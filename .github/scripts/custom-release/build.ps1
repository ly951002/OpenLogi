# 正式构建和同步演练共用编译参数、打包工具及文件校验。此脚本不接触签名密钥。
[CmdletBinding()]
param([string]$Output = 'dist')

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
$env:CARGO_PROFILE_RELEASE_OPT_LEVEL = '2'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$plan = python "$PSScriptRoot/release.py" plan | ConvertFrom-Json
if ($LASTEXITCODE) { throw '读取定制补丁号失败' }
$env:OPENLOGI_CUSTOM_PATCH = [string]$plan.custom_patch
cargo build --locked --release --target x86_64-pc-windows-msvc `
    -p openlogi-desktop -p openlogi-overlay -p openlogi-agent -p openlogi `
    --bin openlogi-desktop --bin openlogi-overlay --bin openlogi-agent --bin openlogi

if ($env:GITHUB_ACTIONS -eq 'true') {
    $tools = Join-Path $env:RUNNER_TEMP wix
    dotnet tool install wix --version 6.0.2 --tool-path $tools
    $env:PATH = "$tools;$env:PATH"
    wix extension add WixToolset.UI.wixext/6.0.2
    wix extension add WixToolset.Util.wixext/6.0.2
}
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
& "$PSScriptRoot/package.ps1" -Binaries (Join-Path $target 'x86_64-pc-windows-msvc/release') -Output $Output
