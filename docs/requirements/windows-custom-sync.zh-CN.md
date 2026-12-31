# 第七阶段：同步上游与处理合并冲突

[原始需求](windows-sided-modifiers.zh-CN.md#33-定时同步与自动合并) · [同步工作流](../../.github/workflows/custom-sync.yml) · [合并脚本](../../.github/scripts/custom-release/sync_upstream.py) · [发布流程](windows-custom-release.zh-CN.md) · [签名与更新](windows-custom-updates.zh-CN.md)

## 启用前

本阶段只在本地实现和验证。没有修改远端分支、仓库设置、密钥、Issue 或发布文件。本地未提交的代码不会参加远端同步。

- 定时任务默认北京时间每天 04:17 执行，对应 UTC 每天 20:17。可在 GitHub Actions 手动运行 `Sync upstream into custom`，选择 `custom`。日常同步留空 `resolution`，不勾选内部重试参数 `retried`。
- 工作流仅允许 `ly951002/OpenLogi` 的 `custom` 分支。按当前设计，正式启用时需将 Fork 默认分支设为 `custom`，保持 `master` 只跟随上游。GitHub 的[定时任务规则](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule)规定定时任务使用默认分支。运行可能延迟，公开仓库连续 60 天没有活动时定时任务可能停用。
- 启用前核对 Fork 继承的其他工作流，尤其是推送到 `master` 时运行的 `release-plz.yml`，避免人工同步触发上游发布操作。确认允许 Actions 运行，分支规则允许自动化账户快进 `master` 和 `custom`，并允许 `custom` 保留合并提交。写权限不足或分支保护拒绝时任务停止，不会自行更改规则。
- 正式发布所需的公钥、签名环境和专用 Pages 站点见[更新配置](windows-custom-updates.zh-CN.md#正式启用前的配置)。**推送定制工作流到 custom 后，推送事件本身就可能公开发布**，与是否已启用每日定时任务无关。
- 默认通过 Actions 的失败状态、错误标注和运行摘要报告问题。维护者应订阅工作流失败通知。若要额外通知指定 Issue 的订阅者，可将仓库变量 `CUSTOM_SYNC_ISSUE` 设为本 Fork 已有 Issue 的正整数编号，并允许通知任务使用 `issues: write`。仅在配置后才写入评论，内容包括失败任务、运行链接和可用的提交号。未配置时不会创建 Issue 或发送评论。

## 每次同步做什么

1. **记录起点。** 核对任务来源，获取上游 `AprilNEA/OpenLogi:master`、Fork 的 `master` 和 `custom` 三个提交号。上游只读。同步和发布共用 `openlogi-custom-release` 并发组，正在执行的任务不会被新的任务取消。GitHub 默认只保留一个等待中的任务，详情见[并发控制说明](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)。
2. **快进主分支。** 只有 Fork 的 `master` 是上游目标的祖先时才允许快进。若上游变更涉及 `.github/workflows`，自动任务先停止，列出文件供维护者审查。同步脚本不强制推送，不重置分支，不写入上游。
3. **准备合并。** 默认用 Git 的三方合并生成一个新提交，第一父提交为原 `custom`，第二父提交为本次上游目标。运行器保留临时分支 `sync/<custom短号>-<上游短号>`，将新增的 Git 对象保存为 `candidate.bundle`，作为运行附件保留 14 天。正常同步不向 Fork 创建临时分支。上游已包含在 `custom` 中时，直接检查该提交的发布状态。
4. **验证同一个提交。** Linux 和 Windows 在独立的只读任务中从同一附件恢复提交，核对完整提交号及双方历史。Linux 检查拼写、ast-grep 规则、同步逻辑和签名发布逻辑。Windows 执行[共用检查脚本](../../.github/scripts/custom-release/verify.ps1)，检查格式、Clippy、工作区测试和非界面模块文档，并编译桌面程序、Agent、悬浮窗和命令行程序。工作区测试包括修饰键、配置、录制、IPC 固定字节及更新验证。实机鼠标和 Typeless 仍须按[验收标准](windows-sided-modifiers.zh-CN.md#51-鼠标映射与-typeless)另行验证。
5. **更新定制分支。** 两个验证任务都通过后，另一个运行器读取准备任务原始附件，不执行候选提交中的脚本。重新核对两条远端分支及提交关系，仅允许快进到已验证的提交。若自动同步期间分支有变化，放弃本次结果，最多从最新状态自动重试一次。再次变化或人工提交过期时停止并报告。
6. **按提交发布。** GitHub 内置令牌推送不会自动产生普通的推送工作流运行，因此使用[显式调度](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow)，单独授予调度任务 `actions: write`。请求中传入 `expected_sha`，发布工作流核对实际提交和远端分支。若分支再次推进，旧提交不会作为新提交发布。发布任务独立记录成败，同步任务完成仅表示已经请求发布检查。

## 失败后怎样恢复

| 情况 | 自动行为与恢复方法 |
|---|---|
| Fork 主分支分叉或领先 | 日志按左右两侧列出各自独有的提交。核对是否把个人提交放到了 `master` 或上游改写了历史。先人工处理分叉，任务不会删除提交 |
| 上游工作流有变化 | 查看完整差异、触发分支、仓库权限及密钥使用。确认安全后，由有权限的维护者仅快进 Fork 的 `master`。如果合并还会改变定制分支的工作流或发布脚本，需在人工审查分支上确认，再走下方手动入口 |
| 同一段代码冲突 | 报告冲突文件，不选择任一方覆盖另一方。此时 `master` 可能已经更新，`custom`、现有 Release 和清单保持不变 |
| 编译或测试失败 | 在失败的运行记录中查看具体命令。可下载 `candidate.bundle` 恢复同一个合并提交，另建 `sync/*` 分支修正。失败的测试不会触发快进 |
| 验证时出现新提交 | 保留新提交，从最新状态重新验证。过期的人工解决分支必须补入双方最新历史后再提交验证 |
| 快进后发布失败 | 不撤销已经验证的合并。检查独立发布任务并修复原因，再运行同步检查。完整 Release 和有效的线上清单均存在时不重复构建或部署。仅缺清单或清单不匹配时复用原附件，重新验证后再部署。网络或权限错误不会被当作清单缺失 |

### 人工处理冲突

以下命令供以后正式启用后使用。请在独立的干净副本执行，先确认 `origin` 指向自己的 Fork。提交号替换为本次运行摘要中的完整值。

```powershell
git fetch --no-tags origin master custom
git switch -c sync/resolve-upstream <原custom提交号>
git merge --no-ff --no-commit <上游目标提交号>
git status
git diff --name-only --diff-filter=U
```

逐文件核对左右修饰键、配置兼容、签名和更新源等个人修改与上游修复。若上游实现了相同功能，先验证旧配置和行为，保留原实现直到维护者确认。解决后逐项暂存文件，检查暂存差异，完成合并提交并执行共用检查。若是编译失败而非文本冲突，可先从附件恢复候选提交。

```powershell
git bundle verify ./candidate.bundle
git bundle list-heads ./candidate.bundle
git fetch ./candidate.bundle <上一步列出的完整临时分支引用>
git switch -c sync/fix-validation FETCH_HEAD
```

在获得推送授权后，只将处理结果发送到本 Fork 的 `sync/*` 分支。手动运行同步工作流时，运行分支仍选择 `custom`，在 `resolution` 填入例如 `sync/resolve-upstream`。工作流检查该提交是否同时包含最新 `custom` 和上游目标，并重新执行全部验证。通过后才快进 `custom`。人工创建的临时分支不会被自动删除。

## 本地验证

需要 Git 2.38 以上和 Python 3.11 以上。发布逻辑测试还需要 Minisign，工作流语法检查使用 actionlint。

```powershell
python .github/scripts/custom-release/test_sync.py -v
python .github/scripts/custom-release/test_release.py
actionlint .github/workflows/custom-sync.yml .github/workflows/custom-windows-release.yml
./.github/scripts/custom-release/verify.ps1
cargo build --locked -p openlogi-desktop -p openlogi-overlay -p openlogi-agent -p openlogi
```

同步测试在临时目录分别创建上游、Fork 和运行器副本，限制 Git 只能使用本地文件协议。测试使用真实 Git 合并和本地裸仓库，模拟 GitHub 调度接口。当前项目的分支、标签及远端配置均不参与写入。

### 本次结果

本地分支为 `custom`，起点为 `3fcf75e026684add7a85483f6727abbf675dadf8`。Windows 端使用本机包含第五至七阶段修改的工作目录进行编译和回归测试。Git 分支场景使用独立测试仓库，未读取上游实时进度。

| 项目 | 结果 |
|---|---|
| 本地 Git 同步 | 13 项通过。包括同一文件不同位置自动合并、完整父提交、分叉、冲突、人工恢复、附件损坏、并发变化、有限重试及任务来源限制 |
| 发布和签名逻辑 | 14 项通过。包括预期提交不匹配、已有有效清单、缺少清单、旧清单以及服务错误 |
| 工作区检查 | 格式、Clippy、工作区测试和非界面模块文档检查通过。4,873 项测试通过，5 项默认跳过 |
| 单独验证 | 使用第六阶段的真实签名文件，验证从 `1.0.2215` 识别 `1.0.2216` 的测试通过。其余四项为真实组播、前台按键注入和两个文档示例，未执行 |
| Windows 编译 | 桌面程序、Agent、悬浮窗和命令行程序均编译成功。保留原有 Cargo 清单警告 |

两个工作流均通过 actionlint 语法检查，拼写和 ast-grep 检查也已通过。

首次在沙箱中运行完整检查时，两项 Flow 身份文件测试在临时目录收到 Windows 拒绝访问，脚本按预期中止。随后在沙箱外离线执行同一脚本，两项测试及其余检查均通过。没有更改原测试条件。

尚未验证 GitHub 托管运行器的定时触发、写权限、分支保护、维护者通知、实际调度、签名发布和 Pages 部署。没有进行鼠标与 Typeless 实机复测。
