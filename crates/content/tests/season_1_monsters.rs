use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;

use content::{Generation, load_for_world};
use game::{Attribute, Cell, Dice, MapNumber, MonsterKind, Spawn};

const LORENCIA: MapNumber = MapNumber(0);
const NORIA: MapNumber = MapNumber(3);

#[test]
fn bull_fighter_and_spider_keep_their_catalog_values() {
    let generation = load_season();
    let bull = kind(&generation, 0);
    let expected = MonsterKind {
        key: "bull_fighter".to_owned(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: positive(120),
        min_damage: 19,
        max_damage: 26,
        defense: 6,
        magic_defense: 0,
        accuracy: 30,
        evasion: 6,
        move_range: 3,
        attack_type: 0,
        attack_range: 1,
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: positive(130),
        money_rate: positive(10),
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    };
    assert_eq!(*bull, expected);
    let spider = kind(&generation, 3);
    assert_eq!((spider.level, spider.life.get()), (2, 40));
}

fn positive(value: u32) -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(value - 1)
}

#[test]
fn the_red_dragon_keeps_its_large_values() {
    let generation = load_season();
    let dragon = kind(&generation, 42);
    assert_eq!(dragon.life.get(), 9_999_999);
    assert_eq!((dragon.min_damage, dragon.max_damage), (99_999, 200_000));
    assert_eq!(dragon.defense, 500_000);
    assert_eq!(dragon.accuracy, 99_999);
    assert_eq!(dragon.attack_type, 150);
    assert_eq!(dragon.resistances, [9, 7, 9, 9]);
}

#[test]
fn lorencia_and_noria_spawn_the_recorded_populations() {
    let generation = load_season();
    assert_eq!(generation.monsters.len(), 18);
    assert_eq!(generation.spawns.len(), 26);
    let lorencia = [
        (0, 60),
        (1, 45),
        (2, 175),
        (3, 80),
        (4, 60),
        (5, 15),
        (6, 20),
        (7, 15),
        (9, 15),
        (14, 30),
        (42, 1),
    ];
    assert_eq!(population(&generation, LORENCIA), BTreeMap::from(lorencia));
    let noria = [(26, 45), (28, 65), (29, 55), (30, 55), (31, 70), (32, 70), (33, 55)];
    assert_eq!(population(&generation, NORIA), BTreeMap::from(noria));
}

#[test]
fn the_first_nine_rows_keep_fifteen_births_on_each_original_cell_in_order() {
    let generation = load_season();
    assert_eq!(generation.spawns[3].end, Cell { x: 93, y: 94 });
    assert_eq!(generation.spawns[4].end, Cell { x: 88, y: 128 });
    let rows = [
        (LORENCIA, 2, (178, 127)),
        (LORENCIA, 14, (133, 173)),
        (LORENCIA, 9, (131, 176)),
        (LORENCIA, 4, (92, 127)),
        (LORENCIA, 5, (89, 127)),
        (LORENCIA, 0, (180, 127)),
        (NORIA, 28, (156, 115)),
        (NORIA, 31, (155, 116)),
        (NORIA, 32, (207, 133)),
    ];
    for (spawn, (map, number, (x, y))) in generation.spawns[..9].iter().zip(rows) {
        assert_eq!(spawn.map, map);
        assert_eq!(spawn.monster, kind(&generation, number).key);
        assert_eq!((spawn.count.get(), spawn.distance), (15, 5));
        assert_eq!(spawn.birth_cells().collect::<Vec<_>>(), [Cell { x, y }]);
    }
}

#[test]
fn the_nine_one_cell_rows_roll_a_direction_only_for_the_budge_dragons() {
    let generation = load_season();
    let mut dice = Scripted::default();
    let mut facings = Vec::new();
    for (index, spawn) in generation.spawns[..9].iter().enumerate() {
        let rolls_before = dice.sides.len();
        facings.extend(spawn.birth_facings(&mut dice));
        let rolled = dice.sides.len() - rolls_before;
        assert_eq!(rolled, if index == 0 { 15 } else { 0 }, "spawn {index}");
    }
    assert_eq!(dice.sides, [8; 15]);
    assert_eq!(facings[..15], [3; 15]);
    assert_eq!(facings[15..], [0xFE; 120]);
    assert_eq!(
        spawn_at(&generation, LORENCIA, 0, Cell { x: 180, y: 127 })
            .facing
            .fixed(),
        Some(0xFE)
    );
}

#[test]
fn the_remaining_rows_keep_their_order_after_the_nine_one_cell_groups() {
    let generation = load_season();
    let expected = [
        (3, 180, 90),
        (2, 180, 90),
        (2, 135, 20),
        (0, 135, 20),
        (6, 95, 168),
        (14, 95, 168),
        (1, 8, 11),
        (4, 8, 11),
        (7, 8, 11),
        (42, 198, 108),
        (26, 128, 0),
        (28, 0, 0),
        (29, 0, 0),
        (30, 0, 128),
        (31, 0, 128),
        (32, 128, 128),
        (33, 0, 128),
    ];
    let rows = &generation.spawns[9..];
    assert_eq!(rows.len(), expected.len());
    for (spawn, (number, x, y)) in rows.iter().zip(expected) {
        assert_eq!(spawn.monster, kind(&generation, number).key);
        assert_eq!(spawn.start, Cell { x, y });
        assert_eq!(spawn.facing.fixed(), None);
    }
}

#[test]
fn the_wide_hound_area_keeps_its_bounds_and_cells() {
    let generation = load_season();
    let hound = spawn_at(&generation, LORENCIA, 1, Cell { x: 8, y: 11 });
    assert_eq!((hound.end, hound.distance), (Cell { x: 94, y: 244 }, 30));
    let terrain = &generation.maps[&LORENCIA].terrain;
    assert_eq!(hound.birth_cells().count(), 20_038);
    assert_eq!(
        hound.birth_cells().filter(|&cell| terrain.can_spawn(cell)).count(),
        17_990
    );
}

#[derive(Default)]
struct Scripted {
    sides: Vec<u32>,
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.sides.push(sides.get());
        3
    }
}

fn load_season() -> Generation {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    load_for_world(&folder, "repack-1.02i", None, None).unwrap_or_else(|error| panic!("{error}"))
}

fn kind(generation: &Generation, number: u16) -> &MonsterKind {
    let found = generation.monsters.iter().find(|kind| kind.number == number);
    found.unwrap_or_else(|| panic!("no monster number {number}"))
}

fn population(generation: &Generation, map: MapNumber) -> BTreeMap<u16, u32> {
    let mut counts = BTreeMap::new();
    for spawn in generation.spawns.iter().filter(|spawn| spawn.map == map) {
        let Some(kind) = generation.monsters.iter().find(|kind| kind.key == spawn.monster) else {
            panic!("spawn of unloaded monster {}", spawn.monster);
        };
        *counts.entry(kind.number).or_default() += u32::from(spawn.count.get());
    }
    counts
}

fn spawn_at(generation: &Generation, map: MapNumber, number: u16, start: Cell) -> &Spawn {
    let key = &kind(generation, number).key;
    let found = generation
        .spawns
        .iter()
        .find(|spawn| spawn.map == map && spawn.start == start && spawn.monster == *key);
    found.unwrap_or_else(|| panic!("no spawn of monster {number} at {start:?}"))
}
