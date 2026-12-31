"""只用本地示例和模拟响应检查云端修复的权限与次数。"""
import json
import io
import contextlib
import unittest
from unittest.mock import Mock, patch

import repair as r


class RepairTest(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(r.sync, "record"))
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))

    def test_error_adapter_never_offers_the_patch_or_changes_verification(self):
        event = "events.emit(DriverEvent::Failed(error.to_string()));"
        source = "verify_signature();\n    " + event + "\ncheck_url();"
        reason = "E0308:2:" + r.UPDATER
        prompt = r.make_prompt(r.UPDATER, source, reason, "")
        self.assertNotIn("verify_signature", prompt)
        self.assertNotIn("gpui_updater::ErrorKind::Other", prompt)
        reply = dict(before="error.to_string()", cause="type change", retest="driver",
                     after="gpui_updater::UpdateError::new(gpui_updater::ErrorKind::Other, error.to_string())")
        data = dict(status="completed", usage=dict(input_tokens=200, output_tokens=100),
                    output=[dict(type="message", content=[dict(type="output_text", text=json.dumps(reply))])])
        with patch.object(r.urllib.request, "urlopen", return_value=io.BytesIO(json.dumps(data).encode())):
            answer = r.ask(prompt, "simulation")
        updated = r.apply_answer(r.UPDATER, source, reason, answer)
        self.assertTrue(updated.startswith("verify_signature();\n    events.emit("))
        self.assertTrue(updated.endswith("\ncheck_url();"))
        self.assertEqual(updated.count("error.to_string()"), 1)
        for edit in (dict(before="verify_signature();"), dict(after="return"),
                     dict(after=reply["after"].replace("error.to_string()", "String::new()"))):
            with self.assertRaises(ValueError):
                r.apply_answer(r.UPDATER, source, reason, reply | edit)
        data["usage"]["output_tokens"] = 10000
        with patch.object(r.urllib.request, "urlopen", return_value=io.BytesIO(json.dumps(data).encode())):
            with self.assertRaisesRegex(RuntimeError, "费用上限"):
                r.ask(prompt, "simulation")

    def test_stale_branch_or_retargeted_tag_fails_before_proposal(self):
        item = r.sync.Snapshot("a"*40, "b"*40, "c"*40, "v0.9.1")
        with patch.dict(r.os.environ, MASTER_SHA="d"*40), patch.object(r.sync, "tips", return_value=("d"*40, "e"*40)):
            with patch.object(r.release, "upstream_commit", return_value=item.upstream), self.assertRaises(r.sync.Moved):
                r.check_tips(item)
            with patch.object(r.release, "upstream_commit", return_value="f"*40), self.assertRaisesRegex(RuntimeError, "标签"):
                r.check_tips(item)

    def test_no_proposal_on_success_or_infrastructure_failure(self):
        with patch.object(r.subprocess, "run") as run, patch.object(r.sync, "output") as output:
            run.return_value = Mock(returncode=0, stdout=b"ok")
            r.verify("")
            output.assert_not_called()
            run.return_value = Mock(returncode=1, stdout=b"network unavailable")
            with self.assertRaises(RuntimeError):
                r.verify("")
            output.assert_not_called()
            run.return_value = Mock(returncode=1, stdout=f"test {r.ALT_TEST} ... FAILED".encode())
            r.verify("")
            output.assert_called_once_with("diagnostic", "alt")

    def test_model_entry_denies_rerun_schedule_or_publish_mode(self):
        settings = dict(RUNNER_TEMP=".", VERIFY_ONLY="true", GITHUB_EVENT_NAME="workflow_dispatch",
                        GITHUB_RUN_ATTEMPT="1", GITHUB_REPOSITORY=r.release.REPO, GITHUB_ACTIONS="true",
                        GITHUB_REF="refs/heads/custom", GITHUB_WORKFLOW_REF=(
                            r.release.REPO + "/.github/workflows/custom-sync.yml@refs/heads/custom"))
        with patch.object(r.sys, "argv", ["repair.py", "ask"]), patch.object(r, "ask") as ask:
            for changes in [dict(GITHUB_RUN_ATTEMPT="2"), dict(VERIFY_ONLY="false"),
                            dict(GITHUB_EVENT_NAME="schedule"), dict(GITHUB_REF="refs/heads/master")]:
                with patch.object(r.os, "environ", settings | changes), self.assertRaises(RuntimeError):
                    r.main()
            ask.assert_not_called()

    def test_diagnostics_only_identify_supported_source_errors(self):
        log = r"error[E0308]: mismatched types" + "\n --> " + r.UPDATER + ":252:57\n"
        self.assertEqual(r.diagnose(log + "token=private"), "E0308:252:" + r.UPDATER)
        self.assertEqual(r.diagnose("test " + r.ALT_TEST + " ... FAILED"), "alt")
        for failure in ("network timeout", "invalid signature", "cargo failed", "test ignored ... FAILED"):
            self.assertIsNone(r.diagnose(failure))

    def test_conflict_keeps_upstream_and_custom_behavior(self):
        conflict = "<<<<<<< ours\nright_alt()\n||||||| base\nalt()\n=======\nrelease(alt())\n>>>>>>> theirs"
        source = "fn key() {\n" + conflict + "\n}\n"
        fixed = r.replace(r.RECORDER, source, conflict, "release(right_alt())", "conflict")
        self.assertEqual(fixed, "fn key() {\nrelease(right_alt())\n}\n")
        for value in ("right_alt()", "release(alt())", "panic!()", "#[ignore]", conflict):
            with self.assertRaises(ValueError):
                r.replace(r.RECORDER, source, conflict, value, "conflict")

    def test_right_alt_and_tests_are_separate(self):
        old = "ModifierKey::Alt => (VK_LMENU, VK_LMENU),"
        new = old.replace(", VK_LMENU", ", VK_RMENU")
        tests = "\n#[cfg(test)]\nmod tests { assert!(true); }"
        self.assertEqual(r.replace(r.RECORDER, old + tests, old, new, "alt"), new + tests)
        for path, before, after in [(r.RECORDER, "true", "false"), (r.RECORDER, old, "#[ignore]"),
                                    (r.UPDATER, old, new), (".github/scripts/custom-release/release.py", old, new)]:
            with self.assertRaises(ValueError):
                r.replace(path, old + tests, before, after, "alt")
        source = "fn side_with() {\n" + old + "\n}\n" + tests
        prompt = r.make_prompt(r.RECORDER, source, "alt", "")
        self.assertIn("VK_LMENU", prompt)
        self.assertNotIn("assert!", prompt)
        with self.assertRaises(ValueError):
            r.make_prompt(r.RECORDER, source, "alt", "Authorization: Bearer abc")

    def test_reservation_is_per_pair_and_rejects_replayed_runs(self):
        api = Mock()
        api.request.return_value = []
        key = r.reserve(api, "a" * 40, "b" * 40, "10", 1)
        api.request.return_value = [{"context": key, "description": "run 10, attempt 1"}]
        for run, attempt in [("10", 1), ("11", 1), ("11", 2), ("10", 3)]:
            with self.assertRaises(RuntimeError):
                r.reserve(api, "a" * 40, "b" * 40, run, attempt)
        r.reserve(api, "a" * 40, "b" * 40, "10", 2)
        api.request.return_value.insert(0, {"context": key, "description": "run 10, attempt 2"})
        with self.assertRaises(RuntimeError):
            r.reserve(api, "a" * 40, "b" * 40, "10", 2)

    def test_budget_and_unavailable_service_stop_without_retry(self):
        with patch.object(r.urllib.request, "urlopen", side_effect=TimeoutError) as call:
            with self.assertRaises(ValueError):
                r.ask("x" * 50000, "test")
            call.assert_not_called()
            with self.assertRaises(TimeoutError):
                r.ask("small", "test")
            self.assertEqual(call.call_count, 1)
            data = json.loads(call.call_args.args[0].data)
            self.assertEqual(data["model"], "gpt-6.3-astra")
            self.assertEqual(r.estimate(1000, 1000), 0.048)
            self.assertLessEqual(r.estimate(r.MAX_INPUT_BYTES + 512, data["max_output_tokens"]), r.MAX_USD)
            self.assertFalse(data["store"])
            self.assertNotIn("tools", data)
            self.assertNotIn("test", data["input"])


if __name__ == "__main__":
    unittest.main()
