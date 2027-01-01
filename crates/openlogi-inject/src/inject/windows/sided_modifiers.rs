//! Windows 点按和按住操作共用同一套修饰键选侧规则。

use super::{
    ForegroundLayout, HeldKey, INPUT, KeyCombo, ModifiersDown, chord_inputs, modifier_vk,
    send_inputs,
};
use crate::inject::{HeldChordKind, HeldOutput, HoldTransition, with_held_output};
use openlogi_core::binding::{BareModifiers, ModifierSide, Modifiers};

pub(super) fn tap(mods: BareModifiers) {
    with_held_output(|held| {
        let inputs = modifier_inputs(
            mods.modifiers(),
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
    pub(in crate::inject) fn resolve(&self, mods: Modifiers) -> Vec<HeldKey> {
        let mut keys = Vec::with_capacity(4);
        let ctrl = mods.control_side().or_else(|| {
            mods.contains(Modifiers::COMMAND)
                .then_some(ModifierSide::Default)
        });
        for (side, left, right) in [
            (ctrl, HeldKey::Control, HeldKey::RightControl),
            (mods.shift_side(), HeldKey::Shift, HeldKey::RightShift),
            (mods.alt_side(), HeldKey::Alt, HeldKey::RightAlt),
        ] {
            let down = |key| modifier_vk(key).is_some_and(|vk| self.contains(vk));
            keys.push(match side {
                None => continue,
                Some(ModifierSide::Right) => right,
                Some(ModifierSide::Default) if !down(left) && down(right) => right,
                Some(ModifierSide::Default | ModifierSide::Left) => left,
            });
        }
        if mods.contains(Modifiers::SUPER) {
            keys.push(HeldKey::Super);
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
    mods: Modifiers,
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
    let mut keys = down.resolve(combo.modifiers());
    // 保持旧点按顺序：Cmd 在 Shift 前，普通 Ctrl 在 Shift 后。
    if !combo.has_command() && combo.has_shift() && combo.has_control() {
        keys.swap(0, 1);
    }
    keys.into_iter().filter_map(modifier_vk).collect()
}
