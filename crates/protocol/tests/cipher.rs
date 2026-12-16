//! The cipher against bytes made by the research's reference (`c3c4_reference.py`) from the fixtures of the capture.

use bytes::BytesMut;
use proptest::collection::vec;
use proptest::prelude::*;
use protocol::cipher::{CipherError, Inbound, Outbound};
use protocol::{Kind, Packet};

// The fixtures in clear, with the C3 header the cipher gives a logical packet that travels encrypted.
const LOGIN: &str = include_str!("../../../tests/fixtures/gameserver/client-login-f101.hex");
const KEEPALIVE: &str = include_str!("../../../tests/fixtures/gameserver/client-keepalive-0e.hex");
const ENTER_RESULT: &str = include_str!("../../../tests/fixtures/gameserver/server-enter-result-f303.hex");
const INVENTORY: &str = include_str!("../../../tests/fixtures/gameserver/server-inventory-f310.hex");

// Client to server, serial 0, Enc1 and XOR32.
const LOGIN_ON_THE_WIRE: &str = "C3443365242B2954E1FDADA396B9E55D585F69227081CEFB510320971D2A81462CB580AA3D6D2F4331A3BE19380DA5A10DBDDEF7735969FFCA74A43DC7CDDE705570D9EC";
// The keepalive, client to server, with serials 0, 1 and 2.
const KEEPALIVE_ON_THE_WIRE: [&str; 3] = [
    "C318DDF43B969425B2729C81B400E0647DAC6A21166D102E",
    "C3181780234963C7A223A080B500E0647DAC6A21166D102E",
    "C31873327DDA0D4600CC4083B600E0647DAC6A21166D102E",
];
// Server to client, serial 0, Enc2, padding of zeros.
const ENTER_RESULT_ON_THE_WIRE: &str = "C34F46810D8A00DC62B2D9C2F7CBCD38705422B35F7C71443F0205A5D94971B5298EBB6FA21F2D982BB71D8EE6D31E423B640FFAC163B48ABFCE4C296B451BA2E9597742451B0D0F125202D4D8C6F8";
// The inventory with no items, made by the research's c3c4_reference.py: server to client, serial 0, Enc2.
const EMPTY_INVENTORY: &str = "C4 00 06 F3 10 00";
const EMPTY_INVENTORY_ON_THE_WIRE: &str = "C4 00 0E A3 CB 1A 80 84 18 B1 66 6C 22 1B";

fn bytes_of(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::bytes)
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    digits
        .chunks(2)
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

fn packet_of(bytes: &[u8]) -> Option<Packet> {
    protocol::split(&mut BytesMut::from(bytes), 0x2000).ok().flatten()
}

fn packet_from_hex(hex: &str) -> Option<Packet> {
    packet_of(&bytes_of(hex))
}

/// A fixture as the cipher sees a logical packet that is encrypted on the wire.
fn encrypted_form(hex: &str, header: u8) -> Option<Packet> {
    let mut bytes = bytes_of(hex);
    *bytes.first_mut()? = header;
    packet_of(&bytes)
}

#[test]
fn opens_a_walk_sent_in_c1() {
    let opened = Inbound::new()
        .open(packet_from_hex("C1 08 D3 EC 23 E2 0B 08").unwrap())
        .unwrap();
    assert_eq!(opened.as_bytes(), [0xC1, 0x08, 0xD3, 0xB6, 0x73, 0x73, 0x76, 0x70]);
}

#[test]
fn opens_the_character_list_request() {
    let opened = Inbound::new().open(packet_from_hex("C1 04 F3 7A").unwrap()).unwrap();
    assert_eq!(opened.as_bytes(), [0xC1, 0x04, 0xF3, 0x00]);
}

#[test]
fn a_three_byte_packet_stays_as_it_is() {
    let opened = Inbound::new().open(packet_from_hex("C1 03 71").unwrap()).unwrap();
    assert_eq!(opened.as_bytes(), [0xC1, 0x03, 0x71]);
}

