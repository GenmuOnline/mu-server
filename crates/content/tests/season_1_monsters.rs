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

type Summoned = (
    u16,
    &'static str,
    [u32; 2],
    [u32; 2],
    [u32; 3],
    [u8; 2],
    u64,
    [u32; 3],
    u8,
);

// Level, life, damage, defense, accuracy, evasion, attack range, view and the divisors of D's Monster.txt.
const SUMMONED: [Summoned; 5] = [
    (
        10,
        "dark_knight",
        [48, 3000],
        [150, 155],
        [80, 240, 70],
        [1, 5],
        1400,
        [200, 14, 3],
        3,
    ),
    (
        20,
        "elite_yeti",
        [36, 1200],
        [120, 125],
        [50, 180, 43],
        [1, 6],
        1400,
        [180, 14, 4],
        0,
    ),
    (
        21,
        "assassin",
        [26, 800],
        [95, 100],
        [33, 130, 33],
        [1, 7],
        2000,
        [180, 14, 4],
        0,
    ),
    (
        150,
        "bali",
        [55, 15000],
        [165, 200],
        [300, 260, 75],
        [1, 7],
        1600,
        [160, 10, 3],
        6,
    ),
    (
        151,
        "soldier",
        [44, 10000],
        [145, 180],
        [250, 290, 86],
        [4, 7],
        1600,
        [160, 10, 3],
        6,
    ),
];

#[test]
fn the_species_an_elf_summons_keep_their_catalog_values() {
    let generation = load_season();
    for row in SUMMONED {
        assert_summoned(&generation, row);
    }
}

fn assert_summoned(generation: &Generation, row: Summoned) {
    let (number, key, [level, life], damage, [defense, accuracy, evasion], ranges, attack, rates, resistance) = row;
    let species = kind(generation, number);
    assert_eq!((species.key.as_str(), species.attribute), (key, Attribute(2)));
    assert_eq!((u32::from(species.level), species.life.get()), (level, life), "{key}");
    assert_eq!([species.min_damage, species.max_damage], damage, "{key}");
    assert_eq!(
        [species.defense, species.accuracy, species.evasion],
        [defense, accuracy, evasion],
        "{key}"
    );
    assert_eq!([species.attack_range, species.view_range], ranges, "{key}");
    assert_eq!(species.attack_interval, Duration::from_millis(attack), "{key}");
    let drops = [
        species.item_rate.get(),
        species.money_rate.get(),
        u32::from(species.max_item_level),
    ];
    assert_eq!(drops, rates, "{key}");
    let expected = if key == "elite_yeti" {
        [0, 3, 0, 0]
    } else {
        [resistance; 4]
    };
    assert_eq!(species.resistances, expected, "{key}");
}

