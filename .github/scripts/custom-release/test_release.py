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
        self.tag = None
        self.release = None
        self.uploads = 0
        self.change_head = False
        self.fail_at = 0

    def request(self, method, path, data=None):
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


class ReleaseTest(unittest.TestCase):
    def setUp(self):
        temp_keys = tempfile.TemporaryDirectory()
        self.addCleanup(temp_keys.cleanup)
        key = Path(temp_keys.name) / "test.key"
        pub = key.with_suffix(".pub")
        subprocess.run(["minisign", "-G", "-W", "-p", pub, "-s", key],
                       stdout=subprocess.DEVNULL, check=True)
        env = patch.dict(os.environ, {
            "OPENLOGI_UPDATE_BASE_URL": "https://ly951002.github.io/OpenLogi",
            "OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY": pub.read_text().splitlines()[1],
            "OPENLOGI_UPDATE_MINISIGN_SECRET_KEY": base64.b64encode(key.read_bytes()).decode(),
        })
        env.start()
        self.addCleanup(env.stop)
        self.plan = r.Plan("a" * 40, "b" * 40, "20261230", 2216)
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
        self.assertEqual(self.plan.version, "1.0.2216")
        self.assertEqual(self.plan.tag, "custom-20261230-aaaaaaaaaaaa")
        self.assertEqual(r.version(65535), "1.0.65535")
        self.assertEqual(r.version(65536), "1.1.0")
        with self.assertRaises(ValueError):
            r.version(65536 * 256)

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
