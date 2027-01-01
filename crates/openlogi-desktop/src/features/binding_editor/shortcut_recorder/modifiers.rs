//! 录制期间保留同时按下的最多一组修饰键，松开最后一个键后再确认。
use super::Recording;
use gpui::{Keystroke, Modifiers};
use openlogi_core::binding::{ModifierKey, ModifierSequence, ModifierSide, Modifiers as Keys};
use std::cell::Cell;

#[cfg(target_os = "windows")]
use super::windows::side;

#[cfg(not(target_os = "windows"))]
pub(super) fn side(_: ModifierKey) -> Option<ModifierSide> {
    Some(ModifierSide::Default)
}

#[derive(Default)]
pub(super) struct Pending {
    recording: Cell<Option<Recording>>,
    peak: Cell<u8>,
    order: Cell<ModifierSequence>,
}

impl Pending {
    pub(super) fn capture(
        &self,
        modifiers: Modifiers,
        key: Option<&str>,
        read_side: impl Fn(ModifierKey) -> Option<ModifierSide>,
    ) -> Recording {
        let mut keys = Keys::empty();
        if modifiers.platform {
            keys |= if cfg!(target_os = "macos") {
                Keys::COMMAND
            } else {
                Keys::SUPER
            };
        }
        for (group, pressed) in [
            (ModifierKey::Control, modifiers.control),
            (ModifierKey::Alt, modifiers.alt),
            (ModifierKey::Shift, modifiers.shift),
        ] {
            if pressed {
                let Some(position) = read_side(group) else {
                    return Recording::Unsupported;
                };
                let Ok(updated) = keys.with_side(group, Some(position)) else {
                    return Recording::Unsupported;
                };
                keys = updated;
            }
        }
        let Ok(sequence) = self.order.get().updated(keys) else {
            return Recording::Unsupported;
        };
        self.order.set(sequence);
        let label = sequence.rendered_label().unwrap_or_default();
        if let Some(key) = key {
            let chord = if label.is_empty() {
                key.to_owned()
            } else {
                format!("{label}+{key}")
            };
            chord
                .parse()
                .map_or(Recording::Unsupported, Recording::Chord)
        } else {
            label
                .parse()
                .map_or(Recording::Unsupported, Recording::Bare)
        }
    }

    /// 等待全部松开再确认，以便区分单独的右 Ctrl 和右 Ctrl 加普通键。
    pub(super) fn changed(&self, modifiers: Modifiers) -> Option<Recording> {
        let count = modifiers.number_of_modifiers();
        if count == 0 {
            return self.recording.take();
        }
        // 部分松开时也要移除已松开的键，再按下时它应排在仍按住的键之后。
        let recording = self.capture(modifiers, None, side);
        if count >= self.peak.get() {
            self.peak.set(count);
            self.recording.set(Some(recording));
        }
        None
    }

    pub(super) fn press(&self, keystroke: &Keystroke, held: Modifiers) -> Recording {
        // GPUI 为单独松开的修饰键生成一次不带左右信息的按键事件。
        // 多个修饰键一起松开时只通知 modifiers_changed。
        if matches!(
            keystroke.key.as_str(),
            "control" | "shift" | "alt" | "platform"
        ) && !keystroke.modifiers.modified()
        {
            self.recording.take().unwrap_or(Recording::Unsupported)
        } else if held.shift && !keystroke.modifiers.shift && super::is_symbol(&keystroke.key) {
            // GPUI 会将 Shift 加数字或符号报告为转换后的字符。
            Recording::ShiftedSymbol
        } else if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            Recording::Cancelled
        } else {
            self.capture(keystroke.modifiers, Some(&keystroke.key), side)
        }
    }
}
