//! 设置页、菜单和启动检查共用同一个更新器。Windows 使用签名的定制稳定版。
//!
//! [`install`] builds the entity at GPUI startup and publishes it as a
//! [`SharedUpdater`] global. Settings → Updates, the app menu and the consent
//! prompt all drive that one entity and read the same [`UpdateStatus`] from
//! it, whichever backend runs it:
//!
//! - **Sparkle** ([`gpui_updater_sparkle`]) when the running bundle embeds
//!   `Sparkle.framework` — the macOS release bundle `xtask macos package`
//!   builds. It reads its per-architecture appcast and EdDSA key from
//!   `Info.plist`, installs on quit, and can replace an `/Applications` copy
//!   the user cannot write to.
//! - Windows 使用定制驱动，签名清单和安装包均通过验证才保存，重启后再次验证。
//! - **The built-in engine** otherwise — Linux, an unbundled
//!   `cargo run`, a bundle without Sparkle, or one whose Sparkle fails to
//!   load — on the minisign-verified static `latest.json` manifest.
//!
//! No backend polls. With [`AppSettings::check_for_updates`] on, exactly
//! one check runs per launch and it opens no window; the result shows in
//! Settings → Updates. With [`AppSettings::auto_install_updates`] also on, a
//! found update downloads and stages in the background and applies on the
//! next restart. Sparkle's own schedule stays off: the bundle ships
//! `SUEnableAutomaticChecks = NO`, and [`install`] switches it back off should
//! the user defaults ever say otherwise.
//!
//! A check the user asks for ("Check for Updates" in Settings → Updates or the
//! app menu) works regardless of the settings. Under Sparkle it opens
//! Sparkle's update window, which carries the release notes and the install
//! button.
//!
//! Windows 忽略旧配置的 Beta 选项。其他平台仍在重启时读取所选通道。
//!
//! [`AppSettings::auto_install_updates`] is owned by the config; Sparkle's
//! `automaticallyDownloadsUpdates` mirrors it. Sparkle's update window has a
//! checkbox for the same preference, so a change made there is adopted back
//! into the config instead of being overwritten at the next launch.

use gpui::{App, AppContext as _, Context, Entity, Global, Subscription};
#[cfg(not(target_os = "windows"))]
use gpui_updater::{EngineConfig, StaticManifestSource, Verification, Version};
use gpui_updater::{UpdateStatus, Updater};
#[cfg(target_os = "windows")]
mod windows;
use gpui_updater_sparkle::{SparkleDriver, SparkleOptions, StagedUpdatePolicy};
use openlogi_core::config::AppSettings;
use openlogi_core::update_feed::UpdateChannel;
#[cfg(target_os = "windows")]
pub(crate) use windows::apply_pending;

use crate::state::AppState;

// Windows 构建必须显式注入这个地址，不能继承官方更新源。
#[cfg(target_os = "windows")]
const UPDATE_BASE_URL: &str = "https://ly951002.github.io/OpenLogi";
#[cfg(not(target_os = "windows"))]
const UPDATE_BASE_URL: &str = match option_env!("OPENLOGI_UPDATE_BASE_URL") {
    Some(url) if !url.is_empty() => url,
    _ => "https://updates.openlogi.org",
};

/// The channel the shared updater follows this launch, as [`install`]
/// decided it.
struct ChannelInUse(UpdateChannel);

impl Global for ChannelInUse {}

/// The channel the shared updater follows this launch. Before [`install`]
/// runs, the channel the current settings name.
pub(crate) fn channel_in_use(cx: &App) -> UpdateChannel {
    cx.try_global::<ChannelInUse>().map_or_else(
        || followed_channel(AppState::try_read(cx).map(AppState::app_settings)),
        |in_use| in_use.0,
    )
}

/// The channel `settings` make this build follow; without settings, the
/// running version's channel.
pub(crate) fn followed_channel(settings: Option<&AppSettings>) -> UpdateChannel {
    if cfg!(target_os = "windows") {
        return UpdateChannel::Stable;
    }
    UpdateChannel::followed(
        settings.and_then(|settings| settings.update_channel),
        env!("CARGO_PKG_VERSION"),
    )
}

