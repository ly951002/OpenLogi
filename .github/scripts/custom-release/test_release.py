"""在本机模拟 GitHub 发布，不连接远端。"""

import base64
import hashlib
import json
import subprocess
import os
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest.mock import patch

import release as r


class FakeGitHub:
    def __init__(self, plan):
        self.head = plan.sha
        self.master = plan.base
        self.tag = None
        self.release = None
        self.uploads = 0
        self.change_head = False
        self.fail_at = 0

    def request(self, method, path, data=None):
        if path == "/git/ref/heads/master":
            return {"object": {"sha": self.master}}
        if path == "/git/ref/heads/custom":
            return {"object": {"sha": self.head}}
        if path.startswith("/git/ref/tags/"):
            return {"object": {"sha": self.tag}} if self.tag else None
        if path.startswith("/releases?"):
            return [self.release] if self.release else []
        if method == "POST" and path == "/releases":
            assert not self.release and data["draft"]
            self.release = dict(data, id=1, assets=[])
        elif path == "/releases/1" and method == "PATCH":
            assert self.release["draft"]
            self.release.update(data)
            if not self.release["draft"]:
                self.tag = self.release["target_commitish"]
        elif method == "DELETE" and path.startswith("/releases/assets/"):
            assert self.release["draft"]
            self.release["assets"] = [a for a in self.release["assets"]
                                      if a["id"] != int(path.split("/")[-1])]
        elif path != "/releases/1" or method != "GET":
            raise AssertionError((method, path))
        return self.release

    def upload(self, release_id, path):
        assert release_id == 1 and self.release["draft"]
        self.uploads += 1
        if self.uploads == self.fail_at:
            raise RuntimeError("网络中断")
        self.release["assets"].append({
            "id": self.uploads, "name": path.name, "state": "uploaded",
            "digest": "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest(),
        })
        if self.change_head:
            self.head = "d" * 40


