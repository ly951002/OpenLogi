//! 修饰键的位置选择、名称和冲突检查。

use super::{Error, Modifiers};

/// 默认沿用系统后端原有的选择规则，也可指定左右位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierSide {
    /// 未指定位置。
    Default,
    /// 仅左键。
    Left,
    /// 仅右键。
    Right,
}

/// 可以独立选择左右位置的修饰键。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierKey {
    /// Ctrl 键。
    Control,
    /// Alt 键。
    Alt,
    /// Shift 键。
    Shift,
}

impl ModifierKey {
    /// 编辑器显示和配置检查使用相同的顺序。
    pub const ALL: [Self; 3] = [Self::Control, Self::Alt, Self::Shift];

    const fn group(self) -> [Modifiers; 3] {
        match self {
            Self::Control => Modifiers::CTRL_KEYS,
            Self::Alt => Modifiers::ALT_KEYS,
            Self::Shift => Modifiers::SHIFT_KEYS,
        }
    }
}

/// 无法按要求选择修饰键的原因。
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ModifierSelectionError {
    /// 同时指定了多个位置或重复指定同一侧。
    #[error("conflicting modifier selection: {0}")]
    Conflict(String),
    /// 进程间传递的顺序与修饰键集合不一致。
    #[error("invalid modifier order")]
    InvalidOrder,
    /// 当前平台不能输出指定侧的修饰键。
    #[error("sided modifiers require Windows: {0}")]
    Unsupported(String),
}

impl Modifiers {
    const CTRL_KEYS: [Self; 3] = [Self::CONTROL, Self::LEFT_CONTROL, Self::RIGHT_CONTROL];
    const ALT_KEYS: [Self; 3] = [Self::OPTION, Self::LEFT_ALT, Self::RIGHT_ALT];
    const SHIFT_KEYS: [Self; 3] = [Self::SHIFT, Self::LEFT_SHIFT, Self::RIGHT_SHIFT];
    /// 查询修饰键的位置，未启用时返回 `None`。
    #[must_use]
    pub const fn side(self, key: ModifierKey) -> Option<ModifierSide> {
        let [default, left, right] = key.group();
        if self.contains(left) {
            Some(ModifierSide::Left)
        } else if self.contains(right) {
            Some(ModifierSide::Right)
        } else if self.contains(default) {
            Some(ModifierSide::Default)
        } else {
            None
        }
    }

    /// Ctrl 的位置，未使用时返回 `None`。不含平台相关的 Cmd 映射。
    #[must_use]
    pub const fn control_side(self) -> Option<ModifierSide> {
        self.side(ModifierKey::Control)
    }

    /// Alt 的位置，未使用时返回 `None`。
    #[must_use]
    pub const fn alt_side(self) -> Option<ModifierSide> {
        self.side(ModifierKey::Alt)
    }

    /// Shift 的位置，未使用时返回 `None`。
    #[must_use]
    pub const fn shift_side(self) -> Option<ModifierSide> {
        self.side(ModifierKey::Shift)
    }

    /// 替换一个修饰键的位置，传入 `None` 则移除该键。其他修饰键保持不变。
    ///
    /// # Errors
    /// 指定的位置与已有配置冲突或当前平台不支持时返回错误。
    pub fn with_side(
        self,
        key: ModifierKey,
        side: Option<ModifierSide>,
    ) -> Result<Self, ModifierSelectionError> {
        let [default, left, right] = key.group();
        let chosen = match side {
            None => Self::empty(),
            Some(ModifierSide::Default) => default,
            Some(ModifierSide::Left) => left,
            Some(ModifierSide::Right) => right,
        };
        (self.difference(default | left | right) | chosen).checked()
    }

