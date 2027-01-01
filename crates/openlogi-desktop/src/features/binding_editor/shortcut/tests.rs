/// 使用测试目录中的配置文件，验证界面修改在重新读取后仍然有效。
pub(crate) fn install_mouse_with_config(cx: &mut gpui::TestAppContext, path: &std::path::Path) {
    use crate::services::assets::AssetResolver;
    use crate::state::{AppState, ConfigPersistence, Sources, tests::direct_inventory};
    use gpui::AppContext as _;
    let (config, file) = openlogi_core::config::ConfigFile::load_from_path(path).unwrap();
    cx.update(|cx| {
        let resolver = AssetResolver::new();
        let (commands, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let state = cx.new(|_| {
            AppState::new(Sources {
                inventories: &[direct_inventory([0xa3, 0x93, 0xca, 0xe0])],
                persistence: ConfigPersistence::UserFile(file),
                ..Sources::in_memory(config, &resolver, commands)
            })
        });
        AppState::set_global(state, cx);
    });
}
