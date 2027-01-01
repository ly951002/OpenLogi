//! 鼠标按钮和操作环共用的快捷键输入规则。

use openlogi_core::binding::{Action, KeyCombo, KeyComboParseError};

/// 鼠标按钮可选择点按或按住，操作环只点按一次。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ShortcutMode {
    #[default]
    Tap,
    Hold,
}

impl ShortcutMode {
    /// 无普通键时，按一个或多个修饰键解析，保留各键的左右位置。
    pub(crate) fn parse(self, input: &str) -> Option<Action> {
        match input.parse::<KeyCombo>() {
            Ok(combo) => Some(match self {
                Self::Tap => Action::CustomShortcut(combo),
                Self::Hold => Action::HoldShortcut(combo),
            }),
            Err(KeyComboParseError::MissingKey) => {
                let mods = input.parse().ok()?;
                Some(match self {
                    Self::Tap => Action::TapModifier(mods),
                    Self::Hold => Action::HoldModifier(mods),
                })
            }
            Err(_) => None,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
