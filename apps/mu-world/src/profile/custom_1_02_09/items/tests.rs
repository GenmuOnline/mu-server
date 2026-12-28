use super::{Equipment, LiveItemFlags, appearance_equipment, creation_equipment, expand_inventory, list_equipment};
use super::{Item, ItemWireError, inventory_bytes, shown_equipment, zen_floor_bytes};
use game::items::{ClientItem, ItemDefinition, ItemInstance, ItemKey, OptionKind, Requirements};

#[test]
fn inventory_reads_both_live_flags_independently_of_excellent_options() {
    assert_eq!(
        expand_inventory([0x0B, 0x44, 0x01, 0xC1], LiveItemFlags::new(0x85)),
        [0x2B, 0x44, 0x01, 0x41, 0x05, 0x80, 0x00],
    );
}

// The client reads 24 bits of the amount, so a larger pile is drawn at the most it can show.
#[test]
fn a_pile_of_zen_is_drawn_with_its_amount_up_to_what_the_client_reads() {
    assert_eq!(zen_floor_bytes(60_007), [0x0f, 0x00, 0xea, 0x00, 0x67, 0xe0, 0x00]);
    assert_eq!(zen_floor_bytes(74_565), [0x0f, 0x01, 0x23, 0x00, 0x45, 0xe0, 0x00]);
    assert_eq!(zen_floor_bytes(16_777_215), [0x0f, 0xff, 0xff, 0x00, 0xff, 0xe0, 0x00]);
    assert_eq!(zen_floor_bytes(16_777_216), [0x0f, 0xff, 0xff, 0x00, 0xff, 0xe0, 0x00]);
}

#[test]
fn an_empty_character_has_three_wire_equipment_representations() {
    let empty: Equipment<'_> = [None; 12];
    assert_eq!(creation_equipment(&empty).unwrap(), [0xFF; 24]);
    assert_eq!(
        list_equipment(&empty).unwrap(),
        [
            0xFF, 0xF0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0xF8, 0, 0, 0xF0, 0xFF, 0xFF, 0xFF, 0xF0, 0
        ]
    );
    assert_eq!(
        appearance_equipment(&empty).unwrap(),
        [
            0xFF, 0xF0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0xF8, 0, 0, 0xF0, 0xFF, 0xFF, 0xFF, 0xF0, 0
        ]
    );
}

#[test]
fn inventory_encodes_a_fixed_box_variant_at_its_client_level() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("season 1");
    for (name, level_byte) in [("box_of_luck", 0), ("box_of_kundun_1", 0x40)] {
        let definition = generation.items().get(name).expect("valid catalog entry");
        let instance = example_instance(definition, 0, 1, &[]);
        let item = Item {
            definition,
            instance: &instance,
        };
        assert_eq!(inventory_bytes(item).unwrap(), [11, level_byte, 1, 0, 0, 0xE0, 0]);
    }
}

#[test]
fn inventory_reproduces_the_captured_weapon_and_armor() {
    let capture = fixture(include_str!(
        "../../../../../../tests/fixtures/gameserver/server-inventory-f310.hex"
    ));
    let [weapon, _, chest, ..] = worn_definitions();
    let weapon_instance = example_instance(
        &weapon,
        13,
        115,
        &[
            (OptionKind::Skill, 1),
            (OptionKind::Luck, 1),
            (OptionKind::Additional, 7),
        ],
    );
    let chest_instance = example_instance(&chest, 13, 106, &[(OptionKind::Luck, 1), (OptionKind::Additional, 7)]);
    assert_eq!(
        &inventory_bytes(Item {
            definition: &weapon,
            instance: &weapon_instance
        })
        .unwrap(),
        &capture[7..14]
    );
    assert_eq!(
        &inventory_bytes(Item {
            definition: &chest,
            instance: &chest_instance
        })
        .unwrap(),
        &capture[23..30]
    );
}

#[test]
fn character_creation_encodes_the_dataserver_starter_pairs() {
    let capture = fixture(include_str!(
        "../../../../../../tests/fixtures/gameserver/server-char-create-equipped-f301.hex"
    ));
    let axe = example_definition(1, 0);
    let instance = example_instance(&axe, 0, 18, &[]);
    let mut equipment = [None; 12];
    equipment[0] = Some(Item {
        definition: &axe,
        instance: &instance,
    });
    assert_eq!(creation_equipment(&equipment).unwrap(), capture[19..43]);
}

#[test]
fn list_and_live_appearance_use_their_respective_companion_and_set_flags() {
    let selection = fixture(include_str!(
        "../../../../../../tests/fixtures/gameserver/server-char-list-f300.hex"
    ));
    let appearance = fixture(include_str!(
        "../../../../../../tests/fixtures/gameserver/server-viewport-create-equipped-12.hex"
    ));
    let definitions = worn_definitions();
    let slots = [0, 2, 3, 4, 5, 8];
    let levels = [13, 13, 13, 4, 13, 0];
    let instances =
        std::array::from_fn::<_, 6, _>(|index| example_instance(&definitions[index], levels[index], 1, &[]));
    let mut equipment = [None; 12];
    for (index, slot) in slots.into_iter().enumerate() {
        equipment[slot] = Some(Item {
            definition: &definitions[index],
            instance: &instances[index],
        });
    }
    assert_eq!(list_equipment(&equipment).unwrap(), selection[23..40]);
    assert_eq!(appearance_equipment(&equipment).unwrap(), appearance[10..27]);
}