#[test]
fn opens_the_login() {
    let opened = Inbound::new()
        .open(packet_from_hex(LOGIN_ON_THE_WIRE).unwrap())
        .unwrap();
    assert_eq!(opened.kind(), Kind::C3);
    assert_eq!(opened.as_bytes().len(), 49);
    assert_eq!(&opened.as_bytes()[28..33], b"10209");
    assert_eq!(opened, encrypted_form(LOGIN, 0xC3).unwrap());
}

#[test]
fn opens_the_keepalive_without_its_padding() {
    let opened = Inbound::new()
        .open(packet_from_hex(KEEPALIVE_ON_THE_WIRE[0]).unwrap())
        .unwrap();
    assert_eq!(opened, encrypted_form(KEEPALIVE, 0xC3).unwrap());
    assert_eq!(opened.as_bytes().len(), 12);
}

#[test]
fn counts_the_serial_from_zero() {
    let mut inbound = Inbound::new();
    for wire in KEEPALIVE_ON_THE_WIRE {
        assert!(inbound.open(packet_from_hex(wire).unwrap()).is_ok(), "{wire}");
    }
}

#[test]
fn rejects_a_repeated_serial() {
    let mut inbound = Inbound::new();
    inbound
        .open(packet_from_hex(KEEPALIVE_ON_THE_WIRE[0]).unwrap())
        .unwrap();
    let again = inbound.open(packet_from_hex(KEEPALIVE_ON_THE_WIRE[0]).unwrap());
    assert_eq!(again, Err(CipherError::WrongSerial { expected: 1, found: 0 }));
}

#[test]
fn rejects_a_skipped_serial() {
    let skipped = Inbound::new().open(packet_from_hex(KEEPALIVE_ON_THE_WIRE[1]).unwrap());
    assert_eq!(skipped, Err(CipherError::WrongSerial { expected: 0, found: 1 }));
}

#[test]
fn rejects_a_block_that_was_changed() {
    let mut bytes = bytes_of(KEEPALIVE_ON_THE_WIRE[0]);
    bytes[5] ^= 0x01;
    let changed = Inbound::new().open(packet_of(&bytes).unwrap());
    assert_eq!(changed, Err(CipherError::BadChecksum));
}

#[test]
fn rejects_blocks_that_do_not_fill_a_whole_number() {
    let cut = packet_from_hex("C3 0E 01 02 03 04 05 06 07 08 09 0A 0B 0C").unwrap();
    assert_eq!(Inbound::new().open(cut), Err(CipherError::BadLength { length: 12 }));
    let short = packet_from_hex("C3 05 01 02 03").unwrap();
    assert_eq!(Inbound::new().open(short), Err(CipherError::BadLength { length: 3 }));
}

#[test]
fn rejects_a_block_that_holds_only_the_serial() {
    // Sealed by c3c4_reference.py with the client's keys: serial 0 and nothing after it.
    let only_the_serial = packet_from_hex("C3 0D 04 89 7C FD 0B 03 21 9C AC C4 F8").unwrap();
    let opened = Inbound::new().open(only_the_serial);
    assert_eq!(opened, Err(CipherError::BadLength { length: 1 }));
}

#[test]
fn seals_the_entry_to_the_world_as_the_client_opens_it() {
    let sealed = Outbound::new()
        .seal(encrypted_form(ENTER_RESULT, 0xC3).unwrap())
        .unwrap();
    assert_eq!(sealed.as_bytes().len(), 0x4F);
    assert_eq!(sealed.as_bytes(), bytes_of(ENTER_RESULT_ON_THE_WIRE));
}

#[test]
fn seals_a_short_c4_as_a_c4() {
    let sealed = Outbound::new().seal(packet_from_hex(EMPTY_INVENTORY).unwrap()).unwrap();
    assert_eq!(sealed.as_bytes(), bytes_of(EMPTY_INVENTORY_ON_THE_WIRE));
}

#[test]
fn a_c3_holds_up_to_185_bytes() {
    let mut outbound = Outbound::new();
    let largest = Packet::encrypted_short(0xF3, &[0; 182]).unwrap();
    assert_eq!(outbound.seal(largest).unwrap().as_bytes().len(), 0xFF);
    let one_more = Packet::encrypted_short(0xF3, &[0; 183]).unwrap();
    assert_eq!(outbound.seal(one_more), Err(CipherError::BadLength { length: 266 }));
}

