"""只在 Fork 的同步工作流内更新分支。合并和验证之间传递同一份 Git 对象。"""

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import urllib.error

import release

FORK = f"https://github.com/{release.REPO}.git"
UPSTREAM = "https://github.com/AprilNEA/OpenLogi.git"
WORKFLOW = "custom-sync.yml"
RELEASE = "custom-windows-release.yml"


class Moved(RuntimeError):
    """验证依据已变化，旧结果不能用于更新分支。"""


def record(message):
    # 文件名和提交主题可能含 Markdown 或 Actions 指令，只当作普通文本。
    lines = str(message).replace("::", "∶∶").splitlines()
    for line in lines:
        print("    " + line, flush=True)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as stream:
            for line in lines:
                print("    " + line, file=stream)
            print(file=stream)


def output(name, value):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
        print(f"{name}={value}", file=stream)


def check_context():
    ref = f"{release.REPO}/.github/workflows/{WORKFLOW}@refs/heads/custom"
    if (os.getenv("GITHUB_ACTIONS") != "true" or os.getenv("GITHUB_REPOSITORY") != release.REPO
            or os.getenv("GITHUB_REF") != "refs/heads/custom"
            or os.getenv("GITHUB_WORKFLOW_REF") != ref
            or os.getenv("GITHUB_EVENT_NAME") not in {"workflow_dispatch", "schedule"}):
        raise RuntimeError("只允许从指定 Fork 的 custom 同步工作流执行")


def git(*args, data=None, allowed=(0,), env=None):
    result = subprocess.run(["git", *args], input=data, capture_output=True, env=env)
    if result.returncode not in allowed:
        record(result.stderr.decode("utf-8", errors="replace"))
        raise RuntimeError(f"git {args[0]} 执行失败，退出码 {result.returncode}")
    return result


def text(*args):
    return git(*args).stdout.decode("utf-8", errors="replace").strip()


def oid(value):
    if not re.fullmatch("[0-9a-f]{40}", value):
        raise RuntimeError("提交号无效")
    return value


def contains(tip, ancestor):
    return git("merge-base", "--is-ancestor", ancestor, tip, allowed=(0, 1)).returncode == 0


def fetch(repo, ref):
    git("fetch", "--no-tags", repo, ref)
    return oid(text("rev-parse", "FETCH_HEAD^{commit}"))


def tips():
    refs = text("ls-remote", "--refs", FORK, "refs/heads/master", "refs/heads/custom")
    found = {ref: oid(sha) for sha, ref in (line.split() for line in refs.splitlines())}
    if len(found) != 2:
        raise RuntimeError("Fork 缺少 master 或 custom，不自动创建分支")
    return found["refs/heads/master"], found["refs/heads/custom"]


def unchanged(master, custom):
    actual = tips()
    if actual != (master, custom):
        raise Moved(f"分支已变化，当前 master {actual[0]}，custom {actual[1]}")


def advance(branch, before, after, master, custom):
    # 先检查提交关系，再核对远端。普通推送还会拒绝传输期间的非快进更新。
    if not contains(after, before):
        raise RuntimeError(f"{branch} 无法快进")
    unchanged(master, custom)
    try:
        git("push", "--no-follow-tags", FORK, f"{after}:refs/heads/{branch}")
    except RuntimeError:
        unchanged(master, custom)
        raise
    record(f"已快进 {branch}  {before}  {after}")


@dataclass(frozen=True)
class Snapshot:
    custom: str
    upstream: str
    candidate: str
    tag: str

    def __post_init__(self):
        for sha in (self.custom, self.upstream, self.candidate):
            oid(sha)
        release.version(self.tag)

    def recheck_tag(self):
        if release.upstream_commit(self.tag) != self.upstream:
            raise RuntimeError("上游正式标签发生变化，停止同步")

    @property
    def ref(self):
        return f"refs/heads/sync/{self.custom[:12]}-{self.upstream[:12]}"


def merge(custom, upstream, *, trial=False):
    # merge-tree 不检出上游代码，也不会把冲突标记留在工作目录中。
    result = git("-c", "merge.conflictStyle=diff3", "merge-tree", "--write-tree", "--name-only", "-z", custom, upstream,
                 allowed=(0, 1))
    tree, *paths = result.stdout.split(b"\0")
    if result.returncode:
        conflicts = []
        for path in paths:
            if not path:
                break
            conflicts.append(os.fsdecode(path))
            record("冲突文件 " + json.dumps(os.fsdecode(path), ensure_ascii=False))
        if not trial or len(conflicts) != 1:
            raise RuntimeError("自动合并冲突，请从记录的 custom 和上游提交人工解决")
        import repair
        path = conflicts[0]
        if path not in repair.SOURCES:
            raise RuntimeError("冲突文件不在修复范围内")
        repair.context(path, text("show", oid(tree.decode()) + ":" + path), "conflict")
        output("conflict", "conflict:" + path)
    message = f"chore(sync): merge upstream release {upstream[:12]}\n".encode()
    return oid(git("commit-tree", oid(tree.decode()), "-p", custom, "-p", upstream,
                   data=message).stdout.decode().strip())


