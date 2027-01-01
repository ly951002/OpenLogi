"""OpenLogi 定制 Windows 版的版本号、校验文件和 GitHub Release。"""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

REPO = "ly951002/OpenLogi"
BASE_URL = "https://ly951002.github.io/OpenLogi"
MANIFEST = "latest.json"
SUMS = "SHA256SUMS.txt"
# 仅为指定上游正式版发布定制补丁。新上游版本默认从无后缀的首版开始。
CUSTOM_PATCHES = {"v0.9.1": 3}
REVIEW_PATHS = (".github/workflows", ".github/actions", ".github/scripts/custom-release",
                "packaging/windows", "crates/openlogi-desktop/src/platform/updater",
                "crates/openlogi-core/src/update_feed.rs", "crates/openlogi-core/src/brand.rs")


def require_review(sha, trusted):
    if not re.fullmatch("[0-9a-f]{40}", trusted) or git("merge-base", trusted, sha) != trusted:
        raise RuntimeError("缺少经过人工审查的签名基准提交")
    if git("diff", "--no-renames", "--name-only", trusted, sha, "--", *REVIEW_PATHS):
        raise RuntimeError("工作流、打包或更新代码已变化，需要重新审查")


def verify_build(plan, folder, api):
    artifact_id = int(os.environ["BUILD_ARTIFACT"])
    item = api.request("GET", f"/actions/artifacts/{artifact_id}")
    run = item["workflow_run"]
    if (item["id"] != artifact_id or item["expired"]
            or item["name"] != plan.stem + "-" + os.environ["GITHUB_RUN_ATTEMPT"]
            or run["id"] != int(os.environ["GITHUB_RUN_ID"])
            or run["head_sha"] != plan.sha or run["head_branch"] != "custom"):
        raise RuntimeError("附件与本次构建或提交不符")
    if verify_files(plan, folder, signed=False)[SUMS] != os.environ["BUILD_SUMS"]:
        raise RuntimeError("附件摘要与构建任务记录不同")


def version(tag):
    number = r"(?:0|[1-9][0-9]{0,4})"
    if not re.fullmatch(rf"v{number}\.{number}\.{number}", tag):
        raise ValueError("需要上游三段数字正式版标签")
    major, minor, patch = map(int, tag[1:].split("."))
    if major > 255 or minor > 255 or patch > 65535:
        raise ValueError("上游版本超出 MSI 版本范围")
    return tag[1:]


def git(*args):
    return subprocess.check_output(["git", *args], encoding="utf-8").strip()


def workspace_version(commit=None):
    content = git("show", f"{commit}:Cargo.toml") if commit else Path("Cargo.toml").read_text(encoding="utf-8")
    return tomllib.loads(content)["workspace"]["package"]["version"]


def upstream_json(path):
    # 只读取上游公开记录，不转发 Fork 的令牌。
    with urllib.request.urlopen("https://api.github.com/repos/AprilNEA/OpenLogi" + path, timeout=30) as response:
        return json.load(response)


def upstream_commit(tag):
    version(tag)
    item = upstream_json("/releases/tags/" + tag)
    if item["draft"] or item["prerelease"] or item["tag_name"] != tag:
        raise RuntimeError("上游未发布对应正式版")
    # 正式版可能使用附注标签，Release 的 target_commitish 也可能只是 master。
    ref = upstream_json("/git/ref/tags/" + tag)["object"]
    if ref["type"] == "tag":
        ref = upstream_json("/git/tags/" + ref["sha"])["object"]
    if ref["type"] != "commit" or not re.fullmatch("[0-9a-f]{40}", ref["sha"]):
        raise RuntimeError("上游标签未指向有效提交")
    return ref["sha"]


