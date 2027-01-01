use super::*;

#[test]
#[cfg(target_os = "windows")]
fn sided_modifiers_wire_format() {
    assert_wire(
        &Action::HoldModifier("RAlt".parse().unwrap()),
        "3dfb000801fb0008",
    );
    assert_wire(
        &Action::TapModifier("RAlt".parse().unwrap()),
        "41fb000801fb0008",
    );
    assert_wire(
        &"LCtrl+RAlt+F12".parse::<KeyCombo>().unwrap(),
        "fb00094502fb0001fb0008",
    );
    assert_wire(
        &"RCtrl+LAlt+F12".parse::<KeyCombo>().unwrap(),
        "fb00064502fb0002fb0004",
    );
    assert_wire(
        &"RShift+Space".parse::<KeyCombo>().unwrap(),
        "fb00202c01fb0020",
    );
    assert_wire(
        &Action::TapModifier("RAlt+RShift".parse().unwrap()),
        "41fb002802fb0008fb0020",
    );
    assert_wire(
        &Action::TapModifier("RShift+RAlt".parse().unwrap()),
        "41fb002802fb0020fb0008",
    );
    assert_wire(
        &"RShift+RAlt+F12".parse::<KeyCombo>().unwrap(),
        "fb00284502fb0020fb0008",
    );
}

#[test]
fn invalid_sided_modifiers_on_wire_are_rejected() {
    for (bits, order) in [
        (0x0808_u16, vec![8_u16, 0x800]),
        (0x0300, vec![0x100, 0x200]),
        (0x3000, vec![0x1000, 0x2000]),
        (0x8000, vec![0x8000]),
        // 有效集合配上缺失、重复、额外或合并的顺序项都不得通过。
        (6, vec![4]),
        (6, vec![4, 4]),
        (6, vec![4, 2, 8]),
        (6, vec![6]),
    ] {
        let codec = bincode::DefaultOptions::new();
        let bare = codec.serialize(&(bits, &order)).unwrap();
        codec
            .deserialize::<openlogi_core::binding::BareModifiers>(&bare)
            .unwrap_err();
        let combo = codec.serialize(&(bits, 0x04_u8, order)).unwrap();
        codec.deserialize::<KeyCombo>(&combo).unwrap_err();
    }
}
