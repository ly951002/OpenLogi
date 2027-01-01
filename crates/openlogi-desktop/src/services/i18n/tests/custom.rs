//! 使用应用实际加载的语言目录，核对定制文案和上游文案能否同时读取。
#[test]
fn custom_locale_resolves_alongside_upstream() {
    assert_eq!(
        rust_i18n::t!("custom.shortcut_tap", locale = "zh-CN"),
        "单击"
    );
    assert_eq!(
        rust_i18n::t!("custom.shortcut_hold", locale = "zh-CN"),
        "长按"
    );
    assert_eq!(
        rust_i18n::t!("custom.download_zip", locale = "zh-CN"),
        "下载 ZIP"
    );
    assert_eq!(
        rust_i18n::t!("custom.invalid_shortcut", locale = "zh-CN"),
        "请检查按键名称，每种修饰键只能选一个位置。"
    );
    assert_eq!(
        rust_i18n::t!("actions.shortcut_hold", locale = "zh-CN"),
        "按住"
    );
    assert_eq!(
        rust_i18n::t!("custom.download_zip", locale = "de"),
        "ZIP herunterladen"
    );
}