@dataclass(frozen=True)
class Plan:
    sha: str
    base: str
    upstream_tag: str

    @classmethod
    def checkout(cls, *, pinned_base=None, publishing=False):
        if git("rev-parse", "--is-shallow-repository") != "false":
            raise RuntimeError("核对上游正式标签需要完整历史")
        sha = git("rev-parse", "HEAD")
        tag = "v" + workspace_version()
        expected = version(tag)
        base = pinned_base or upstream_commit(tag)
        if not re.fullmatch("[0-9a-f]{40}", base) or git("merge-base", base, sha) != base:
            raise RuntimeError("定制提交未包含上游正式版本")
        if workspace_version(base) != expected or workspace_version(sha) != expected:
            raise RuntimeError("上游标签、提交与当前工作区版本不一致")
        if publishing and git("merge-base", "origin/master", sha) != base:
            raise RuntimeError("定制版的上游基础提交与正式标签不一致，禁止发布")
        return cls(sha, base, tag)

    @property
    def version(self):
        return version(self.upstream_tag)

    @property
    def custom_patch(self):
        patch = CUSTOM_PATCHES.get(self.upstream_tag, 0)
        if type(patch) is not int or not 0 <= patch <= 65535:
            raise ValueError("定制补丁号超出范围")
        return patch

    @property
    def tag(self):
        suffix = f".{self.custom_patch}" if self.custom_patch else ""
        return self.upstream_tag + "-custom" + suffix

    @property
    def stem(self):
        return f"OpenLogi-{self.tag[1:]}-x64"

    @property
    def packages(self):
        return (self.stem + ".msi", self.stem + ".zip")

    @property
    def signed_files(self):
        return (*(name + ".minisig" for name in self.packages), MANIFEST, MANIFEST + ".minisig")

    @property
    def downloads(self):
        return f"https://github.com/{REPO}/releases/download/{self.tag}/"

    def marker(self, commit):
        return f"<!-- openlogi-custom {commit} upstream {self.base} -->"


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
    if plan.custom_patch:
        data["custom_patch"] = plan.custom_patch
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


def confirm_feed(plan, api):
    item = preflight(plan, api)
    if not item or item["draft"]:
        raise RuntimeError("更新清单缺少对应的正式版本")
    # Pages 部署成功后，公开地址可能暂时仍返回上一版清单。
    for attempt in range(6):
        if attempt:
            time.sleep(15)
        if current_feed(item):
            print(f"已验证线上清单和签名 {plan.tag}")
            return
    raise RuntimeError("线上清单或签名与已发布附件不一致")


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
        check_refs(plan, api, published=item)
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


def check_refs(plan, api, *, published=None):
    if api.request("GET", "/git/ref/heads/custom")["object"]["sha"] != plan.sha:
        raise RuntimeError("custom 已更新，停止发布旧提交")
    if os.getenv("EXPECTED_UPSTREAM_SHA") and api.request("GET", "/git/ref/heads/master")["object"]["sha"] != plan.base:
        raise RuntimeError("Fork master 已更新，停止发布旧提交")
    tag = api.request("GET", "/git/ref/tags/" + plan.tag)
    if published:
        if not tag or tag["object"]["sha"] != published["target_commitish"]:
            raise RuntimeError("已发布版本的标签缺失或提交不符")
    elif tag:
        raise RuntimeError("定制标签已存在，不能复用")


def release_order(tag):
    upstream, separator, suffix = tag.partition("-custom")
    if not separator or (suffix and not re.fullmatch(r"\.[1-9][0-9]{0,4}", suffix)):
        raise ValueError("无效的定制版标签")
    patch = int(suffix[1:]) if suffix else 0
    if patch > 65535:
        raise ValueError("定制补丁号超出范围")
    return (*map(int, version(upstream).split(".")), patch)


