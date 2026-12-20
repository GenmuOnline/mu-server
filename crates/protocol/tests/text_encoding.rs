use proptest::prelude::*;
use protocol::profiles::custom_1_02_09::connect::WorldAddress;
use protocol::profiles::custom_1_02_09::game::{
    CharacterList, CharacterListCharacter, ClientMessage, Login, SelectCharacter, read,
};
use protocol::profiles::{ReadError, Secret, WriteError};
use protocol::{Packet, PacketError, TextEncoding};

fn character_selection(name: &[u8]) -> Result<Packet, PacketError> {
    let mut body = [0; 11];
    body[0] = 0x03;
    body[1..1 + name.len()].copy_from_slice(name);
    Packet::short(0xF3, &body)
}

fn character_list(name: &str) -> CharacterList {
    CharacterList {
        highest_class: 4,
        characters: vec![CharacterListCharacter {
            slot: 0,
            name: name.to_owned(),
            level: 1,
            flags: 0,
            class: 32,
            equipment: vec![0; 17],
            guild_status: 255,
        }],
    }
}

fn login(account: &str, password: &str) -> Login {
    Login {
        account: Secret::new(account),
        password: Secret::new(password),
        tick: 0,
        version: "10209".to_owned(),
        serial: "MULORDSVERSAO102".to_owned(),
    }
}

#[test]
fn reads_an_accent_in_the_page_of_the_server() {
    let packet = character_selection(b"Jos\xe9").unwrap();
    assert_eq!(
        read(&packet, TextEncoding::Windows1252),
        Ok(Some(ClientMessage::SelectCharacter(SelectCharacter {
            name: "José".to_owned()
        })))
    );
}

