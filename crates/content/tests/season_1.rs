use std::path::Path;

use content::{Generation, load_for_world};
use game::{Cell, MapNumber};

mod support;

#[test]
fn reads_the_generation() {
    let generation = load_season();
    assert_eq!(generation.name, "season-1");
    assert_eq!(generation.protocol, "custom-1.02.09");
    assert_eq!(generation.walk_receive_interval, std::time::Duration::from_millis(100));
    assert_eq!(generation.characters.per_account, 5);
    assert_eq!(generation.characters.unrendered_name_parts, ["webzen"]);
    assert_eq!(generation.characters.name_pattern, "^[A-Za-z0-9]{3,10}$");
}

#[test]
fn season_1_limits_walk_requests_to_14_steps_on_both_maps() {
    let generation = load_season();
    for map in [MapNumber(0), MapNumber(3)] {
        assert_eq!(generation.maps[&map].longest_path_steps, 14);
    }
}

#[test]
fn lorencia_is_the_original_terrain() {
    let generation = load_season();
    let lorencia = &generation.maps[&MapNumber(0)].terrain;
    let safe = Cell { x: 133, y: 127 };
    assert!(lorencia.is_safe(safe));
    assert!(lorencia.can_walk(safe));
    assert!(lorencia.can_walk(Cell { x: 182, y: 128 }));
    assert!(!lorencia.can_walk(Cell { x: 0, y: 0 }));
}

#[test]
fn noria_contains_the_fairy_elf_safe_spawn() {
    let generation = load_season();
    let noria = &generation.maps[&MapNumber(3)].terrain;
    let spawn = Cell { x: 175, y: 112 };
    assert!(noria.is_safe(spawn));
    assert!(noria.can_walk(spawn));
}

#[test]
fn the_classes_are_born_with_the_original_numbers() {
    let generation = load_season();
    for (key, stats, health, mana) in [
        ("dark_wizard", [18, 18, 15, 30, 0], 60.0, 60.0),
        ("dark_knight", [28, 20, 25, 10, 0], 110.0, 20.0),
        ("fairy_elf", [22, 25, 20, 15, 0], 80.0, 30.0),
        ("magic_gladiator", [26, 26, 26, 26, 0], 110.0, 60.0),
    ] {
        let class = generation.classes.iter().find(|class| class.key.0 == key).unwrap();
        assert_eq!(
            [
                class.strength,
                class.agility,
                class.vitality,
                class.energy,
                class.command
            ],
            stats,
            "{key}"
        );
        assert_eq!([class.health, class.mana], [health, mana], "{key}");
    }
}

