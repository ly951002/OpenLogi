"""OpenLogi 定制 Windows 版的版本号、校验文件和 GitHub Release。"""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import tempfile
import urllib.error
import urllib.request
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path

REPO = "ly951002/OpenLogi"
BASE_URL = "https://ly951002.github.io/OpenLogi"
MANIFEST = "latest.json"
SUMS = "SHA256SUMS.txt"


def version(count):
    # Windows Installer 只比较前三段，次版本和修订号分别占 8 位和 16 位。
    minor, patch = divmod(count, 65536)
    if count <= 0 or minor > 255:
        raise ValueError("提交数超出 MSI 版本范围")
    return f"1.{minor}.{patch}"


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


@dataclass(frozen=True)
class Plan:
    sha: str
    base: str
    date: str
    count: int

    @classmethod
    def checkout(cls):
        if git("rev-parse", "--is-shallow-repository") != "false":
            raise RuntimeError("生成版本号需要完整历史")
        sha = git("rev-parse", "HEAD")
        base = git("merge-base", "origin/master", sha)
        timestamp = int(git("show", "-s", "--format=%ct", sha))
        date = datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y%m%d")
        return cls(sha, base, date, int(git("rev-list", "--count", sha)))

    @property
    def version(self):
        return version(self.count)

    @property
    def tag(self):
        return f"custom-{self.date}-{self.sha[:12]}"

    @property
    def stem(self):
        return f"OpenLogi-{self.tag}-windows-x86_64"

    @property
    def packages(self):
        return (self.stem + ".msi", self.stem + ".zip")

    @property
    def signed_files(self):
        return (*(name + ".minisig" for name in self.packages), MANIFEST, MANIFEST + ".minisig")

    @property
    def downloads(self):
        return f"https://github.com/{REPO}/releases/download/{self.tag}/"

    @property
    def marker(self):
        return f"<!-- openlogi-custom {self.sha} -->"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sums(plan, hashes):
    return "".join(f"{hashes[name]}  {name}\n" for name in sorted(hashes) if name != SUMS).encode()


def write_checksums(plan, folder):
    hashes = {name: digest(folder / name) for name in plan.packages}
    (folder / SUMS).write_bytes(sums(plan, hashes))


def verify_files(plan, folder, *, signed=True):
    required = {*plan.packages, SUMS}
    if signed:
        required.update(plan.signed_files)
    files = {p.name: p for p in folder.iterdir()}
    if set(files) != required:
        raise RuntimeError("发布目录缺少必需文件或混入其他文件")
    if any(p.is_symlink() or not p.is_file() or not p.stat().st_size for p in files.values()):
        raise RuntimeError("文件为空或类型不正确")
    hashes = {name: digest(p) for name, p in files.items()}
    if files[SUMS].read_bytes() != sums(plan, hashes):
        raise RuntimeError("本地校验值不匹配")
    if signed:
        key = public_key()
        if files[MANIFEST].read_bytes() != manifest(plan, folder):
            raise RuntimeError("清单与版本或附件不符")
        for name in (*plan.packages, MANIFEST):
            minisign("-V", "-P", key, "-m", files[name], "-x", files[name + ".minisig"])
    return hashes


def public_key():
    key = os.environ.get("OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY", "").strip()
    if os.environ.get("OPENLOGI_UPDATE_BASE_URL") != BASE_URL:
        raise RuntimeError("缺少定制更新源或地址不正确")
    if not re.fullmatch(r"RW[A-Za-z0-9+/]{54}", key) or base64.b64decode(key)[:2] != b"Ed":
        raise RuntimeError("需要 Minisign Ed25519 公钥")
    return key


def manifest(plan, folder):
    assets = []
    for name in plan.packages:
        path = folder / name
        assets.append({
            "os": "windows", "arch": "x86_64", "format": path.suffix[1:],
            "name": name, "size": path.stat().st_size, "sha256": digest(path),
            "url": plan.downloads + name,
            "signature": (folder / (name + ".minisig")).read_text(encoding="utf-8"),
            "signature_url": plan.downloads + name + ".minisig",
        })
    data = {
        "schema_version": 1, "channel": "stable", "version": plan.version, "tag": plan.tag,
        "release_url": f"https://github.com/{REPO}/releases/tag/{plan.tag}", "assets": assets,
    }
    return (json.dumps(data, indent=2) + "\n").encode()


def minisign(*args):
    # 子进程只读临时密钥文件，不继承签名密钥和 GitHub 令牌。
    env = {k: v for k, v in os.environ.items()
           if k not in {"OPENLOGI_UPDATE_MINISIGN_SECRET_KEY", "GH_TOKEN"}}
    result = subprocess.run(["minisign", *args], env=env, capture_output=True,
                            stdin=subprocess.DEVNULL, timeout=120)
    if result.returncode:
        raise RuntimeError("Minisign 签名或验签失败，请检查密钥和附件")


