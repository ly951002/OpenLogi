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

mod sided;
pub use sided::{ModifierKey, ModifierSelectionError, ModifierSide};

impl Modifiers {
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

/// 按首次按下的顺序保存 Cmd、Super、Ctrl、Alt 和 Shift。左右位置互斥。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModifierSequence {
    flags: Modifiers,
    order: [Modifiers; 5],
}

impl Default for ModifierSequence {
    fn default() -> Self {
        Self {
            flags: Modifiers::empty(),
            order: [Modifiers::empty(); 5],
        }
    }
}

impl ModifierSequence {
    /// 保留仍按住的键，新增的键排在最后。
    ///
    /// # Errors
    /// 拒绝冲突或当前平台不支持的位置。
    pub fn updated(&self, pressed: Modifiers) -> Result<Self, ModifierSelectionError> {
        pressed.checked()?;
        let mut result = Self::default();
        for &key in self.keys() {
            if pressed.contains(key) {
                result.push(key);
            }
        }
        for (key, _) in Modifiers::LABELS {
            if pressed.contains(key) && !self.flags.contains(key) {
                result.push(key);
            }
        }
        Ok(result)
    }

    /// 按下顺序，每项只包含一个修饰键。
    #[must_use]
    pub fn keys(&self) -> &[Modifiers] {
        &self.order[..self.flags.bits().count_ones() as usize]
    }

    /// 不区分先后顺序的修饰键集合。
    #[must_use]
    pub const fn flags(self) -> Modifiers {
        self.flags
    }

    fn push(&mut self, key: Modifiers) {
        self.order[self.keys().len()] = key;
        self.flags.insert(key);
    }

    pub(super) fn add_token(
        &mut self,
        key: Modifiers,
        token: &str,
    ) -> Result<(), ModifierSelectionError> {
        let mut flags = self.flags;
        flags.add_token(key, token)?;
        if flags != self.flags {
            self.push(key);
        }
        Ok(())
    }

    /// 按录制或手输顺序显示规范键名。
    #[must_use]
    pub fn rendered_label(&self) -> Option<String> {
        let names: Vec<_> = self
            .keys()
            .iter()
            .filter_map(|key| {
                Modifiers::LABELS
                    .iter()
                    .find_map(|(flag, name)| (key == flag).then_some(*name))
            })
            .collect();
        (!names.is_empty()).then(|| names.join("+"))
    }

    pub(super) fn wire_order(&self) -> Vec<u16> {
        self.keys().iter().map(Modifiers::bits).collect()
    }

    pub(super) fn from_wire(
        flags: Modifiers,
        order: &[u16],
    ) -> Result<Self, ModifierSelectionError> {
        let mut remaining = flags.checked()?;
        let mut result = Self::default();
        for &bits in order {
            let key = Modifiers::from_bits_retain(bits);
            if !bits.is_power_of_two() || !remaining.contains(key) {
                return Err(ModifierSelectionError::InvalidOrder);
            }
            result.push(key);
            remaining.remove(key);
        }
        if !remaining.is_empty() {
            return Err(ModifierSelectionError::InvalidOrder);
        }
        Ok(result)
    }
}

/// 至少包含一个修饰键，不含普通按键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BareModifiers(ModifierSequence);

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
        self.0.flags()
    }

    /// 按下顺序，包含左右位置。
    #[must_use]
    pub const fn sequence(self) -> ModifierSequence {
        self.0
    }

    /// Canonical user-facing label.
    #[must_use]
    pub fn rendered_label(self) -> String {
        self.0.rendered_label().unwrap_or_default()
    }
}

#[derive(Serialize, Deserialize)]
struct BareModifiersWire(u16, Vec<u16>);

impl TryFrom<BareModifiersWire> for BareModifiers {
    type Error = BareModifiersParseError;

    fn try_from(value: BareModifiersWire) -> Result<Self, Self::Error> {
        let modifiers =
            Modifiers::from_bits(value.0).ok_or(BareModifiersParseError::InvalidBits(value.0))?;
        if modifiers.is_empty() {
            return Err(BareModifiersParseError::NoModifiers);
        }
        Ok(Self(ModifierSequence::from_wire(modifiers, &value.1)?))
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
            BareModifiersWire(self.modifiers().bits(), self.0.wire_order()).serialize(serializer)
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

        let mut modifiers = ModifierSequence::default();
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
    fn bare_modifiers_preserve_input_order() {
        let ctrl = "Ctrl".parse::<BareModifiers>().expect("Ctrl is valid");
        assert_eq!(ctrl.modifiers(), Modifiers::CONTROL);
        assert_eq!(ctrl.rendered_label(), "Ctrl");

        let combined = "Shift+Ctrl+Alt"
            .parse::<BareModifiers>()
            .expect("multi-modifier is valid");
        assert_eq!(combined.rendered_label(), "Shift+Ctrl+Alt");
        assert_ne!(combined, "Ctrl+Alt+Shift".parse().unwrap());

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
            BareModifiers::try_from(BareModifiersWire(128, vec![])),
            Err(BareModifiersParseError::InvalidBits(128))
        );
        assert_eq!(
            BareModifiers::try_from(BareModifiersWire(0, vec![])),
            Err(BareModifiersParseError::NoModifiers)
        );
    }

    #[test]
    fn bare_modifiers_toml_uses_the_canonical_text_label() {
        #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
        struct Wrapper {
            hold: BareModifiers,
        }
        let hold = "Shift+Ctrl".parse::<BareModifiers>().expect("valid");
        let wrapper = Wrapper { hold };
        let encoded = toml::to_string(&wrapper).expect("serialization");
        assert_eq!(encoded, "hold = \"Shift+Ctrl\"\n");
        assert_eq!(toml::from_str::<Wrapper>(&encoded), Ok(wrapper));
    }
}