#[test]
fn sends_c1_and_c2_untouched() {
    let mut outbound = Outbound::new();
    for hex in [ENTER_RESULT, INVENTORY] {
        let packet = packet_from_hex(hex).unwrap();
        assert_eq!(outbound.seal(packet.clone()).unwrap(), packet);
    }
}

#[cfg(feature = "client")]
mod from_the_client_side {
    use super::*;
    use protocol::cipher::client;

    #[test]
    fn the_client_side_writes_the_captured_login() {
        let sealed = client::Outbound::new()
            .seal(encrypted_form(LOGIN, 0xC3).unwrap())
            .unwrap();
        assert_eq!(sealed.as_bytes(), bytes_of(LOGIN_ON_THE_WIRE));
    }

    #[test]
    fn the_client_side_opens_the_entry_to_the_world() {
        let wire = packet_from_hex(ENTER_RESULT_ON_THE_WIRE).unwrap();
        let opened = client::Inbound::new().open(wire).unwrap();
        assert_eq!(opened, encrypted_form(ENTER_RESULT, 0xC3).unwrap());
    }

    #[test]
    fn the_client_side_opens_a_short_c4() {
        let wire = packet_from_hex(EMPTY_INVENTORY_ON_THE_WIRE).unwrap();
        let opened = client::Inbound::new().open(wire).unwrap();
        assert_eq!(opened.as_bytes(), bytes_of(EMPTY_INVENTORY));
    }

    #[test]
    fn a_packet_over_255_bytes_travels_as_c4_and_comes_back_whole() {
        let logical = encrypted_form(INVENTORY, 0xC4).unwrap();
        let wire = Outbound::new().seal(logical.clone()).unwrap();
        assert_eq!(wire.kind(), Kind::C4);
        assert_eq!(client::Inbound::new().open(wire).unwrap(), logical);
    }

    #[test]
    fn the_world_opens_a_c4_the_client_sends_where_the_original_cannot() {
        let body: Vec<u8> = (0..300).map(|index| u8::try_from(index % 251).unwrap_or(0)).collect();
        let logical = Packet::encrypted_long(0xF3, &body).unwrap();
        let wire = client::Outbound::new().seal(logical.clone()).unwrap();
        assert_eq!(wire.kind(), Kind::C4);
        let opened = Inbound::new().open(wire).unwrap();
        assert_eq!((opened.code(), opened.body()), (logical.code(), logical.body()));
    }

    #[test]
    fn the_client_sends_and_the_world_opens_every_size_that_fits_a_c3() {
        let (mut sending, mut receiving) = (client::Outbound::new(), Inbound::new());
        for length in 3..=185 {
            let body: Vec<u8> = (0..length - 3)
                .map(|index| u8::try_from(index % 251).unwrap_or(0))
                .collect();
            let logical = Packet::encrypted_short(0xF3, &body).unwrap();
            let opened = receiving.open(sending.seal(logical.clone()).unwrap()).unwrap();
            let same = (opened.code(), opened.body()) == (logical.code(), logical.body());
            assert!(same, "{length} bytes");
        }
    }
}

proptest! {
    #[test]
    fn never_panics(header in 0xC1_u8..=0xC4, body in vec(any::<u8>(), 1..512)) {
        let mut bytes = vec![header];
        if header == 0xC1 || header == 0xC3 {
            bytes.push(u8::try_from((body.len() + 2).min(255)).unwrap_or(255));
        } else {
            bytes.extend_from_slice(&u16::try_from(body.len() + 3).unwrap_or(0).to_be_bytes());
        }
        bytes.extend_from_slice(&body);
        if let Some(packet) = packet_of(&bytes) {
            if let Ok(opened) = Inbound::new().open(packet.clone()) {
                let _ = (opened.code(), opened.body());
            }
            let _ = Outbound::new().seal(packet);
        }
    }
}