def select_tag(requested):
    if requested:
        release.version(requested)
        return requested
    try:
        item = release.upstream_json("/releases/latest")
    except urllib.error.HTTPError as error:
        # 只有预发布版时 latest 可能不存在。仓库不可访问或接口异常不能算作无更新。
        if error.code != 404:
            raise
        entries = release.upstream_json("/releases?per_page=100")
        if any(not entry["prerelease"] and not entry["draft"] for entry in entries):
            raise
        record("上游暂无正式发布")
        return None
    tag = item["tag_name"]
    if item["draft"] or item["prerelease"] or "-" in tag:
        record("没有可同步的正式版本")
        return None
    release.version(tag)
    return tag


def plan(trigger, bundle, resolution, *, preview=False, requested="", reviewed="", trial=False):
    if trial and (not preview or resolution or reviewed):
        raise RuntimeError("自动修复试验仅限普通只验证任务")
    if (requested or reviewed) and not preview:
        raise RuntimeError("指定历史版本或已审查提交仅限只验证模式")
    tag = select_tag(requested)
    if not tag:
        return None
    upstream = release.upstream_commit(tag)
    if fetch(UPSTREAM, "refs/tags/" + tag) != upstream:
        raise RuntimeError("获取的正式标签与上游发布记录不一致")
    if release.workspace_version(upstream) != release.version(tag):
        raise RuntimeError("上游正式标签与工作区版本不一致")
    master = fetch(FORK, "refs/heads/master")
    custom = fetch(FORK, "refs/heads/custom")
    record(f"上游 {tag} {upstream}\nFork master {master}\nFork custom {custom}")
    if trial:
        output("master", master)
    if reviewed and reviewed != upstream:
        raise RuntimeError("审查记录与目标提交不一致")
    if trigger != custom:
        raise Moved("排队时 custom 已更新")
    if not contains(upstream, master):
        record("左侧为 Fork 独有，右侧为上游独有")
        record(text("log", "--left-right", "--format=%m %H %s", f"{master}...{upstream}"))
        raise RuntimeError("Fork master 无法快进，保留两个分支")
    included = contains(custom, upstream)
    if not preview and not included:
        # 同一版本的标签若被改指到更晚的提交，单靠快进检查无法发现。
        existing = release.find_release(release.Plan(custom, upstream, tag), release.GitHub())
        if existing:
            raise RuntimeError("该版本已有发布记录，但 custom 缺少对应上游提交")
    sensitive = release.REVIEW_PATHS
    if master != upstream:
        changes = text("diff", "--name-only", master, upstream, "--", *sensitive)
        if changes:
            record(changes)
            if not reviewed:
                raise RuntimeError("上游修改了工作流或定制脚本，请先人工审查")
        if not preview:
            advance("master", master, upstream, master, custom)
            master = upstream
    if resolution:
        if not resolution.startswith("sync/") or git(
                "check-ref-format", "refs/heads/" + resolution, allowed=(0, 1)).returncode:
            raise RuntimeError("人工解决分支必须是有效的 sync/* 分支")
        candidate = fetch(FORK, "refs/heads/" + resolution)
        if not contains(candidate, custom) or not contains(candidate, upstream):
            raise RuntimeError("人工解决分支未包含最新 custom 和上游正式版")
        record(f"人工解决分支 {resolution}  {candidate}")
    elif included:
        candidate = custom
    else:
        candidate = merge(custom, upstream, trial=trial)
    result = Snapshot(custom, upstream, candidate, tag)
    if release.workspace_version(candidate) != release.version(tag):
        raise RuntimeError("候选提交版本与上游正式版不一致")
    unchanged(master, custom)
    bundle.with_name("candidate.diff").write_bytes(git("diff", "--binary", custom, candidate).stdout)
    record(f"候选提交 {candidate}\n" + text("diff", "--stat", custom, candidate))
    if candidate == custom:
        return result
    changes = text("diff", "--name-only", custom, candidate, "--", *sensitive)
    if changes:
        record(changes)
        if not resolution and not reviewed:
            raise RuntimeError("合并改变工作流或定制发布脚本，请审查后通过 sync/* 提交结果")
    git("branch", result.ref.removeprefix("refs/heads/"), candidate)
    # 只验证时 Fork 的 master 没有前进，附件必须带上完整的上游增量。
    git("bundle", "create", str(bundle), result.ref, "^" + custom)
    record(f"临时分支 {result.ref}\n待验证提交 {candidate}")
    return result


