use protocol::TextEncoding;
use protocol::cipher::Inbound;
use protocol::profiles::custom_1_02_09::game::{self, ClientMessage, VaultZenRequest};

#[test]
fn reads_a_vault_zen_deposit_from_the_client_wire() {
    let bytes = [0xc1, 0x08, 0x81, 0x08, 0x86, 0x34, 0xab, 0xd8];
    let packet = protocol::split(&mut bytes.as_slice().into(), 0x2000).unwrap().unwrap();
    let packet = Inbound::new().open(packet).unwrap();
    assert_eq!(
        game::read(&packet, TextEncoding::Ascii).unwrap(),
        Some(ClientMessage::VaultZenRequest(VaultZenRequest { mode: 0, amount: 50 }))
    );
}

#[test]
fn reads_a_vault_zen_withdrawal_from_the_client_wire() {
    let bytes = [0xc1, 0x08, 0x81, 0x09, 0xa1, 0x13, 0x8c, 0xff];
    let packet = protocol::split(&mut bytes.as_slice().into(), 0x2000).unwrap().unwrap();
    let packet = Inbound::new().open(packet).unwrap();
    assert_eq!(
        game::read(&packet, TextEncoding::Ascii).unwrap(),
        Some(ClientMessage::VaultZenRequest(VaultZenRequest { mode: 1, amount: 20 }))
    );
}

#[test]
fn ignores_a_vault_zen_request_in_c3() {
    // A deposit of 50 as our writer sealed it before the fix: the client never sends this form.
    let bytes = [
        0xc3, 0x0d, 0x0c, 0xc6, 0x1c, 0xc9, 0x49, 0x64, 0xb3, 0x84, 0x61, 0x8a, 0xb0,
    ];
    let packet = protocol::split(&mut bytes.as_slice().into(), 0x2000).unwrap().unwrap();
    let packet = Inbound::new().open(packet).unwrap();
    assert_eq!(packet.kind(), protocol::Kind::C3);
    assert_eq!(game::read(&packet, TextEncoding::Ascii).unwrap(), None);
}
