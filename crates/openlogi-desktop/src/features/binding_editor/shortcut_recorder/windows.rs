//! 仅读取当前窗口线程正在处理的按键消息，不安装全局键盘钩子。

use openlogi_core::binding::{ModifierKey, ModifierSide};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
};

pub(super) fn side(key: ModifierKey) -> Option<ModifierSide> {
    side_with(key, pressed)
}

#[expect(unsafe_code, reason = "读取当前消息队列中的左右修饰键状态")]
fn pressed(vk: u16) -> bool {
    // SAFETY: GetKeyState 只接收虚拟键码，无指针参数。
    unsafe { GetKeyState(i32::from(vk)) < 0 }
}

fn side_with(key: ModifierKey, down: impl Fn(u16) -> bool) -> Option<ModifierSide> {
    let (left, right) = match key {
        ModifierKey::Control => (VK_LCONTROL, VK_RCONTROL),
        ModifierKey::Alt => (VK_LMENU, VK_RMENU),
        ModifierKey::Shift => (VK_LSHIFT, VK_RSHIFT),
    };
    match (down(left), down(right)) {
        (true, false) => Some(ModifierSide::Left),
        (false, true) => Some(ModifierSide::Right),
        (false, false) => Some(ModifierSide::Default),
        (true, true) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::binding_editor::shortcut_recorder::{Pending, Recording};

    #[test]
    fn captures_both_sides_alone_and_in_chords() {
        for (vk, label) in [
            (VK_LMENU, "LAlt"),
            (VK_RMENU, "RAlt"),
            (VK_LCONTROL, "LCtrl"),
            (VK_RCONTROL, "RCtrl"),
            (VK_LSHIFT, "LShift"),
            (VK_RSHIFT, "RShift"),
        ] {
            let mods = gpui::Modifiers {
                alt: matches!(vk, VK_LMENU | VK_RMENU),
                control: matches!(vk, VK_LCONTROL | VK_RCONTROL),
                shift: matches!(vk, VK_LSHIFT | VK_RSHIFT),
                ..Default::default()
            };
            let read = |group| side_with(group, |code| code == vk);
            assert_eq!(
                Pending::default().capture(mods, None, read),
                Recording::Bare(label.parse().unwrap())
            );
            assert_eq!(
                Pending::default().capture(mods, Some("c"), read),
                Recording::Chord(format!("{label}+C").parse().unwrap())
            );
        }
        let mods = gpui::Modifiers {
            control: true,
            shift: true,
            ..Default::default()
        };
        let result = Pending::default().capture(mods, Some("a"), |key| {
            side_with(key, |vk| matches!(vk, VK_LCONTROL | VK_RSHIFT))
        });
        assert_eq!(result, Recording::Chord("LCtrl+RShift+A".parse().unwrap()));
        assert_eq!(
            Pending::default().capture(mods, None, |key| side_with(key, |_| true)),
            Recording::Unsupported
        );
    }

    #[test]
    fn recorder_preserves_each_press_and_repress_for_bare_and_mixed_chords() {
        let alt = gpui::Modifiers {
            alt: true,
            ..Default::default()
        };
        let shift = gpui::Modifiers {
            shift: true,
            ..Default::default()
        };
        let both = gpui::Modifiers { shift: true, ..alt };
        let pending = Pending::default();
        let record = |mods, key| pending.capture(mods, key, |_| Some(ModifierSide::Right));
        record(shift, None);
        assert_eq!(
            record(both, None),
            Recording::Bare("RShift+RAlt".parse().unwrap())
        );
        assert_eq!(
            record(both, Some("a")),
            Recording::Chord("RShift+RAlt+A".parse().unwrap())
        );
        record(alt, None);
        assert_eq!(
            record(both, None),
            Recording::Bare("RAlt+RShift".parse().unwrap())
        );
    }
}
