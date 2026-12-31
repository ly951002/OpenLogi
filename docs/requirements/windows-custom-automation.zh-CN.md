# OpenLogi Custom 发布与自动同步验证记录

[第十一至十三阶段计划](windows-sided-modifiers.zh-CN.md#第十一阶段发布首个使用上游版本号的定制版) · [第十阶段合并记录](windows-custom-v0.9.1-validation.zh-CN.md) · [正式发布任务](https://github.com/ly951002/OpenLogi/actions/runs/52922006897)

## 第十一阶段

本次正式发布指定上游 `v0.9.1`、Windows x64 和定制标签 `v0.9.1-custom`。发布工作流使用提交 `9c05201f`，不含以下第十二、十三阶段的开发改动。

| Fork 分支 | 推送前 | 快进后 |
|---|---|---|
| `master` | `725d29413c1c7c11d8bf8b152da5004e894d22ae` | `f040f8c885ba7aa6698fe3e876963d0aaaa56d14` |
| `custom` | `e2c69db3c6e68129d5a58ea442fa886b61b6a0a8` | `9c05201f850438b1afa6d540922b0e1563ed4f1b` |

- 先比对第十阶段验证提交和本地合并结果，除两份记录外，1,684 个 Git 文件条目相同。补充旧版换版说明前，新增测试因说明缺少 `1.0.2221` 失败。修改后 25 项发布测试和 22 项临时仓库同步测试通过。
- 默认 Rust 1.88 低于项目要求。明确使用 1.101.0，在 Windows 上运行 `verify.ps1`。格式、Clippy、非界面模块文档检查均通过。工作区 4,885 项测试通过，5 项按项目设置跳过。单独使用第十阶段测试包运行 `signed_release_from_disk` 通过。
- `cargo xtask ci ast-grep typos wasm clippy-windows`、`cargo xtask ci cargo-deny`、40 项 IPC 固定字节测试、定制工作流 actionlint 检查和项目规定的 Linux musl 交叉检查通过。未在本机运行 macOS 测试和 Nix 打包。
- 继承的 `release.yml` 匹配 `v*`，`release-plz.yml` 监听 `master`。在 Fork 暂停这两个工作流和旧版定制发布入口后，先后快进两条分支。核对远端文件与本地 Git 对象一致后，只恢复定制发布工作流。未手工创建标签，未变更签名环境的人工审核。
- 发布前复核旧标签 `custom-20261231-e2c69db3c6e6` 的七个附件。线上清单和签名均匿名直接返回 HTTP 200，摘要与原附件一致，正式公钥验签通过。
- GitHub 的准备和构建任务通过。下载签名前的[构建附件](https://github.com/ly951002/OpenLogi/actions/runs/52922006897/artifacts/18313053227)，核对其 SHA-256 为 `861cc090542bcfb3d18bb5d11be0d78e61d298a4d8bd70c1ed7016914a4a93d9`。解包后对照校验文件，反编译 MSI 确认版本 `0.9.1`，逐项核对其中四个程序与 ZIP 内相应文件的摘要。WiX 提示将 `Wix4CloseApplication` 作为自定义表读取，未影响核验。

| [正式发布文件](https://github.com/ly951002/OpenLogi/releases/tag/v0.9.1-custom) | SHA-256 |
|---|---|
| `OpenLogi-0.9.1-custom-x64.msi` | `3450bcb0f51870a730cd474676dc1151605b8f4667bc26786f06dbad2f8f0039` |
| `OpenLogi-0.9.1-custom-x64.zip` | `60fb058a20fdbc9136080682467334d599889dafd3f1b0dd93a07d3792d631fd` |

签名审核由维护者在 GitHub 完成。签名、发布、公开文件核验、部署和线上确认均成功。独立下载七个公开文件，核对全部摘要与三份 Minisign 签名。MSI 和 ZIP 均与签名前相同。[最新发布入口](https://github.com/ly951002/OpenLogi/releases/latest)指向 `v0.9.1-custom`，旧版七个附件摘要保持不变。使用正式公钥执行客户端离线测试，模拟从 `0.9.0` 升级，两种文件均通过，未安装 MSI。

| 匿名直连 | HTTP | SHA-256，与正式附件相同 |
|---|---|---|
| [latest.json](https://ly951002.github.io/OpenLogi/channels/stable/latest.json) | 200 | `041413ea370c1276af4b8f7d409cef19a9eb90be70703aff2287a72c804186a3` |
| [latest.json.minisig](https://ly951002.github.io/OpenLogi/channels/stable/latest.json.minisig) | 200 | `20f258679a4666de70596ff5e3290d4dad81c9b5109005259af55119249c8c97` |

### 换版和实机验证

仅在确认新版本的下载、签名和更新清单后换版。先备份 `%USERPROFILE%\.config\openlogi\config.toml`。若指定了绝对路径 `XDG_CONFIG_HOME`，改用该目录下的 `openlogi\config.toml`。退出 OpenLogi，核对 Windows 已安装应用列表。有旧版 `1.0.2221` 时先卸载，再安装 `OpenLogi-0.9.1-custom-x64.msi`。本次换版不能计入自动升级验收。

用户选择自行安装。本次未改动本机程序或配置。按[实机验收条件](windows-sided-modifiers.zh-CN.md#51-鼠标映射与-typeless)检查版本、Agent 通信、鼠标映射、按应用设置、右 Alt 和 Typeless。首次跨正式版本升级、便携版提示和下载须另行记录。此前版本的十轮听写结果不用于本版。

## 第十二阶段

提交 `273228b8` 更新了[发布工作流](../../.github/workflows/custom-windows-release.yml)和[发布脚本](../../.github/scripts/custom-release/release.py)。构建、签名、公开附件和部署使用独立任务。构建任务不读取私钥。签名任务只检出工作区清单，从人工审查过的提交取出签名脚本。先核对工作流、脚本、Windows 打包及更新器差异，再核对当前分支、上游标签、运行编号、附件编号、名称、来源提交和构建任务独立记录的摘要。只有最后的签名步骤能读取私钥。

27 项发布测试通过，包括错误分支、旧提交、过期附件、错误附件编号以及替换安装包后重新计算校验文件。用本次真实构建附件和 GitHub 元数据复核了来源。另以 `273228b8` 为旧审核基准核对 `8f2af2cb`，确认新增工作流后旧基准被拒绝。签名脚本使用模拟 GitHub 接口和临时密钥验证。尚未在托管签名任务中验证这些新增限制。

### 线上验证

维护者审查并批准后，`custom` 已快进到 `8f2af2cbcd55e2408008c815ff9724e6b19171ce`，`CUSTOM_REVIEWED_COMMIT` 指向同一提交。[普通推送构建](https://github.com/ly951002/OpenLogi/actions/runs/52926328271)验证和打包成功，签名、发布、更新清单及部署均跳过。独立触发的上游 `master` CI 使用自托管运行器，在最后一次核查时仍在排队，不计入本次通过项。

[首次手动同步](https://github.com/ly951002/OpenLogi/actions/runs/52926416007)以非预览模式运行。23 项同步测试和 9 项修复测试通过。确认上游仍为 `f040f8c8`，候选与当前 `custom` 一致，日志显示已有发布和有效清单。没有推进分支、调用模型或请求重复发布。随后开启 `CUSTOM_DAILY_SYNC` 和 `CUSTOM_AUTO_PUBLISH`，回读均为 `true`。签名环境保留人工审核及分支限制。定时触发和下一次新版本发布仍需跟踪。

[开关开启后的第二次手动同步](https://github.com/ly951002/OpenLogi/actions/runs/52930352422)也成功。日志再次确认已发布且清单有效。没有执行修复、快进或发布调度。复查 Fork 仍只有两个正式版本，各有七个附件。两次都是手动触发，不能证明定时事件已实际到达。

### 后续审查和操作

1. 本次审查范围可用 `git diff 9c05201f..8f2af2cb -- .github` 查看。后续变更受审查文件时，重新核查受保护环境、工作流权限、发布来源与更新器。人工审查后将完整提交号写入仓库变量 `CUSTOM_REVIEWED_COMMIT`，否则拒绝签名。
2. 保留 `custom-signing` 的必需审核人和限定 `custom` 的分支策略。手动选择 `verify_signing` 验证签名，确认不会发布。当前分支规则只防止删除和非快进更新，尚不足以防止有人提交绕过检查的新工作流。不能仅凭脚本测试取消审批。
3. 若以后停用工作流，恢复时先关闭两个开关，再启用 [custom-sync.yml](../../.github/workflows/custom-sync.yml)。确认上游没有新版本后，手动执行非预览同步，核对摘要显示已有版本和有效清单，且未调度发布。
4. `CUSTOM_DAILY_SYNC=true` 允许北京时间每天 04:17 同步，`CUSTOM_AUTO_PUBLISH=true` 允许同步任务请求发布和修复清单。两者可独立关闭，未设置时均关闭。另可直接停用对应工作流。自动发布开关不代替人工签名审核。
5. 下一次上游正式版到达时，逐项核对分支、Windows 检查、打包、签名、七个公开附件、Pages 与实际升级。未经此次验证，不将无人值守发布或 MSI 自动升级标为已验收。

## 第十三阶段

提交 `8f2af2cb` 增加[修复任务](../../.github/workflows/custom-repair.yml)、[共用验证任务](../../.github/workflows/custom-validate.yml)和[修复脚本](../../.github/scripts/custom-release/repair.py)。试验仅允许手动只验证模式。成功也不会调度签名、合入分支或发布。

- 评估[官方 Action](https://learn.chatgpt.com/docs/github-action)后，为限制单次请求的输入、输出和工具权限，试验采用 [Responses API](https://developers.openai.com/api/reference/resources/responses/methods/create) 调用 Codex。模型只接收经过筛选的源码片段、错误类别、必要的接口说明及第二次尝试所需的前次差异，返回一项 JSON 修改建议、原因和复测建议。不开启工具，不上传整份运行日志。
- 使用 [GPT-6.3 Astra](https://developers.openai.com/api/docs/models/gpt-6.3-astra)。每次最多 6,000 输入字节和 1,280 输出 token，网络超时 90 秒，调用步骤限时 2 分钟。按每百万输入和输出 token 分别 8 和 40 美元估算，每次上限 0.11 美元。费用按用量估算，不能代替服务端账单控制。
- [密钥检查](../../.github/workflows/custom-codex-check.yml)仅允许手动从 `custom` 运行。它使用同一模型和请求函数，发送一次固定 JSON 示例，输出上限为 512 token。检查不发送源码，不占用修复次数，不签名或发布。
- 首次试用前，在仅允许 `custom` 的独立环境 `custom-codex-preview` 配置 `CUSTOM_CODEX_API_KEY`，设置仓库变量 `CUSTOM_CODEX_PREVIEW=true`，手动勾选 `verify_only` 和 `try_repair`。关闭变量后恢复原来的失败停止行为。不要将密钥放入源码、日志、输入框或运行附件。
- 可信准备任务使用 [GitHub 提交状态](https://docs.github.com/en/rest/commits/statuses)记录次数。状态名称包含上游完整提交号，状态附在 `custom` 起点。状态成功只表示已登记这次尝试。第二次仅允许在同一次运行内、首次独立验证仍报可修复错误时执行。取消、超时、服务错误和越权均停止。模型任务没有写权限。验证任务没有模型密钥和签名私钥。
- 试验只允许修饰键和录制相关文件中的单处普通表达式修改，以及更新器旧错误事件的参数适配。多文件冲突、测试、签名、权限、下载来源和版本规则交给人工处理。程序只对允许的文件生成 Git 对象，复查实际差异、双方历史、上游标签和两个分支。修复结果还需通过独立的 Windows 测试、打包及 Linux 检查。

### 本地演练

23 项同步测试、9 项修复测试和 27 项发布测试通过。修复请求采用模拟响应，未创建线上计数状态、读取正式密钥或调用计费服务。

| 情况 | 结果 |
|---|---|
| 同一行冲突 | 用 Git 三方合并生成冲突，修复后在新副本还原候选提交，确认包含两方历史和修改，模拟 Fork 的引用不变 |
| 第十阶段编译错误 | 从 `0a8bd471` 重新编译，在更新器第 252 行复现 `E0308`。模拟建议使用完整类型名构造错误事件。只改错误参数，保留原消息。重新编译、7 项更新器测试和独立签名包复验通过 |
| 右 Alt 回归 | 在临时副本将右侧按键返回值改成左侧，原始断言报告实际为 `LEFT_ALT`、预期为 `RIGHT_ALT`。恢复后检查实现与原版一致，左右修饰键及组合键测试通过 |
| 限制与异常 | 模拟重复运行、第三次请求、超时、费用超限、修改测试、修改签名脚本、过期分支和标签改指，均拒绝继续 |

隔离副本中的修复提交 `3ad2ce6a` 和开发分支的 `8f2af2cb` 分别通过 Windows 工作区检查，均为 4,885 项通过、5 项跳过。另在隔离副本编译四个程序、生成 MSI 与 ZIP，用一次性密钥签署并复核七个文件，再用客户端测试程序读取两种安装包并验签。该副本的安装包只供测试。日志及测试包保存在本机 `target/phase11/`。

云端模型生成合格补丁的能力、托管运行器权限、实际费用及通知仍待验证。尚未授权修复结果自动进入正式同步。
