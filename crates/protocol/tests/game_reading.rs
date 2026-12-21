//! What the first game messages do with packets the examples of their files do not cover.

use bytes::BytesMut;
use protocol::profiles::ReadError;
use protocol::profiles::custom_1_02_09::game::{Chat, ClientMessage, Login, Moved, Walk, read};
use protocol::{Packet, TextEncoding};

fn packet_of(bytes: &[u8]) -> Option<Packet> {
    protocol::split(&mut BytesMut::from(bytes), 0x2000).ok().flatten()
}

#[test]
fn chat_uses_the_client_encoding_and_ignores_the_supplied_sender() {
    let packet = packet_of(b"\xC1\x18\x00\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF/move Jos\xE9\0").unwrap();
    assert_eq!(
        read(&packet, TextEncoding::Windows1252),
        Ok(Some(ClientMessage::Chat(Chat {
            text: "/move José".to_owned()
        })))
    );
}

#[test]
fn chat_with_no_room_for_the_terminator_keeps_its_last_byte() {
    let mut bytes = [b'a'; 73];
    bytes[..13].copy_from_slice(b"\xC1\x49\x00Name\0\0\0\0\0\0");
    bytes[72] = b'!';
    let packet = packet_of(&bytes).unwrap();
    assert_eq!(
        Chat::read(&packet, TextEncoding::Ascii).unwrap().text,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!"
    );
}

#[test]
fn chat_with_room_for_a_terminator_requires_one() {
    let packet = packet_of(b"\xC1\x13\x00Name\0\0\0\0\0\0/move ").unwrap();
    assert_eq!(
        Chat::read(&packet, TextEncoding::Ascii),
        Err(ReadError::NotText {
            message: "Chat",
            field: "text"
        })
    );
}

#[test]
fn chat_ignores_padding_after_the_terminator() {
    let mut bytes = [0; 73];
    bytes[..20].copy_from_slice(b"\xC1\x49\x00Name\0\0\0\0\0\0/move 0");
    let padded = packet_of(&bytes).unwrap();
    assert_eq!(Chat::read(&padded, TextEncoding::Ascii).unwrap().text, "/move 0");
    bytes[72] = 0xff;
    let trailing = packet_of(&bytes).unwrap();
    assert_eq!(Chat::read(&trailing, TextEncoding::Ascii).unwrap().text, "/move 0");
}

#[test]
fn chat_refuses_text_beyond_the_clients_byte_limit() {
    let mut bytes = [b'a'; 74];
    bytes[..13].copy_from_slice(b"\xC1\x4A\x00Name\0\0\0\0\0\0");
    bytes[73] = 0;
    let packet = packet_of(&bytes).unwrap();
    assert!(Chat::read(&packet, TextEncoding::Ascii).is_err());
}

#[test]
fn chat_refuses_invalid_bytes_in_the_client_encoding() {
    let packet = packet_of(b"\xC1\x0F\x00Name\0\0\0\0\0\0\xE9\0").unwrap();
    assert_eq!(
        Chat::read(&packet, TextEncoding::Utf8),
        Err(ReadError::NotText {
            message: "Chat",
            field: "text"
        })
    );
}

#[test]
fn the_password_is_never_printed() {
    let login = Login::read(&packet_of(&login_bytes()).unwrap(), TextEncoding::Ascii)
        .unwrap()
        .unwrap();
    let printed = format!("{login:?}");
    assert!(!printed.contains("hunter2") && !printed.contains("myname"), "{printed}");
    assert!(!printed.contains("104, 117"), "{printed}");
}

/// A login of the account `myname` and the password `hunter2`, as the cipher hands it over.
fn login_bytes() -> Vec<u8> {
    let secret = |text: &[u8]| -> Vec<u8> {
        let mut field = text.to_vec();
        field.resize(10, 0);
        field
            .iter()
            .zip([0xFC, 0xCF, 0xAB].iter().cycle())
            .map(|(byte, key)| byte ^ key)
            .collect()
    };
    let mut bytes = vec![0xC3, 0x31, 0xF1, 0x01];
    bytes.extend(secret(b"myname"));
    bytes.extend(secret(b"hunter2"));
    bytes.extend([0; 4]);
    bytes.extend(b"10209");
    bytes.extend(b"MULORDSVERSAO102");
    bytes
}

#[test]
fn reads_a_path_of_three_steps() {
    let walk = Walk::read(&packet_of(&[0xC1, 0x08, 0xD3, 0xB6, 0x73, 0x73, 0x76, 0x70]).unwrap()).unwrap();
    assert_eq!(
        walk,
        Walk {
            from_x: 0xB6,
            from_y: 0x73,
            facing: 7,
            steps: vec![7, 6, 7]
        }
    );
}

#[test]
fn reads_the_longest_path_the_client_sends() {
    let bytes = [
        0xC1, 0x0D, 0xD3, 0x64, 0x64, 0x3D, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x30,
    ];
    let walk = Walk::read(&packet_of(&bytes).unwrap()).unwrap();
    assert_eq!((walk.facing, walk.steps), (3, vec![3; 13]));
}

#[test]
fn reads_a_turn_without_steps() {
    let walk = Walk::read(&packet_of(&[0xC1, 0x06, 0xD3, 0x64, 0x64, 0x30]).unwrap()).unwrap();
    assert_eq!((walk.facing, walk.steps), (3, vec![]));
}

