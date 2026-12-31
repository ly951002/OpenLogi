//! 在录制按钮拥有焦点时，记录组合键或单独的修饰键。

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Context, FocusHandle, Keystroke, Modifiers, Subscription, Window};
use openlogi_core::binding::{
    BareModifiers, KeyCombo, ModifierKey, ModifierSide, Modifiers as Keys,
};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(test)]
mod tests;

/// What one key press recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recording {
    /// A chord a custom shortcut can send.
    Chord(KeyCombo),
    /// 所有修饰键已松开，期间未按普通键。
    Bare(BareModifiers),
    /// The recording stopped without a chord: Escape without modifiers, or
    /// focus left the recording area.
    Cancelled,
    /// A key a custom shortcut cannot send, such as a media key.
    Unsupported,
    /// Shift with a digit or symbol key, such as Shift+]. GPUI reports such
    /// a press as the character it types, without Shift (`}` for Shift+]),
    /// and which key types that character depends on the keyboard layout.
    /// The recorder cannot tell which chord was pressed, so it records none.
    ShiftedSymbol,
}

impl Recording {
    /// The recording for `keystroke` while the window saw `held` modifiers
    /// down.
    ///
    /// Every GPUI platform drops Shift from a digit or symbol key and reports
    /// the shifted character instead: Shift+] arrives as `}` and Shift+1 as
    /// `!`. Only `held`, which GPUI tracks from modifier changes, still shows
    /// Shift. Without this check such a press is either rejected or, on a
    /// layout whose shifted character is a key a chord can name (Shift+7
    /// types `/` on German), recorded as a different chord.
    pub(crate) fn from_press(keystroke: &Keystroke, held: Modifiers) -> Self {
        if held.shift && !keystroke.modifiers.shift && is_symbol(&keystroke.key) {
            return Self::ShiftedSymbol;
        }
        Self::from(keystroke)
    }
}

/// Whether GPUI names `key` by a single character that has no case: a digit
/// or a symbol. GPUI keeps Shift for letters and for named keys such as
/// `tab` or `pageup`.
fn is_symbol(key: &str) -> bool {
    let mut characters = key.chars();
    matches!(
        (characters.next(), characters.next()),
        (Some(character), None) if !character.is_alphabetic()
    )
}

impl From<&Keystroke> for Recording {
    fn from(keystroke: &Keystroke) -> Self {
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            return Self::Cancelled;
        }
        capture(keystroke.modifiers, Some(&keystroke.key), side)
    }
}

#[cfg(target_os = "windows")]
use windows::side;

#[cfg(not(target_os = "windows"))]
fn side(_: ModifierKey) -> Option<ModifierSide> {
    Some(ModifierSide::Default)
}

fn capture(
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

/// A view that owns a [`ShortcutRecorder`].
pub(crate) trait RecordsShortcut: Sized + 'static {
    /// The recording ended with `recording`. The view must drop its
    /// [`ShortcutRecorder`] here, which stops the recording.
    fn shortcut_recorded(
        &mut self,
        recording: Recording,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}

/// A recording in progress, scoped to the element that tracks `focus`.
///
/// Starting it focuses that element. While focus stays inside it, the next
/// key press in the window is recorded ahead of the window's key bindings, so
/// a chord such as Cmd+W records instead of closing the window. When focus
/// leaves it, for example because the user clicks elsewhere or the editor is
/// no longer rendered, the recording ends as [`Recording::Cancelled`] and key
/// presses reach their usual target. Dropping it stops recording.
pub(crate) struct ShortcutRecorder {
    _interceptor: Subscription,
    _focus_out: Subscription,
    _activation: Subscription,
    pending: Rc<Cell<Option<Recording>>>,
    peak: u8,
}

impl ShortcutRecorder {
    /// 等待全部松开再确认，以便区分单独的右 Ctrl 和右 Ctrl 加普通键。
    pub(crate) fn modifiers_changed(&mut self, modifiers: Modifiers) -> Option<Recording> {
        let count = modifiers.number_of_modifiers();
        if count == 0 {
            return self.pending.take();
        }
        if count >= self.peak {
            self.peak = count;
            self.pending.set(Some(capture(modifiers, None, side)));
        }
        None
    }

    /// Start recording for the view `cx` belongs to.
    pub(crate) fn start<V: RecordsShortcut>(
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        window.focus(focus, cx);
        let target = window.window_handle();
        let view = cx.weak_entity();
        let area = focus.clone();
        let pending = Rc::new(Cell::new(None));
        let released = Rc::clone(&pending);
        let interceptor = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != target {
                return;
            }
            let recording = if area.contains_focused(window, cx) {
                cx.stop_propagation();
                // GPUI 为单独松开的修饰键生成一次不带左右信息的按键事件。
                // 多个修饰键一起松开时只通知 modifiers_changed。
                if matches!(
                    event.keystroke.key.as_str(),
                    "control" | "shift" | "alt" | "platform"
                ) && !event.keystroke.modifiers.modified()
                {
                    released.take().unwrap_or(Recording::Unsupported)
                } else {
                    Recording::from_press(&event.keystroke, window.modifiers())
                }
            } else {
                Recording::Cancelled
            };
            view.update(cx, |view, cx| view.shortcut_recorded(recording, window, cx))
                .ok();
        });
        let focus_out = cx.on_focus_out(focus, window, |view, _, window, cx| {
            view.shortcut_recorded(Recording::Cancelled, window, cx);
        });
        let activation = cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active() {
                view.shortcut_recorded(Recording::Cancelled, window, cx);
            }
        });
        Self {
            pending,
            peak: 0,
            _activation: activation,
            _interceptor: interceptor,
            _focus_out: focus_out,
        }
    }
}
