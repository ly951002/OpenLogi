//! Windows 点按和按住操作共用同一套修饰键选侧规则。

use super::{
    ForegroundLayout, HeldKey, INPUT, KeyCombo, ModifiersDown, chord_inputs, modifier_vk,
    send_inputs,
};
use crate::inject::{HeldChordKind, HeldOutput, HoldTransition, with_held_output};
use openlogi_core::binding::{BareModifiers, ModifierSequence, ModifierSide, Modifiers};

pub(super) fn tap(mods: BareModifiers) {
    with_held_output(|held| {
        let inputs = modifier_inputs(
            mods.sequence(),
            ForegroundLayout::current(),
            &ModifiersDown::current(held),
        );
        if !inputs.is_empty() {
            send_inputs(&inputs);
        }
    });
}

impl ModifiersDown {
    // 只有默认配置允许借用另一侧。显式左键与默认输出的左键共用同一个持有计数。
    pub(in crate::inject) fn resolve(&self, mods: ModifierSequence) -> Vec<HeldKey> {
        let mut keys = Vec::with_capacity(4);
        for &modifier in mods.keys() {
            let key = if modifier == Modifiers::SUPER {
                HeldKey::Super
            } else {
                let (side, left, right) = if let Some(side) = modifier.shift_side() {
                    (side, HeldKey::Shift, HeldKey::RightShift)
                } else if let Some(side) = modifier.alt_side() {
                    (side, HeldKey::Alt, HeldKey::RightAlt)
                } else {
                    // Windows 上 Cmd 与 Ctrl 共用同一个物理键。
                    (
                        modifier.control_side().unwrap_or(ModifierSide::Default),
                        HeldKey::Control,
                        HeldKey::RightControl,
                    )
                };
                let down = |key| modifier_vk(key).is_some_and(|vk| self.contains(vk));
                match side {
                    ModifierSide::Right => right,
                    ModifierSide::Default if !down(left) && down(right) => right,
                    ModifierSide::Default | ModifierSide::Left => left,
                }
            };
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    pub(in crate::inject) fn transition(
        &self,
        output: &mut HeldOutput,
        released: Option<&HeldChordKind>,
        pressed: Option<&mut HeldChordKind>,
    ) -> HoldTransition {
        if let Some(kind) = pressed {
            let keys = kind.held_keys_with(|mods| self.resolve(mods));
            *kind = HeldChordKind::Resolved(keys, kind.tapped_key());
            output.transition_around(released, Some(kind), &self.held_keys())
        } else {
            output.transition_around(released, None, &[])
        }
    }
}

pub(super) const MODIFIER_KEYS: [HeldKey; 7] = [
    HeldKey::Control,
    HeldKey::RightControl,
    HeldKey::Shift,
    HeldKey::RightShift,
    HeldKey::Alt,
    HeldKey::RightAlt,
    HeldKey::Super,
];

pub(super) fn modifier_inputs(
    mods: ModifierSequence,
    layout: ForegroundLayout,
    down: &ModifiersDown,
) -> Vec<INPUT> {
    let keys: Vec<_> = down
        .resolve(mods)
        .into_iter()
        .filter_map(modifier_vk)
        .collect();
    chord_inputs(None, &keys, layout, down)
}

pub(super) fn combo_modifiers(combo: &KeyCombo, down: &ModifiersDown) -> Vec<u16> {
    down.resolve(combo.sequence())
        .into_iter()
        .filter_map(modifier_vk)
        .collect()
}