class VersionTest(unittest.TestCase):
    @patch.dict(r.CUSTOM_PATCHES, {"v0.9.1": 1}, clear=True)
    def test_custom_patch_follows_only_its_upstream(self):
        plan = r.Plan("a" * 40, "b" * 40, "v0.9.1")
        self.assertEqual(plan.version, "0.9.1")
        self.assertEqual(plan.tag, "v0.9.1-custom.1")
        self.assertEqual(plan.stem, "OpenLogi-0.9.1-custom.1-x64")
        newer = r.Plan(plan.sha, "c" * 40, "v0.9.2")
        self.assertEqual(newer.tag, "v0.9.2-custom")
        self.assertEqual(newer.stem, "OpenLogi-0.9.2-custom-x64")

    def test_patch_order_is_numeric_and_canonical(self):
        tags = ["v0.9.1-custom", "v0.9.1-custom.1", "v0.9.1-custom.9", "v0.9.1-custom.10", "v0.9.2-custom"]
        self.assertEqual(sorted(reversed(tags), key=r.release_order), tags)
        for suffix in [".0", ".01", ".65536", ".1.2", "-rc", ".-1"]:
            with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                r.release_order("v0.9.1-custom" + suffix)

    def test_canonical_stable_tag_and_msi_limits(self):
        for tag in ("v0.9.1", "v0.10.0", "v1.0.0", "v255.255.65535"):
            self.assertEqual(r.version(tag), tag[1:])
        for tag in ("0.9.1", "v0.09.1", "v0.9", "v0.9.1.1", "v0.9.1-custom",
                    "v0.9.1-beta.1", "v0.9.1+build", "v256.0.0", "v0.256.0",
                    "v0.9.65536", "v0.9.1\n", "v０.9.1"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                r.version(tag)

    def test_release_must_be_published_and_resolve_to_a_commit(self):
        item = dict(tag_name="v0.9.1", draft=False, prerelease=False)
        commit = dict(type="commit", sha="a" * 40)
        for overrides in [dict(draft=True), dict(prerelease=True), dict(tag_name="v0.9.2")]:
            with patch.object(r, "upstream_json", return_value=item | overrides), self.assertRaises(RuntimeError):
                r.upstream_commit("v0.9.1")
        for refs in [[{"object": commit}], [{"object": dict(type="tag", sha="b" * 40)}, {"object": commit}]]:
            with patch.object(r, "upstream_json", side_effect=[item, *refs]):
                self.assertEqual(r.upstream_commit("v0.9.1"), commit["sha"])

    def test_tagged_commit_and_custom_checkout_must_agree(self):
        sha, base = "a" * 40, "b" * 40
        for changed in [sha, base]:
            def workspace(ref=None):
                return "0.9.0" if ref == changed else "0.9.1"

            with (self.subTest(changed=changed), patch.object(r, "git", side_effect=["false", sha, base]),
                  patch.object(r, "workspace_version", workspace), patch.object(r, "upstream_commit", return_value=base),
                  self.assertRaisesRegex(RuntimeError, "工作区版本不一致")):
                r.Plan.checkout()

    def test_post_release_commits_may_be_tested_but_not_published(self):
        sha, base, development = "a" * 40, "b" * 40, "c" * 40
        with patch.object(r, "workspace_version", return_value="0.9.1"), \
                patch.object(r, "upstream_commit", return_value=base):
            with patch.object(r, "git", side_effect=["false", sha, base]):
                self.assertEqual(r.Plan.checkout().version, "0.9.1")
            with patch.object(r, "git", side_effect=["false", sha, base, development]), \
                    self.assertRaisesRegex(RuntimeError, "禁止发布"):
                r.Plan.checkout(publishing=True)
            with patch.object(r, "git", side_effect=["false", sha, base, base]):
                self.assertEqual(r.Plan.checkout(publishing=True).base, base)


class ReleaseTest(unittest.TestCase):
    def setUp(self):
        temp_keys = tempfile.TemporaryDirectory()
        self.addCleanup(temp_keys.cleanup)
        key = Path(temp_keys.name) / "test.key"
        pub = key.with_suffix(".pub")
        subprocess.run(["minisign", "-G", "-W", "-p", pub, "-s", key],
                       stdout=subprocess.DEVNULL, check=True)
        env = patch.dict(os.environ, {
            "REPAIR_ONLY": "false", "EXPECTED_UPSTREAM_SHA": "",
            "OPENLOGI_UPDATE_BASE_URL": "https://ly951002.github.io/OpenLogi",
            "OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY": pub.read_text().splitlines()[1],
            "OPENLOGI_UPDATE_MINISIGN_SECRET_KEY": base64.b64encode(key.read_bytes()).decode(),
        })
        env.start()
        self.addCleanup(env.stop)
        self.enterContext(patch.dict(r.CUSTOM_PATCHES, {}, clear=True))
        self.plan = r.Plan("a" * 40, "b" * 40, "v0.9.1")
        self.api = FakeGitHub(self.plan)
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        for name in self.plan.packages:
            (self.folder / name).write_bytes(name.encode())
        r.write_checksums(self.plan, self.folder)
        r.sign(self.plan, self.folder)

    def publish(self):
        return r.publish(self.plan, self.folder, self.api, "2026-12-31")

    def test_feed_requires_all_public_downloads_and_retries_without_republishing(self):
        self.publish()
        with tempfile.TemporaryDirectory() as dest:
            site = Path(dest) / "site"
            def fetch(url):
                self.assertTrue(url.startswith("https://github.com/ly951002/OpenLogi/releases/download/" + self.plan.tag + "/"))
                return (self.folder / url.split("/")[-1]).read_bytes()

            for bad in [lambda _: b"incorrect", lambda _: b""]:
                with self.assertRaises(RuntimeError):
                    r.feed(self.plan, self.api, site, bad)
                self.assertFalse(site.exists())
            r.feed(self.plan, self.api, site, fetch)
            manifest = site / "channels/stable/latest.json"
            self.assertTrue(manifest.with_suffix(".json.minisig").exists())
            data = json.loads(manifest.read_bytes())
            self.assertEqual(data["version"], self.plan.version)
            self.assertEqual([a["format"] for a in data["assets"]], ["msi", "zip"])
            self.assertEqual(self.api.uploads, 7)

    def test_tampered_signatures_or_wrong_configuration_stop_before_upload(self):
        for key in ["OPENLOGI_UPDATE_BASE_URL", "OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY"]:
            with patch.dict(os.environ, {key: ""}), self.assertRaises(RuntimeError):
                self.publish()
        with patch.dict(os.environ, {"OPENLOGI_UPDATE_BASE_URL": "https://updates.openlogi.org"}), self.assertRaises(RuntimeError):
            self.publish()
        for name in self.plan.signed_files:
            path = self.folder / name
            saved = path.read_bytes()
            path.write_bytes(b"bad")
            with self.assertRaises(RuntimeError):
                self.publish()
            path.write_bytes(saved)
        self.assertIsNone(self.api.release)

    def test_missing_secret_and_wrong_public_key_are_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            unsigned = Path(temp)
            for name in self.plan.packages:
                (unsigned / name).write_bytes(b"unsigned")
            r.write_checksums(self.plan, unsigned)
            with patch.dict(os.environ, {"OPENLOGI_UPDATE_MINISIGN_SECRET_KEY": ""}), self.assertRaises(RuntimeError):
                r.sign(self.plan, unsigned)
            self.assertFalse((unsigned / "latest.json").exists())
        other_key = base64.b64encode(b"Ed" + bytes(40)).decode()
        with patch.dict(os.environ, {"OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY": other_key}), self.assertRaises(RuntimeError):
            self.publish()
        self.assertIsNone(self.api.release)

    def test_signature_is_verified_even_when_attacker_rewrites_checksums(self):
        path = self.folder / "latest.json.minisig"
        path.write_bytes(b"tampered")
        hashes = {p.name: r.digest(p) for p in self.folder.iterdir()}
        (self.folder / r.SUMS).write_bytes(r.sums(self.plan, hashes))
        with self.assertRaisesRegex(RuntimeError, "Minisign"):
            self.publish()
        self.assertIsNone(self.api.release)

    def test_version_and_tag(self):
        self.assertEqual(self.plan.version, "0.9.1")
        self.assertEqual(self.plan.tag, "v0.9.1-custom")
        self.assertEqual(self.plan.packages, ("OpenLogi-0.9.1-custom-x64.msi", "OpenLogi-0.9.1-custom-x64.zip"))
        self.publish()
        self.assertEqual(self.api.release["name"], "OpenLogi v0.9.1 Custom")
        for instruction in ("1.0.2221", "Back up", "quit OpenLogi", "Uninstall", self.plan.packages[0]):
            self.assertIn(instruction, self.api.release["body"])
        self.assertEqual(self.api.release["make_latest"], "true")

    def test_signed_patch_and_next_upstream_are_separate_releases(self):
        self.publish()
        first = self.api.release
        with patch.dict(r.CUSTOM_PATCHES, {"v0.9.1": 1}), tempfile.TemporaryDirectory() as directory:
            plan = r.Plan("c" * 40, self.plan.base, "v0.9.1")
            with patch.object(self.api, "request", return_value=[first]):
                self.assertIsNone(r.find_release(plan, self.api))
                with self.assertRaisesRegex(RuntimeError, "上游提交"):
                    r.find_release(r.Plan(plan.sha, "d" * 40, plan.upstream_tag), self.api)
            folder = Path(directory)
            for name in plan.packages:
                (folder / name).write_bytes(name.encode())
            r.write_checksums(plan, folder)
            r.sign(plan, folder)
            api = FakeGitHub(plan)
            r.publish(plan, folder, api, "2027-01-01")
            data = json.loads((folder / r.MANIFEST).read_bytes())
            self.assertEqual((data["version"], data["custom_patch"], data["tag"]), ("0.9.1", 1, plan.tag))
            self.assertEqual(api.release["name"], "OpenLogi v0.9.1-custom.1")
            self.assertFalse(api.release["prerelease"])
            self.assertIn("manually", api.release["body"])
            self.assertEqual(api.uploads, 7)
            with patch.object(api, "request", return_value=[api.release, first]):
                self.assertIsNone(r.find_release(r.Plan(plan.sha, "e" * 40, "v0.9.2"), api))
                with patch.dict(r.CUSTOM_PATCHES, {}, clear=True), self.assertRaisesRegex(RuntimeError, "禁止回退"):
                    r.find_release(plan, api)

    def test_another_commit_cannot_replace_a_published_version(self):
        self.publish()
        original = json.dumps(self.api.release)
        self.api.head = "c" * 40
        self.plan = r.Plan(self.api.head, self.plan.base, self.plan.upstream_tag)
        self.publish()
        self.assertEqual(self.api.uploads, 7)
        self.assertEqual(json.dumps(self.api.release), original)

    def test_manual_builds_repeat_without_publishing_or_repairing(self):
        self.publish()
        with patch.object(r, "current_feed", return_value=True) as check:
            self.assertEqual(r.prepare(self.plan, self.api, False),
                             dict(build="true", repair="false", publish="false"))
            check.assert_not_called()
            self.assertEqual(r.prepare(self.plan, self.api, True),
                             dict(build="false", repair="false", publish="true"))
            check.return_value = False
            self.assertEqual(r.prepare(self.plan, self.api, True),
                             dict(build="false", repair="true", publish="true"))
        self.assertEqual(self.api.uploads, 7)

    def test_tag_reassignment_and_unrelated_draft_block_publication(self):
        self.publish()
        self.api.tag = "d" * 40
        with self.assertRaises(RuntimeError):
            self.publish()
        self.api.tag = None
        self.api.release["draft"] = True
        self.api.head = "c" * 40
        self.plan = r.Plan(self.api.head, self.plan.base, self.plan.upstream_tag)
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertEqual(self.api.uploads, 7)

    def test_existing_feed_must_match_signed_release_before_skipping(self):
        self.publish()
        item = self.api.release
        seen = []

        def fetch(url):
            seen.append(url)
            return (self.folder / url.split("/")[-1]).read_bytes()

        self.assertTrue(r.current_feed(item, fetch))
        self.assertEqual(seen, [r.BASE_URL + "/channels/stable/latest.json",
                                r.BASE_URL + "/channels/stable/latest.json.minisig"])
        self.assertFalse(r.current_feed(item, lambda _: b"older version"))
        for status in [404, 503]:
            def offline(url):
                raise urllib.error.HTTPError(url, status, "unavailable", {}, None)

            if status == 404:
                self.assertFalse(r.current_feed(item, offline))
            else:
                with self.assertRaises(urllib.error.HTTPError):
                    r.current_feed(item, offline)
        self.assertEqual(self.api.uploads, 7)

    def test_publish_once_and_keep_previous_release(self):
        self.publish()
        self.assertFalse(self.api.release["draft"])
        self.assertEqual(self.api.tag, self.plan.sha)
        self.assertIn(self.plan.base, self.api.release["body"])
        self.assertIn(self.plan.version, self.api.release["body"])
        self.assertIn("2026-12-31 UTC", self.api.release["body"])
        self.publish()
        self.assertEqual(self.api.uploads, 7)

    def test_old_numbering_is_history_and_newer_stable_blocks_rollback(self):
        history = [{"tag_name": "custom-20261231-e2c69db3c6e6", "draft": False},
                   {"tag_name": "v1.0.0-custom", "draft": True},
                   {"tag_name": "v1.0.0-custom", "draft": False, "prerelease": True}]
        with patch.object(self.api, "request", return_value=history):
            self.assertIsNone(r.find_release(self.plan, self.api))
            history.append({"tag_name": "v0.10.0-custom", "draft": False})
            with self.assertRaisesRegex(RuntimeError, "禁止回退"):
                r.find_release(self.plan, self.api)

    def test_repair_never_rebuilds_or_resigns_missing_release(self):
        with patch.dict(os.environ, {"REPAIR_ONLY": "true"}), self.assertRaisesRegex(RuntimeError, "禁止重新构建"):
            r.prepare(self.plan, self.api, True)
        self.assertEqual(self.api.uploads, 0)

    def test_verify_public_feed_after_deploy_does_not_republish(self):
        self.publish()
        with patch.object(r.time, "sleep") as wait, patch.object(r, "current_feed") as check:
            check.side_effect = [False, True]
            r.confirm_feed(self.plan, self.api)
            wait.assert_called_once()
            check.side_effect = None
            check.return_value = False
            with self.assertRaisesRegex(RuntimeError, "线上清单"):
                r.confirm_feed(self.plan, self.api)
        self.assertEqual(self.api.uploads, 7)

    def test_synchronized_publication_requires_three_matching_inputs(self):
        env = dict(GITHUB_ACTIONS="true", GITHUB_REPOSITORY=r.REPO, GITHUB_REF="refs/heads/custom",
                   GITHUB_SHA=self.plan.sha, GITHUB_EVENT_NAME="workflow_dispatch", PUBLISH_REQUESTED="true",
                   GITHUB_ACTOR="github-actions[bot]", EXPECTED_SHA=self.plan.sha,
                   EXPECTED_UPSTREAM_SHA=self.plan.base, EXPECTED_UPSTREAM_VERSION=self.plan.version)
        with patch.dict(os.environ, env):
            r.check_context(self.plan)
            for key, value in [("EXPECTED_UPSTREAM_VERSION", "0.9.2"), ("EXPECTED_UPSTREAM_SHA", "c" * 40),
                               ("EXPECTED_SHA", ""), ("GITHUB_EVENT_NAME", "push")]:
                with patch.dict(os.environ, {key: value}), self.assertRaises(RuntimeError):
                    r.check_context(self.plan)
            with patch.dict(os.environ, {"EXPECTED_UPSTREAM_SHA": "", "EXPECTED_UPSTREAM_VERSION": ""}):
                with self.assertRaisesRegex(RuntimeError, "缺少同步验证记录"):
                    r.check_context(self.plan)
                with patch.dict(os.environ, {"GITHUB_ACTOR": "maintainer"}):
                    r.check_context(self.plan)
            self.api.master = "c" * 40
            with self.assertRaisesRegex(RuntimeError, "master"):
                self.publish()
        self.assertEqual(self.api.uploads, 0)

    def test_only_the_requested_fork_branch_and_verified_commit_are_allowed(self):
        env = {"GITHUB_ACTIONS": "true", "GITHUB_REPOSITORY": r.REPO,
               "GITHUB_REF": "refs/heads/custom", "GITHUB_SHA": self.plan.sha}
        with patch.dict(os.environ, env, clear=True):
            r.check_context(self.plan)
            for key, value in [("GITHUB_REF", "refs/heads/master"),
                               ("EXPECTED_SHA", "d" * 40),
                               ("GITHUB_REF", "refs/tags/custom-test"),
                               ("GITHUB_REPOSITORY", "AprilNEA/OpenLogi"),
                               ("GITHUB_ACTIONS", "false"),
                               ("GITHUB_SHA", "b" * 40)]:
                with patch.dict(os.environ, {key: value}), self.assertRaises(RuntimeError):
                    r.check_context(self.plan)

    def test_signing_checks_build_identity_and_independent_checksum(self):
        for name in self.plan.signed_files:
            (self.folder / name).unlink()
        r.write_checksums(self.plan, self.folder)
        env = dict(BUILD_ARTIFACT="17", GITHUB_RUN_ID="8", GITHUB_RUN_ATTEMPT="2",
                   BUILD_SUMS=r.digest(self.folder / r.SUMS))
        artifact = dict(id=17, name=self.plan.stem + "-2", expired=False,
                        workflow_run=dict(id=8, head_sha=self.plan.sha, head_branch="custom"))
        with patch.dict(os.environ, env), patch.object(self.api, "request", return_value=artifact):
            r.verify_build(self.plan, self.folder, self.api)
            for key, value in [("id", 7), ("name", "other"), ("expired", True),
                               ("workflow_run", dict(artifact["workflow_run"], head_sha="c" * 40)),
                               ("workflow_run", dict(artifact["workflow_run"], head_branch="master"))]:
                with patch.dict(artifact, {key: value}), self.assertRaises(RuntimeError):
                    r.verify_build(self.plan, self.folder, self.api)
            (self.folder / self.plan.packages[0]).write_bytes(b"changed")
            r.write_checksums(self.plan, self.folder)
            with self.assertRaisesRegex(RuntimeError, "摘要"):
                r.verify_build(self.plan, self.folder, self.api)

    def test_unreviewed_signing_code_is_rejected(self):
        trusted = "d" * 40
        with patch.object(r, "git", side_effect=[trusted, ""]):
            r.require_review(self.plan.sha, trusted)
        with patch.object(r, "git", side_effect=[trusted, ".github/workflows/custom-sync.yml"]), self.assertRaises(RuntimeError):
            r.require_review(self.plan.sha, trusted)
        with self.assertRaises(RuntimeError):
            r.require_review(self.plan.sha, "")

    def test_rebuilt_files_replace_only_the_matching_draft(self):
        self.api.fail_at = 2
        with self.assertRaises(RuntimeError):
            self.publish()
        for name in self.plan.signed_files:
            (self.folder / name).unlink()
        (self.folder / self.plan.packages[0]).write_bytes(b"rebuilt")
        r.write_checksums(self.plan, self.folder)
        r.sign(self.plan, self.folder)
        self.publish()
        self.assertFalse(self.api.release["draft"])
        self.assertEqual(len(self.api.release["assets"]), 7)
        self.api.release["body"] = "another release"
        with self.assertRaises(RuntimeError):
            self.publish()

    def test_bad_upload_keeps_the_release_private(self):
        upload = self.api.upload

        def corrupt(release_id, path):
            upload(release_id, path)
            self.api.release["assets"][-1]["digest"] = None

        self.api.upload = corrupt
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertTrue(self.api.release["draft"])

    def test_changed_branch_before_or_during_upload(self):
        self.api.head = "c" * 40
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertIsNone(self.api.release)
        self.api.head = self.plan.sha
        self.api.change_head = True
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertTrue(self.api.release["draft"])

    def test_interrupted_upload_resumes_draft(self):
        self.api.fail_at = 2
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertTrue(self.api.release["draft"])
        self.publish()
        self.assertFalse(self.api.release["draft"])
        self.assertEqual(self.api.uploads, 8)

    def test_wrong_tag_or_damaged_release_cannot_be_replaced(self):
        self.api.tag = "c" * 40
        with self.assertRaises(RuntimeError):
            self.publish()
        self.api.tag = None
        self.publish()
        self.api.release["assets"][0]["digest"] = "sha256:" + "0" * 64
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertEqual(self.api.uploads, 7)

    def test_reject_corrupt_or_extra_local_files(self):
        extra = self.folder / "config.toml"
        extra.write_text("private", encoding="utf-8")
        with self.assertRaises(RuntimeError):
            self.publish()
        extra.unlink()
        (self.folder / self.plan.packages[0]).write_bytes(b"changed")
        with self.assertRaises(RuntimeError):
            self.publish()
        self.assertIsNone(self.api.release)


if __name__ == "__main__":
    unittest.main()
