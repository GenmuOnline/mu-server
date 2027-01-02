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

#[sqlx::test(migrations = false)]
async fn named_item_options_preserve_migrated_attributes_and_inventory_bytes(pool: sqlx::PgPool) {
    let migrations = sqlx::migrate!("../../crates/storage/migrations");
    migrations.run_to(13, &pool).await.unwrap();
    seed_named_option_upgrade(&pool).await;
    sqlx::raw_sql("
        INSERT INTO items (character_id, location, slot, definition, level, durability)
        SELECT id, 'inventory', seed.slot, 'wings_of_dragon', 0, 20 FROM characters
        CROSS JOIN (VALUES (8), (9)) AS seed(slot);
        INSERT INTO item_options (item_id, definition, rank)
        SELECT items.id, 'wing_special', seed.rank FROM items JOIN (VALUES (8, 32), (9, 39)) AS seed(slot, rank) USING (slot);
    ").execute(&pool).await.unwrap();
    migrations.run(&pool).await.unwrap();

    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();
    let catalog = generation.items();
    let cases = [
        (
            "kris",
            &[
                (OptionKind::Luck, 1),
                (OptionKind::Additional, 7),
                (OptionKind::Excellent, 63),
            ][..],
        ),
        ("small_axe", &[(OptionKind::Excellent, 6)][..]),
        ("short_bow", &[(OptionKind::Skill, 1), (OptionKind::Excellent, 32)][..]),
        ("short_sword", &[(OptionKind::Additional, 2)][..]),
        (
            "small_shield",
            &[(OptionKind::Additional, 4), (OptionKind::Excellent, 63)][..],
        ),
        (
            "wings_of_dragon",
            &[(OptionKind::Additional, 3), (OptionKind::WingSpecial, 0x27)][..],
        ),
        (
            "wings_of_dragon",
            &[(OptionKind::Additional, 2), (OptionKind::WingSpecial, 0x01)][..],
        ),
        (
            "wings_of_dragon",
            &[(OptionKind::Additional, 1), (OptionKind::WingSpecial, 0x20)][..],
        ),
        ("wings_of_dragon", &[(OptionKind::WingSpecial, 0x20)][..]),
        ("wings_of_dragon", &[(OptionKind::WingSpecial, 0x27)][..]),
    ];
    for (slot, (key, old_options)) in (0_i16..).zip(cases) {
        assert_migrated_option(&pool, catalog, slot, key, old_options).await;
    }
}

async fn assert_migrated_option(
    pool: &sqlx::PgPool,
    catalog: &game::items::ItemCatalog,
    slot: i16,
    key: &str,
    old_options: &[(OptionKind, u8)],
) {
    let definition = catalog.get(key).unwrap();
    let before = example_instance(definition, 0, 20, old_options);
    let rows = migrated_options(pool, slot).await;
    let mut named = definition.named_options(&before).unwrap();
    named.sort_unstable();
    assert_eq!(
        rows.iter()
            .map(|(name, rank)| (name.as_str(), u8::try_from(*rank).unwrap()))
            .collect::<Vec<_>>(),
        named,
        "{key}"
    );
    let after = crate::character_inventory::item_instance(
        catalog,
        storage::StoredItem {
            id: storage::ItemId::from_u128(1),
            slot: storage::ItemSlot::Inventory(u8::try_from(slot).unwrap()),
            definition: key.into(),
            level: 0,
            durability: 20,
            options: rows
                .into_iter()
                .map(|(definition, rank)| storage::StoredItemOption {
                    definition,
                    rank: u8::try_from(rank).unwrap(),
                })
                .collect(),
        },
    )
    .unwrap();
    assert_eq!(after, before, "{key}");
    assert_eq!(
        definition.attributes(&after, catalog.durability_rules()).unwrap(),
        definition.attributes(&before, catalog.durability_rules()).unwrap(),
        "{key}"
    );
    assert_eq!(
        inventory_bytes(Item {
            definition,
            instance: &after
        })
        .unwrap(),
        inventory_bytes(Item {
            definition,
            instance: &before
        })
        .unwrap(),
        "{key}"
    );
}

#[sqlx::test(migrations = false)]
async fn named_item_options_roll_back_when_a_legacy_row_is_unrecognized(pool: sqlx::PgPool) {
    assert_option_upgrade_rollback(&pool, 3, "short_sword", "wing_special", 8).await;
}

#[sqlx::test(migrations = false)]
async fn named_item_options_roll_back_when_the_definition_does_not_grant_a_skill(pool: sqlx::PgPool) {
    assert_option_upgrade_rollback(&pool, 0, "kris", "skill", 1).await;
}

async fn assert_option_upgrade_rollback(pool: &sqlx::PgPool, slot: i16, key: &str, option: &str, rank: i16) {
    let migrations = sqlx::migrate!("../../crates/storage/migrations");
    migrations.run_to(13, pool).await.unwrap();
    seed_named_option_upgrade(pool).await;
    let id: String = sqlx::query_scalar(
        "INSERT INTO item_options SELECT id, $2, $3 FROM items WHERE slot = $1 RETURNING item_id::text",
    )
    .bind(slot)
    .bind(option)
    .bind(rank)
    .fetch_one(pool)
    .await
    .unwrap();
    let before = all_upgrade_options(pool).await;
    let error = migrations.run(pool).await.unwrap_err().to_string();
    assert!(
        error.contains(&format!("item {id} ({key}), option {option} with rank {rank}")),
        "{error}"
    );
    assert_migration_14_rolled_back(pool, &before).await;
}

async fn assert_migration_14_rolled_back(pool: &sqlx::PgPool, before: &[(i16, String, i16)]) {
    assert_eq!(all_upgrade_options(pool).await, before);
    let installed: Option<i64> = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(installed, Some(13));
    let constraint_left_behind: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_constraint WHERE conname = 'item_options_named_rank_check')")
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(!constraint_left_behind);
}