#[test]
fn lorencia_and_noria_spawn_the_recorded_populations() {
    let generation = load_season();
    assert_eq!(generation.monsters.len(), 23);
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
fn the_first_nine_rows_keep_their_raw_ends_and_cells_in_order() {
    let generation = load_season();
    let rows = [
        (LORENCIA, 2, (178, 127), (179, 128), square(178, 127)),
        (LORENCIA, 14, (133, 173), (134, 174), square(133, 173)),
        (LORENCIA, 9, (131, 176), (132, 177), square(131, 176)),
        (LORENCIA, 4, (92, 127), (93, 94), columns_92_and_93()),
        (LORENCIA, 5, (89, 127), (88, 128), square(88, 127)),
        (LORENCIA, 0, (180, 127), (181, 128), square(180, 127)),
        (NORIA, 28, (156, 115), (157, 116), square(156, 115)),
        (NORIA, 31, (155, 116), (156, 117), square(155, 116)),
        (NORIA, 32, (207, 133), (208, 134), square(207, 133)),
    ];
    for (spawn, (map, number, start, end, cells)) in generation.spawns[..9].iter().zip(rows) {
        assert_eq!(spawn.map, map);
        assert_eq!((spawn.start.x, spawn.start.y), start);
        assert_eq!((spawn.end.x, spawn.end.y), end);
        assert_eq!(spawn.monster, kind(&generation, number).key);
        assert_eq!((spawn.count.get(), spawn.distance), (15, 5));
        assert_eq!(spawn.birth_cells().collect::<Vec<_>>(), cells, "{start:?}");
        let terrain = &generation.maps[&map].terrain;
        assert!(cells.iter().all(|&cell| terrain.can_spawn(cell)), "{start:?}");
    }
}

fn square(x: u8, y: u8) -> Vec<Cell> {
    [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
        .map(|(x, y)| Cell { x, y })
        .to_vec()
}

fn columns_92_and_93() -> Vec<Cell> {
    (94..=127).flat_map(|y| [92, 93].map(|x| Cell { x, y })).collect()
}

#[test]
fn the_first_nine_rows_roll_a_direction_only_for_the_budge_dragons() {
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
fn the_remaining_rows_keep_their_order_after_the_first_nine() {
    let generation = load_season();
    let expected = [
        (3, 30, (180, 90), (226, 244), 80),
        (2, 30, (180, 90), (226, 244), 80),
        (2, 30, (135, 20), (240, 88), 80),
        (0, 30, (135, 20), (240, 88), 45),
        (6, 30, (95, 168), (175, 244), 20),
        (14, 30, (95, 168), (175, 244), 15),
        (1, 30, (8, 11), (94, 244), 45),
        (4, 30, (8, 11), (94, 244), 45),
        (7, 30, (8, 11), (60, 80), 15),
        (42, 10, (198, 108), (199, 109), 1),
        (26, 30, (128, 0), (251, 128), 45),
        (28, 30, (0, 0), (128, 128), 50),
        (29, 30, (0, 0), (128, 128), 55),
        (30, 30, (0, 128), (251, 245), 55),
        (31, 30, (0, 128), (251, 245), 55),
        (32, 30, (128, 128), (251, 245), 55),
        (33, 30, (0, 128), (128, 245), 55),
    ];
    let rows = &generation.spawns[9..];
    assert_eq!(rows.len(), expected.len());
    for (spawn, (number, distance, start, end, count)) in rows.iter().zip(expected) {
        assert_eq!(spawn.monster, kind(&generation, number).key);
        assert_eq!((spawn.start.x, spawn.start.y), start);
        assert_eq!((spawn.end.x, spawn.end.y), end);
        assert_eq!((spawn.distance, spawn.count.get()), (distance, count));
        assert_eq!(spawn.facing.fixed(), None);
    }
}

#[test]
fn the_single_red_dragon_can_be_born_on_any_of_four_cells() {
    let generation = load_season();
    let dragon = spawn_at(&generation, LORENCIA, 42, Cell { x: 198, y: 108 });
    let terrain = &generation.maps[&LORENCIA].terrain;
    let cells: Vec<_> = dragon.birth_cells().filter(|&cell| terrain.can_spawn(cell)).collect();
    assert_eq!(dragon.count.get(), 1);
    assert_eq!(cells, square(198, 108));
}

#[test]
fn the_wide_hound_area_keeps_its_bounds_and_cells() {
    let generation = load_season();
    let hound = spawn_at(&generation, LORENCIA, 1, Cell { x: 8, y: 11 });
    assert_eq!((hound.end, hound.distance), (Cell { x: 94, y: 244 }, 30));
    let terrain = &generation.maps[&LORENCIA].terrain;
    assert_eq!(hound.birth_cells().count(), 20_358);
    assert_eq!(
        hound.birth_cells().filter(|&cell| terrain.can_spawn(cell)).count(),
        18_266
    );
}

#[test]
fn the_written_occupancy_bit_in_noria_is_walkable_but_admits_no_birth() {
    let generation = load_season();
    let terrain = &generation.maps[&NORIA].terrain;
    let occupied = Cell { x: 63, y: 43 };
    assert!(terrain.can_walk(occupied));
    assert!(!terrain.is_safe(occupied));
    assert!(!terrain.can_spawn(occupied));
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
    load_for_world(&folder, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap_or_else(|error| panic!("{error}"))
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