/// Host of the compiled update host URL, without credentials or path data.
///
/// Every channel's manifest, and the release bundle's Sparkle feed
/// (`SUFeedURL`), live on this host: the app and `xtask macos package` both
/// read it from `OPENLOGI_UPDATE_BASE_URL`.
pub(crate) fn manifest_host() -> Result<String, url::ParseError> {
    manifest_host_from_url(UPDATE_BASE_URL)
}

fn manifest_host_from_url(manifest_url: &str) -> Result<String, url::ParseError> {
    let url = url::Url::parse(manifest_url)?;
    url.host_str()
        .map(str::to_owned)
        .ok_or(url::ParseError::EmptyHost)
}

/// Base64 minisign public key, embedded at build time by the release workflow.
/// Absent in local/dev builds, which then fail closed (see [`new_entity`]).
const MINISIGN_PUBLIC_KEY: Option<&str> = option_env!("OPENLOGI_UPDATE_MINISIGN_PUBLIC_KEY");

/// App-global handle to the shared updater entity.
#[derive(Clone)]
pub struct SharedUpdater(pub Entity<Updater>);

impl Global for SharedUpdater {}

/// Holds the shared updater's observer alive for the app's lifetime. Dropping
/// the [`Subscription`] would stop both the engine's background download of a
/// found update and the adoption of Sparkle's auto-install checkbox, so it
/// lives in a global rather than a local.
struct UpdaterObserver(
    #[expect(dead_code, reason = "held to keep the observer alive")] Subscription,
);

impl Global for UpdaterObserver {}

/// 没有共享实例时也使用本平台的更新策略，缺少密钥时拒绝更新。
pub fn new_entity(cx: &mut App) -> Entity<Updater> {
    let channel = channel_in_use(cx);
    cx.new(|cx| engine_updater(channel, cx))
}

#[cfg(target_os = "windows")]
fn engine_updater(_: UpdateChannel, cx: &mut Context<Updater>) -> Updater {
    Updater::with_driver(windows::Driver::default(), cx)
}

#[cfg(not(target_os = "windows"))]
fn engine_updater(channel: UpdateChannel, cx: &mut Context<Updater>) -> Updater {
    let source = StaticManifestSource::new(channel.manifest_url(UPDATE_BASE_URL))
        .os(std::env::consts::OS)
        .arch(release_arch())
        .format(release_format());
    #[expect(
        clippy::expect_used,
        reason = "CARGO_PKG_VERSION is cargo-provided and always valid semver"
    )]
    let version = Version::parse(env!("CARGO_PKG_VERSION")).expect("valid embedded version");
    let mut config = EngineConfig::new(version).verification(Verification::Strict);
    if let Some(key) = minisign_public_key() {
        config = config.minisign_public_key(key);
    }
    Updater::new(source, config, cx)
}

/// The embedded minisign public key, trimmed, or `None` when the build did not
/// bake one in.
fn minisign_public_key() -> Option<&'static str> {
    MINISIGN_PUBLIC_KEY
        .map(str::trim)
        .filter(|key| !key.is_empty())
}

#[cfg(not(target_os = "windows"))]
fn release_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        arch => arch,
    }
}

#[cfg(not(target_os = "windows"))]
fn release_format() -> &'static str {
    match std::env::consts::OS {
        "macos" => "dmg",
        _ => "tar.gz",
    }
}

/// The Sparkle.framework the running bundle embeds, or `None` — and the engine
/// takes over — when it embeds none or Sparkle cannot run.
///
/// Sparkle always offers the appcast's untagged items, the stable releases.
/// Off the stable channel it also offers the items tagged with `channel`.
fn load_sparkle(channel: UpdateChannel) -> Option<SparkleDriver> {
    if cfg!(target_os = "windows") {
        return None;
    }
    // Settings → Updates offers "Restart to Update" itself, so Sparkle prompts
    // for nothing once an update is staged; it still installs on quit.
    let mut options = SparkleOptions::new().staged_updates(StagedUpdatePolicy::HostRelaunches);
    if channel != UpdateChannel::Stable {
        options = options.channel(channel.as_str());
    }
    SparkleDriver::load(options).unwrap_or_else(|error| {
        tracing::warn!(%error, "Sparkle is embedded but cannot run; updating through the built-in engine");
        None
    })
}

