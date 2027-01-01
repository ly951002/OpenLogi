use super::*;

#[test]
fn sided_modifiers_roundtrip_with_app_overrides() {
    let text = format!(
        r#"
schema_version = {SCHEMA_VERSION}
[devices."unit:1".bindings]
Back = {{ HoldModifier = "RAlt" }}
Forward = {{ CustomShortcut = "LCtrl+RAlt+F12" }}
GestureButton = {{ HoldShortcut = "RShift+Space" }}
[devices."unit:1".per_app_bindings."exe:editor.exe"]
Back = {{ HoldModifier = "LAlt" }}
"#
    );
    let cfg = write_and_read(&toml::from_str::<Config>(&text).unwrap());
    let global = cfg.effective_bindings("unit:1", None);
    let app = cfg.effective_bindings("unit:1", Some("exe:editor.exe"));
    assert_eq!(
        global[&ButtonId::Back],
        Binding::Single(Action::HoldModifier("RAlt".parse().unwrap()))
    );
    assert_eq!(
        app[&ButtonId::Back],
        Binding::Single(Action::HoldModifier("LAlt".parse().unwrap()))
    );
    assert_eq!(
        app[&ButtonId::Forward],
        Binding::Single(Action::CustomShortcut("LCtrl+RAlt+F12".parse().unwrap()))
    );
    assert_eq!(
        app[&ButtonId::GestureButton],
        Binding::Single(Action::HoldShortcut("RShift+Space".parse().unwrap()))
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, &text).unwrap();
    let (loaded, file) = ConfigFile::load_from_path(&path).unwrap();
    for bad in ["Alt+RAlt", "unknown"] {
        fs::write(&path, text.replacen("RAlt", bad, 1)).unwrap();
        let Err(err) = file.reload() else {
            panic!("不应接受 {bad}")
        };
        let message = err.to_string();
        assert!(
            message.contains("Back") && message.contains(bad),
            "{message}"
        );
        assert_eq!(loaded.effective_bindings("unit:1", None), global);
    }
}
