use super::*;

fn replace_shortcut(view: &Entity<MouseModelView>, cx: &mut VisualTestContext, value: &str) {
    cx.update(|window, cx| {
        view.read(cx)
            .custom_shortcut_input
            .clone()
            .update(cx, |input, cx| {
                input.replace_all(value.to_owned(), window, cx);
            });
        window.draw(cx).clear(cx);
    });
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn mouse_sided_modifiers_save_reopen_and_clear(cx: &mut TestAppContext) {
    let (view, cx) = wheel_hold_view(cx, false, Config::ephemeral(), ButtonId::Forward);
    let text = |cx: &mut VisualTestContext| {
        view.read_with(cx, |v, cx| {
            v.custom_shortcut_input.read(cx).value().to_string()
        })
    };
    click_picker_control(cx, "inspector-current-action");
    for removed in [
        "inspector-action-shortcut-modifiers",
        "inspector-action-Alt-right",
    ] {
        assert!(cx.debug_bounds(removed).is_none());
    }
    click_picker_control(cx, "inspector-action-custom-shortcut-input");
    cx.simulate_input("RAlt");
    click_picker_control(cx, "inspector-action-custom-shortcut-add");
    let right = "RAlt".parse().unwrap();
    assert_forward_binding(cx, &Action::TapModifier(right));
    click_picker_control(cx, "inspector-current-action");
    assert_eq!(text(cx), "RAlt");
    click_picker_control(cx, "inspector-action-shortcut-hold");
    click_picker_control(cx, "inspector-action-custom-shortcut-add");
    assert_forward_binding(cx, &Action::HoldModifier(right));
    click_picker_control(cx, "inspector-current-action");
    assert_eq!(text(cx), "RAlt");
    assert!(
        cx.debug_bounds("inspector-action-custom-shortcut-record")
            .is_some()
    );
    for bad in ["", "Alt+RAlt", "LCtrl+BadKey"] {
        replace_shortcut(&view, cx, bad);
        click_picker_control(cx, "inspector-action-custom-shortcut-add");
        assert!(
            cx.debug_bounds("inspector-action-custom-shortcut-error")
                .is_some()
        );
        assert_forward_binding(cx, &Action::HoldModifier(right));
    }
    for (label, expected) in [
        (
            "LCtrl+Alt+RShift",
            Action::HoldModifier("LCtrl+Alt+RShift".parse().unwrap()),
        ),
        (
            "RCtrl+LAlt+F12",
            Action::HoldShortcut("RCtrl+LAlt+F12".parse().unwrap()),
        ),
    ] {
        replace_shortcut(&view, cx, label);
        assert!(
            cx.debug_bounds("inspector-action-custom-shortcut-error")
                .is_none()
        );
        click_picker_control(cx, "inspector-action-custom-shortcut-add");
        assert_forward_binding(cx, &expected);
        click_picker_control(cx, "inspector-current-action");
        assert_eq!(text(cx), label);
    }
    drop(view);
    cx.update(|window, _| window.remove_window());
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn mouse_saves_modifier_pair_for_tap_and_hold(cx: &mut TestAppContext) {
    use crate::features::binding_editor::shortcut::tests::install_mouse_with_config;
    use crate::state::tests::KNOWN_MOUSE_KEY;
    use openlogi_core::binding::Binding;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(openlogi_core::paths::CONFIG_FILE);
    cx.update(gpui_kit::init);
    install_mouse_with_config(cx, &path);
    let (view, cx) = cx.add_window_view(MouseModelView::new);
    cx.simulate_resize(size(px(1200.), px(1000.)));
    view.update(cx, |view, _| {
        view.select(MouseControlId::Button(ButtonId::Forward));
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let pair = "RAlt+RShift".parse().unwrap();
    click_picker_control(cx, "inspector-current-action");
    click_picker_control(cx, "inspector-action-custom-shortcut-input");
    cx.simulate_input("RAlt+RShift");
    for action in [Action::TapModifier(pair), Action::HoldModifier(pair)] {
        if matches!(action, Action::HoldModifier(_)) {
            click_picker_control(cx, "inspector-action-shortcut-hold");
        }
        click_picker_control(cx, "inspector-action-custom-shortcut-add");
        assert_forward_binding(cx, &action);
        let saved = Config::load_from_path(&path).unwrap();
        assert_eq!(
            saved.stored_bindings(KNOWN_MOUSE_KEY)[&ButtonId::Forward],
            Binding::Single(action)
        );
        click_picker_control(cx, "inspector-current-action");
        view.read_with(cx, |view, cx| {
            assert_eq!(view.custom_shortcut_input.read(cx).value(), "RAlt+RShift");
        });
    }
    drop(view);
    cx.update(|window, _| window.remove_window());
}

#[gpui::test]
fn mouse_records_modifiers_on_release_and_replaces_old_chord(cx: &mut TestAppContext) {
    let (view, cx) = wheel_hold_view(cx, false, Config::ephemeral(), ButtonId::Forward);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click_picker_control(cx, "inspector-current-action");
    replace_shortcut(
        &view,
        cx,
        if cfg!(windows) {
            "LCtrl+RAlt+F12"
        } else {
            "Ctrl+Alt+F12"
        },
    );
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    let both = Modifiers {
        control: true,
        ..alt
    };
    let none = Modifiers::default();
    for (sequence, label) in [
        (vec![alt, none], "Alt"),
        (vec![alt, both, alt, none], "Ctrl+Alt"),
    ] {
        click_picker_control(cx, "inspector-action-custom-shortcut-record");
        for mods in sequence {
            cx.simulate_modifiers_change(mods);
            cx.update(|window, cx| window.draw(cx).clear(cx));
            view.read_with(cx, |view, _| {
                assert_eq!(view.mode.is_recording(), mods.modified());
            });
        }
        view.read_with(cx, |view, cx| {
            assert_eq!(view.custom_shortcut_input.read(cx).value(), label);
        });
    }
    click_picker_control(cx, "inspector-action-custom-shortcut-record");
    cx.simulate_modifiers_change(alt);
    cx.simulate_keystrokes("alt-f12");
    cx.simulate_modifiers_change(none);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    click_picker_control(cx, "inspector-action-custom-shortcut-add");
    assert_forward_binding(cx, &Action::CustomShortcut("Alt+F12".parse().unwrap()));
    drop(view);
    cx.update(|window, _| window.remove_window());
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn mouse_sided_modifiers_follow_the_selected_profile(cx: &mut TestAppContext) {
    let (view, cx) = wheel_hold_view(cx, false, Config::ephemeral(), ButtonId::Forward);
    let edit = |cx: &mut VisualTestContext, app: Option<&str>| {
        cx.update(|_, cx| {
            AppState::apply(cx, |state| state.set_editing_app(app.map(str::to_owned)));
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        view.read_with(cx, |view, _| assert!(!picker_open(view)));
        click_picker_control(cx, "inspector-current-action");
        view.read_with(cx, |view, cx| {
            view.custom_shortcut_input.read(cx).value().to_string()
        })
    };
    click_picker_control(cx, "inspector-current-action");
    replace_shortcut(&view, cx, "RAlt");
    click_picker_control(cx, "inspector-action-custom-shortcut-add");
    assert_eq!(edit(cx, Some("exe:editor.exe")), "RAlt");
    replace_shortcut(&view, cx, "LAlt");
    click_picker_control(cx, "inspector-action-custom-shortcut-add");
    click_picker_control(cx, "inspector-current-action");
    replace_shortcut(&view, cx, "Ctrl");
    assert_eq!(edit(cx, None), "RAlt");
    assert_eq!(edit(cx, Some("exe:editor.exe")), "LAlt");
    drop(view);
    cx.update(|window, _| window.remove_window());
}
