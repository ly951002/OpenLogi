//! 定制文案与上游目录分开，按同一套规则检查每种语言。
use super::{SUPPORTED, locale_entries};

#[test]
fn custom_locale_files_have_the_same_keys() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales/custom");
    let expected = locale_entries(include_str!("../../locales/custom/en.toml"));
    assert!(!expected.is_empty());
    for (code, _) in SUPPORTED {
        let text = std::fs::read_to_string(root.join(format!("{code}.toml"))).unwrap();
        assert_eq!(locale_entries(&text), expected, "{code}");
    }
}
