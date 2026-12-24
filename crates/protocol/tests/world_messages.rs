use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{
    CharacterList, CharacterListCharacter, Chat, ClientMessage, Notice, PickUpResult, PlayersAppear, SkillList,
    ZenBalance, read,
};
use protocol::profiles::custom_1_02_09::{ListedSkill, MAX_CHARACTER_NAME_BYTES};
use protocol::{Packet, TextEncoding};

#[test]
fn pickup_results_preserve_item_bytes_and_do_not_read_zen_balances() {
    let pickup = PickUpResult {
        result: 12,
        item: [0, 1, 2, 3, 4, 5, 6],
    };
    let packet = pickup.write().unwrap();
    assert_eq!(packet.as_bytes(), [0xc3, 11, 0x22, 12, 0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(PickUpResult::read(&packet).unwrap(), Some(pickup));
    let refused = PickUpResult {
        result: 0xff,
        item: [0; 7],
    }
    .write()
    .unwrap();
    assert_eq!(refused.as_bytes(), [0xc3, 11, 0x22, 0xff, 0, 0, 0, 0, 0, 0, 0]);
    let balance = ZenBalance { zen: 42 }.write().unwrap();
    assert_eq!(PickUpResult::read(&balance).unwrap(), None);
    let reserved = Packet::encrypted_short(0x22, &[0xfe, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(PickUpResult::read(&reserved).unwrap(), None);
}

#[test]
fn writes_the_client_facing_zen_balance() {
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-zen-balance-22-fe.hex");
    let balance = ZenBalance { zen: 19_088_743 };
    assert_eq!(balance.write().unwrap().as_bytes(), fixture_bytes(fixture).unwrap());
}

fn listed(position: u8, skill: u8, level: u8) -> ListedSkill {
    ListedSkill { position, skill, level }
}

#[test]
fn the_captured_skill_list_is_written_byte_by_byte() {
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-skill-list-f311.hex");
    let list = SkillList::Full(vec![
        listed(0, 44, 0),
        listed(1, 47, 0),
        listed(2, 48, 0),
        listed(3, 41, 0),
        listed(4, 22, 13),
    ]);
    assert_eq!(list.write().unwrap().as_bytes(), fixture_bytes(fixture).unwrap());
}

#[test]
fn the_captured_skill_addition_is_written_byte_by_byte() {
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-skill-learned-f311.hex");
    let added = SkillList::Added(listed(4, 22, 13));
    assert_eq!(added.write().unwrap().as_bytes(), fixture_bytes(fixture).unwrap());
}

#[test]
fn an_empty_skill_list_has_only_its_count() {
    let packet = SkillList::Full(Vec::new()).write().unwrap();
    assert_eq!(packet.as_bytes(), [0xC1, 5, 0xF3, 0x11, 0]);
}

#[test]
fn a_full_list_of_twenty_skills_fits_one_short_packet() {
    let skills = (0..20).map(|place| listed(place, place + 1, 0)).collect();
    let packet = SkillList::Full(skills).write().unwrap();
    assert_eq!(packet.as_bytes()[..5], [0xC1, 65, 0xF3, 0x11, 20]);
    assert_eq!(packet.as_bytes()[62..], [19, 20, 4]);
}

#[test]
fn a_removed_skill_carries_its_level_like_an_addition() {
    let removed = SkillList::Removed(listed(4, 22, 13));
    assert_eq!(
        removed.write().unwrap().as_bytes(),
        [0xC1, 8, 0xF3, 0x11, 0xFF, 4, 22, 0x68]
    );
}

#[test]
fn a_skill_level_that_does_not_fit_its_byte_is_refused() {
    let refused = WriteError::ValueTooBig {
        message: "SkillList",
        field: "level",
        value: 32,
        max: 31,
    };
    assert_eq!(SkillList::Added(listed(0, 22, 32)).write(), Err(refused.clone()));
    assert_eq!(SkillList::Removed(listed(0, 22, 32)).write(), Err(refused));
}

#[test]
fn receives_the_chat_command_from_its_reconstructed_frame() {
    let fixture = include_str!("../../../tests/fixtures/gameserver/client-chat-00.hex");
    let bytes = fixture_bytes(fixture).unwrap();
    let packet = protocol::split(&mut bytes::BytesMut::from(bytes.as_slice()), 255)
        .unwrap()
        .unwrap();
    assert_eq!(
        read(&packet, TextEncoding::Ascii),
        Ok(Some(ClientMessage::Chat(Chat {
            text: "/move Tester 3 120 130".to_owned(),
        })))
    );
}

#[test]
fn writes_a_notice_in_the_captured_chat_format() {
    let notice = Notice {
        text: "Bienvenido a Mu Baires 3".to_owned(),
    };
    let packet = notice.write(TextEncoding::Ascii).unwrap();
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-notice-0d.hex");
    assert_eq!(packet.as_bytes(), fixture_bytes(fixture).unwrap());
}

#[test]
fn a_notice_uses_the_servers_encoding() {
    let notice = Notice {
        text: "sesión".to_owned(),
    };

    assert_eq!(
        notice.write(TextEncoding::Windows1252).unwrap().as_bytes(),
        [
            0xC1, 20, 0x0D, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, b's', b'e', b's', b'i', 0xF3, b'n', 0
        ]
    );
}

#[test]
fn a_notice_with_an_unencodable_accent_is_refused() {
    let notice = Notice {
        text: "sesión".to_owned(),
    };

    assert_eq!(
        notice.write(TextEncoding::Ascii),
        Err(WriteError::UnencodableText {
            message: "Notice",
            field: "text",
            encoding: TextEncoding::Ascii,
        })
    );
}

#[test]
fn a_notice_can_fill_a_short_packet() {
    let notice = Notice { text: "ó".repeat(241) };

    assert_eq!(notice.write(TextEncoding::Windows1252).unwrap().as_bytes().len(), 255);
}

#[test]
fn a_notice_too_long_after_encoding_is_refused() {
    let notice = Notice { text: "ó".repeat(121) };

    assert_eq!(
        notice.write(TextEncoding::Utf8),
        Err(WriteError::TextTooLong {
            message: "Notice",
            field: "text",
            length: 242,
            max: 241,
        })
    );
}

#[test]
fn a_notice_does_not_write_an_embedded_terminator() {
    let notice = Notice {
        text: "A\0B".to_owned(),
    };

    assert_eq!(
        notice.write(TextEncoding::Ascii),
        Err(WriteError::EmbeddedNul {
            message: "Notice",
            field: "text",
        })
    );
}

#[test]
fn a_player_appears_with_its_name_in_the_servers_encoding() {
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-viewport-create-12.hex");
    let bytes = fixture_bytes(fixture).unwrap();
    let packet = Packet::long(0x12, &bytes[4..]).unwrap();
    let mut appearing = PlayersAppear::read(&packet, TextEncoding::Ascii).unwrap().unwrap();
    appearing.players[0].name = "José".to_owned();
    let packet = appearing.write(TextEncoding::Windows1252).unwrap();

    assert_eq!(&packet.as_bytes()[33..43], b"Jos\xE9\0\0\0\0\0\0");
}

#[test]
fn the_character_list_observes_the_profiles_name_limit() {
    let mut list = CharacterList {
        highest_class: 4,
        characters: vec![CharacterListCharacter {
            slot: 0,
            name: "ó".repeat(MAX_CHARACTER_NAME_BYTES),
            level: 1,
            flags: 0,
            class: 0,
            equipment: vec![0; 17],
            guild_status: 0,
        }],
    };
    assert!(list.write(TextEncoding::Windows1252).is_ok());

    list.characters[0].name.push('ó');
    assert!(matches!(
        list.write(TextEncoding::Windows1252),
        Err(WriteError::TextTooLong { .. })
    ));
}

#[test]
fn a_notice_can_be_read_from_the_capture() {
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-notice-0d.hex");
    let packet = Packet::short(0x0D, &fixture_bytes(fixture).unwrap()[3..]).unwrap();

    assert_eq!(
        Notice::read(&packet, TextEncoding::Ascii),
        Ok(Some(Notice {
            text: "Bienvenido a Mu Baires 3".to_owned(),
        }))
    );
}

fn fixture_bytes(fixture: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    fixture
        .lines()
        .find(|line| !line.starts_with('#'))
        .ok_or("fixture contains no packet")?
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| Ok(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?))
        .collect()
}

#[test]
fn character_creation_writes_the_mydll_layout_with_empty_equipment() {
    use protocol::profiles::custom_1_02_09::game::CreateCharacterResult;

    let created = CreateCharacterResult {
        result: 1,
        name: "Tester".to_owned(),
        slot: 0,
        level: 1,
        class: 0x20,
        equipment: vec![0xFF; 24],
    };
    let packet = created.write(TextEncoding::Ascii).unwrap();
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-char-create-result-f301.hex");
    assert_eq!(packet.as_bytes(), fixture_bytes(fixture).unwrap());
}

#[test]
fn the_inventory_keeps_the_long_encrypted_header_when_empty() {
    use protocol::profiles::custom_1_02_09::game::Inventory;

    let empty = Inventory { items: vec![] }.write().unwrap();
    assert_eq!(empty.as_bytes(), [0xC4, 0, 6, 0xF3, 0x10, 0]);
}

#[test]
fn the_inventory_reads_the_item_slots_from_the_capture() {
    use protocol::profiles::custom_1_02_09::game::Inventory;

    let fixture = include_str!("../../../tests/fixtures/gameserver/server-inventory-f310.hex");
    let captured = fixture_bytes(fixture).unwrap();
    let packet = Packet::encrypted_long(0xF3, &captured[4..]).unwrap();
    let inventory = Inventory::read(&packet).unwrap().unwrap();

    assert_eq!(inventory.items.len(), 37);
    assert_eq!(inventory.items[0].slot, 0);
    assert_eq!(inventory.items[0].item, [0x10, 0xEF, 0x73, 0x40, 0, 0, 0]);
    assert_eq!(inventory.items[36].slot, 0x3A);
}

#[test]
fn client_settings_ignore_the_nine_padding_bytes_sent_by_the_client() {
    use protocol::profiles::custom_1_02_09::game::{ClientSettings, SaveClientSettings};

    let settings = [0, 41, 48, 22, 0, 0, 0, 0, 0, 47, 9, 0, 4, 8, 4];
    let mut body = vec![0x30];
    body.extend(settings);
    body.extend([0xFF; 9]);
    let packet = Packet::short(0xF3, &body).unwrap();

    let request = SaveClientSettings::read(&packet).unwrap().unwrap();
    assert_eq!(request.settings, settings);
    let response = ClientSettings {
        settings: request.settings,
    }
    .write()
    .unwrap();
    assert_eq!(
        response.as_bytes(),
        [0xC1, 0x13, 0xF3, 0x30, 0, 41, 48, 22, 0, 0, 0, 0, 0, 47, 9, 0, 4, 8, 4]
    );
}

#[test]
fn client_settings_with_more_than_the_documented_padding_are_refused() {
    use protocol::profiles::custom_1_02_09::game::SaveClientSettings;

    let mut body = vec![0x30];
    body.extend([0; 25]);
    let packet = Packet::short(0xF3, &body).unwrap();

    assert!(SaveClientSettings::read(&packet).is_err());
}

#[test]
fn creation_writes_the_equipped_preview_in_dataserver_slot_order() {
    use protocol::profiles::custom_1_02_09::game::CreateCharacterResult;

    let mut equipment = vec![0xFF; 24];
    equipment[..2].copy_from_slice(&[0x20, 0]);
    let created = CreateCharacterResult {
        result: 1,
        name: "Tester".to_owned(),
        slot: 0,
        level: 1,
        class: 0x20,
        equipment,
    };
    let fixture = include_str!("../../../tests/fixtures/gameserver/server-char-create-equipped-f301.hex");
    assert_eq!(
        created.write(TextEncoding::Ascii).unwrap().as_bytes(),
        fixture_bytes(fixture).unwrap()
    );
}

#[test]
fn the_inventory_reencodes_all_captured_item_records_in_order() {
    use protocol::profiles::custom_1_02_09::game::Inventory;

    let fixture = include_str!("../../../tests/fixtures/gameserver/server-inventory-f310.hex");
    let captured = fixture_bytes(fixture).unwrap();
    let packet = Packet::encrypted_long(0xF3, &captured[4..]).unwrap();
    let inventory = Inventory::read(&packet).unwrap().unwrap();
    assert_eq!(&inventory.write().unwrap().as_bytes()[1..], &captured[1..]);
}
