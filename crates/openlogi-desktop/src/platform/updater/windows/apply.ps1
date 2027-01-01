$ErrorActionPreference = 'Stop'
$package = $env:OPENLOGI_MSI
$exe = $env:OPENLOGI_RELAUNCH
$parent = Get-Process -Id $env:OPENLOGI_WAIT_PID -ErrorAction SilentlyContinue
if ($parent) { $parent.WaitForExit() }
$stream = $null
try {
    $stream = [IO.File]::Open($package, 'Open', 'Read', 'Read')
    $sha256 = [Security.Cryptography.SHA256]::Create()
    try {
        $hash = [BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '')
    } finally {
        $sha256.Dispose()
    }
    if ($hash -ne $env:OPENLOGI_SHA256) {
        throw 'SHA256 mismatch'
    }
    $installer = Join-Path $env:SystemRoot 'System32\msiexec.exe'
    $result = Start-Process -FilePath $installer -ArgumentList ('/i "{0}" /quiet /norestart' -f $package) -Wait -PassThru -WindowStyle Hidden
    if ($result.ExitCode -notin @(0, 3010)) { throw "MSI $($result.ExitCode)" }
} finally {
    if ($stream) { $stream.Dispose() }
    $dir = Split-Path -Parent $package
    foreach ($file in @('update.msi', 'latest.json', 'latest.json.minisig', 'automatic')) {
        Remove-Item -LiteralPath (Join-Path $dir $file) -ErrorAction SilentlyContinue
    }
    try {
        [IO.Directory]::Delete($dir, $false)
        [IO.Directory]::Delete((Split-Path -Parent $dir), $false)
    } catch {
        Write-Warning $_
    }
    foreach ($name in @('OPENLOGI_WAIT_PID', 'OPENLOGI_RELAUNCH', 'OPENLOGI_MSI', 'OPENLOGI_SHA256')) {
        [Environment]::SetEnvironmentVariable($name, $null)
    }
    Start-Process -FilePath $exe
}
