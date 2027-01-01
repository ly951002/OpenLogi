//! 录制期间保留同时按下的最多一组修饰键，松开最后一个键后再确认。
use super::Recording;
use gpui::{Keystroke, Modifiers};
use openlogi_core::binding::{ModifierKey, ModifierSide, Modifiers as Keys};
use std::cell::Cell;

#[cfg(target_os = "windows")]
use super::windows::side;

#[cfg(not(target_os = "windows"))]
pub(super) fn side(_: ModifierKey) -> Option<ModifierSide> {
    Some(ModifierSide::Default)
}

pub(super) fn capture(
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
    let label = keys.rendered_label().unwrap_or_default();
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

#[derive(Default)]
pub(super) struct Pending {
    recording: Cell<Option<Recording>>,
    peak: Cell<u8>,
}
impl Pending {
    /// 等待全部松开再确认，以便区分单独的右 Ctrl 和右 Ctrl 加普通键。
    pub(super) fn changed(&self, modifiers: Modifiers) -> Option<Recording> {
        let count = modifiers.number_of_modifiers();
        if count == 0 {
            return self.recording.take();
        }
        if count >= self.peak.get() {
            self.peak.set(count);
            self.recording.set(Some(capture(modifiers, None, side)));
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
        } else {
            Recording::from_press(keystroke, held)
        }
    }
}