def find_release(plan, api):
    page = 1
    existing = None
    while True:
        batch = api.request("GET", f"/releases?per_page=100&page={page}")
        for item in batch:
            # 只比较新规则的正式标签。历史版 1.0.2221、草稿及测试版不参与排序。
            tag = item["tag_name"]
            if tag.startswith("v") and "-custom" in tag and not item["draft"] and not item.get("prerelease"):
                if release_order(tag) > release_order(plan.tag):
                    raise RuntimeError("已有更新的定制正式版，禁止回退")
                if (tag.startswith(plan.upstream_tag + "-custom") and tag != plan.tag
                        and not (item["body"] or "").startswith(plan.marker(item["target_commitish"]))):
                    raise RuntimeError("同版本的上游提交与已发布版本不一致")
            if item["tag_name"] == plan.tag:
                commit = item["target_commitish"]
                if (existing or not re.fullmatch("[0-9a-f]{40}", commit)
                        or (item["draft"] and commit != plan.sha)
                        or item.get("prerelease")
                        or not (item["body"] or "").startswith(plan.marker(commit))):
                    raise RuntimeError("标签已被其他发布占用")
                existing = item
        if len(batch) < 100:
            return existing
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
    item = find_release(plan, api)
    published = item if item and not item["draft"] else None
    check_refs(plan, api, published=published)
    if published:
        verify_remote(plan, item)
        print("该上游版本已有完整 Release，跳过")
    return item


def publish(plan, folder, api, build_date):
    hashes = verify_files(plan, folder)
    item = preflight(plan, api)
    if item and not item["draft"]:
        return
    date = datetime.strptime(build_date, "%Y-%m-%d").date()
    patch_note = ""
    if plan.custom_patch:
        patch_note = f"""
### Custom patch {plan.custom_patch}

If you are upgrading from the original v0.9.1-custom, quit OpenLogi and install
the MSI manually or replace the portable folder once. That updater skips
same-version patches. This build detects later patches and upstream releases.
"""
    notes = f"""{plan.marker(plan.sha)}
Windows x64 custom build for [{REPO}](https://github.com/{REPO}).

- Version: {plan.version} · built {date} UTC
- Upstream release: [{plan.upstream_tag}](https://github.com/AprilNEA/OpenLogi/releases/tag/{plan.upstream_tag}) at `{plan.base}`
- Custom commit: `{plan.sha}`
- Minisign-signed MSI, ZIP and stable manifest. No Authenticode signature.
- Verified MSI updates apply on the next launch. Portable ZIP updates are manual.
- The MSI uses the same installation identity as upstream and can replace an existing installation.
- Automated checks passed: Windows tests, shortcut recording, IPC, package layout and version checks.
- Hardware and Typeless tests were not run by this workflow.
{patch_note}
### One-time migration from 1.0.2221

Custom versions now follow upstream. Windows Installer cannot automatically downgrade the old MSI.

1. Back up your configuration and quit OpenLogi.
2. Uninstall OpenLogi 1.0.2221 in Windows Settings, then install `{plan.packages[0]}`.
3. Start OpenLogi and check your button mappings, app profiles and update settings. Restore the backup if needed.

### SHA-256

```text
{sums(plan, hashes).decode()}```
"""
    title = f"OpenLogi {plan.tag}" if plan.custom_patch else f"OpenLogi v{plan.version} Custom"
    fields = {"name": title, "body": notes}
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
    released = api.request("PATCH", endpoint, {**fields, "draft": False, "prerelease": False, "make_latest": "true"})
    if released["draft"]:
        raise RuntimeError("发布未完成")
    verify_remote(plan, released, hashes)
    print(f"https://github.com/{REPO}/releases/tag/{plan.tag}")


def check_context(plan):
    expected = os.environ.get("EXPECTED_SHA")
    if expected and expected != plan.sha:
        raise RuntimeError("同步验证的提交与发布任务不一致，停止发布")
    base = os.getenv("EXPECTED_UPSTREAM_SHA")
    expected_version = os.getenv("EXPECTED_UPSTREAM_VERSION")
    if base or expected_version or os.getenv("REPAIR_ONLY") == "true":
        if not expected or base != plan.base or expected_version != plan.version:
            raise RuntimeError("同步验证的版本或上游提交不一致，停止发布")
    if os.getenv("PUBLISH_REQUESTED") == "true":
        if os.getenv("GITHUB_EVENT_NAME") != "workflow_dispatch":
            raise RuntimeError("普通推送不能发布")
        if os.getenv("GITHUB_ACTOR") == "github-actions[bot]" and not (expected and base and expected_version):
            raise RuntimeError("自动发布缺少同步验证记录")
    if (os.environ.get("GITHUB_ACTIONS") != "true"
            or os.environ.get("GITHUB_REPOSITORY") != REPO
            or os.environ.get("GITHUB_REF") != "refs/heads/custom"
            or os.environ.get("GITHUB_SHA") != plan.sha):
        raise RuntimeError("仅允许从指定 Fork 的 custom 提交执行")


