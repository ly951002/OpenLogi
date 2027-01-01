use super::super::sided_modifiers::modifier_inputs;
use super::*;
use crate::inject::{HeldChordKind, HeldOutput};

#[test]
fn sided_modifiers_emit_matching_edges_for_taps_and_holds() {
    let layout = ForegroundLayout::current();
    for (label, vk, scan, extended) in [
        ("LAlt", 0xa4, 0x38, 0),
        ("RAlt", 0xa5, 0x38, KEYEVENTF_EXTENDEDKEY),
        ("LCtrl", 0xa2, 0x1d, 0),
        ("RCtrl", 0xa3, 0x1d, KEYEVENTF_EXTENDEDKEY),
        ("LShift", 0xa0, 0x2a, 0),
        ("RShift", 0xa1, 0x36, 0),
    ] {
        let chord = format!("{label}+F12").parse::<KeyCombo>().unwrap();
        let tap = combo_inputs(&chord, layout, &ModifiersDown::default()).unwrap();
        let bare = label
            .parse::<openlogi_core::binding::BareModifiers>()
            .unwrap();
        let keys = crate::inject::held_keys_for_modifiers(bare.sequence());
        assert_eq!(keys.len(), 1);
        let held = held_key(keys[0], layout).unwrap();
        let lone = modifier_inputs(bare.sequence(), layout, &ModifiersDown::default());
        assert_eq!(lone.len(), 2);
        assert!(modifier_inputs(bare.sequence(), layout, &ModifiersDown(vec![vk])).is_empty());
        assert_eq!(tap.len(), 4);
        for (index, up, flag) in [(0, false, 0), (3, true, KEYEVENTF_KEYUP)] {
            for input in [tap[index], lone[usize::from(up)], key_input(held, up)] {
                // SAFETY: 两种构造方式均生成键盘事件。
                let ki = unsafe { input.Anonymous.ki };
                assert_eq!(
                    (ki.wVk, ki.wScan, ki.dwFlags),
                    (vk, scan, extended | flag),
                    "{label}"
                );
            }
        }
    }
}

#[test]
fn right_alt_shift_modifier_pair_overlaps_for_tap_and_hold() {
    use super::super::{VK_RMENU, VK_RSHIFT};
    use openlogi_core::binding::BareModifiers;

    let pair = "RAlt+RShift".parse::<BareModifiers>().unwrap();
    let down = ModifiersDown::default();
    let tap = modifier_inputs(pair.sequence(), ForegroundLayout::current(), &down);
    assert_eq!(
        edges(&tap),
        [
            (VK_RMENU, false),
            (VK_RSHIFT, false),
            (VK_RSHIFT, true),
            (VK_RMENU, true),
        ]
    );

    let reverse = "RShift+RAlt".parse::<BareModifiers>().unwrap();
    assert_eq!(
        edges(&modifier_inputs(
            reverse.sequence(),
            ForegroundLayout::current(),
            &down
        )),
        [
            (VK_RSHIFT, false),
            (VK_RMENU, false),
            (VK_RMENU, true),
            (VK_RSHIFT, true)
        ]
    );
    let mut output = HeldOutput::default();
    let mut reverse_hold = HeldChordKind::Modifiers(reverse);
    let reverse_keys = [HeldKey::RightShift, HeldKey::RightAlt];
    assert_eq!(
        down.transition(&mut output, None, Some(&mut reverse_hold))
            .down,
        reverse_keys
    );
    assert_eq!(
        down.transition(&mut output, Some(&reverse_hold), None).up,
        reverse_keys
    );
    let mut hold = HeldChordKind::Modifiers(pair);
    let keys = [HeldKey::RightAlt, HeldKey::RightShift];
    assert_eq!(
        down.transition(&mut output, None, Some(&mut hold)).down,
        keys
    );
    assert_eq!(down.transition(&mut output, Some(&hold), None).up, keys);
    assert!(output.owners.is_empty());
}

