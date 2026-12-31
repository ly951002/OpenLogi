# Windows 定制版更新与签名

[需求和验收条件](windows-sided-modifiers.zh-CN.md#4-定制版只从自己的更新源获取更新) · [独立打包](windows-custom-release.zh-CN.md) · [发布工作流](../../.github/workflows/custom-windows-release.yml) · [Windows 更新器](../../crates/openlogi-desktop/src/platform/updater/windows.rs)

## 当前状态

第六阶段只在本地实施。没有推送、创建标签、发布 Release、启用 Pages 或配置正式密钥。下列网址是正式部署的目标，不表示服务已经上线。第五阶段的测试包没有更新公钥，不能用它接收签名更新。

## 用户看到的变化

Windows 更新页显示 `OpenLogi Custom`、当前版本、安装来源、更新状态和 `ly951002/OpenLogi`。更新页、菜单和关于页面共用[定制版发行页面](https://github.com/ly951002/OpenLogi/releases)。只使用稳定版，保留原配置中的 Beta 选择，但在 Windows 不显示通道切换，也不请求 Beta 清单。其他平台沿用原更新方式。

| 选择 | 实际行为 |
|---|---|
| 关闭自动检查 | 启动时不访问更新服务。仍可手动检查和选择下载 |
| 仅开启自动检查 | 每次启动检查一次。发现新版后，在主窗口底部和更新页提示，点击底部提示可打开更新页 |
| MSI 安装版同时开启两项 | 自动下载并验签。退出后再次启动，或主动点击重启更新时，才安装。不在下载完成时关闭程序 |
| 便携版或未识别的副本 | 只提供匹配的 ZIP 下载入口，浏览器负责下载，用户自行替换。隐藏自动安装开关，保留已保存的偏好 |
| 自动下载后关闭任一开关 | 下一次启动放弃自动安装。用户明确选择的手动安装单独处理 |

安装来源使用已有的当前用户注册信息及可执行文件位置检测。启动时若有其他实例运行，单实例检查先返回，避免因重复打开程序而中断当前操作。安装和更新均不由本流程写入鼠标映射、按应用配置或登录启动项。

## 客户端怎样验证更新

1. 构建时注入 `OPENLOGI_UPDATE_BASE_URL` 和 `OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY`。Windows 只接受 `https://ly951002.github.io/OpenLogi`。源地址不正确或公钥缺失、无效时，在联网前停止。
2. 读取 `channels/stable/latest.json` 和 `latest.json.minisig`。先用内置公钥验证原始清单字节，再解析内容。拒绝清单重定向。清单含版本、标签、发行说明地址和两个文件的签名、大小、SHA-256、架构、格式及下载地址。
3. 只接受严格高于本机的定制稳定版。校验 Windows x64、标签、文件名、安装类型和完整下载地址。MSI 下载只允许从指定 Fork 的 Release 跳转到 GitHub 的附件域名 `release-assets.githubusercontent.com`，且必须使用 HTTPS。清单上限为 64 KiB，单个安装文件上限为 256 MiB。
4. 检查大小、SHA-256 和 Minisign 签名后，把安装文件、清单及清单签名一并移入 `%LOCALAPPDATA%\OpenLogi\custom-updates\pending`。下载失败或文件不完整时不会产生可安装的目录。
5. [启动检查](../../crates/openlogi-desktop/src/platform/updater/windows/pending.rs)在取得单实例锁后、连接 Agent 之前执行。确认 MSI 安装来源和用户选择，重新验证版本、清单签名和安装包。每份待安装文件只尝试一次，验证失败时继续启动现有版本。
6. [安装助手](../../crates/openlogi-desktop/src/platform/updater/windows/apply.ps1)等待原进程退出，以只读方式锁定 MSI 并再次核对摘要，执行 `msiexec /i … /quiet /norestart`，随后重新打开程序。参数含义见 [Windows Installer 命令行说明](https://learn.microsoft.com/en-us/windows/win32/msi/standard-installer-command-line-options)。安装失败时尝试重新打开原路径，实际回滚由 Windows Installer 负责。

Minisign 用于校验更新来源和内容。当前 MSI 没有 Windows Authenticode 签名。首次手动安装仍可能出现未知发布者提示。定制 MSI 沿用上游升级标识，可能替换同一用户已装的官方版。正式切换前应备份配置，并在隔离的 Windows 用户环境验证。

## 正式启用前的配置

以下步骤尚未执行。签名密钥应由仓库所有者保管，不要发到聊天或写入仓库。第一次正式安装必须使用嵌入正式公钥的构建。使用临时密钥的测试版无法信任另一把正式密钥。

| 配置位置 | 名称和内容 |
|---|---|
| 仓库 Actions 变量 | `CUSTOM_PAGES_BASE_URL` 设为 `https://ly951002.github.io/OpenLogi`，无末尾斜杠 |
| 仓库 Actions 变量 | `CUSTOM_MINISIGN_PUBLIC_KEY` 仅填 Ed25519 公钥文件的第二行 |
| 受保护环境 `custom-signing` 的 Secret | `CUSTOM_MINISIGN_SECRET_KEY` 填完整私钥文件的 Base64，单行，无换行符。Base64 本身不加密 |
| 仓库 Pages | 选择 GitHub Actions 作为部署来源，允许 `custom` 部署到 `github-pages` 环境。这个工作流会替换本仓库整个 Pages 站点，应先核实现有站点用途 |

可使用 Minisign 0.12 的 `minisign -G -W -p <公钥文件> -s <私钥文件>` 在仓库外的受保护目录生成独立密钥。`-W` 产生可供自动任务使用的无密码私钥，需限制文件读取权限并离线备份。新版本工具需明确选择兼容的 Ed25519 格式，参见 [Minisign 使用说明](https://jedisct1.github.io/minisign/)。不要复用上游或本次测试密钥。更换公钥前需安排密钥迁移，直接替换会使旧版拒绝更新。

签名环境只允许受保护的 `custom` 分支使用，建议要求人工审核涉及工作流、构建和签名脚本的变更。私钥只交给签名步骤，Windows 编译任务只读取公钥。GitHub 的[自定义 Pages 工作流说明](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages)列出了部署环境和权限要求。

## 发布顺序与失败恢复

- 工作流只允许指定 Fork 的 `custom` 分支。配置就绪后推送会公开发布。手动执行默认只构建并上传供测试的三个文件，不调用正式签名任务。手动入口还要求工作流存在于默认分支。
- 手动勾选 `verify_signing` 后，`custom-signing` 环境审核通过才会使用正式密钥为 MSI、ZIP 和更新清单签名，并用仓库公钥逐一验签。可在 `sign` 任务中查看结果。验证模式优先于 `publish`，只保留未签名的构建附件，不创建标签或 Release，也不部署 Pages。
- Windows 生成同版本的 MSI 和 ZIP。签名任务先核对两个文件的摘要，分别签名，再生成并签署 `latest.json`。发布前用客户端对应的公钥验证三份签名。
- Release 包含 MSI、ZIP、清单、上述三份文件的 `.minisig` 和 `SHA256SUMS.txt`，共七个文件。校验文件列出另外六个文件的摘要。草稿上传完成并核对 GitHub 返回的摘要后才公开。
- 从公开地址重新下载七个附件，逐一核对摘要、清单内容和签名。成功后只将清单及清单签名交给 Pages。部署前再次核对分支。下载或验证失败时不会开始部署，现有站点保持不变。
- Release 已公开而清单部署失败时，在该提交仍为分支最新提交的前提下重新执行工作流。已发布文件完整时直接复用。第七阶段增加了线上清单检查。清单和签名都与该版本一致且验签通过时跳过部署。清单缺失或内容不匹配时，重新下载并验证附件后再部署。若已公开文件损坏，停止并另发更高版本，不覆盖原文件。
- 新版本有问题时应修复后发布更高版本。指回旧清单不会让已升级客户端自动降级。Pages 缓存短暂返回不同版本的清单和签名时，客户端会拒绝该次更新，可稍后手动重试。

## 本地复验

使用 Windows x64、Python 3.11 或更高版本、Minisign 0.12 和 PowerShell。以下测试不发布文件。

```powershell
python .github/scripts/custom-release/test_release.py
actionlint .github/workflows/custom-windows-release.yml
cargo test --locked -p openlogi-desktop -- platform::updater:: windows::settings::updates::
cargo test --locked -p openlogi-ui --test catalog_parity
```

在 Windows PowerShell 5.1 中使用 Pester 3.4 运行 `Invoke-Pester -Script .github/scripts/custom-release/apply.Tests.ps1`。测试模拟进程启动，覆盖正常安装、临时文件被修改和安装返回错误，不运行真实安装程序。

用实际文件复验时，先在临时源码副本按工作流注入测试公钥和指定地址，写入版本并编译打包。仅在独立签名进程中传入对应的临时密钥变量 `OPENLOGI_UPDATE_MINISIGN_SECRET_KEY`，执行 `python .github/scripts/custom-release/release.py sign --folder <打包目录>`。不要在开发目录中改写工作区版本。

```powershell
$env:OPENLOGI_TEST_DIST = (Resolve-Path 'target/phase6/1.0.2216').Path
$env:OPENLOGI_TEST_PUBLIC_KEY = (Get-Content 'target/phase6/qa.pub')[1]
$env:OPENLOGI_TEST_PREVIOUS_VERSION = '1.0.2215'
cargo test --locked -p openlogi-desktop signed_release_from_disk -- --ignored --nocapture
```

该项测试使用本地文件代替网络响应，调用客户端的清单、附件和重启时的验证逻辑，止于调用 Windows Installer 之前。


## 本地验证记录

本机使用 Windows x64、Rust 1.101.0、WiX 6.0.2 和 Minisign 0.12。为了不提交测试版本，构建时在临时副本中使用相邻两个提交的历史计数，并把本地定制代码复制进去。文件名中的短提交号标识版本计算所用的基础提交，不能用来还原未提交的修改。两个版本都使用同一把一次性测试公钥。

| 验证内容 | 结果 |
|---|---|
| 桌面程序 | 970 项常规测试通过。读取真实签名文件的测试另行执行 |
| 核心、界面与语言文件 | 516 项核心测试、7 项共享界面测试和 1 项语言文件一致性检查通过 |
| 发布脚本 | 13 项通过。覆盖密钥缺失、不匹配、摘要被重写、上传中断、重复发布、分支发生变化以及下载失败 |
| 安装助手 | 3 项模拟测试通过。记录安装命令，检查禁止系统重启、文件被替换和安装失败后的行为 |
| 工程检查 | 格式、三个相关模块的 Clippy、工作流语法、拼写和 ast-grep 检查通过 |

两次构建都生成了 MSI、ZIP、清单、三份签名和校验文件。测试私钥仅在临时目录中使用，构建结束时已清理。以下结果仅对应本机这次测试，不能用于正式分发。

| 版本 | 基础提交 | MSI 的 SHA-256 |
|---|---|---|
| `1.0.2215` | `831f55da219f` | `9800c171c19ebb0509f8f4f32fbc419b3df4a1b2d4972a0e38c4ecd075b79da3` |
| `1.0.2216` | `3fcf75e02668` | `2f1d7f55b0af1d879ab614e00b19e6a6af4ed0070cbc335ffa5185024b34194b` |

- Rust 客户端的真实文件测试执行了两次，均通过。先以 `1.0.2214` 为当前版本检查 `1.0.2215`，再以 `1.0.2215` 为当前版本检查 `1.0.2216`。测试验证了清单、MSI 和 ZIP 的签名，以及 MSI 暂存与重启前复查。当前版本号由测试传入，没有运行旧版桌面程序。
- 只读检查两份 MSI。产品版本递增，产品代码不同，升级代码相同。分别提取 ZIP 和 MSI 中的四个程序，摘要一致。WiX 反编译对关闭应用程序的自定义表报告 WIX1060 警告，版本读取和文件核对均成功。
- 两个 ZIP 中的桌面程序都包含对应测试公钥、定制 Pages 地址和 Fork 发行页面，未找到官方更新域名。断网测试记录了预期的稳定版清单和签名地址，首个请求失败时没有访问其他地址。
- 通过模拟 GitHub 接口，两个版本均完成七个附件的发布验证、重复执行跳过和两份 Pages 文件的生成。网络调用在模拟中被禁止。
- GPUI 测试在无可见窗口的环境中验证了更新页的来源链接、键盘操作和点击 ZIP 下载入口的行为。没有启动当前用户的正式程序或修改其配置。编译时仍有上游已有的 Cargo 清单和未使用界面方法警告。

尚未执行 GitHub 托管构建、正式密钥签名、公开下载和 Pages 部署。未在本机实际执行 MSI 覆盖升级，未验证升级后的配置保留、桌面端与 Agent 通信或右 Alt 启停 Typeless。正式启用前应在隔离 Windows 环境安装旧版，保存右 Alt 映射与按应用配置，分别验证手动升级、自动升级和便携版下载，重启后核对实际版本及原配置，再进行鼠标实测。