    // 同时收到多个新修饰键时，沿用名称表的顺序。
    pub(super) const LABELS: [(Self, &'static str); 11] = [
        (Self::COMMAND, "Cmd"),
        (Self::SUPER, "Super"),
        (Self::CONTROL, "Ctrl"),
        (Self::LEFT_CONTROL, "LCtrl"),
        (Self::RIGHT_CONTROL, "RCtrl"),
        (Self::OPTION, "Alt"),
        (Self::LEFT_ALT, "LAlt"),
        (Self::RIGHT_ALT, "RAlt"),
        (Self::SHIFT, "Shift"),
        (Self::LEFT_SHIFT, "LShift"),
        (Self::RIGHT_SHIFT, "RShift"),
    ];

    pub(in crate::binding) fn checked(self) -> Result<Self, ModifierSelectionError> {
        for [default, left, right] in ModifierKey::ALL.map(ModifierKey::group) {
            if !self.intersects(left | right) {
                continue;
            }
            if !cfg!(target_os = "windows") {
                return Err(ModifierSelectionError::Unsupported(
                    self.rendered_label().unwrap_or_default(),
                ));
            }
            // Windows 将 Cmd 映射为默认 Ctrl，保留原有 Cmd+Ctrl 写法。
            if self.contains(default)
                || self.contains(left | right)
                || (default == Self::CONTROL && self.contains(Self::COMMAND))
            {
                return Err(ModifierSelectionError::Conflict(
                    self.rendered_label().unwrap_or_default(),
                ));
            }
        }
        Ok(self)
    }

    pub(in crate::binding) fn add_token(
        &mut self,
        modifier: Self,
        token: &str,
    ) -> Result<(), ModifierSelectionError> {
        if self.contains(modifier)
            && ModifierKey::ALL.into_iter().any(|key| {
                matches!(
                    modifier.side(key),
                    Some(ModifierSide::Left | ModifierSide::Right)
                )
            })
        {
            return Err(ModifierSelectionError::Conflict(token.to_owned()));
        }
        *self = (*self | modifier).checked()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::BareModifiers;
    use crate::binding::KeyCombo;

    #[test]
    #[cfg(target_os = "windows")]
    fn sided_modifiers_preserve_labels_and_reject_conflicts() {
        for label in ["LAlt", "RAlt", "LCtrl", "RCtrl", "LShift", "RShift"] {
            let bare = label.to_lowercase().parse::<BareModifiers>().unwrap();
            assert_eq!(bare.rendered_label(), label);
            let chord = format!("{label}+F12").parse::<KeyCombo>().unwrap();
            assert_eq!(chord.modifiers(), bare.modifiers());
            assert_eq!(chord.rendered_label(), format!("{label}+F12"));
            assert_eq!(chord.has_option(), label.ends_with("Alt"));
            assert_eq!(chord.has_control(), label.ends_with("Ctrl"));
            assert_eq!(chord.has_shift(), label.ends_with("Shift"));
        }
        for bad in [
            "Alt+RAlt",
            "Option+LAlt",
            "Ctrl+RCtrl",
            "Shift+RShift",
            "LAlt+RAlt",
            "LCtrl+RCtrl",
            "LShift+RShift",
            "RAlt+RAlt",
            "Cmd+RCtrl",
            "XAlt",
        ] {
            bad.parse::<BareModifiers>().expect_err(bad);
            format!("{bad}+A").parse::<KeyCombo>().expect_err(bad);
        }
        "RAlt".parse::<KeyCombo>().expect_err("组合键需要普通按键");
        assert_eq!(
            "control+Ctrl+Option"
                .parse::<BareModifiers>()
                .unwrap()
                .rendered_label(),
            "Ctrl+Alt"
        );
    }

    #[test]
    #[cfg(not(target_os = "windows"))]
    fn sided_modifiers_require_windows() {
        assert!(
            "RAlt"
                .parse::<BareModifiers>()
                .unwrap_err()
                .to_string()
                .contains("Windows")
        );
        assert!(
            "LCtrl+Space"
                .parse::<KeyCombo>()
                .unwrap_err()
                .to_string()
                .contains("Windows")
        );
    }
}