def sign(plan, folder):
    public_key()
    verify_files(plan, folder, signed=False)
    secret = os.environ.get("OPENLOGI_UPDATE_MINISIGN_SECRET_KEY", "")
    if not secret:
        raise RuntimeError("缺少定制签名私钥")
    with tempfile.TemporaryDirectory() as tmp:
        key = Path(tmp) / "minisign.key"
        key.write_bytes(base64.b64decode(secret.strip(), validate=True))
        for name in (*plan.packages, MANIFEST):
            if name == MANIFEST:
                (folder / name).write_bytes(manifest(plan, folder))
            minisign("-S", "-W", "-s", key, "-m", folder / name, "-x", folder / (name + ".minisig"))
    hashes = {name: digest(folder / name) for name in (*plan.packages, *plan.signed_files)}
    (folder / SUMS).write_bytes(sums(plan, hashes))
    verify_files(plan, folder)


def download(url):
    # 只读公开附件，不向下载站点转发仓库令牌。
    with urllib.request.urlopen(url, timeout=180) as response:
        return response.read(256 * 1024 * 1024 + 1)


def current_feed(item, fetch=download):
    """已发布附件与线上清单一致且签名可信时，不重复部署 Pages。"""
    key = public_key()
    digests = {a["name"]: a["digest"] for a in item["assets"]}
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for name in (MANIFEST, MANIFEST + ".minisig"):
            try:
                data = fetch(f"{BASE_URL}/channels/stable/{name}")
            except urllib.error.HTTPError as error:
                if error.code == 404:
                    return False
                raise
            if "sha256:" + hashlib.sha256(data).hexdigest() != digests[name]:
                return False
            (folder / name).write_bytes(data)
        minisign("-V", "-P", key, "-m", folder / MANIFEST, "-x", folder / (MANIFEST + ".minisig"))
    return True


def feed(plan, api, site, fetch=download):
    item = preflight(plan, api)
    if not item or item["draft"]:
        raise RuntimeError("发布尚未完成")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for asset in item["assets"]:
            name = asset["name"]
            path = folder / name
            path.write_bytes(fetch(plan.downloads + name))
            if "sha256:" + digest(path) != asset["digest"]:
                raise RuntimeError(f"公开附件摘要不一致 {name}")
        verify_files(plan, folder)
        check_refs(plan, api)
        dest = site / "channels/stable"
        dest.mkdir(parents=True)
        for name in (MANIFEST, MANIFEST + ".minisig"):
            (dest / name).write_bytes((folder / name).read_bytes())


class GitHub:
    def request(self, method, path, data=None):
        upload = isinstance(data, Path)
        host = "uploads.github.com" if upload else "api.github.com"
        headers = {
            "Authorization": "Bearer " + os.environ["GH_TOKEN"],
            "Accept": "application/vnd.github+json",
            "Content-Type": "application/octet-stream" if upload else "application/json",
        }
        if upload:
            data = data.read_bytes()
        elif data is not None:
            data = json.dumps(data).encode()
        url = f"https://{host}/repos/{REPO}{path}"
        req = urllib.request.Request(url, method=method, data=data, headers=headers)
        try:
            with urllib.request.urlopen(req, timeout=180) as response:
                return json.loads(response.read() or b"null")
        except urllib.error.HTTPError as exc:
            if exc.code == 404 and method == "GET" and path.startswith("/git/ref/tags/"):
                return None
            raise

    def upload(self, release_id, path):
        self.request("POST", f"/releases/{release_id}/assets?name={path.name}", path)


def check_refs(plan, api):
    if api.request("GET", "/git/ref/heads/custom")["object"]["sha"] != plan.sha:
        raise RuntimeError("custom 已更新，停止发布旧提交")
    tag = api.request("GET", "/git/ref/tags/" + plan.tag)
    if tag and tag["object"]["sha"] != plan.sha:
        raise RuntimeError("已有标签指向其他提交")
    return tag


def find_release(plan, api):
    page = 1
    while True:
        batch = api.request("GET", f"/releases?per_page=100&page={page}")
        for item in batch:
            if item["tag_name"] == plan.tag:
                if (item["target_commitish"] != plan.sha
                        or not (item["body"] or "").startswith(plan.marker)):
                    raise RuntimeError("标签已被其他发布占用")
                return item
        if len(batch) < 100:
            return None
        page += 1


def verify_remote(plan, item, expected=None):
    hashes = {}
    for asset in item["assets"]:
        name = asset["name"]
        value = asset.get("digest") or ""
        if (asset["state"] != "uploaded" or name in hashes
                or not re.fullmatch(r"sha256:[0-9a-f]{64}", value)):
            raise RuntimeError("远端文件不完整或缺少 SHA-256")
        hashes[name] = value[7:]
    if set(hashes) != {*plan.packages, SUMS, *plan.signed_files}:
        raise RuntimeError("远端安装文件不完整")
    checksum = sums(plan, hashes)
    if hashes[SUMS] != hashlib.sha256(checksum).hexdigest() or checksum.decode() not in item["body"]:
        raise RuntimeError("远端文件与发布说明的校验值不一致")
    if expected is not None and hashes != expected:
        raise RuntimeError("上传结果与本次构建不一致")