def import_candidate(result, bundle):
    # 验证与快进使用独立运行器，分别读取只由准备任务生成的同一份文件。
    if text("rev-parse", "HEAD") != result.custom:
        raise RuntimeError("当前工作目录不是同步起点")
    if result.candidate == result.custom:
        if not contains(result.custom, result.upstream):
            raise RuntimeError("当前提交缺少指定的上游正式版")
        return
    git("bundle", "verify", str(bundle))
    actual = fetch(str(bundle), result.ref)
    if actual != result.candidate:
        raise RuntimeError("传递的合并提交号不匹配")
    if not contains(actual, result.custom) or not contains(actual, result.upstream):
        raise RuntimeError("合并结果缺少一方的历史")
    record(f"已核对候选提交 {actual}")


def promote(result):
    result.recheck_tag()
    if not contains(result.candidate, result.upstream):
        raise RuntimeError("待更新提交未包含指定的上游正式版")
    if result.candidate != result.custom:
        advance("custom", result.custom, result.candidate, result.upstream, result.custom)
    unchanged(result.upstream, result.candidate)


def request(api, workflow, inputs):
    api.request("POST", f"/actions/workflows/{workflow}/dispatches",
                {"ref": "custom", "inputs": inputs})
    record(f"已请求运行 {workflow}")


def follow_up(api, retry, result, *, repair=False):
    if not retry:
        result.recheck_tag()
        unchanged(result.upstream, result.candidate)
        request(api, RELEASE, {"publish": True, "expected_sha": result.candidate,
                               "expected_upstream_sha": result.upstream,
                               "expected_version": release.version(result.tag), "repair_only": repair})
    elif os.getenv("RESOLUTION") or os.getenv("RETRIED") == "true":
        raise RuntimeError("分支再次变化或人工解决结果已过期，请重新核对后执行")
    else:
        request(api, WORKFLOW, {"retried": True, "verify_only": False})


def snapshot(custom):
    return Snapshot(custom, os.environ["UPSTREAM_SHA"], os.environ["CANDIDATE"], os.environ["UPSTREAM_TAG"])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["plan", "checkout", "promote", "next"])
    action = parser.parse_args().action
    check_context()
    custom = oid(os.environ["GITHUB_SHA"])
    mode = os.getenv("VERIFY_ONLY", "").lower()
    preview = mode == "true" or (os.getenv("GITHUB_EVENT_NAME") == "workflow_dispatch" and mode != "false")
    if preview and action in ("next", "promote"):
        raise RuntimeError("只验证模式禁止修改分支或调度发布")
    if action == "next":
        if os.getenv("AUTO_PUBLISH") != "true" and os.getenv("RETRY") != "true":
            record("自动发布已暂停，未调度签名、发布或部署")
            return
        api = release.GitHub()
        try:
            retry = os.getenv("RETRY") == "true"
            follow_up(api, retry, None if retry else snapshot(custom), repair=os.getenv("REPAIR") == "true")
        except Moved as error:
            record(error)
            follow_up(api, True, None)
        return

    bundle = Path(os.environ["RUNNER_TEMP"]) / "candidate.bundle"
    try:
        if action == "plan":
            result = plan(custom, bundle, os.getenv("RESOLUTION", ""), preview=preview,
                          requested=os.getenv("TARGET_TAG", ""), reviewed=os.getenv("REVIEWED_SHA", ""),
                          trial=os.getenv("TRY_REPAIR") == "true")
            if not result:
                return
            output("candidate", result.candidate)
            output("upstream", result.upstream)
            output("tag", result.tag)
            output("version", release.version(result.tag))
            if not preview and result.candidate == custom:
                result.recheck_tag()
                state = release.prepare(release.Plan(custom, result.upstream, result.tag), release.GitHub(), True)
                if state["build"] == "false":
                    output("repair", state["repair"])
                    record("只修复更新清单" if state["repair"] == "true" else "已发布且清单有效，无需重复发布")
                    return
            output("validate", "true")
        else:
            result = snapshot(custom)
            import_candidate(result, bundle)
            if action == "checkout":
                git("switch", "--detach", result.candidate)
                if text("rev-parse", "HEAD") != result.candidate:
                    raise RuntimeError("验证提交不匹配")
            else:
                promote(result)
    except Moved as error:
        if preview:
            raise
        record(error)
        output("retry", "true")


if __name__ == "__main__":
    try:
        main()
    except RuntimeError as exc:
        record(f"同步停止  {exc}")
        raise SystemExit(1) from exc