def prepare(plan, api, publishing):
    # 仅验证时不受已发布的同版本影响，也不尝试修复线上清单。
    item = preflight(plan, api) if publishing else None
    build = not item or item["draft"]
    if build and os.getenv("REPAIR_ONLY") == "true":
        raise RuntimeError("修复清单时缺少已发布版本，禁止重新构建")
    return {"publish": str(publishing).lower(), "build": str(build).lower(),
            "repair": str(not build and not current_feed(item)).lower()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["plan", "prepare", "checksum", "authorize", "sign", "publish", "feed", "confirm"])
    parser.add_argument("--folder", type=Path, default=Path("dist"))
    args = parser.parse_args()
    publishing = os.environ.get("PUBLISH_REQUESTED") == "true"
    public_action = args.action in ("publish", "feed", "confirm")
    if public_action and not publishing:
        raise RuntimeError("未请求正式发布")
    if args.action == "publish" and os.getenv("REPAIR_ONLY") == "true":
        raise RuntimeError("修复清单时不能重新发布")
    # 打包和签名使用准备任务核对过的提交。发布和部署前重新查询正式标签。
    expected_base = os.environ.get("BASE_SHA")
    pinned = expected_base if args.action in ("plan", "checksum", "sign") else None
    plan = Plan.checkout(pinned_base=pinned, publishing=publishing)
    if (public_action or args.action == "authorize") and expected_base != plan.base:
        raise RuntimeError("构建与发布的上游正式标签不一致")
    if args.action == "checksum":
        write_checksums(plan, args.folder)
        verify_files(plan, args.folder, signed=False)
        return
    if args.action in ("authorize", "sign"):
        if os.environ.get("GITHUB_ACTIONS") == "true":
            check_context(plan)
            require_review(plan.sha, os.getenv("REVIEWED_COMMIT", ""))
        if args.action == "authorize":
            api = GitHub()
            if publishing:
                check_refs(plan, api)
            elif api.request("GET", "/git/ref/heads/custom")["object"]["sha"] != plan.sha:
                raise RuntimeError("待验证的签名提交已过期")
            verify_build(plan, args.folder, api)
            return
        if os.getenv("GITHUB_ACTIONS") == "true" and digest(args.folder / SUMS) != os.environ["BUILD_SUMS"]:
            raise RuntimeError("签名前摘要发生变化")
        sign(plan, args.folder)
        return
    outputs = {"version": plan.version, "custom_patch": plan.custom_patch, "stem": plan.stem, "sha": plan.sha,
               "base": plan.base, "tag": plan.tag}
    if args.action == "plan":
        print(json.dumps(outputs))
        return
    check_context(plan)
    public_key()
    api = GitHub()
    if args.action == "confirm":
        confirm_feed(plan, api)
        return
    if args.action == "feed":
        if Path("site").exists():
            raise RuntimeError("部署目录已存在，拒绝混入其他文件")
        feed(plan, api, Path("site"))
        return
    if args.action == "prepare":
        if publishing or os.getenv("VERIFY_SIGNING") == "true":
            require_review(plan.sha, os.getenv("REVIEWED_COMMIT", ""))
        outputs.update(prepare(plan, api, publishing))
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
            for key, value in outputs.items():
                print(f"{key}={value}", file=stream)
    else:
        publish(plan, args.folder, api, os.environ["BUILD_DATE"])


if __name__ == "__main__":
    main()
