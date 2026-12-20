//! What the entry messages do with packets the examples of their files do not cover.

use bytes::BytesMut;
use protocol::profiles::ReadError;
use protocol::profiles::custom_1_02_09::connect::{ClientMessage, SelectWorld, WorldList, read};
use protocol::{Packet, WorldCode};

fn packet_of(hex: &str) -> Option<Packet> {
    let digits: Vec<u8> = hex
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::bytes)
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let bytes: Option<Vec<u8>> = digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    protocol::split(&mut BytesMut::from(&bytes?[..]), 0x2000).ok().flatten()
}

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../../tests/fixtures/connectserver/", $name, ".hex"))
    };
}

#[test]
fn reads_the_world_code_low_byte_first() {
    let packet = packet_of("C106F4032C01").unwrap();
    let expected = ClientMessage::SelectWorld(SelectWorld {
        code: WorldCode::new(300),
    });
    assert_eq!(read(&packet), Ok(Some(expected)));
}

#[test]
fn leaves_other_codes_to_whoever_handles_them() {
    for hex in [
        fixture!("client-unknown-code-99"),
        fixture!("client-unknown-subcode-f409"),
        fixture!("client-enter-game"),
        "C10310",
        "C10311",
    ] {
        assert_eq!(read(&packet_of(hex).unwrap()), Ok(None), "{hex}");
    }
}

#[test]
fn does_not_read_the_forms_the_1_02i_client_never_sends() {
    for hex in [
        fixture!("client-old-version-01"),
        fixture!("client-old-version-06"),
        fixture!("client-old-version-07"),
        fixture!("client-list-f404"),
        fixture!("client-order-f500"),
    ] {
        assert_eq!(read(&packet_of(hex).unwrap()), Ok(None), "{hex}");
    }
}

#[test]
fn ignores_a_request_in_a_long_packet() {
    assert_eq!(read(&packet_of("C20005F402").unwrap()), Ok(None));
}

#[test]
fn rejects_a_request_that_lacks_a_byte() {
    assert_eq!(
        read(&packet_of("C105F40300").unwrap()),
        Err(ReadError::Truncated {
            message: "SelectWorld",
            needed: 6,
            found: 5
        })
    );
    assert_eq!(
        read(&packet_of("C105050061").unwrap()),
        Err(ReadError::Truncated {
            message: "LauncherVersion",
            needed: 6,
            found: 5
        })
    );
}

#[test]
fn rejects_a_list_whose_count_does_not_match_its_worlds() {
    let two_declared_one_present = packet_of("C2000BF406000200000000").unwrap();
    assert_eq!(
        WorldList::read(&two_declared_one_present),
        Err(ReadError::WrongCount {
            message: "WorldList",
            field: "worlds",
            count: 2,
            bytes: 4
        })
    );
}

#[test]
fn a_packet_that_is_not_the_list_is_not_read_as_one() {
    let hello = packet_of(fixture!("server-hello")).unwrap();
    let address = packet_of(fixture!("server-world-address")).unwrap();
    assert_eq!(WorldList::read(&hello), Ok(None));
    assert_eq!(WorldList::read(&address), Ok(None));
}
