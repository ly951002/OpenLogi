//! 定制更新页的版本标识、安装开关和便携版下载按钮。

use super::{App, Installation, InstallationSource};

pub(super) const BUILD: &str = if cfg!(target_os = "windows") {
    concat!("OpenLogi Custom ", env!("CARGO_PKG_VERSION"))
} else {
    concat!("OpenLogi ", env!("CARGO_PKG_VERSION"))
};
pub(super) const SOURCE: &str = if cfg!(target_os = "windows") {
    "ly951002/OpenLogi"
} else {
    "GitHub Releases"
};

pub(super) fn allow_install(cx: &App) -> bool {
    !cfg!(target_os = "windows")
        || matches!(
            cx.try_global::<Installation>(),
            Some(Installation::Detected(InstallationSource::WindowsMsi))
        )
}

#[cfg(target_os = "windows")]
pub(super) fn download_zip(url: &str) -> super::Button {
    use super::Button;
    use gpui::InteractiveElement as _;
    let url = url.to_owned();
    Button::new("update-zip")
        .outline()
        .label(tr!("updates.download_zip"))
        .debug_selector(|| "update-zip".into())
        .on_click(move |_, _, cx| cx.open_url(&url))
}