/// Publish the shared updater as a global and, when the user has opted in, run
/// exactly one check on launch. Call once from the GPUI `run` closure, on the
/// main thread (Sparkle requires it).
pub fn install(cx: &mut App, settings: &AppSettings) {
    let channel = followed_channel(Some(settings));
    tracing::info!(channel = channel.as_str(), "update channel");
    cx.set_global(ChannelInUse(channel));
    let updater = cx.new(|cx| match load_sparkle(channel) {
        Some(sparkle) => Updater::with_driver(sparkle, cx),
        None => engine_updater(channel, cx),
    });
    with_sparkle(&updater, cx, |sparkle| {
        // OpenLogi never polls — see the module docs.
        if sparkle.automatically_checks_for_updates() == Some(true) {
            sparkle.set_automatically_checks_for_updates(false);
        }
        mirror_auto_install(sparkle, settings.auto_install_updates);
    });

    // Reads the setting live, so toggling it at runtime — or a later manual
    // check — is honoured. Inert until the app state is up.
    let observer = cx.observe(&updater, |updater, cx| {
        let Some(settings) = AppState::try_read(cx).map(AppState::app_settings) else {
            return;
        };
        let auto_install = settings.auto_install_updates;
        let current = updater.read(cx);
        if !cfg!(target_os = "windows") && current.is_driver_backed() {
            adopt_sparkle_auto_install(&updater, auto_install, cx);
        } else if auto_install
            && matches!(current.status(), UpdateStatus::Available(_))
            && (!cfg!(target_os = "windows")
                || (settings.check_for_updates && portable_url(current).is_none()))
        {
            #[cfg(target_os = "windows")]
            updater.update(cx, |u, _| {
                if let Some(driver) = u.driver_mut::<windows::Driver>() {
                    driver.automatic_install();
                }
            });
            #[cfg(not(target_os = "windows"))]
            updater.update(cx, Updater::download_and_install);
        }
    });
    cx.set_global(UpdaterObserver(observer));

    if settings.check_for_updates {
        start_background_check(&updater, settings.auto_install_updates, cx);
    }
    cx.set_global(SharedUpdater(updater));
}

