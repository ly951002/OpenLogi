"""在独立的本地 Git 仓库验证同步，禁用所有网络传输。"""

import contextlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import urllib.error
from unittest.mock import Mock, patch

import sync_upstream as sync


def git(*args):
    return subprocess.check_output(["git", *args], encoding="utf-8").strip()


class SyncTest(unittest.TestCase):
    def setUp(self):
        env = {
            "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_ALLOW_PROTOCOL": "file", "GIT_TERMINAL_PROMPT": "0",
            "GIT_AUTHOR_NAME": "Test", "GIT_AUTHOR_EMAIL": "test@example.org",
            "GIT_COMMITTER_NAME": "Test", "GIT_COMMITTER_EMAIL": "test@example.org",
            "GITHUB_STEP_SUMMARY": "", "GITHUB_OUTPUT": "",
        }
        # Windows 上整表恢复环境变量会丢失值为空的 Git 配置项。
        for key, value in env.items():
            if key in os.environ:
                self.addCleanup(os.environ.__setitem__, key, os.environ[key])
            else:
                self.addCleanup(os.environ.pop, key, None)
            os.environ[key] = value
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(contextlib.chdir(root))
        self.fork = root / "fork.git"
        self.upstream = root / "upstream.git"
        self.bundle = root / "candidate.bundle"
        self.enterContext(patch.object(sync, "FORK", str(self.fork)))
        self.enterContext(patch.object(sync, "UPSTREAM", str(self.upstream)))
        for repo in [self.fork, self.upstream]:
            git("init", "-q", "--bare", "-b", "master", repo)
        git("init", "-q", "-b", "master", "work")
        self.enterContext(contextlib.chdir("work"))
        git("remote", "add", "origin", self.fork)
        self.commit("Cargo.toml", '[workspace.package]\nversion = "0.9.1"\n')
        self.base = self.commit("mouse.txt", "original\n1\n2\n3\n4\n5\nend\n")
        self.send(self.upstream, "master")
        self.send(self.fork, "master")
        git("switch", "-qc", "custom")
        self.custom = self.commit("mouse.txt", "right alt\n1\n2\n3\n4\n5\nend\n")
        self.send(self.fork, "custom")
        self.log = self.enterContext(patch.object(sync, "record"))
        self.tag = "v0.9.1"
        self.stable(self.base)
        self.enterContext(patch.object(sync.release, "upstream_json", side_effect=self.upstream_json))
        self.enterContext(patch.object(sync.release.GitHub, "request", return_value=[]))
        self.enterContext(patch("urllib.request.urlopen", side_effect=AssertionError("同步测试禁止联网")))

    def stable(self, sha):
        # 只在用完即删除的上游模拟库中设置测试引用。
        git("--git-dir", self.upstream, "update-ref", "refs/tags/" + self.tag, sha)
        self.published = sha

    def upstream_json(self, path):
        if path in ("/releases/latest", "/releases/tags/" + self.tag):
            return dict(tag_name=self.tag, draft=False, prerelease=False)
        if path == "/git/ref/tags/" + self.tag:
            return {"object": dict(type="commit", sha=self.published)}
        raise AssertionError(path)

    def commit(self, path, text):
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")
        git("add", "--", path)
        git("commit", "-qm", "test: " + str(path))
        return git("rev-parse", "HEAD")

    def send(self, repo, branch):
        git("push", "-q", repo, "HEAD:refs/heads/" + branch)

    def upstream_change(self, path="new.txt", text="upstream", *, released=True):
        git("switch", "-q", "master")
        sha = self.commit(path, text)
        self.send(self.upstream, "master")
        if released:
            self.stable(sha)
        git("switch", "-q", "custom")
        return sha

    def tip(self, branch="custom"):
        return git("--git-dir", self.fork, "rev-parse", branch)

    def plan(self, resolution=""):
        return sync.plan(self.custom, self.bundle, resolution)

    def run_step(self, action, **values):
        output = self.bundle.parent / (action + ".out")
        output.write_text("", encoding="utf-8")
        env = {
            **os.environ, "RETRIED": "", "RESOLUTION": "", "VERIFY_ONLY": "false", "AUTO_PUBLISH": "true",
            "TRY_REPAIR": "false",
            "UPSTREAM_TAG": self.tag, "UPSTREAM_SHA": self.published, "REVIEWED_SHA": "", "TARGET_TAG": "",
            "GITHUB_ACTIONS": "true", "GITHUB_REPOSITORY": "ly951002/OpenLogi",
            "GITHUB_REF": "refs/heads/custom", "GITHUB_SHA": self.custom,
            "GITHUB_WORKFLOW_REF": "ly951002/OpenLogi/.github/workflows/custom-sync.yml@refs/heads/custom",
            "GITHUB_EVENT_NAME": "schedule", "RUNNER_TEMP": str(self.bundle.parent),
            "GITHUB_OUTPUT": str(output), **values,
        }
        with patch.object(os, "environ", env), patch.object(sys, "argv", ["sync_upstream.py", action]):
            sync.main()
        if output.exists():
            return dict(line.split("=", 1) for line in output.read_text().splitlines())
        return {}

    def test_ignore_development_commits_after_release(self):
        head = self.upstream_change()
        self.upstream_change("not-released.txt", released=False)
        result = self.plan()
        self.assertEqual(result.upstream, head)
        self.assertEqual(self.tip("master"), head)
        self.assertNotIn("not-released.txt", git("ls-tree", "--name-only", result.candidate))

    def test_draft_beta_and_prerelease_never_advance_branches(self):
        for draft, pre, tag in [(True, False, "v0.9.2"), (False, True, "v0.9.2"),
                                (False, False, "v0.9.2-beta.1")]:
            item = dict(draft=draft, prerelease=pre, tag_name=tag)
            with patch.object(sync.release, "upstream_json", return_value=item):
                self.assertEqual(self.run_step("plan"), {})
        self.assertEqual(sync.tips(), (self.base, self.custom))
        self.assertFalse(self.bundle.exists())

    def test_no_latest_release_is_distinct_from_network_failure(self):
        def missing(code):
            return urllib.error.HTTPError("https://example.invalid", code, "test", {}, None)

        with patch.object(sync.release, "upstream_json", side_effect=[missing(404), [
                dict(draft=False, prerelease=True)]]):
            self.assertEqual(self.run_step("plan"), {})
        with patch.object(sync.release, "upstream_json", side_effect=missing(503)), self.assertRaises(urllib.error.HTTPError):
            self.run_step("plan")
        self.assertEqual(sync.tips(), (self.base, self.custom))

    def test_existing_version_checks_feed_without_republishing_personal_changes(self):
        self.upstream_change("beta.txt", released=False)
        with patch.object(sync.release, "prepare") as prepare:
            for repair in ("false", "true"):
                prepare.return_value = dict(build="false", repair=repair)
                outputs = self.run_step("plan")
                self.assertEqual(outputs["repair"], repair)
                self.assertNotIn("validate", outputs)
                self.assertEqual(outputs["candidate"], self.custom)
            prepare.return_value = dict(build="true", repair="false")
            self.assertEqual(self.run_step("plan")["validate"], "true")
        self.assertEqual(sync.tips(), (self.base, self.custom))
        self.assertFalse(self.bundle.exists())
        with patch.object(sync.release, "GitHub") as api:
            self.run_step("next", CANDIDATE=self.custom, REPAIR="true", RETRY="false")
            self.assertTrue(api.return_value.request.call_args.args[2]["inputs"]["repair_only"])

    def test_retarget_during_fetch_validation_and_dispatch(self):
        head = self.upstream_change()
        self.published = self.base
        with self.assertRaisesRegex(RuntimeError, "发布记录不一致"):
            self.plan()
        self.assertEqual(sync.tips(), (self.base, self.custom))
        self.published = head
        result = self.plan()
        self.published = self.base
        with self.assertRaisesRegex(RuntimeError, "标签发生变化"):
            sync.promote(result)
        self.assertEqual(self.tip(), self.custom)
        api = Mock()
        with self.assertRaisesRegex(RuntimeError, "标签发生变化"):
            sync.follow_up(api, False, result)
        api.request.assert_not_called()

    def test_retarget_of_already_published_version_stops_before_fast_forward(self):
        self.upstream_change()
        old = sync.release.Plan(self.custom, self.base, self.tag)
        item = dict(tag_name=old.tag, draft=False, target_commitish=self.custom, body=old.marker(self.custom))
        with patch.object(sync.release.GitHub, "request", return_value=[item]), self.assertRaises(RuntimeError):
            self.plan()
        self.assertEqual(sync.tips(), (self.base, self.custom))

    def test_sensitive_script_review_only_allows_preview_of_exact_commit(self):
        head = self.upstream_change(".github/scripts/custom-release/release.py")
        with self.assertRaisesRegex(RuntimeError, "人工审查"):
            self.plan()
        with self.assertRaisesRegex(RuntimeError, "只验证"):
            sync.plan(self.custom, self.bundle, "", reviewed=head)
        with self.assertRaisesRegex(RuntimeError, "审查记录"):
            sync.plan(self.custom, self.bundle, "", preview=True, reviewed=self.base)
        result = sync.plan(self.custom, self.bundle, "", preview=True, requested=self.tag, reviewed=head)
        self.assertEqual(result.upstream, head)
        self.assertEqual(sync.tips(), (self.base, self.custom))

    def test_tag_version_mismatch_stops_before_master_moves(self):
        self.upstream_change("Cargo.toml", '[workspace.package]\nversion = "0.10.0"\n')
        with self.assertRaisesRegex(RuntimeError, "工作区版本不一致"):
            self.plan()
        self.assertEqual(sync.tips(), (self.base, self.custom))

    def test_new_upstream_keeps_custom_changes_but_resets_patch(self):
        self.tag = "v0.9.2"
        head = self.upstream_change("Cargo.toml", '[workspace.package]\nversion = "0.9.2"\n')
        result = self.plan()
        self.assertEqual(result.upstream, head)
        self.assertTrue(sync.contains(result.candidate, self.custom))
        self.assertTrue(sync.contains(result.candidate, head))
        self.assertIn("right alt", git("show", result.candidate + ":mouse.txt"))
        self.assertEqual(sync.release.workspace_version(result.candidate), "0.9.2")
        plan = sync.release.Plan(result.candidate, result.upstream, result.tag)
        self.assertEqual(plan.tag, "v0.9.2-custom")
        self.assertEqual(self.tip(), self.custom)

    def test_preview_in_fresh_checkout_cannot_write_or_dispatch(self):
        head = self.upstream_change()
        before = git("--git-dir", self.fork, "show-ref")
        options = dict(GITHUB_EVENT_NAME="workflow_dispatch", VERIFY_ONLY="true")
        outputs = self.run_step("plan", **options)
        self.assertEqual(outputs["validate"], "true")
        self.assertEqual(outputs["tag"], self.tag)
        self.assertEqual(outputs["upstream"], head)
        self.assertTrue(self.bundle.with_name("candidate.diff").is_file())
        git("clone", "-q", "--no-local", self.fork, "../preview")
        with contextlib.chdir("../preview"):
            git("switch", "-q", "--detach", self.custom)
            options["CANDIDATE"] = outputs["candidate"]
            self.run_step("checkout", **options)
            self.assertEqual(git("rev-parse", "HEAD"), outputs["candidate"])
            self.assertEqual(Path("new.txt").read_text(), "upstream")
            with patch.object(sync.release, "GitHub") as api:
                for job in ("promote", "next"):
                    with self.assertRaisesRegex(RuntimeError, "只验证"):
                        self.run_step(job, **options)
                api.assert_not_called()
        self.assertEqual(git("--git-dir", self.fork, "show-ref"), before)

    def test_validate_exact_merge_in_fresh_checkout_before_advancing(self):
        head = self.upstream_change()
        outputs = self.run_step("plan")
        self.assertEqual(outputs["validate"], "true")
        self.assertEqual(outputs["upstream"], head)
        result = sync.Snapshot(self.custom, head, outputs["candidate"], self.tag)
        self.assertEqual(self.tip("master"), head)
        self.assertEqual(self.tip(), self.custom)
        self.assertEqual(git("rev-parse", "HEAD"), self.custom)
        self.assertTrue(self.bundle.exists())
        for job in ("validate", "promote"):
            git("clone", "-q", "--no-local", self.fork, "../" + job)
            with contextlib.chdir("../" + job):
                git("switch", "-q", "--detach", self.custom)
                env = {"CANDIDATE": result.candidate, "UPSTREAM_SHA": head}
                if job == "validate":
                    self.run_step("checkout", **env)
                    self.assertEqual(git("rev-parse", "HEAD"), result.candidate)
                    self.assertEqual(Path("mouse.txt").read_text(), "right alt\n1\n2\n3\n4\n5\nend\n")
                    self.assertEqual(Path("new.txt").read_text(), "upstream")
                    self.assertEqual(self.tip(), self.custom)
                else:
                    self.run_step("promote", **env)
                    self.assertEqual(git("rev-parse", "HEAD"), self.custom)
        self.assertEqual(self.tip(), result.candidate)
        self.assertEqual(git("show", "-s", "--format=%P", result.candidate),
                         f"{self.custom} {head}")
        self.assertEqual(git("--git-dir", self.fork, "branch", "--list", "sync/*"), "")
        self.assertEqual(git("--git-dir", self.upstream, "branch", "--list", "custom"), "")

    def test_dispatch_pins_both_commits_and_version(self):
        with patch.object(sync.release, "GitHub") as api:
            self.run_step("next", CANDIDATE=self.custom, AUTO_PUBLISH="false")
            api.assert_not_called()
        result = self.plan()
        self.assertEqual(result.candidate, self.custom)
        self.assertFalse(self.bundle.exists())
        self.assertEqual(self.tip(), self.custom)
        self.assertEqual(self.tip("master"), self.base)
        api = Mock()
        sync.follow_up(api, False, result)
        api.request.assert_called_once_with(
            "POST", "/actions/workflows/custom-windows-release.yml/dispatches",
            {"ref": "custom", "inputs": {"publish": True, "expected_sha": self.custom,
             "expected_upstream_sha": self.base, "expected_version": "0.9.1", "repair_only": False}})

    def test_separate_lines_merge_and_unchanged_second_run_creates_nothing(self):
        self.upstream_change("mouse.txt", "original\n1\n2\n3\n4\n5\nupstream\n")
        result = self.plan()
        self.assertEqual(git("show", result.candidate + ":mouse.txt"),
                         "right alt\n1\n2\n3\n4\n5\nupstream")
        sync.promote(result)
        self.custom = result.candidate
        self.assertEqual(self.plan().candidate, result.candidate)

    def test_divergence_lists_both_sides_without_changing_either(self):
        git("switch", "-q", "master")
        fork_only = self.commit("fork.txt", "fork")
        self.send(self.fork, "master")
        git("switch", "-q", "--detach", self.base)
        head = self.commit("new.txt", "new")
        self.send(self.upstream, "master")
        self.stable(head)
        git("switch", "-q", "custom")
        with self.assertRaisesRegex(RuntimeError, "快进"):
            self.plan()
        self.assertIn(fork_only, str(self.log.call_args_list))
        self.assertIn(head, str(self.log.call_args_list))
        self.assertEqual(self.tip("master"), fork_only)
        self.assertEqual(self.tip(), self.custom)

    def test_conflict_and_manual_recovery_preserve_both_parents(self):
        head = self.upstream_change("mouse.txt", "new upstream\n")
        with self.assertRaisesRegex(RuntimeError, "冲突"):
            self.plan()
        self.assertIn("mouse.txt", str(self.log.call_args_list))
        self.assertEqual(self.tip(), self.custom)
        self.assertEqual(self.tip("master"), head)
        self.assertFalse(self.bundle.exists())
        git("switch", "-qc", "sync/manual")
        merge = subprocess.run(["git", "merge", "--no-commit", head], capture_output=True)
        self.assertEqual(merge.returncode, 1)
        resolution = self.commit("mouse.txt", "new upstream + right alt\n")
        self.send(self.fork, "sync/manual")
        git("switch", "-q", "custom")
        result = self.plan("sync/manual")
        self.assertEqual(result.candidate, resolution)
        sync.import_candidate(result, self.bundle)
        sync.promote(result)
        self.assertEqual(self.tip(), resolution)

    def test_trial_conflict_bundle_preserves_both_histories_without_changing_fork(self):
        import repair
        git("switch", "-q", "master")
        self.base = self.commit(repair.RECORDER, "fn key() {\n    alt()\n}\n")
        self.send(self.fork, "master")
        git("switch", "-qc", "trial")
        self.custom = self.commit(repair.RECORDER, "fn key() {\n    right_alt()\n}\n")
        git("merge", "--no-edit", "custom")
        self.custom = git("rev-parse", "HEAD")
        self.send(self.fork, "custom")
        upstream = self.upstream_change(repair.RECORDER, "fn key() {\n    release(alt())\n}\n")
        git("switch", "-q", "trial")
        before = git("--git-dir", self.fork, "show-ref")
        with self.assertRaisesRegex(RuntimeError, "只验证"):
            self.run_step("plan", TRY_REPAIR="true")
        result = self.run_step("plan", GITHUB_EVENT_NAME="workflow_dispatch", VERIFY_ONLY="true", TRY_REPAIR="true")
        self.assertEqual(result["conflict"], "conflict:" + repair.RECORDER)
        snapshot = sync.Snapshot(self.custom, upstream, result["candidate"], self.tag)
        git("clone", "-q", "--no-local", self.fork, "../inspect")
        with contextlib.chdir("../inspect"), patch("os.environ", {
                **os.environ,
                "DIAGNOSTIC": result["conflict"], "MASTER_SHA": self.base, "ATTEMPT": "1",
                "GITHUB_OUTPUT": str(self.bundle.parent / "repair.out")}):
            git("switch", "-q", "--detach", self.custom)
            path, source, reason = repair.candidate(snapshot, self.bundle.parent)
            self.assertIn("right_alt", repair.make_prompt(path, source, reason, ""))
            old = "\n".join(source.splitlines()[1:-1])
            repair.save_patch(snapshot, self.bundle.parent, path, source, reason,
                              dict(before=old, after="    release(right_alt())", cause="conflict", retest="both"))
        repaired = (self.bundle.parent / "repair.out").read_text().strip().split("=")[1]
        git("clone", "-q", "--no-local", self.fork, "../verify")
        with contextlib.chdir("../verify"):
            git("switch", "-q", "--detach", self.custom)
            sync.import_candidate(sync.Snapshot(self.custom, upstream, repaired, self.tag), self.bundle)
            self.assertIn("release(right_alt())", git("show", repaired + ":" + repair.RECORDER))
        self.assertEqual(git("--git-dir", self.fork, "show-ref"), before)

    def test_manual_branch_must_contain_both_tips(self):
        self.upstream_change()
        self.send(self.fork, "sync/old")
        for name in ("master", "custom", "sync/../x", "sync/old"):
            with self.subTest(branch=name), self.assertRaises(RuntimeError):
                self.plan(name)
        self.assertEqual(self.tip(), self.custom)

    def test_concurrent_custom_commit_is_preserved_and_replanned(self):
        head = self.upstream_change()
        result = self.plan()
        newer = self.commit("mine.txt", "personal")
        self.send(self.fork, "custom")
        with self.assertRaises(sync.Moved):
            sync.promote(result)
        api = Mock()
        with self.assertRaises(sync.Moved):
            sync.follow_up(api, False, result)
        api.request.assert_not_called()
        self.assertEqual(self.tip(), newer)
        with self.assertRaises(sync.Moved):
            self.plan()
        fresh = sync.plan(newer, self.bundle.with_suffix(".retry"), "")
        self.assertNotEqual(fresh.candidate, result.candidate)
        self.assertEqual(git("show", "-s", "--format=%P", fresh.candidate), f"{newer} {head}")

    def test_new_tip_can_only_request_one_automatic_retry(self):
        api = Mock()
        with patch("os.getenv", return_value=""):
            sync.follow_up(api, True, None)
        api.request.assert_called_once_with(
            "POST", "/actions/workflows/custom-sync.yml/dispatches",
            {"ref": "custom", "inputs": {"retried": True, "verify_only": False}})
        for env in ({"RETRIED": "true"}, {"RESOLUTION": "sync/manual"}):
            with patch("os.getenv", side_effect=env.get), self.assertRaises(RuntimeError):
                sync.follow_up(api, True, None)
        self.assertEqual(api.request.call_count, 1)

    def test_changed_master_stops_promotion(self):
        self.upstream_change()
        result = self.plan()
        git("switch", "-q", "master")
        self.commit("other.txt", "change")
        self.send(self.fork, "master")
        with self.assertRaises(sync.Moved):
            sync.promote(result)
        self.assertEqual(self.tip(), self.custom)

    def test_validation_failure_or_wrong_bundle_never_advances_custom(self):
        self.upstream_change()
        result = self.plan()
        with self.assertRaises(RuntimeError):
            sync.import_candidate(result, self.bundle.with_suffix(".missing"))
        self.bundle.write_bytes(b"corrupt")
        with self.assertRaises(RuntimeError):
            sync.import_candidate(result, self.bundle)
        self.assertEqual(self.tip(), self.custom)

    def test_stale_validation_dispatches_only_a_fresh_sync(self):
        head = self.upstream_change()
        result = self.plan()
        newer = self.commit("change.txt", "edit")
        self.send(self.fork, "custom")
        git("switch", "-q", "--detach", self.custom)
        outputs = self.run_step("promote", CANDIDATE=result.candidate, UPSTREAM_SHA=head)
        self.assertEqual(outputs, {"retry": "true"})
        with patch.object(sync.release, "GitHub") as api:
            self.run_step("next", CANDIDATE=result.candidate, RETRY=outputs["retry"])
            api.return_value.request.assert_called_once_with(
                "POST", "/actions/workflows/custom-sync.yml/dispatches",
                {"ref": "custom", "inputs": {"retried": True, "verify_only": False}})
        self.assertEqual(self.tip(), newer)

    def test_upstream_workflow_changes_require_review(self):
        self.upstream_change(".github/workflows/test.yml", "name: Review\n")
        with self.assertRaisesRegex(RuntimeError, "工作流"):
            self.plan()
        self.assertEqual(self.tip(), self.custom)

    def test_only_designated_fork_and_events_are_allowed(self):
        env = {
            "GITHUB_ACTIONS": "true",
            "GITHUB_REPOSITORY": "ly951002/OpenLogi",
            "GITHUB_REF": "refs/heads/custom",
            "GITHUB_WORKFLOW_REF": "ly951002/OpenLogi/.github/workflows/custom-sync.yml@refs/heads/custom",
            "GITHUB_EVENT_NAME": "schedule",
        }
        with patch("os.getenv", side_effect=env.get):
            sync.check_context()
            env["GITHUB_EVENT_NAME"] = "workflow_dispatch"
            sync.check_context()
            for key in env:
                with patch.dict(env, {key: "other"}), self.assertRaises(RuntimeError):
                    sync.check_context()


if __name__ == "__main__":
    unittest.main()
