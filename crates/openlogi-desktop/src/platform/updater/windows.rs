//! Windows 定制版只信任自己的稳定版清单。联网和验签均在后台执行。
use std::io::Read as _;
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use gpui::{App, Entity};
use gpui_updater::{
    Asset, DriverEvent, DriverEvents, ErrorKind, Release, UpdateDriver, UpdateError, UpdateStatus,
    Updater, Version,
};
use minisign_verify::{PublicKey, Signature};
use openlogi_core::brand::RELEASES_URL;
use openlogi_core::update_feed::UpdateChannel;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::platform::installation::InstallationSource;
use crate::state::AppState;

mod pending;
pub(crate) use pending::apply_pending;
#[cfg(test)]
mod tests;

pub(super) const UPDATE_BASE_URL: &str = "https://ly951002.github.io/OpenLogi";

const MAX_PACKAGE: u64 = 256 * 1024 * 1024;
const MAX_FEED: u64 = 64 * 1024;

#[derive(Deserialize)]
struct Manifest {
    schema_version: u32,
    channel: UpdateChannel,
    version: String,
    #[serde(default)]
    custom_patch: u16,
    tag: String,
    release_url: String,
    assets: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    os: String,
    arch: String,
    format: String,
    name: String,
    size: u64,
    url: String,
    sha256: String,
    signature: String,
}

struct SignedFeed {
    json: Vec<u8>,
    signature: Vec<u8>,
}

struct Candidate {
    feed: SignedFeed,
    package: Package,
    version: Version,
}

struct Trust {
    key: PublicKey,
    current: Version,
    current_patch: u16,
}

impl Trust {
    fn embedded() -> Result<Self> {
        let mut trust = Self::new(
            option_env!("OPENLOGI_UPDATE_BASE_URL"),
            super::minisign_public_key(),
            env!("CARGO_PKG_VERSION"),
        )?;
        trust.current_patch = option_env!("OPENLOGI_CUSTOM_PATCH")
            .unwrap_or("0")
            .parse()?;
        Ok(trust)
    }

    fn new(base: Option<&str>, key: Option<&str>, current: &str) -> Result<Self> {
        ensure!(base == Some(UPDATE_BASE_URL), "未配置定制更新源");
        let key = PublicKey::from_base64(key.context("未配置更新公钥")?).context("更新公钥无效")?;
        Ok(Self {
            key,
            current: Version::parse(current)?,
            current_patch: 0,
        })
    }

    fn check(
        &self,
        source: InstallationSource,
        mut get: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<Option<Candidate>> {
        let url = UpdateChannel::Stable.manifest_url(UPDATE_BASE_URL);
        let feed = SignedFeed {
            json: get(&url)?,
            signature: get(&format!("{url}.minisig"))?,
        };
        self.select(feed, source)
    }

    fn select(&self, feed: SignedFeed, source: InstallationSource) -> Result<Option<Candidate>> {
        let signature = Signature::decode(std::str::from_utf8(&feed.signature)?)?;
        self.key
            .verify(&feed.json, &signature, false)
            .context("更新清单签名无效")?;
        let manifest: Manifest = serde_json::from_slice(&feed.json)?;
        let version = Version::parse(&manifest.version)?;
        ensure!(
            manifest.schema_version == 1
                && manifest.channel == UpdateChannel::Stable
                && version.pre.is_empty()
                && version.build.is_empty()
                && u8::try_from(version.major).is_ok()
                && u8::try_from(version.minor).is_ok()
                && u16::try_from(version.patch).is_ok(),
            "清单通道或版本无效"
        );
        // 上游版本优先。同一上游版本内按补丁号比较，避免把 custom.N 当成预发布版。
        if (&version, manifest.custom_patch) <= (&self.current, self.current_patch) {
            return Ok(None);
        }
        let mut label = format!("{version}-custom");
        let display_version = if manifest.custom_patch == 0 {
            version
        } else {
            label = format!("{label}.{}", manifest.custom_patch);
            Version::parse(&label)?
        };
        let tag = format!("v{label}");
        ensure!(
            manifest.tag == tag && manifest.release_url == format!("{RELEASES_URL}/tag/{tag}"),
            "发行来源不符"
        );
        let format = if source == InstallationSource::WindowsMsi {
            "msi"
        } else {
            "zip"
        };
        let mut matches = manifest.assets.into_iter().filter(|a| {
            a.os == "windows"
                && a.arch == "x86_64"
                && a.arch == std::env::consts::ARCH
                && a.format == format
        });
        let package = matches.next().context("没有匹配的 Windows 更新包")?;
        let name = format!("OpenLogi-{label}-x64.{format}");
        ensure!(
            matches.next().is_none()
                && package.name == name
                && package.url == format!("{RELEASES_URL}/download/{tag}/{name}")
                && (1..=MAX_PACKAGE).contains(&package.size)
                && package.sha256.len() == 64
                && package.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
            "更新包信息无效"
        );
        Signature::decode(&package.signature)?;
        Ok(Some(Candidate {
            feed,
            package,
            version: display_version,
        }))
    }

    fn verify(&self, package: &Package, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() as u64 == package.size
                && format!("{:x}", Sha256::digest(bytes)) == package.sha256,
            "更新包大小或摘要不符"
        );
        self.key
            .verify(bytes, &Signature::decode(&package.signature)?, false)
            .context("更新包签名无效")
    }
}

