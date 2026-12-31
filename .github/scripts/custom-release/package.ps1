# 在编译完成的仓库根目录运行，直接核对上游版本，不改写工作区。
[CmdletBinding()]
param(
    [string]$Binaries = 'target/x86_64-pc-windows-msvc/release',
    [string]$Output = 'dist'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$script = Join-Path $PSScriptRoot 'release.py'
$plan = python $script plan | ConvertFrom-Json
if ($LASTEXITCODE) { throw '读取版本信息失败' }
$version = $plan.version
if ($env:EXPECTED_VERSION -and $env:EXPECTED_VERSION -cne $version) {
    throw "准备任务和打包任务的版本不一致"
}
$bin = (Resolve-Path -LiteralPath $Binaries).Path
if (Test-Path -LiteralPath $Output) { throw "请使用新的输出目录，避免混入旧文件 $Output" }

$work = (New-Item -Type Directory -Path "target/package-$([guid]::NewGuid())" -Force).FullName
$stage = Join-Path $work 'stage'
New-Item -Type Directory -Path "$stage/bin" -Force | Out-Null
$files = [ordered]@{
    'OpenLogiExe'        = 'OpenLogi.exe'
    'OpenLogiAgentExe'   = 'openlogi-agent.exe'
    'OpenLogiOverlayExe' = 'openlogi-overlay.exe'
    'OpenLogiCliExe'     = 'bin/openlogi.exe'
}
foreach ($entry in $files.GetEnumerator()) {
    $name = if ($entry.Key -eq 'OpenLogiExe') { 'openlogi-desktop.exe' } else { Split-Path $entry.Value -Leaf }
    $source = Join-Path $bin $name
    $pe = [IO.BinaryReader]::new([IO.File]::OpenRead($source))
    try {
        $pe.BaseStream.Position = 60
        $pe.BaseStream.Position = $pe.ReadUInt32()
        if ($pe.ReadUInt32() -ne 0x4550 -or $pe.ReadUInt16() -ne 0x8664) { throw "不是 x64 程序 $name" }
    } finally { $pe.Dispose() }
    Copy-Item -LiteralPath $source -Destination (Join-Path $stage $entry.Value)
}
foreach ($exe in @('OpenLogi.exe','openlogi-agent.exe','openlogi-overlay.exe')) {
    if ((Get-Item -LiteralPath "$stage/$exe").VersionInfo.ProductVersion -ne $version) {
        throw "程序版本与预期的 $version 不一致 $exe"
    }
}
$reported = & "$stage/bin/openlogi.exe" --version
if ($LASTEXITCODE -or $reported -ne "openlogi $version") { throw "命令行版本不匹配 $reported" }
Copy-Item -LiteralPath 'packaging/windows/openlogi-installation.json' -Destination $stage
$zip = "$work/$($plan.stem).zip"
$msi = "$work/$($plan.stem).msi"
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
$unpacked = "$work/portable"
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $unpacked)
if (@(Get-ChildItem $unpacked -File -Recurse).Count -ne 5 -or
    (Get-Content "$unpacked/openlogi-installation.json" -Raw | ConvertFrom-Json).source -ne 'windows-portable') {
    throw '便携版目录不完整或安装类型标记错误'
}

# 从已解压的 ZIP 生成 MSI，避免第二次编译引入不同版本。
wix build packaging/windows/OpenLogi.wxs -arch x64 -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext `
    -d "Version=$version" -d "ExeFile=$unpacked/OpenLogi.exe" -d "AgentExeFile=$unpacked/openlogi-agent.exe" `
    -d "OverlayExeFile=$unpacked/openlogi-overlay.exe" -d "CliExeFile=$unpacked/bin/openlogi.exe" -o $msi
if ($LASTEXITCODE) { throw '生成 MSI 失败' }
wix msi decompile $msi -x "$work/extracted" -o "$work/verified.wxs"
if ($LASTEXITCODE) { throw '读取 MSI 失败' }
[xml]$xml = Get-Content "$work/verified.wxs" -Raw
if ($xml.Wix.Package.Version -ne $version) { throw 'MSI 版本不匹配' }
foreach ($entry in $files.GetEnumerator()) {
    $expected = (Get-FileHash -LiteralPath (Join-Path $stage $entry.Value)).Hash
    foreach ($path in @((Join-Path $unpacked $entry.Value), "$work/extracted/File/$($entry.Key)")) {
        if ((Get-FileHash -LiteralPath $path).Hash -ne $expected) { throw "程序校验失败 $path" }
    }
}
New-Item -Type Directory -Path $Output | Out-Null
Copy-Item -LiteralPath $msi, $zip -Destination $Output
python $script checksum --folder $Output
if ($LASTEXITCODE) { throw '生成 SHA-256 校验文件失败' }
Get-Content -LiteralPath "$Output/SHA256SUMS.txt"