#[test]
fn named_item_options_reject_conflicting_families() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();
    for options in [
        [("additional_damage", 2), ("additional_life_recovery", 3)],
        [("excellent_rate", 1), ("wing_maximum_life", 1)],
        [("wing_additional_damage_selected", 1), ("additional_damage", 2)],
        [("wing_additional_damage_selected", 1), ("additional_life_recovery", 2)],
        [("additional_damage", 2), ("wing_additional_damage_selected", 1)],
        [("additional_life_recovery", 2), ("wing_additional_damage_selected", 1)],
    ] {
        let item = storage::StoredItem {
            id: storage::ItemId::from_u128(1),
            slot: storage::ItemSlot::Equipment(7),
            definition: "wings_of_dragon".into(),
            level: 0,
            durability: 20,
            options: options
                .map(|(definition, rank)| storage::StoredItemOption {
                    definition: definition.into(),
                    rank,
                })
                .into(),
        };
        let error = crate::character_inventory::item_instance(generation.items(), item)
            .unwrap_err()
            .to_string();
        assert!(error.contains("incompatible"), "{error}");
    }
}

#[test]
fn named_item_options_write_an_ungraded_wing_selector_without_inventing_a_grade() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .unwrap()
        .generation;
    let definition = generation.items().get("wings_of_dragon").unwrap();
    for mask in [0x20, 0x27] {
        let instance = example_instance(definition, 0, 20, &[(OptionKind::WingSpecial, mask)]);
        let rows = crate::character_inventory::stored_options(definition, &instance).unwrap();
        assert_eq!(rows.len(), if mask == 0x20 { 1 } else { 4 });
        assert!(
            rows.iter()
                .any(|row| row.definition == "wing_additional_damage_selected" && row.rank == 1)
        );
        assert_eq!(
            &inventory_bytes(Item {
                definition,
                instance: &instance
            })
            .unwrap(),
            &[5, 0, 20, mask, 0, 0xc0, 0]
        );
    }
}

async fn seed_named_option_upgrade(pool: &sqlx::PgPool) {
    sqlx::raw_sql("
        INSERT INTO accounts (login_name, password_hash, email) VALUES ('keeper', '$argon2id$fixture', 'keeper@example.test');
        INSERT INTO characters (account_id, name, class, slot, level, experience, strength, agility, vitality, energy,
                                map_number, position_x, position_y, facing_direction, current_health, current_mana)
        SELECT id, 'Keeper', 'dark_knight', 0, 1, 0, 28, 20, 25, 10, 0, 125, 125, 0, 100, 20 FROM accounts;
        INSERT INTO items (character_id, location, slot, definition, level, durability)
        SELECT characters.id, 'inventory', seed.slot, seed.definition, 0, 20 FROM characters
        CROSS JOIN (VALUES (0, 'kris'), (1, 'small_axe'), (2, 'short_bow'), (3, 'short_sword'),
                           (4, 'small_shield'), (5, 'wings_of_dragon'), (6, 'wings_of_dragon'), (7, 'wings_of_dragon')) AS seed(slot, definition);
        INSERT INTO item_options (item_id, definition, rank)
        SELECT items.id, seed.definition, seed.rank FROM items JOIN
        (VALUES (0, 'luck', 1), (0, 'additional', 7), (0, 'excellent', 63), (1, 'excellent', 6),
                (2, 'skill', 1), (2, 'excellent', 32), (3, 'additional', 2), (4, 'additional', 4),
                (4, 'excellent', 63), (5, 'additional', 3), (5, 'wing_special', 39),
                (6, 'additional', 2), (6, 'wing_special', 1), (7, 'additional', 1), (7, 'wing_special', 32)) AS seed(slot, definition, rank) USING (slot);
    ").execute(pool).await.unwrap();
}

async fn migrated_options(pool: &sqlx::PgPool, slot: i16) -> Vec<(String, i16)> {
    sqlx::query_as("SELECT o.definition, o.rank FROM item_options o JOIN items i ON i.id = o.item_id WHERE i.slot = $1 ORDER BY o.definition")
        .bind(slot).fetch_all(pool).await.unwrap()
}

async fn all_upgrade_options(pool: &sqlx::PgPool) -> Vec<(i16, String, i16)> {
    sqlx::query_as("SELECT i.slot, o.definition, o.rank FROM item_options o JOIN items i ON i.id = o.item_id ORDER BY i.slot, o.definition")
        .fetch_all(pool).await.unwrap()
}