def preflight(plan, api):
    tag = check_refs(plan, api)
    item = find_release(plan, api)
    if item and not item["draft"]:
        if not tag:
            raise RuntimeError("已发布版本缺少对应标签")
        verify_remote(plan, item)
        print("本次提交已有完整 Release，跳过")
    return item


def publish(plan, folder, api, build_date):
    hashes = verify_files(plan, folder)
    item = preflight(plan, api)
    if item and not item["draft"]:
        return
    date = datetime.strptime(build_date, "%Y-%m-%d").date()
    notes = f"""{plan.marker}
Windows x64 custom build for [{REPO}](https://github.com/{REPO}).

- Version: {plan.version} · built {date} UTC
- Fork master base: `{plan.base}`
- Custom commit: `{plan.sha}`
- Minisign-signed MSI, ZIP and stable manifest. No Authenticode signature.
- Verified MSI updates apply on the next launch. Portable ZIP updates are manual.
- The MSI uses the same installation identity as upstream and can replace an existing installation.
- Automated checks passed: Windows tests, shortcut recording, IPC, package layout and version checks.
- Hardware and Typeless tests were not run by this workflow.

### SHA-256

```text
{sums(plan, hashes).decode()}```
"""
    fields = {"name": f"OpenLogi Custom {plan.version} · Windows x64", "body": notes}
    if not item:
        item = api.request("POST", "/releases", {
            **fields, "tag_name": plan.tag, "target_commitish": plan.sha, "draft": True,
        })
    endpoint = f"/releases/{item['id']}"
    if not item["draft"] or any(a["name"] not in hashes for a in item["assets"]):
        raise RuntimeError("拒绝修改已发布版本或有额外附件的草稿")
    # 仅替换同一提交的自动草稿中不完整或摘要不符的文件。
    existing = {a["name"]: a for a in item["assets"]}
    for name, value in hashes.items():
        old = existing.get(name)
        if old and old["state"] == "uploaded" and old.get("digest") == "sha256:" + value:
            continue
        if old:
            if not api.request("GET", endpoint)["draft"]:
                raise RuntimeError("草稿已被发布")
            api.request("DELETE", f"/releases/assets/{old['id']}")
        api.upload(item["id"], folder / name)
    current = api.request("GET", endpoint)
    if not current["draft"]:
        raise RuntimeError("草稿状态发生变化")
    current.update(fields)
    verify_remote(plan, current, hashes)
    check_refs(plan, api)
    released = api.request("PATCH", endpoint, {**fields, "draft": False, "prerelease": False})
    if released["draft"]:
        raise RuntimeError("发布未完成")
    verify_remote(plan, released, hashes)
    print(f"https://github.com/{REPO}/releases/tag/{plan.tag}")


def check_context(plan):
    expected = os.environ.get("EXPECTED_SHA")
    if expected and expected != plan.sha:
        raise RuntimeError("同步验证的提交与发布任务不一致，停止发布")
    if (os.environ.get("GITHUB_ACTIONS") != "true"
            or os.environ.get("GITHUB_REPOSITORY") != REPO
            or os.environ.get("GITHUB_REF") != "refs/heads/custom"
            or os.environ.get("GITHUB_SHA") != plan.sha):
        raise RuntimeError("仅允许从指定 Fork 的 custom 提交执行")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["plan", "prepare", "checksum", "sign", "publish", "feed"])
    parser.add_argument("--folder", type=Path, default=Path("dist"))
    args = parser.parse_args()
    plan = Plan.checkout()
    if args.action == "checksum":
        write_checksums(plan, args.folder)
        verify_files(plan, args.folder, signed=False)
        return
    if args.action == "sign":
        if os.environ.get("GITHUB_ACTIONS") == "true":
            check_context(plan)
        sign(plan, args.folder)
        return
    outputs = {"version": plan.version, "stem": plan.stem, "sha": plan.sha,
               "base": plan.base, "tag": plan.tag}
    if args.action == "plan":
        print(json.dumps(outputs))
        return
    check_context(plan)
    public_key()
    api = GitHub()
    if args.action == "feed":
        if Path("site").exists():
            raise RuntimeError("部署目录已存在，拒绝混入其他文件")
        feed(plan, api, Path("site"))
        return
    if args.action == "prepare":
        item = preflight(plan, api)
        build = not item or item["draft"]
        outputs["build"] = str(build).lower()
        outputs["repair"] = str(not build and not current_feed(item)).lower()
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
            for key, value in outputs.items():
                print(f"{key}={value}", file=stream)
    else:
        if os.environ.get("BASE_SHA") != plan.base:
            raise RuntimeError("构建与发布的上游基础提交不一致")
        publish(plan, args.folder, api, os.environ["BUILD_DATE"])


if __name__ == "__main__":
    main()