#[test]
fn writes_the_euro_sign_as_the_client_does() {
    let packet = character_list("€").write(TextEncoding::Windows1252).unwrap();
    assert_eq!(&packet.as_bytes()[8..18], &[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn reads_a_character_list_name_in_the_page_of_the_server() {
    let packet = Packet::short(
        0xF3,
        &[
            0x00, 0x04, 0x00, 0x01, 0x00, 0x4A, 0x6F, 0x73, 0xE9, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0x20, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF,
        ],
    )
    .unwrap();
    assert_eq!(
        CharacterList::read(&packet, TextEncoding::Windows1252),
        Ok(Some(character_list("José")))
    );
}

#[test]
fn refuses_to_write_a_letter_the_page_does_not_have() {
    assert_eq!(
        character_list("漢").write(TextEncoding::Windows1252),
        Err(WriteError::UnencodableText {
            message: "CharacterList",
            field: "name",
            encoding: TextEncoding::Windows1252
        })
    );
}

#[test]
fn refuses_bytes_that_are_not_utf_8() {
    assert_eq!(
        SelectCharacter::read(&character_selection(b"Jos\xe9").unwrap(), TextEncoding::Utf8),
        Err(ReadError::NotText {
            message: "SelectCharacter",
            field: "name"
        })
    );
}

#[test]
fn ascii_refuses_any_other_byte_in_both_directions() {
    assert!(character_list("sesión").write(TextEncoding::Ascii).is_err());
    assert_eq!(
        SelectCharacter::read(&character_selection(b"\xe9").unwrap(), TextEncoding::Ascii),
        Err(ReadError::NotText {
            message: "SelectCharacter",
            field: "name"
        })
    );
}

#[test]
fn measures_a_field_in_encoded_bytes() {
    let list = character_list("ññññññññññ");
    let packet = list.write(TextEncoding::Windows1252).unwrap();
    assert_eq!(&packet.as_bytes()[8..18], &[0xF1; 10]);
    assert_eq!(
        list.write(TextEncoding::Utf8),
        Err(WriteError::TextTooLong {
            message: "CharacterList",
            field: "name",
            length: 20,
            max: 10
        })
    );
}

#[test]
fn writes_utf_8_when_the_server_uses_it() {
    let packet = character_list("José").write(TextEncoding::Utf8).unwrap();
    assert_eq!(
        &packet.as_bytes()[8..18],
        &[0x4A, 0x6F, 0x73, 0xC3, 0xA9, 0, 0, 0, 0, 0]
    );
}

#[test]
fn an_identifier_is_ascii_in_every_encoding() {
    let world = WorldAddress {
        host: "ñ.example".to_owned(),
        port: 55901,
    };
    assert!(world.write().is_err());
    for encoding in [TextEncoding::Ascii, TextEncoding::Windows1252, TextEncoding::Utf8] {
        assert_eq!(
            login("ñ", "test").write(encoding),
            Err(WriteError::UnencodableText {
                message: "Login",
                field: "account",
                encoding: TextEncoding::Ascii
            })
        );
        let packet = Packet::encrypted_short(
            0xF1,
            &[
                0x01, 0x3F, 0x7E, 0xAB, 0xFC, 0xCF, 0xAB, 0xFC, 0xCF, 0xAB, 0xFC, 0x88, 0xAA, 0xD8, 0x88, 0xCF, 0xAB,
                0xFC, 0xCF, 0xAB, 0xFC, 0, 0, 0, 0, b'1', b'0', b'2', b'0', b'9', b'M', b'U', b'L', b'O', b'R', b'D',
                b'S', b'V', b'E', b'R', b'S', b'A', b'O', b'1', b'0', b'2',
            ],
        )
        .unwrap();
        assert_eq!(
            Login::read(&packet, encoding),
            Err(ReadError::NotText {
                message: "Login",
                field: "account"
            })
        );
    }
}

#[test]
fn any_byte_of_windows_1252_comes_back_unchanged() {
    let encoding = TextEncoding::Windows1252;
    for byte in 1..=u8::MAX {
        assert_eq!(encoding.encode(&encoding.decode(&[byte]).unwrap()), Some(vec![byte]));
    }
}

#[test]
fn a_password_with_an_accent_is_never_printed() {
    let login = login("test", "José");
    let packet = login.write(TextEncoding::Windows1252).unwrap();
    assert_eq!(
        &packet.as_bytes()[14..24],
        &[0xB6, 0xA0, 0xD8, 0x15, 0xCF, 0xAB, 0xFC, 0xCF, 0xAB, 0xFC]
    );
    let decoded = Login::read(&packet, TextEncoding::Windows1252).unwrap().unwrap();
    assert!(decoded.password.expose() == "José");
    assert!(format!("{decoded:?}").contains("password: Secret(..)"));
    let write_error = login.write(TextEncoding::Ascii).unwrap_err();
    let read_error = Login::read(&packet, TextEncoding::Utf8).unwrap_err();
    for output in [
        format!("{decoded:?}"),
        format!("{write_error:?} {write_error}"),
        format!("{read_error:?} {read_error}"),
    ] {
        assert!(!output.contains("José"));
        assert!(!output.contains("Jos"));
        assert!(!output.contains("74, 111, 115"));
        assert!(!output.contains("182, 160, 216"));
    }
}

#[test]
fn knows_only_the_names_of_the_configuration() {
    assert_eq!("ascii".parse(), Ok(TextEncoding::Ascii));
    assert_eq!("windows-1252".parse(), Ok(TextEncoding::Windows1252));
    assert_eq!("utf-8".parse(), Ok(TextEncoding::Utf8));
    assert!("latin1".parse::<TextEncoding>().is_err());
    assert!("cp1252".parse::<TextEncoding>().is_err());
}

proptest! {
    #[test]
    fn reading_text_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
        for encoding in [TextEncoding::Ascii, TextEncoding::Windows1252, TextEncoding::Utf8] {
            let _ = encoding.decode(&bytes);
        }
    }

    #[test]
    fn selecting_a_character_never_panics(
        name in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..64),
            prop::collection::vec(any::<u8>(), 10),
        ],
    ) {
        let mut body = vec![0x03];
        body.extend(name);
        let packet = Packet::short(0xF3, &body)?;
        for encoding in [TextEncoding::Ascii, TextEncoding::Windows1252, TextEncoding::Utf8] {
            prop_assert!(!matches!(read(&packet, encoding), Ok(None)));
        }
    }

    #[test]
    fn reading_login_text_never_panics(
        fields in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..64),
            prop::collection::vec(any::<u8>(), 45),
        ],
    ) {
        let mut body = vec![0x01];
        body.extend(fields);
        let arbitrary_login = Packet::encrypted_short(0xF1, &body)?;
        let valid_login = login("test", "").write(TextEncoding::Ascii)?;
        if let Some(account) = body.get_mut(1..11) {
            // Let the reader reach the arbitrary password even in ASCII.
            account.copy_from_slice(&valid_login.body()[1..11]);
        }
        let readable_account = Packet::encrypted_short(0xF1, &body)?;

        for encoding in [TextEncoding::Ascii, TextEncoding::Windows1252, TextEncoding::Utf8] {
            prop_assert!(!matches!(read(&arbitrary_login, encoding), Ok(None)));
            prop_assert!(!matches!(read(&readable_account, encoding), Ok(None)));
        }
    }

}
