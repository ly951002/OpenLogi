# Windows 定制版的独立构建与发布

[需求与验收条件](windows-sided-modifiers.zh-CN.md#35-独立-release-文件) · [工作流](../../.github/workflows/custom-windows-release.yml) · [打包脚本](../../.github/scripts/custom-release/package.ps1) · [发布脚本](../../.github/scripts/custom-release/release.py)

## 当前发布方式

第六阶段已在同一工作流中加入签名和清单部署。下文保留第五阶段的初次验证记录。正式启用前应先阅读[第六阶段配置、验证及恢复说明](windows-custom-updates.zh-CN.md)，准备专用 Pages 站点、定制公钥及受保护的签名环境。完成配置后，推送到 `custom` 可能公开附件并更新客户端读取的清单。

## 第五阶段的范围

工作流仅服务于 `ly951002/OpenLogi` 的 `custom` 分支。它不合并上游、不修改默认分支，也不生成 `v*` 标签。第五阶段的首次本地构建仅供手动安装。MSI 和程序未使用 Authenticode 签名，未启用 Minisign 自动更新。SHA-256 可用于检查下载文件是否完整，不能代替签名。

MSI 沿用上游的安装位置和升级标识，安装时可能替换已安装的 OpenLogi。需要临时试用时可先退出已有程序，再解压便携包。便携版仍可能读取同一用户的 OpenLogi 配置，建议先备份配置。不要同时运行不同版本的桌面程序和 Agent。

## 触发条件

- GitHub Actions、签名和 Pages 配置就绪后，推送到 `custom` 会触发构建和公开发布。推送到 `master`、标签和拉取请求均不触发本工作流。
- 在 Actions 中手动运行时选择 `custom`。默认只构建，可在本次运行的附件中下载文件。勾选 `verify_signing` 可[验证正式签名](windows-custom-updates.zh-CN.md#发布顺序与失败恢复)，即使同时勾选 `publish` 也不会发布。只有单独勾选 `publish` 才会发布。GitHub 的[手动触发规则](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_dispatch)要求工作流存在于默认分支。如果默认分支仍为 `master` 且不含此文件，手动入口暂不可用。推送触发不依赖这个入口。
- 仓库必须允许使用工作流中的 Actions，并允许发布任务使用 `contents: write`。Pages 部署任务单独取得 `pages: write` 和 `id-token: write`，其他任务只读仓库内容。无需配置个人访问令牌，不使用上游发布环境或签名密钥。
- 同一时间只执行一次定制发布。构建前和公开草稿前均核对远端 `custom` 与本次提交。分支推进后旧任务停止发布，由新提交重新构建。[同步任务](windows-custom-sync.zh-CN.md)使用 GitHub 内置令牌快进分支后，显式请求发布并传入已验证的提交号。

## 版本和文件

标签采用 `custom-YYYYMMDD-短提交号`，日期取提交的 UTC 日期，短提交号取前 12 位。发布说明另记实际构建日期、完整提交号、与 Fork 的 `master` 共同祖先、架构、签名状态和验证范围。

程序和 MSI 使用同一个三段版本号。对完整历史运行 `git rev-list --count HEAD` 得到提交数 N。主版本固定为 1，次版本为 N 除以 65536 的整数商，修订号为余数。例如 2216 对应 `1.0.2216`，65536 对应 `1.1.0`。这要求 `custom` 只向前推进，不改写已发布历史。浅克隆和超出 MSI 版本范围的提交数会被拒绝。

Windows 构建任务先生成三个文件。签名后公开的文件见[第六阶段说明](windows-custom-updates.zh-CN.md)。

| 文件 | 用途 |
|---|---|
| `OpenLogi-custom-YYYYMMDD-短提交号-windows-x86_64.msi` | 当前用户的安装包 |
| 同名 `.zip` | 便携版，含桌面程序、Agent、悬浮窗、`bin/openlogi.exe` 和安装类型标记 |
| `SHA256SUMS.txt` | 两个下载文件的 SHA-256 |

## 验证与失败处理

1. Windows 任务在原始提交上运行格式、Clippy、工作区测试和非界面模块文档检查。只有运行器上的副本会通过 `cargo xtask release stamp-version` 改写版本。四个程序在同一次 Release 编译中生成，使用静态 CRT。
2. 打包时核对 x64 架构和程序版本。用解压后的 ZIP 生成 MSI，再用 WiX 解包，核对安装包版本及四个程序的文件摘要。构建结果只允许包含上表中的三个文件。
3. 发布任务重新计算摘要，核对提交号和上游基础提交。文件先上传到草稿，GitHub 返回的摘要与本地一致才公开。[GitHub Release 接口](https://docs.github.com/en/rest/releases/releases)和[附件接口](https://docs.github.com/en/rest/releases/assets)由发布脚本调用。
4. 同一提交已有完整版本时跳过。若上传中断，重试可复用同一提交的自动草稿，只替换缺失或校验不通过的附件。遇到其他人创建的同名版本、标签指向不同提交、草稿中存在额外文件或已公开版本不完整时停止，保留历史版本供人工核查。
5. 失败后先查看 Actions 失败步骤。可在原提交仍是分支最新提交时重新运行。若已有新提交，使用新提交的工作流。自动构建不会代替实际鼠标与 Typeless 的实机验收。

## 本地检查

从仓库根目录运行以下命令，仅验证发布逻辑和计算版本，无需 GitHub 令牌。Python 需为 3.11 或更高版本。第六阶段的测试还需要 Minisign 0.12 命令行工具。

```powershell
python .github/scripts/custom-release/test_release.py
python .github/scripts/custom-release/release.py plan
actionlint .github/workflows/custom-windows-release.yml
```

本地打包需在临时工作树中执行，以免版本写入影响开发目录。使用工作流中相同的构建环境变量、版本写入步骤和编译命令，安装 WiX 6.0.2 及同版本的 UI、Util 扩展，最后执行 `.github/scripts/custom-release/package.ps1`。默认从 `target/x86_64-pc-windows-msvc/release` 读取程序，在新的 `dist` 目录中生成文件。可以用 `-Binaries` 和 `-Output` 指定目录。

## 第五阶段首次本地验证

Windows x64，Rust 1.101.0，WiX 6.0.2。程序源码为 `3fcf75e026684add7a85483f6727abbf675dadf8`。本次使用本地工作流脚本完成打包，未创建 Git 标签，未向 GitHub 上传文件。

- 提交数为 2216。桌面程序、Agent、悬浮窗、命令行程序及 MSI 的产品版本均为 `1.0.2216`。源码目录的工作区版本保留为 `0.9.0`。
- 从便携 ZIP 和 MSI 分别提取四个程序，每个程序的 SHA-256 都与打包前一致。ZIP 内有便携版标记，MSI 只包含四个应用程序文件。
- 9 项发布逻辑测试和 99 项鼠标、录制及本地化回归测试通过。工作流语法、拼写和 ast-grep 检查通过。使用本次实际文件和模拟 GitHub 接口验证了首次发布和重复执行跳过。
- 没有实际安装 MSI、启动发行版桌面程序或重新测试 Typeless。GitHub 托管运行器、令牌权限、公开附件下载和升级安装仍需另行验证。

以下摘要只适用于本次本地构建。重新构建时以对应的 `SHA256SUMS.txt` 为准。

| 文件 | SHA-256 |
|---|---|
| `OpenLogi-custom-20261231-3fcf75e02668-windows-x86_64.msi` | `f4ea6746d1d81b236fdc9723091c9bde42f09b0a61b7aa490bec42a11d652966` |
| `OpenLogi-custom-20261231-3fcf75e02668-windows-x86_64.zip` | `aef06e79f77f94402deb5e84c6617b9838ce17a9c574283bebd9468961a79837` |