#[test]
fn sided_modifiers_in_mixed_chords_use_only_the_requested_side() {
    let tap = |text: &str, down: &[u16]| {
        edges(
            &combo_inputs(
                &text.parse().unwrap(),
                ForegroundLayout::current(),
                &ModifiersDown(down.to_vec()),
            )
            .unwrap(),
        )
    };
    assert_eq!(
        tap("RAlt+RCtrl+F12", &[]),
        [
            (0xa5, false),
            (0xa3, false),
            (0x7b, false),
            (0x7b, true),
            (0xa3, true),
            (0xa5, true)
        ]
    );
    assert_eq!(
        tap("Ctrl+Cmd+A", &[]),
        [(0xa2, false), (0x41, false), (0x41, true), (0xa2, true)]
    );
    for (chord, ctrl, alt) in [
        ("LCtrl+RAlt+F12", 0xa2, 0xa5),
        ("RCtrl+LAlt+F12", 0xa3, 0xa4),
    ] {
        assert_eq!(
            tap(chord, &[]),
            [
                (ctrl, false),
                (alt, false),
                (0x7b, false),
                (0x7b, true),
                (alt, true),
                (ctrl, true)
            ]
        );
        assert_eq!(tap(chord, &[ctrl, alt]), [(0x7b, false), (0x7b, true)]);
    }
    assert_eq!(
        tap("RShift+Space", &[0xa0]),
        [(0xa1, false), (0x20, false), (0x20, true), (0xa1, true)]
    );
    assert_eq!(
        tap("LCtrl+A", &[0xa3]),
        [(0xa2, false), (0x41, false), (0x41, true), (0xa2, true)]
    );
    assert_eq!(tap("Ctrl+A", &[0xa3]), [(0x41, false), (0x41, true)]);
}

#[test]
fn sided_modifiers_hold_and_replace_respect_physical_owners() {
    use openlogi_core::binding::HeldKeys;
    let mut output = HeldOutput::default();
    let bare = |s: &str| HeldChordKind::Modifiers(s.parse().unwrap());
    let mut right = bare("RCtrl");
    let mut shared = HeldChordKind::Chord("RCtrl+LAlt+F12".parse().unwrap(), HeldKeys::WholeChord);
    let mut left = bare("LCtrl");
    let physical_left = ModifiersDown(vec![0xa2]);
    assert_eq!(
        physical_left
            .transition(&mut output, None, Some(&mut right))
            .down,
        [HeldKey::RightControl]
    );
    assert!(
        physical_left
            .transition(&mut output, None, Some(&mut left))
            .down
            .is_empty()
    );
    let both = ModifiersDown(vec![0xa2, 0xa3]);
    assert_eq!(
        both.transition(&mut output, None, Some(&mut shared)).down,
        [HeldKey::Alt, HeldKey::Key(usage("F12"))]
    );
    assert!(
        both.transition(&mut output, Some(&right), None)
            .up
            .is_empty()
    );
    assert!(
        both.transition(&mut output, Some(&left), None)
            .up
            .is_empty()
    );
    let mut replacement = bare("RAlt");
    let change = both.transition(&mut output, Some(&shared), Some(&mut replacement));
    assert_eq!(
        change.up,
        [
            HeldKey::RightControl,
            HeldKey::Alt,
            HeldKey::Key(usage("F12"))
        ]
    );
    assert_eq!(change.down, [HeldKey::RightAlt]);
    assert_eq!(
        both.transition(&mut output, Some(&replacement), None).up,
        [HeldKey::RightAlt]
    );
    assert!(output.owners.is_empty());
}

#[test]
fn sided_modifiers_default_remembers_which_side_it_borrowed() {
    let mut output = HeldOutput::default();
    let none = ModifiersDown::default();
    for (label, vk, key) in [
        ("LAlt", 0xa4, HeldKey::Alt),
        ("RAlt", 0xa5, HeldKey::RightAlt),
    ] {
        let mut explicit = HeldChordKind::Modifiers(label.parse().unwrap());
        let mut default = HeldChordKind::Modifiers("Alt".parse().unwrap());
        assert_eq!(
            none.transition(&mut output, None, Some(&mut explicit)).down,
            [key]
        );
        let down = ModifiersDown(vec![vk]);
        assert!(
            down.transition(&mut output, None, Some(&mut default))
                .down
                .is_empty()
        );
        assert!(
            down.transition(&mut output, Some(&explicit), None)
                .up
                .is_empty()
        );
        assert_eq!(none.transition(&mut output, Some(&default), None).up, [key]);
    }
}
