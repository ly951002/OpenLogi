use super::*;

#[gpui::test]
fn portable_download_opens_zip_without_installing(cx: &mut TestAppContext) {
    use crate::platform::updater::SharedUpdater;
    use gpui_updater::{Asset, DriverEvent, DriverEvents, Release, UpdateDriver, Version};

    const DOWNLOAD: &str = "https://github.com/ly951002/OpenLogi/releases/download/v0.9.1-custom/OpenLogi-0.9.1-custom-x64.zip";
    struct Portable;
    impl UpdateDriver for Portable {
        fn start(&mut self, events: DriverEvents) {
            events.emit(DriverEvent::Found(Release::new(
                Version::new(0, 9, 1),
                Asset::new("OpenLogi-0.9.1-custom-x64.zip", DOWNLOAD, 100),
            )));
        }
        fn check(&mut self) {
            panic!("不应再次检查");
        }
        fn install(&mut self) {
            panic!("禁止安装 MSI");
        }
        fn relaunch(&mut self) {
            panic!("禁止重启");
        }
    }
    let _locale = LOCALE_LOCK.lock().unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::ui::theme::register_builtin_themes(cx);
        let (commands, _) = tokio::sync::mpsc::unbounded_channel();
        let state = cx.new(|_| {
            AppState::new(Sources::in_memory(
                Config::ephemeral(),
                &AssetResolver::new(),
                commands,
            ))
        });
        AppState::set_global(state, cx);
        cx.set_global(Installation::Detected(InstallationSource::WindowsPortable));
        let updater = cx.new(|cx| Updater::with_driver(Portable, cx));
        cx.set_global(SharedUpdater(updater));
    });
    cx.run_until_parked();
    let handle = cx.open_window(gpui::size(px(920.), px(640.)), |window, cx| {
        let settings = cx.new(|cx| SettingsView::new(SettingsPage::Updates, window, cx));
        gpui_kit::component::Root::new(settings, window, cx)
    });
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    visual.update(|window, cx| window.draw(cx).clear(cx));
    let button = visual.debug_bounds("update-zip").unwrap();
    assert!(button.right() <= px(920.));
    visual.simulate_click(button.center(), Modifiers::default());
    assert_eq!(visual.opened_url().as_deref(), Some(DOWNLOAD));
}
