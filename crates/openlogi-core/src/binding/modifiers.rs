//! Keyboard modifiers: their bit layout and the names a binding spells them
//! with.
//!
//! [`Modifiers`] is the set a [`super::KeyCombo`] carries beside its key.
//! [`BareModifiers`] is a non-empty set held with no key at all, the payload
//! of `Action::HoldModifier`.

use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

bitflags::bitflags! {
    /// A set of keyboard modifiers, possibly empty.
    ///
    /// 原有五位保持不变，高字节表示指定了左右位置的修饰键。
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Modifiers: u16 {
        /// Command, the cross-platform primary modifier: Command on macOS,
        /// Control on Linux and Windows.
        const COMMAND = 1 << 0;
        /// Shift.
        const SHIFT = 1 << 1;
        /// Control.
        const CONTROL = 1 << 2;
        /// Option on macOS, Alt elsewhere.
        const OPTION = 1 << 3;
        /// The logo key, written `Super`, `Win`, or `Meta`: Command on macOS,
        /// the Windows key, `KEY_LEFTMETA` on Linux. Unlike
        /// [`Self::COMMAND`], it never becomes Control.
        const SUPER = 1 << 4;
        /// 左 Ctrl。
        const LEFT_CONTROL = 1 << 8;
        /// 右 Ctrl。
        const RIGHT_CONTROL = 1 << 9;
        /// 左 Alt。
        const LEFT_ALT = 1 << 10;
        /// 右 Alt。
        const RIGHT_ALT = 1 << 11;
        /// 左 Shift。
        const LEFT_SHIFT = 1 << 12;
        /// 右 Shift。
        const RIGHT_SHIFT = 1 << 13;
    }
}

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

    // 同一份名称表决定解析、显示和保存顺序。
    const LABELS: [(Self, &'static str); 11] = [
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

    pub(super) fn checked(self) -> Result<Self, ModifierSelectionError> {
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

    pub(super) fn add_token(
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

    /// The modifier a binding token names, ignoring case, or `None` for any
    /// other token.
    pub(super) fn from_token(token: &str) -> Option<Self> {
        match token.to_ascii_lowercase().as_str() {
            "command" => Some(Self::COMMAND),
            "win" | "meta" => Some(Self::SUPER),
            "control" => Some(Self::CONTROL),
            "option" => Some(Self::OPTION),
            _ => Self::LABELS
                .into_iter()
                .find_map(|(flag, name)| name.eq_ignore_ascii_case(token).then_some(flag)),
        }
    }

    /// Canonical user-facing label, or `None` for the empty set.
    #[must_use]
    pub fn rendered_label(self) -> Option<String> {
        let parts: Vec<_> = Self::LABELS
            .into_iter()
            .filter_map(|(flag, name)| self.contains(flag).then_some(name))
            .collect();
        (!parts.is_empty()).then(|| parts.join("+"))
    }
}

/// One or more modifiers held with no ordinary key: the payload of
/// `Action::HoldModifier`.
///
/// 必须至少包含一个修饰键。配置使用规范名称，进程间传递已校验的 [`Modifiers`] 位集合。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BareModifiers(Modifiers);

/// Why a bare-modifier binding could not be parsed.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum BareModifiersParseError {
    /// The string was blank.
    #[error("modifier binding must not be empty")]
    Empty,
    /// The token is not a supported modifier name.
    #[error("unsupported modifier token: {0}")]
    UnknownToken(String),
    /// Serialized bits contain an unknown flag.
    #[error("unsupported modifier bits: {0:#04x}")]
    InvalidBits(u16),
    /// 修饰键的位置无效。
    #[error(transparent)]
    Selection(#[from] ModifierSelectionError),
    /// The serialized set is empty.
    #[error("modifier binding must contain at least one modifier")]
    NoModifiers,
}

impl BareModifiers {
    /// The held modifiers, never empty.
    #[must_use]
    pub const fn modifiers(self) -> Modifiers {
        self.0
    }

    /// Canonical user-facing label.
    #[must_use]
    pub fn rendered_label(self) -> String {
        self.0.rendered_label().unwrap_or_default()
    }
}

#[derive(Serialize, Deserialize)]
struct BareModifiersWire(u16);

impl TryFrom<BareModifiersWire> for BareModifiers {
    type Error = BareModifiersParseError;

    fn try_from(value: BareModifiersWire) -> Result<Self, Self::Error> {
        let modifiers =
            Modifiers::from_bits(value.0).ok_or(BareModifiersParseError::InvalidBits(value.0))?;
        if modifiers.is_empty() {
            return Err(BareModifiersParseError::NoModifiers);
        }
        Ok(Self(modifiers.checked()?))
    }
}

impl Serialize for BareModifiers {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            serializer.serialize_str(&self.rendered_label())
        } else {
            BareModifiersWire(self.0.bits()).serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for BareModifiers {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            String::deserialize(deserializer)?
                .parse()
                .map_err(de::Error::custom)
        } else {
            Self::try_from(BareModifiersWire::deserialize(deserializer)?).map_err(de::Error::custom)
        }
    }
}

impl FromStr for BareModifiers {
    type Err = BareModifiersParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.is_empty() {
            return Err(BareModifiersParseError::Empty);
        }

        let mut modifiers = Modifiers::empty();
        for raw in input.split('+') {
            let token = raw.trim();
            let Some(modifier) = Modifiers::from_token(token) else {
                return Err(BareModifiersParseError::UnknownToken(token.to_string()));
            };
            modifiers.add_token(modifier, token)?;
        }

        Ok(Self(modifiers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn tokens_name_their_modifier_in_any_case() {
        assert_eq!(Modifiers::from_token("CMD"), Some(Modifiers::COMMAND));
        assert_eq!(Modifiers::from_token("win"), Some(Modifiers::SUPER));
        assert_eq!(Modifiers::from_token("Option"), Some(Modifiers::OPTION));
        assert_eq!(Modifiers::from_token("A"), None);
    }

    #[test]
    fn label_follows_canonical_order_and_is_none_when_empty() {
        let set = Modifiers::SHIFT | Modifiers::CONTROL | Modifiers::SUPER;
        assert_eq!(set.rendered_label().as_deref(), Some("Super+Ctrl+Shift"));
        assert_eq!(Modifiers::empty().rendered_label(), None);
    }

    #[test]
    fn bare_modifiers_parse_one_or_more_in_canonical_order() {
        let ctrl = "Ctrl".parse::<BareModifiers>().expect("Ctrl is valid");
        assert_eq!(ctrl.modifiers(), Modifiers::CONTROL);
        assert_eq!(ctrl.rendered_label(), "Ctrl");

        let combined = "Shift+Ctrl+Alt"
            .parse::<BareModifiers>()
            .expect("multi-modifier is valid");
        assert_eq!(combined.rendered_label(), "Ctrl+Alt+Shift");

        let logo = "Win+Ctrl".parse::<BareModifiers>().expect("Super is valid");
        assert_eq!(logo.modifiers(), Modifiers::SUPER | Modifiers::CONTROL);
        assert_eq!(logo.rendered_label(), "Super+Ctrl");
    }

    #[test]
    fn bare_modifiers_reject_empty_ordinary_keys_and_unknown_tokens() {
        assert_eq!(
            "".parse::<BareModifiers>(),
            Err(BareModifiersParseError::Empty)
        );
        assert!(matches!(
            "Ctrl+A".parse::<BareModifiers>(),
            Err(BareModifiersParseError::UnknownToken(t)) if t == "A"
        ));
        assert!(matches!(
            "Ctrl+Hyper".parse::<BareModifiers>(),
            Err(BareModifiersParseError::UnknownToken(t)) if t == "Hyper"
        ));
    }

    #[test]
    fn bare_modifiers_wire_rejects_unknown_bits_and_zero() {
        assert_eq!(
            BareModifiers::try_from(BareModifiersWire(128)),
            Err(BareModifiersParseError::InvalidBits(128))
        );
        assert_eq!(
            BareModifiers::try_from(BareModifiersWire(0)),
            Err(BareModifiersParseError::NoModifiers)
        );
    }

    #[test]
    fn bare_modifiers_toml_uses_the_canonical_text_label() {
        #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
        struct Wrapper {
            hold: BareModifiers,
        }
        let hold = "Ctrl+Shift".parse::<BareModifiers>().expect("valid");
        let wrapper = Wrapper { hold };
        let encoded = toml::to_string(&wrapper).expect("serialization");
        assert_eq!(encoded, "hold = \"Ctrl+Shift\"\n");
        assert_eq!(toml::from_str::<Wrapper>(&encoded), Ok(wrapper));
    }
}
