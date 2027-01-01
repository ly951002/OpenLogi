//! 只在启动时交给 Windows Installer。后台下载和退出程序均不触发安装。
use std::fs::{self, File};
use std::io::Read as _;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, ensure};
use openlogi_core::config::AppSettings;

use super::{Candidate, InstallationSource, MAX_FEED, Request, SignedFeed, Trust};

pub(super) fn root() -> Result<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("缺少本地应用目录")?);
    ensure!(local.is_absolute(), "本地目录无效");
    // Windows Installer 无法打开混用正反斜杠的 MSI 路径。
    Ok(local.join("OpenLogi").join("custom-updates"))
}

pub(super) fn stage(
    root: &Path,
    trust: &Trust,
    update: &Candidate,
    bytes: &[u8],
    request: Request,
) -> Result<()> {
    ensure!(update.package.format == "msi", "便携版不能安装 MSI");
    trust.verify(&update.package, bytes)?;
    fs::create_dir_all(root)?;
    let temp = tempfile::tempdir_in(root)?;
    let path = temp.path();
    fs::write(path.join("latest.json"), &update.feed.json)?;
    fs::write(path.join("latest.json.minisig"), &update.feed.signature)?;
    fs::write(path.join("update.msi"), bytes)?;
    if matches!(request, Request::Automatic) {
        fs::write(path.join("automatic"), [])?;
    }
    // 同一卷内重命名，只有完整文件才能成为下一次启动的输入。
    fs::rename(path, root.join("pending"))?;
    Ok(())
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "待更新文件过大");
    Ok(bytes)
}

pub(super) fn ready(
    dir: &Path,
    trust: &Trust,
    settings: &AppSettings,
    source: InstallationSource,
) -> Result<Option<String>> {
    if source != InstallationSource::WindowsMsi
        || (dir.join("automatic").try_exists()?
            && !(settings.check_for_updates && settings.auto_install_updates))
    {
        return Ok(None);
    }
    let feed = SignedFeed {
        json: read(&dir.join("latest.json"), MAX_FEED)?,
        signature: read(&dir.join("latest.json.minisig"), MAX_FEED)?,
    };
    let Some(candidate) = trust.select(feed, source)? else {
        return Ok(None);
    };
    let msi = read(&dir.join("update.msi"), candidate.package.size)?;
    trust.verify(&candidate.package, &msi)?;
    Ok(Some(candidate.package.sha256))
}

/// 仅 MSI 安装版在单实例锁内调用。先移出待安装目录，失败后不会循环安装。
pub(crate) fn apply_pending(settings: &AppSettings) -> Result<bool> {
    let root = root()?;
    let pending = root.join("pending");
    if !pending.try_exists()? || InstallationSource::detect() != InstallationSource::WindowsMsi {
        return Ok(false);
    }
    let trust = Trust::embedded()?;
    let attempt = tempfile::tempdir_in(&root)?;
    let dir = attempt.path().join("verified");
    fs::rename(pending, &dir)?;
    let Some(hash) = ready(&dir, &trust, settings, InstallationSource::WindowsMsi)? else {
        return Ok(false);
    };
    let system = PathBuf::from(std::env::var_os("SystemRoot").context("找不到 Windows 目录")?)
        .join("System32");
    ensure!(system.is_absolute(), "系统目录无效");
    // 路径只通过环境传递。辅助进程等本进程退出，在只读锁内再次核对摘要。
    Command::new(system.join("WindowsPowerShell/v1.0/powershell.exe"))
        .creation_flags(0x0800_0000)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("apply.ps1"),
        ])
        .env("OPENLOGI_WAIT_PID", std::process::id().to_string())
        .env("OPENLOGI_RELAUNCH", std::env::current_exe()?)
        .env("OPENLOGI_MSI", dir.join("update.msi"))
        .env("OPENLOGI_SHA256", hash)
        .spawn()?;
    let _ = attempt.keep();
    Ok(true)
}