fn allowed_redirect(location: &str) -> bool {
    url::Url::parse(location).is_ok_and(|url| {
        url.origin().ascii_serialization() == "https://release-assets.githubusercontent.com"
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn fetch(url: &str, limit: u64, progress: Option<&DriverEvents>) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .into();
    let mut response = agent.get(url).call()?;
    // Pages 清单不跟随重定向。Release 附件只允许 GitHub 自己的下载域名。
    if progress.is_some() && response.status().is_redirection() {
        let location = response
            .headers()
            .get("location")
            .context("缺少下载地址")?
            .to_str()?;
        ensure!(allowed_redirect(location), "下载地址不属于 GitHub Release");
        response = agent.get(location).call()?;
    }
    ensure!(response.status().as_u16() == 200, "更新请求失败");
    let mut reader = response.into_body().into_reader().take(limit + 1);
    let mut bytes = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut last = 0;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
        let downloaded = bytes.len() as u64;
        ensure!(downloaded <= limit, "更新文件过大");
        if let Some(events) = progress
            && downloaded - last >= 512 * 1024
        {
            events.emit(DriverEvent::Downloading {
                downloaded,
                total: Some(limit),
            });
            last = downloaded;
        }
    }
    Ok(bytes)
}

#[derive(Clone, Copy)]
enum Request {
    Check,
    Manual,
    Automatic,
}

#[derive(Default)]
pub(super) struct Driver {
    sender: Option<mpsc::SyncSender<Request>>,
}

impl Driver {
    fn send(&self, request: Request) {
        if let Some(sender) = &self.sender {
            let _ = sender.try_send(request);
        }
    }
}

/// 仅手动替换的 Windows 版本直接打开已验签清单中的 ZIP。
pub(crate) fn portable_url(updater: &Updater) -> Option<&str> {
    updater
        .available()
        .filter(|release| {
            std::path::Path::new(&release.asset.name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .map(|release| release.asset.url.as_str())
}

/// 只为已启用自动检查和安装的 MSI 用户安排后台安装。
pub(super) fn observe_update(updater: &Entity<Updater>, cx: &mut App) {
    let Some(settings) = AppState::try_read(cx).map(AppState::app_settings) else {
        return;
    };
    let current = updater.read(cx);
    if settings.auto_install_updates
        && settings.check_for_updates
        && matches!(current.status(), UpdateStatus::Available(_))
        && portable_url(current).is_none()
    {
        updater.update(cx, |u, _| {
            if let Some(driver) = u.driver_mut::<Driver>() {
                driver.send(Request::Automatic);
            }
        });
    }
}

impl UpdateDriver for Driver {
    fn start(&mut self, events: DriverEvents) {
        let (tx, rx) = mpsc::sync_channel(1);
        self.sender = Some(tx);
        std::thread::spawn(move || {
            let mut candidate = None;
            for request in rx {
                match process(request, &mut candidate, &events) {
                    Ok(DriverEvent::ReadyToRelaunch(version)) => {
                        events.emit(DriverEvent::ReadyToRelaunch(version));
                        break;
                    }
                    Ok(event) => events.emit(event),
                    Err(error) => {
                        candidate = None;
                        events.emit(DriverEvent::Failed(UpdateError::new(
                            ErrorKind::Other,
                            error.to_string(),
                        )));
                    }
                }
            }
        });
    }

    fn check(&mut self) {
        self.send(Request::Check);
    }
    fn install(&mut self) {
        self.send(Request::Manual);
    }
    fn relaunch(&mut self) {
        // 设置页调用 GPUI 的 restart，进程重新启动后统一处理待安装文件。
    }
}

fn process(
    request: Request,
    candidate: &mut Option<Candidate>,
    events: &DriverEvents,
) -> Result<DriverEvent> {
    let trust = Trust::embedded()?;
    let source = InstallationSource::detect();
    if matches!(request, Request::Check) {
        events.emit(DriverEvent::Checking);
        *candidate = trust.check(source, |url| fetch(url, MAX_FEED, None))?;
        let Some(update) = candidate else {
            return Ok(DriverEvent::UpToDate);
        };
        let p = &update.package;
        return Ok(DriverEvent::Found(Release::new(
            update.version.clone(),
            Asset::new(&p.name, &p.url, p.size),
        )));
    }
    let Some(update) = candidate.take() else {
        return Ok(DriverEvent::Settled);
    };
    if source != InstallationSource::WindowsMsi || update.package.format != "msi" {
        bail!("此版本只支持手动下载 ZIP");
    }
    let package = &update.package;
    events.emit(DriverEvent::Downloading {
        downloaded: 0,
        total: Some(package.size),
    });
    let bytes = fetch(&package.url, package.size, Some(events))?;
    pending::stage(&pending::root()?, &trust, &update, &bytes, request)?;
    Ok(DriverEvent::ReadyToRelaunch(update.version))
}