#[test]
fn the_example_starts_each_class_with_its_configured_equipment() {
    let generation = load_season();
    for (key, expected) in [
        ("dark_wizard", &[][..]),
        ("dark_knight", &[(0, "small_axe")][..]),
        ("fairy_elf", &[(0, "arrow"), (1, "short_bow")][..]),
        ("magic_gladiator", &[(0, "short_sword"), (1, "small_shield")][..]),
        ("dark_lord", &[(0, "short_sword"), (1, "small_shield")][..]),
    ] {
        let class = generation.classes.iter().find(|class| class.key.0 == key).unwrap();
        let actual = class
            .starter_items
            .iter()
            .map(|(slot, instance)| (*slot, instance.definition.0.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{key}");
    }
}

#[test]
fn one_server_can_remove_a_starter_kit_without_changing_another_servers_kit() {
    let directory = support::TestDirectory::new().unwrap();
    let first = directory.path().join("first.toml");
    let second = directory.path().join("second.toml");
    std::fs::write(&first, "[[class]]\nkey = 'dark_knight'\nstarter_items = []\n").unwrap();
    std::fs::write(&second, "[[class]]\nkey = 'dark_knight'\nhealth = 120.0\n").unwrap();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let knight = |settings: &Path| {
        let generation = load_for_world(&folder, "repack-1.02i", Some(settings), None)
            .map(|server| server.generation)
            .expect("season settings");
        generation
            .classes
            .into_iter()
            .find(|class| class.key.0 == "dark_knight")
            .unwrap()
    };
    assert!(knight(&first).starter_items.is_empty());
    assert_eq!(knight(&second).starter_items[&0].definition.0, "small_axe");
}

#[test]
fn a_server_can_put_an_item_in_the_backpack_with_its_own_level_and_durability() {
    let directory = support::TestDirectory::new().unwrap();
    let settings = directory.path().join("world.toml");
    std::fs::write(
        &settings,
        "[[class]]\nkey = 'dark_wizard'\nstarter_items = [{ slot = 12, item = 'kris', level = 3, durability = 9, options = { luck = 1 } }]\n",
    ).unwrap();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = load_for_world(&folder, "repack-1.02i", Some(&settings), None)
        .map(|server| server.generation)
        .expect("season settings");
    let wizard = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_wizard")
        .unwrap();
    let item = &wizard.starter_items[&12];
    assert_eq!(item.definition.0, "kris");
    assert_eq!([item.level, item.durability], [3, 9]);
    assert_eq!(item.options[&game::items::OptionKind::Luck], 1);
}

#[test]
fn a_server_cannot_configure_invalid_starter_slots() {
    let directory = support::TestDirectory::new().unwrap();
    let settings = directory.path().join("world.toml");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    for (items, reason) in [
        ("{ slot = 76, item = 'kris' }", "invalid starter slot 76"),
        ("{ slot = 68, item = 'kris' }", "outside the grid"),
        (
            "{ slot = 67, item = 'kris' }, { slot = 75, item = 'box_of_luck' }",
            "overlaps",
        ),
        (
            "{ slot = 0, item = 'small_axe' }, { slot = 0, item = 'small_axe' }",
            "duplicate starter slot 0",
        ),
        ("{ slot = 2, item = 'small_axe' }", "does not fit equipment slot 2"),
        ("{ slot = 1, item = 'short_bow' }", "class cannot wear the item"),
        (
            "{ slot = 0, item = 'kris', level = 3 }",
            "does not meet the requirements",
        ),
    ] {
        std::fs::write(
            &settings,
            format!("[[class]]\nkey = 'dark_knight'\nstarter_items = [{items}]\n"),
        )
        .unwrap();
        let error = load_for_world(&folder, "repack-1.02i", Some(&settings), None)
            .map(|server| server.generation)
            .expect_err("invalid settings")
            .to_string();
        assert!(error.contains("world.toml:3:") && error.contains(reason), "{error}");
    }
}

#[test]
fn the_dark_lord_is_born_with_the_official_numbers() {
    let generation = load_season();
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_lord")
        .unwrap();
    assert_eq!(
        [
            class.strength,
            class.agility,
            class.vitality,
            class.energy,
            class.command
        ],
        [26, 20, 20, 15, 25]
    );
}

#[test]
fn a_magic_gladiator_needs_a_character_of_level_220() {
    let generation = load_season();
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "magic_gladiator")
        .unwrap();
    assert_eq!(class.needs_a_character_of_level, Some(220));
}

fn load_season() -> Generation {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    match load_for_world(&folder, "repack-1.02i", None, None).map(|server| server.generation) {
        Ok(generation) => generation,
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn the_dark_lords_health_and_mana_match_the_gameserver_example() {
    let generation = load_season();
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_lord")
        .unwrap();
    assert_eq!([class.health, class.mana], [110.0, 60.0]);
}

#[test]
fn the_dark_lord_grows_with_its_own_rates_and_command_adds_no_bp() {
    let generation = load_season();
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_lord")
        .unwrap();
    assert_eq!([class.health_per_level, class.mana_per_level], [1.5, 1.0]);
    assert_eq!([class.health_per_vitality, class.mana_per_energy], [2.0, 1.5]);
    assert_eq!(class.bp_weights, [30, 20, 10, 15, 0]);
}

#[test]
fn configured_npcs_are_on_walkable_cells_on_both_maps() {
    let generation = load_season();
    let expected = [
        ("lorencia_shop", 0, 116, 141, 251),
        ("lorencia_vault", 0, 147, 145, 240),
        ("noria_shop", 3, 173, 125, 242),
        ("noria_vault", 3, 172, 96, 240),
        ("lorencia_potions", 0, 127, 86, 253),
        ("noria_craftsman", 3, 195, 124, 243),
        ("lorencia_bar", 0, 123, 133, 255),
    ];
    assert_eq!(generation.npcs.len(), expected.len());
    for (key, map, x, y, class) in expected {
        let npc = generation.npcs.iter().find(|npc| npc.key == key).unwrap();
        assert_eq!((npc.map, npc.cell, npc.class), (MapNumber(map), Cell { x, y }, class));
        assert!(generation.maps[&npc.map].terrain.can_walk(npc.cell));
    }
}

#[test]
fn example_shops_offer_plain_full_durability_gear_at_client_prices() {
    let generation = load_season();
    for key in ["lorencia", "noria"] {
        let shop = &generation.shops[key];
        for (slot, name, durability, price) in [(0, "kris", 20, 240), (1, "small_axe", 18, 84)] {
            let entry = &shop.entries[&slot];
            assert_eq!(entry.item.definition.0, name);
            assert_eq!(entry.item.level, 0);
            assert!(entry.item.options.is_empty());
            assert_eq!(entry.item.durability, durability);
            assert_eq!(entry.buy_price, price);
        }
    }
}