/// 仅手动替换的 Windows 版本直接打开已验签清单中的 ZIP。
pub(crate) fn portable_url(updater: &Updater) -> Option<&str> {
    updater
        .available()
        .filter(|release| {
            cfg!(target_os = "windows")
                && std::path::Path::new(&release.asset.name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .map(|release| release.asset.url.as_str())
}

/// The shared updater entity, if [`install`] has run.
pub fn shared(cx: &App) -> Option<Entity<Updater>> {
    cx.try_global::<SharedUpdater>().map(|g| g.0.clone())
}

/// Run the check OpenLogi starts on its own — at launch, or right after the
/// user opts in — as opposed to one the user asks for. It opens no window, and
/// a found update downloads only when the user opted into automatic install.
pub(crate) fn check_in_background(cx: &mut App) {
    let Some(updater) = shared(cx) else {
        return;
    };
    let auto_install =
        AppState::try_read(cx).is_some_and(|state| state.app_settings().auto_install_updates);
    start_background_check(&updater, auto_install, cx);
}

fn start_background_check(updater: &Entity<Updater>, auto_install: bool, cx: &mut App) {
    let checked_by_sparkle = with_sparkle(updater, cx, |sparkle| {
        if auto_install {
            // Sparkle's unattended check: with automatic downloads mirrored
            // on, a found update downloads and stages without any window.
            sparkle.check_in_background();
        } else {
            // Ask the feed only; the answer lands in Settings → Updates.
            sparkle.check_for_update_information();
        }
    });
    if checked_by_sparkle.is_none() {
        // The engine's check is silent; the observer installed by `install`
        // downloads what it finds when the user opted in.
        updater.update(cx, Updater::check);
    }
}

/// Commit the user's automatic-install choice from Settings → Updates and
/// mirror it into Sparkle.
///
/// Sparkle is written first: were it still holding the old value when an
/// updater notification arrives, the observer would adopt that value back. The
/// value the config retains is mirrored once more after the commit, so a
/// refused save takes Sparkle back with it.
pub(crate) fn set_auto_install_updates(enabled: bool, cx: &mut App) {
    let updater = shared(cx);
    if let Some(updater) = &updater {
        with_sparkle(updater, cx, |sparkle| {
            mirror_auto_install(sparkle, enabled);
        });
    }
    AppState::apply(cx, |state| state.commit_auto_install_updates(enabled));
    if let Some(updater) = &updater {
        mirror_retained_auto_install(updater, cx);
    }
}

/// Run `f` on the Sparkle driver when Sparkle runs `updater`; `None` when the
/// engine does.
fn with_sparkle<R>(
    updater: &Entity<Updater>,
    cx: &mut App,
    f: impl FnOnce(&SparkleDriver) -> R,
) -> Option<R> {
    updater.update(cx, |updater, _| {
        updater.driver_mut::<SparkleDriver>().as_deref().map(f)
    })
}

/// Write `enabled` to Sparkle's automatic downloads unless it already holds
/// it — Sparkle persists every write in the user defaults.
fn mirror_auto_install(sparkle: &SparkleDriver, enabled: bool) {
    if sparkle.automatically_downloads_updates() != Some(enabled) {
        sparkle.set_automatically_downloads_updates(enabled);
    }
}

/// Mirror the automatic-install value the config retained into Sparkle. A save
/// the config refuses — `config.toml` changed on disk, or it cannot be
/// written — restores the previous value, and Sparkle must not keep
/// downloading on its own while the config says it does not.
fn mirror_retained_auto_install(updater: &Entity<Updater>, cx: &mut App) {
    let Some(retained) =
        AppState::try_read(cx).map(|state| state.app_settings().auto_install_updates)
    else {
        return;
    };
    with_sparkle(updater, cx, |sparkle| {
        mirror_auto_install(sparkle, retained);
    });
}

/// Adopt a change made with the "Automatically download and install updates"
/// checkbox in Sparkle's update window. OpenLogi writes Sparkle's value only
/// alongside the config ([`install`], [`set_auto_install_updates`]), so a
/// difference can only have come from that checkbox.
fn adopt_sparkle_auto_install(updater: &Entity<Updater>, configured: bool, cx: &mut App) {
    let chosen =
        with_sparkle(updater, cx, SparkleDriver::automatically_downloads_updates).flatten();
    if let Some(chosen) = chosen
        && chosen != configured
    {
        AppState::apply(cx, |state| state.commit_auto_install_updates(chosen));
        mirror_retained_auto_install(updater, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use openlogi_core::config::Config;

    use super::*;
    use crate::services::assets::AssetResolver;
    use crate::state::{ConfigPersistence, Sources};

    #[cfg(target_os = "windows")]
    #[test]
    fn custom_windows_never_follows_upstream_or_beta() {
        let mut config = Config::ephemeral();
        config.app_settings.update_channel = Some(UpdateChannel::Beta);
        assert_eq!(
            followed_channel(Some(&config.app_settings)),
            UpdateChannel::Stable
        );
        assert_eq!(manifest_host().unwrap(), "ly951002.github.io");
        assert_eq!(
            openlogi_core::brand::RELEASES_URL,
            "https://github.com/ly951002/OpenLogi/releases"
        );
    }

    #[test]
    fn manifest_host_excludes_credentials_paths_and_queries() {
        for (manifest_url, host) in [
            (
                "https://updates.openlogi.org/channels/stable/latest.json",
                "updates.openlogi.org",
            ),
            (
                "https://mirror.example.org/channels/stable/latest.json",
                "mirror.example.org",
            ),
            (
                "https://user:secret@mirror.example.org:8443/latest.json?token=private#fragment",
                "mirror.example.org",
            ),
            (
                "https://mirror.example.org?token=private#fragment",
                "mirror.example.org",
            ),
            ("https://[2001:db8::1]:8443/latest.json", "[2001:db8::1]"),
        ] {
            assert_eq!(manifest_host_from_url(manifest_url).unwrap(), host);
        }
    }

    #[test]
    fn manifest_host_rejects_invalid_or_hostless_urls() {
        assert_eq!(
            manifest_host_from_url("not a URL").unwrap_err(),
            url::ParseError::RelativeUrlWithoutBase
        );
        for manifest_url in [
            "https://",
            "file:///latest.json",
            "mailto:updates@example.org",
        ] {
            assert_eq!(
                manifest_host_from_url(manifest_url).unwrap_err(),
                url::ParseError::EmptyHost
            );
        }
    }

    /// 未加载 Sparkle 时，两个开关仍然使用现有的应用设置。
    #[gpui::test]
    fn without_sparkle_the_platform_updater_still_commits_settings(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let (commands, _) = tokio::sync::mpsc::unbounded_channel();
            let state = cx.new(|_| {
                AppState::new(Sources::in_memory(
                    Config::ephemeral(),
                    &AssetResolver::new(),
                    commands,
                ))
            });
            AppState::set_global(state, cx);
            let settings = AppState::try_read(cx).unwrap().app_settings().clone();
            assert!(!settings.check_for_updates, "no check may run in this test");
            install(cx, &settings);

            let updater = shared(cx).unwrap();
            assert_eq!(
                updater.read(cx).is_driver_backed(),
                cfg!(target_os = "windows")
            );
            assert!(with_sparkle(&updater, cx, |_| ()).is_none());

            for enabled in [true, false] {
                set_auto_install_updates(enabled, cx);
                assert_eq!(
                    AppState::try_read(cx)
                        .unwrap()
                        .app_settings()
                        .auto_install_updates,
                    enabled
                );
            }
        });
    }

    /// A channel picked after launch is committed, but this launch's updater
    /// keeps the channel it started on.
    #[gpui::test]
    fn a_picked_channel_commits_and_applies_at_the_next_launch(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let (commands, _) = tokio::sync::mpsc::unbounded_channel();
            let state = cx.new(|_| {
                AppState::new(Sources::in_memory(
                    Config::ephemeral(),
                    &AssetResolver::new(),
                    commands,
                ))
            });
            AppState::set_global(state, cx);
            let settings = AppState::try_read(cx).unwrap().app_settings().clone();
            assert!(!settings.check_for_updates, "no check may run in this test");
            assert_eq!(settings.update_channel, None);
            let launched = followed_channel(None);
            assert_eq!(channel_in_use(cx), launched);
            install(cx, &settings);

            let picked = match launched {
                UpdateChannel::Stable => UpdateChannel::Beta,
                UpdateChannel::Beta => UpdateChannel::Stable,
            };
            AppState::apply(cx, |state| state.commit_update_channel(picked));
            let committed = AppState::try_read(cx).unwrap().app_settings().clone();
            assert_eq!(committed.update_channel, Some(picked));
            assert_eq!(
                followed_channel(Some(&committed)),
                if cfg!(target_os = "windows") {
                    UpdateChannel::Stable
                } else {
                    picked
                }
            );
            assert_eq!(channel_in_use(cx), launched);
            assert_eq!(
                crate::services::diagnostics::collect(cx).app.update_channel,
                Some(launched),
                "the report names the channel the updater uses, not the pending pick"
            );
        });
    }

    /// A save the config refuses keeps the configured value; that retained
    /// value is what `set_auto_install_updates` mirrors into Sparkle afterwards.
    #[gpui::test]
    fn a_refused_save_keeps_the_configured_auto_install(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let (commands, _) = tokio::sync::mpsc::unbounded_channel();
            let resolver = AssetResolver::new();
            let state = cx.new(|_| {
                AppState::new(Sources {
                    persistence: ConfigPersistence::ReadOnly("read-only".into()),
                    ..Sources::in_memory(Config::ephemeral(), &resolver, commands)
                })
            });
            AppState::set_global(state, cx);
            let settings = AppState::try_read(cx).unwrap().app_settings().clone();
            assert!(!settings.check_for_updates, "no check may run in this test");
            install(cx, &settings);

            let configured = settings.auto_install_updates;
            set_auto_install_updates(!configured, cx);
            assert_eq!(
                AppState::try_read(cx)
                    .unwrap()
                    .app_settings()
                    .auto_install_updates,
                configured
            );
        });
    }
}
