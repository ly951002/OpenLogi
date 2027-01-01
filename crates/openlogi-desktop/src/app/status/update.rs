//! 在主窗口内提示可用的定制更新。
use super::{App, Attention, Button, SharedString};
use gpui_kit::component::{Sizable as _, button::ButtonVariants as _};

pub(in crate::app) fn update_notice(cx: &App) -> Option<Attention> {
    use gpui_updater::UpdateStatus;
    if !cfg!(target_os = "windows") {
        return None;
    }
    let updater = crate::platform::updater::shared(cx)?;
    match updater.read(cx).status() {
        UpdateStatus::Available(v) => Some(Attention::Update(
            tr!("updates.update_version_available", version => v),
        )),
        UpdateStatus::Staged(v) => Some(Attention::Update(
            tr!("updates.update_version_ready", version => v),
        )),
        _ => None,
    }
}

pub(super) fn button(message: SharedString) -> Button {
    Button::new("open-update-settings")
        .ghost()
        .small()
        .label(message)
        .on_click(|_, _, cx| {
            crate::windows::settings::open_at(crate::windows::settings::SettingsPage::Updates, cx);
        })
}