#[test]
fn rejects_a_path_shorter_than_it_says() {
    let short = packet_of(&[0xC1, 0x07, 0xD3, 0x64, 0x64, 0x33, 0x33]).unwrap();
    assert_eq!(
        Walk::read(&short),
        Err(ReadError::Truncated {
            message: "Walk",
            needed: 8,
            found: 7
        })
    );
}

#[test]
fn rejects_a_step_that_is_not_a_direction() {
    let odd = packet_of(&[0xC1, 0x07, 0xD3, 0x64, 0x64, 0x02, 0x18]).unwrap();
    assert_eq!(
        Walk::read(&odd),
        Err(ReadError::OutOfRange {
            message: "Walk",
            field: "steps",
            value: 8,
            highest: 7
        })
    );
}

#[test]
fn writes_where_a_character_goes() {
    let moved = Moved {
        key: 0x1234,
        x: 0xB3,
        y: 0x74,
        facing: 7,
    };
    assert_eq!(
        moved.write().unwrap().as_bytes(),
        [0xC1, 0x08, 0xD3, 0x12, 0x34, 0xB3, 0x74, 0x70]
    );
}

#[test]
fn a_facing_that_does_not_fit_half_a_byte_is_not_written() {
    let moved = Moved {
        key: 1,
        x: 1,
        y: 1,
        facing: 16,
    };
    assert!(moved.write().is_err());
}

#[test]
fn a_keepalive_reports_the_client_tick_and_character_speeds() {
    use protocol::profiles::custom_1_02_09::game::{self, ClientMessage, Keepalive};

    let packet = packet_of(&[0xC3, 12, 0x0E, 0, 0x6A, 0xCC, 0, 1, 0x28, 3, 0x68, 2]).unwrap();
    assert_eq!(
        game::read(&packet, TextEncoding::Ascii).unwrap(),
        Some(ClientMessage::Keepalive(Keepalive {
            tick: 0x0100_CC6A,
            attack_speed: 0x0328,
            magic_speed: 0x0268,
        }))
    );
}

#[test]
fn a_ping_reply_is_read_in_clear_with_no_body() {
    use protocol::profiles::custom_1_02_09::game::{self, ClientMessage, PingReply};

    let captured = [0xC1, 3, 0x71];
    let packet = protocol::cipher::Inbound::new()
        .open(packet_of(&captured).unwrap())
        .unwrap();
    assert_eq!(packet.as_bytes(), captured);
    assert_eq!(
        game::read(&packet, TextEncoding::Ascii).unwrap(),
        Some(ClientMessage::PingReply(PingReply))
    );
}

#[test]
fn a_ping_reply_with_a_body_is_refused() {
    use protocol::profiles::custom_1_02_09::game::PingReply;

    let packet = packet_of(&[0xC1, 4, 0x71, 0]).unwrap();
    assert!(PingReply::read(&packet).is_err());
}

#[test]
fn a_delete_request_reads_the_personal_code_without_the_login_xor() {
    use protocol::profiles::custom_1_02_09::game::DeleteCharacter;

    let packet = packet_of(b"\xC1\x18\xF3\x02Tester\0\0\0\0example987").unwrap();
    let request = DeleteCharacter::read(&packet, TextEncoding::Ascii).unwrap().unwrap();
    assert_eq!(request.personal_code.expose(), "example987");
    assert!(!format!("{request:?}").contains("example987"));
}

#[test]
fn an_item_move_without_encryption_is_ignored() {
    use protocol::profiles::custom_1_02_09::game;

    let body = [0, 0x15, 0x21, 0x0B, 0x2C, 0, 0, 0x70, 0, 0, 3];
    let clear = Packet::short(0x24, &body).unwrap();
    let encrypted = Packet::encrypted_short(0x24, &body).unwrap();

    assert_eq!(game::read(&clear, TextEncoding::Ascii).unwrap(), None);
    assert!(matches!(
        game::read(&encrypted, TextEncoding::Ascii).unwrap(),
        Some(game::ClientMessage::MoveItem(_))
    ));
}

#[test]
fn trade_zen_requires_its_offer_marker_and_exact_length() {
    use protocol::profiles::custom_1_02_09::game::TradeZenOffer;

    let wrong_marker = packet_of(&[0xc1, 8, 0x3a, 1, 1, 0, 0, 0]).unwrap();
    assert_eq!(TradeZenOffer::read(&wrong_marker), Ok(None));
    let too_long = packet_of(&[0xc1, 9, 0x3a, 0, 1, 0, 0, 0, 0]).unwrap();
    assert!(TradeZenOffer::read(&too_long).is_err());
}

#[test]
fn trade_zen_responses_use_distinct_markers() {
    use protocol::profiles::custom_1_02_09::game::{TradePeerZen, TradeZenResult};

    let result = packet_of(&[0xc1, 4, 0x3a, 0]).unwrap();
    assert_eq!(TradeZenResult::read(&result), Ok(None));
    let peer = packet_of(&[0xc1, 8, 0x3b, 1, 0, 0, 0, 0]).unwrap();
    assert_eq!(TradePeerZen::read(&peer), Ok(None));
}
