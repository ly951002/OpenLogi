//! 录制和手动输入使用同一套配置解析规则。没有普通键时按修饰键处理。

use openlogi_core::binding::{Action, KeyCombo, KeyComboParseError, ModifierSelectionError};

use super::inspector::{ActionPickerContext, Release, ShortcutError, ShortcutMode};
use gpui::{InteractiveElement as _, div};

impl ShortcutMode {
    pub(super) fn saved(action: &Action) -> Option<(Self, String)> {
        match action {
            Action::CustomShortcut(combo) => Some((Self::Tap, combo.rendered_label())),
            Action::HoldShortcut(combo) => Some((Self::Hold, combo.rendered_label())),
            Action::TapModifier(bare) => Some((Self::Tap, bare.rendered_label())),
            Action::HoldModifier(bare) => Some((Self::Hold, bare.rendered_label())),
            _ => None,
        }
    }

    pub(super) fn action(self, input: &str, release: Release) -> Result<Action, ShortcutError> {
        self.parse(input)
            .filter(|action| {
                release == Release::Delivered
                    || !matches!(action, Action::TapModifier(_) | Action::HoldModifier(_))
            })
            .ok_or(ShortcutError::Unrecognized)
    }
}

fn invalid_part(input: &str) -> Option<String> {
    match input.parse::<KeyCombo>().err()? {
        KeyComboParseError::UnknownToken(token)
        | KeyComboParseError::Selection(
            ModifierSelectionError::Conflict(token) | ModifierSelectionError::Unsupported(token),
        ) => Some(token),
        _ => None,
    }
}

pub(super) fn record_area(picker: &ActionPickerContext<'_>) -> gpui::Div {
    let view = picker.view;
    let recording = picker.shortcut_recording;
    div()
        .track_focus(picker.shortcut_record_focus)
        .on_modifiers_changed({
            let view = view.clone();
            move |event, window, cx| {
                if recording {
                    view.update(cx, |view, cx| {
                        view.record_modifiers(event.modifiers, window, cx);
                    });
                }
            }
        })
}

pub(super) fn shortcut_error(error: ShortcutError, input: &str) -> gpui::SharedString {
    match error {
        ShortcutError::Unrecognized => {
            let message = tr!("actions.invalid_shortcut");
            match invalid_part(input) {
                Some(part) if !part.trim().is_empty() => format!("{part}  {message}").into(),
                _ => message,
            }
        }
        ShortcutError::ShiftedSymbol => tr!("actions.shifted_symbol_unrecordable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_input_follows_selected_mode() {
        let key = if cfg!(windows) { "RAlt" } else { "Alt" };
        let mods = key.parse().unwrap();
        for (mode, action) in [
            (ShortcutMode::Tap, Action::TapModifier(mods)),
            (ShortcutMode::Hold, Action::HoldModifier(mods)),
        ] {
            assert_eq!(mode.action(key, Release::Delivered), Ok(action.clone()));
            assert_eq!(ShortcutMode::saved(&action), Some((mode, key.to_owned())));
            assert_eq!(
                mode.action(key, Release::None),
                Err(ShortcutError::Unrecognized)
            );
            for bad in ["", "Ctrl+BadKey", "Alt+RAlt", "Ctrl++"] {
                assert_eq!(
                    mode.action(bad, Release::Delivered),
                    Err(ShortcutError::Unrecognized)
                );
            }
        }
    }

    #[test]
    fn invalid_part_identifies_bad_keys_and_conflicts() {
        assert_eq!(invalid_part("Ctrl+BadKey").as_deref(), Some("BadKey"));
        assert_eq!(invalid_part("Alt+RAlt").as_deref(), Some("Alt+RAlt"));
    }
}
