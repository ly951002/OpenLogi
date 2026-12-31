"""只在 Fork 的同步工作流内更新分支。合并和验证之间传递同一份 Git 对象。"""

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess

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


def git(*args, data=None, allowed=(0,)):
    result = subprocess.run(["git", *args], input=data, capture_output=True)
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
    return oid(text("rev-parse", "FETCH_HEAD"))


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

    def __post_init__(self):
        for sha in (self.custom, self.upstream, self.candidate):
            oid(sha)

    @property
    def ref(self):
        return f"refs/heads/sync/{self.custom[:12]}-{self.upstream[:12]}"


def merge(custom, upstream):
    # merge-tree 不检出上游代码，也不会把冲突标记留在工作目录中。
    result = git("merge-tree", "--write-tree", "--name-only", "-z", custom, upstream,
                 allowed=(0, 1))
    tree, *paths = result.stdout.split(b"\0")
    if result.returncode:
        for path in paths:
            if not path:
                break
            record("冲突文件 " + json.dumps(os.fsdecode(path), ensure_ascii=False))
        raise RuntimeError("自动合并冲突，请从记录的 custom 和上游提交人工解决")
    message = f"chore(sync): merge upstream master {upstream[:12]}\n".encode()
    return oid(git("commit-tree", oid(tree.decode()), "-p", custom, "-p", upstream,
                   data=message).stdout.decode().strip())


def plan(trigger, bundle, resolution):
    master = fetch(FORK, "refs/heads/master")
    custom = fetch(FORK, "refs/heads/custom")
    upstream = fetch(UPSTREAM, "refs/heads/master")
    record(f"上游 master {upstream}\nFork master {master}\nFork custom {custom}")
    if trigger != custom:
        raise Moved("排队时 custom 已更新")
    if not contains(upstream, master):
        record("左侧为 Fork 独有，右侧为上游独有")
        record(text("log", "--left-right", "--format=%m %H %s", f"{master}...{upstream}"))
        raise RuntimeError("Fork master 无法快进，保留两个分支")
    if master != upstream:
        workflows = text("diff", "--name-only", master, upstream, "--", ".github/workflows")
        if workflows:
            record(workflows)
            raise RuntimeError("上游修改了工作流，请审查后人工快进 Fork master")
        advance("master", master, upstream, master, custom)
    if resolution:
        if not resolution.startswith("sync/") or git(
                "check-ref-format", "refs/heads/" + resolution, allowed=(0, 1)).returncode:
            raise RuntimeError("人工解决分支必须是有效的 sync/* 分支")
        candidate = fetch(FORK, "refs/heads/" + resolution)
        if not contains(candidate, custom) or not contains(candidate, upstream):
            raise RuntimeError("人工解决分支未包含最新 custom 和上游 master")
        record(f"人工解决分支 {resolution}  {candidate}")
    elif contains(custom, upstream):
        unchanged(upstream, custom)
        record("已包含上游提交，只检查本次定制提交的发布状态")
        return Snapshot(custom, upstream, custom)
    else:
        candidate = merge(custom, upstream)
    result = Snapshot(custom, upstream, candidate)
    if candidate == custom:
        return result
    changes = text("diff", "--name-only", custom, candidate, "--",
                   ".github/workflows", ".github/scripts/custom-release")
    if changes:
        record(changes)
        if not resolution:
            raise RuntimeError("合并改变工作流或定制发布脚本，请审查后通过 sync/* 提交结果")
    unchanged(upstream, custom)
    git("branch", result.ref.removeprefix("refs/heads/"), candidate)
    git("bundle", "create", str(bundle), result.ref, "^" + custom, "^" + upstream)
    record(f"临时分支 {result.ref}\n待验证提交 {candidate}")
    return result


def import_candidate(result, bundle):
    # 验证与快进使用独立运行器，分别读取只由准备任务生成的同一份文件。
    if text("rev-parse", "HEAD") != result.custom:
        raise RuntimeError("当前工作目录不是同步起点")
    git("bundle", "verify", str(bundle))
    actual = fetch(str(bundle), result.ref)
    if actual != result.candidate:
        raise RuntimeError("传递的合并提交号不匹配")
    if not contains(actual, result.custom) or not contains(actual, result.upstream):
        raise RuntimeError("合并结果缺少一方的历史")
    record(f"已核对候选提交 {actual}")


def promote(result):
    if not contains(result.candidate, result.upstream):
        raise RuntimeError("待更新提交未包含指定的上游 master")
    advance("custom", result.custom, result.candidate, result.upstream, result.custom)
    unchanged(result.upstream, result.candidate)


def request(api, workflow, inputs):
    api.request("POST", f"/actions/workflows/{workflow}/dispatches",
                {"ref": "custom", "inputs": inputs})
    record(f"已请求运行 {workflow}")


def follow_up(api, retry, candidate):
    if not retry:
        if tips()[1] != oid(candidate):
            raise Moved("发布前 custom 已更新")
        request(api, RELEASE, {"publish": True, "expected_sha": candidate})
    elif os.getenv("RESOLUTION") or os.getenv("RETRIED") == "true":
        raise RuntimeError("分支再次变化或人工解决结果已过期，请重新核对后执行")
    else:
        request(api, WORKFLOW, {"retried": True})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["plan", "checkout", "promote", "next"])
    action = parser.parse_args().action
    check_context()
    custom = oid(os.environ["GITHUB_SHA"])
    if action == "next":
        api = release.GitHub()
        try:
            follow_up(api, os.getenv("RETRY") == "true", os.getenv("CANDIDATE"))
        except Moved as error:
            record(error)
            follow_up(api, True, None)
        return

    bundle = Path(os.environ["RUNNER_TEMP"]) / "candidate.bundle"
    try:
        if action == "plan":
            result = plan(custom, bundle, os.getenv("RESOLUTION", ""))
            output("candidate", result.candidate)
            output("upstream", result.upstream)
            output("validate", str(result.candidate != custom).lower())
        else:
            result = Snapshot(custom, os.environ["UPSTREAM_SHA"], os.environ["CANDIDATE"])
            import_candidate(result, bundle)
            if action == "checkout":
                git("switch", "--detach", result.candidate)
                if text("rev-parse", "HEAD") != result.candidate:
                    raise RuntimeError("验证提交不匹配")
            else:
                promote(result)
    except Moved as error:
        record(error)
        output("retry", "true")


if __name__ == "__main__":
    try:
        main()
    except RuntimeError as exc:
        record(f"同步停止  {exc}")
        raise SystemExit(1) from exc
