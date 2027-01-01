use super::*;

#[test]
#[cfg(target_os = "windows")]
fn sided_modifiers_wire_format() {
    assert_wire(&Action::HoldModifier("RAlt".parse().unwrap()), "3dfb0008");
    assert_wire(&Action::TapModifier("RAlt".parse().unwrap()), "41fb0008");
    assert_wire(&"LCtrl+RAlt+F12".parse::<KeyCombo>().unwrap(), "fb000945");
    assert_wire(&"RCtrl+LAlt+F12".parse::<KeyCombo>().unwrap(), "fb000645");
    assert_wire(&"RShift+Space".parse::<KeyCombo>().unwrap(), "fb00202c");
}

#[test]
fn invalid_sided_modifiers_on_wire_are_rejected() {
    for bits in [0x0808_u16, 0x0300, 0x3000, 0x8000] {
        let mut encoded = bincode::DefaultOptions::new().serialize(&bits).unwrap();
        bincode::DefaultOptions::new()
            .deserialize::<openlogi_core::binding::BareModifiers>(&encoded)
            .unwrap_err();
        encoded.push(0x04);
        bincode::DefaultOptions::new()
            .deserialize::<KeyCombo>(&encoded)
            .unwrap_err();
    }
}