#[test]
fn live_appearance_encodes_an_excellent_flag_for_each_hand_and_armor_slot() {
    let definition = example_definition(0, 16);
    let instance = example_instance(&definition, 0, 1, &[(OptionKind::Excellent, 0x21)]);
    let item = Item {
        definition: &definition,
        instance: &instance,
    };
    let flags = [0x04, 0x02, 0x80, 0x40, 0x20, 0x10, 0x08, 0, 0, 0, 0, 0];
    for (slot, flag) in flags.into_iter().enumerate() {
        let mut equipment = [None; 12];
        equipment[slot] = Some(item);
        assert_eq!(appearance_equipment(&equipment).unwrap()[9], flag, "slot {slot}");
    }
}

#[test]
fn live_appearance_combines_excellent_flags_while_selection_marks_the_companion() {
    let definition = example_definition(0, 16);
    let instance = example_instance(&definition, 0, 1, &[(OptionKind::Excellent, 1)]);
    let companion = example_definition(13, 1);
    let companion_instance = example_instance(&companion, 0, 1, &[]);
    let item = Item {
        definition: &definition,
        instance: &instance,
    };
    let mut equipment = [None; 12];
    equipment[0] = Some(item);
    equipment[6] = Some(item);
    equipment[8] = Some(Item {
        definition: &companion,
        instance: &companion_instance,
    });
    assert_eq!(list_equipment(&equipment).unwrap()[9], 1);
    assert_eq!(appearance_equipment(&equipment).unwrap()[9], 0x0C);
}

fn worn_definitions() -> [ItemDefinition; 6] {
    [(0, 16), (7, 16), (8, 16), (9, 1), (10, 16), (13, 1)].map(|(group, number)| example_definition(group, number))
}

fn example_definition(group: u8, number: u8) -> ItemDefinition {
    ItemDefinition {
        key: ItemKey(format!("item_{group}_{number}")),
        client: ClientItem {
            group,
            number,
            level: None,
        },
        size: [1, 1],
        durability: 120,
        base_level: 6,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 13,
        upgrade_profile: None,
        options: [
            OptionKind::Skill,
            OptionKind::Luck,
            OptionKind::Additional,
            OptionKind::Excellent,
        ]
        .into(),
        resistance: [0; 4],
        skill: None,
    }
}

fn example_instance(
    definition: &ItemDefinition,
    level: u8,
    durability: u8,
    options: &[(OptionKind, u8)],
) -> ItemInstance {
    ItemInstance {
        definition: definition.key.clone(),
        level,
        durability,
        options: options.iter().copied().collect(),
    }
}

fn fixture(data: &str) -> Vec<u8> {
    data.lines()
        .find(|line| !line.starts_with('#'))
        .unwrap()
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn a_dark_lords_left_hand_uses_the_clients_compact_raven_code() {
    let raven = example_definition(13, 5);
    let instance = example_instance(&raven, 0, 1, &[]);
    let item = Item {
        definition: &raven,
        instance: &instance,
    };
    let mut equipment = [None; 12];
    equipment[1] = Some(item);
    for bytes in [
        list_equipment(&equipment).unwrap(),
        appearance_equipment(&equipment).unwrap(),
    ] {
        assert_eq!([bytes[1], bytes[12], bytes[15]], [0x05, 0xaf, 0x00]);
    }
    assert_eq!(inventory_bytes(item).unwrap(), [0x05, 0, 1, 0, 0, 0xd0, 0]);
}

#[test]
fn a_neighbor_sees_a_compact_level_and_equipment_slot() {
    let definition = example_definition(8, 16);
    let instance = example_instance(
        &definition,
        9,
        115,
        &[(OptionKind::Luck, 1), (OptionKind::Additional, 7)],
    );
    let item = Item {
        definition: &definition,
        instance: &instance,
    };

    let shown = shown_equipment(1, Some(item)).unwrap();

    assert_eq!(shown, [0x10, 0x15, 0x73, 0x40, 0, 0x80, 0]);
}

#[test]
fn a_neighbor_sees_the_equipment_slot_empty_after_removal() {
    let shown = shown_equipment(1, None).unwrap();

    assert_eq!(shown, [0xFF, 0x10, 0, 0xFF, 0, 0xFF, 0]);
}

#[test]
fn a_backpack_slot_cannot_be_shown_as_equipment() {
    assert!(matches!(
        shown_equipment(12, None),
        Err(ItemWireError::EquipmentSlot(12))
    ));
}
