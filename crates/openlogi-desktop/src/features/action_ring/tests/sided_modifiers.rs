use super::*;

#[gpui::test]
fn ring_saves_modifier_pair_as_a_tap(cx: &mut TestAppContext) {
    use crate::features::binding_editor::shortcut::tests::install_mouse_with_config;
    use crate::state::tests::KNOWN_MOUSE_KEY;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(openlogi_core::paths::CONFIG_FILE);
    cx.update(gpui_kit::init);
    install_mouse_with_config(cx, &path);
    let (panel, cx) = cx.add_window_view(|_, cx| ActionRingPanel::new(cx));
    cx.simulate_resize(size(px(1200.), px(1000.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let pair = if cfg!(windows) {
        "RAlt+RShift"
    } else {
        "Alt+Shift"
    };
    let expected = Action::TapModifier(pair.parse().unwrap());
    for (text, action) in [
        ("Ctrl+K", Action::CustomShortcut("Ctrl+K".parse().unwrap())),
        (pair, expected.clone()),
        ("Alt+RAlt", expected),
        ("Alt", Action::TapModifier("Alt".parse().unwrap())),
    ] {
        cx.update(|window, cx| {
            let input = panel.read(cx).shortcut_input.clone().unwrap();
            input.update(cx, |input, cx| {
                input.replace_all(text.to_owned(), window, cx);
            });
            window.draw(cx).clear(cx);
        });
        let add = cx.debug_bounds("ring-add-shortcut").unwrap();
        cx.simulate_click(add.center(), gpui::Modifiers::default());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let layout = AppState::try_read(cx).unwrap().current_action_ring_layout();
            let entry = &layout.slots[&ActionRingSlot::Top];
            assert_eq!(entry.action(), &action, "{text}");
            assert_eq!(entry_caption(entry).as_ref(), action.label());
            let saved = Config::load_from_path(&path).unwrap();
            assert_eq!(saved.action_ring(KNOWN_MOUSE_KEY).default, layout);
        });
    }
}
