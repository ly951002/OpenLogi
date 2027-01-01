# 用 Pester 替换安装和重启动作，不调用真实的 Windows Installer。
Describe 'Windows 定制更新安装助手' {
    $path = Join-Path $PSScriptRoot '../../../crates/openlogi-desktop/src/platform/updater/windows/apply.ps1'
    $apply = [scriptblock]::Create([IO.File]::ReadAllText((Resolve-Path $path).Path))
    BeforeEach {
        $work = Join-Path $TestDrive "test $([guid]::NewGuid())"
        $dir = (New-Item -ItemType Directory -Path (Join-Path $work 'verified') -Force).FullName
        $env:OPENLOGI_WAIT_PID = '2147483647'
        $env:OPENLOGI_MSI = Join-Path $dir 'update.msi'
        $env:OPENLOGI_RELAUNCH = Join-Path $TestDrive 'test.exe'
        Set-Content -LiteralPath $env:OPENLOGI_MSI -Value 'test'
        $env:OPENLOGI_SHA256 = (Get-FileHash -LiteralPath $env:OPENLOGI_MSI).Hash
        Mock Get-FileHash { throw 'Get-FileHash unavailable' } -ParameterFilter { $null -ne $InputStream }
        Mock Start-Process { [pscustomobject]@{ExitCode=0} }
    }

    It '校验通过才静默安装，禁止系统重启' {
        & $apply
        Assert-MockCalled Start-Process -Times 1 -Exactly -Scope It -ParameterFilter {
            $FilePath -like '*\System32\msiexec.exe' -and $Wait -and $PassThru -and
            $ArgumentList[0] -match '^/i ".+verified\\update.msi" /quiet /norestart$'
        }
        Assert-MockCalled Start-Process -Times 1 -Exactly -Scope It -ParameterFilter { $FilePath -like '*test.exe' }
        Test-Path -LiteralPath $work | Should Be $false
    }

    It '临时文件再次被修改时只启动原程序' {
        Add-Content -LiteralPath $env:OPENLOGI_MSI -Value 'tampered'
        { & $apply } | Should Throw 'SHA256 mismatch'
        Assert-MockCalled Start-Process -Times 0 -Exactly -Scope It -ParameterFilter { $FilePath -like '*msiexec.exe' }
        Assert-MockCalled Start-Process -Times 1 -Exactly -Scope It -ParameterFilter { $FilePath -like '*test.exe' }
    }

    It '安装失败后清理本次文件并重新启动' {
        Mock Start-Process { [pscustomobject]@{ExitCode=1603} } -ParameterFilter { $FilePath -like '*msiexec.exe' }
        { & $apply } | Should Throw 'MSI 1603'
        Assert-MockCalled Start-Process -Times 1 -Exactly -Scope It -ParameterFilter { $FilePath -like '*test.exe' }
        Test-Path -LiteralPath $work | Should Be $false
    }
}
