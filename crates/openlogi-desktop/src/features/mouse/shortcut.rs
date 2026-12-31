//! 录制和手动输入使用同一套配置解析规则。没有普通键时按修饰键处理。

use openlogi_core::binding::{Action, KeyCombo, KeyComboParseError, ModifierSelectionError};

use super::inspector::{Release, ShortcutError, ShortcutMode};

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
        match input.parse::<KeyCombo>() {
            Ok(combo) => Ok(match self {
                Self::Tap => Action::CustomShortcut(combo),
                Self::Hold => Action::HoldShortcut(combo),
            }),
            Err(KeyComboParseError::MissingKey) if release == Release::Delivered => {
                let mods = input.parse().map_err(|_| ShortcutError::Unrecognized)?;
                Ok(match self {
                    Self::Tap => Action::TapModifier(mods),
                    Self::Hold => Action::HoldModifier(mods),
                })
            }
            _ => Err(ShortcutError::Unrecognized),
        }
    }
}

pub(super) fn invalid_part(input: &str) -> Option<String> {
    match input.parse::<KeyCombo>().err()? {
        KeyComboParseError::UnknownToken(token)
        | KeyComboParseError::Selection(
            ModifierSelectionError::Conflict(token) | ModifierSelectionError::Unsupported(token),
        ) => Some(token),
        _ => None,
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
