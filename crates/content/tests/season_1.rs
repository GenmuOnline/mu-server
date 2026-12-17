use std::path::Path;

use content::{Generation, load};
use game::{Cell, MapNumber};

#[test]
fn reads_the_generation() {
    let generation = load_season();
    assert_eq!(generation.name, "season-1");
    assert_eq!(generation.protocol, "webzen-1.02i");
    assert_eq!(generation.walk_receive_interval, std::time::Duration::from_millis(100));
    assert_eq!(generation.characters.per_account, 5);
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
    match load(&folder) {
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
fn the_dark_lord_grows_with_its_own_rates_and_uses_command_for_bp() {
    let generation = load_season();
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_lord")
        .unwrap();
    assert_eq!([class.health_per_level, class.mana_per_level], [1.5, 1.0]);
    assert_eq!([class.health_per_vitality, class.mana_per_energy], [2.0, 1.5]);
    assert_eq!(class.bp_weights, [30, 20, 10, 15, 30]);
}
