use protocol::profiles::custom_1_02_09::game::VaultPinAction;

#[test]
fn pin_action_round_trips_the_little_endian_fields() {
    let bytes = [
        0xc3, 0x10, 0x83, 0x00, 0x34, 0x12, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0, 0, 0,
    ];
    let packet = protocol::split(&mut bytes.as_slice().into(), 0x2000).unwrap().unwrap();
    let action = VaultPinAction::read(&packet).unwrap();
    assert_eq!(action.action, 0);
    assert_eq!(action.pin, 0x1234);
    assert_eq!(action.personal_code, b"1234567\0\0\0");
    assert_eq!(action.write().unwrap().as_bytes(), bytes);
}

#[test]
fn pin_action_debug_redacts_both_credentials() {
    let action = VaultPinAction {
        action: 1,
        pin: 0x1234,
        personal_code: b"1234567\0\0\0".to_vec(),
    };
    let debug = format!("{action:?}");
    assert!(debug.contains("action: 1"));
    assert!(debug.contains("[redacted]"));
    assert!(!debug.contains("1234"));
    assert!(!debug.contains("1234567"));
    assert_eq!(action.write().unwrap().as_bytes().len(), 16);
}
