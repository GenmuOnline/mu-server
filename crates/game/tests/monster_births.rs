//! Monster births as observed by a player and by the operator.

mod engagement_rules;
mod monster_limits;

use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Dice, Direction, Fact, GroundIdentity, MapNumber, MapRules, MonsterKind,
    MonsterLimits, MonsterSighting, Npc, NpcKind, OmittedBirth, PlayerId, Spawn, SpawnError, SpawnFacing, Terrain,
    World,
};

const MAP: MapNumber = MapNumber(0);
const WALL: u8 = 0x04;

/// Rolls in order, each with the number of sides the game is expected to ask for.
struct Scripted(VecDeque<(u32, u32)>);

impl Scripted {
    fn new(rolls: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(rolls.into_iter().collect())
    }
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let Some((expected, value)) = self.0.pop_front() else {
            panic!("unexpected roll with {sides} sides");
        };
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn world(attributes: &[(Cell, u8)]) -> World {
    world_with_range(attributes, 255)
}

fn world_with_range(attributes: &[(Cell, u8)], view_cells: u8) -> World {
    let Ok(mut cells): Result<Box<[u8; 65_536]>, _> = vec![0; 65_536].into_boxed_slice().try_into() else {
        panic!("terrain must have 65,536 cells");
    };
    for &(cell, attribute) in attributes {
        cells[usize::from(cell.y) * 256 + usize::from(cell.x)] = attribute;
    }
    let rules = MapRules {
        terrain: Terrain::new(cells),
        view_cells,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    World::new(
        BTreeMap::from([(MAP, rules)]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    )
}

fn kind(key: &str, number: u16, life: u32) -> MonsterKind {
    MonsterKind {
        key: key.into(),
        number,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN.saturating_add(life - 1),
        min_damage: 1,
        max_damage: 2,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 1,
        move_range: 3,
        attack_type: 0,
        attack_range: 1,
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(3),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
}

fn kinds() -> Vec<MonsterKind> {
    vec![kind("bull_fighter", 0, 100)]
}

fn spawn(start: Cell, end: Cell, count: u16) -> Spawn {
    Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MAP,
        start,
        end,
        distance: 5,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN.saturating_add(count - 1),
        life: None,
        respawn: None,
    }
}

fn point(at: Cell) -> Spawn {
    spawn(at, at, 1)
}

fn npc() -> Npc {
    Npc {
        key: "guard".into(),
        kind: NpcKind::Vault,
        map: MAP,
        cell: cell(1, 1),
        facing: Direction::South,
        class: 240,
        interaction_range: 3,
    }
}

fn install(world: &mut World, spawns: &[Spawn], dice: &mut dyn Dice) -> Vec<OmittedBirth> {
    install_with_limits(world, spawns, dice, monster_limits::monster_limits())
}

fn install_with_limits(
    world: &mut World,
    spawns: &[Spawn],
    dice: &mut dyn Dice,
    limits: MonsterLimits,
) -> Vec<OmittedBirth> {
    match world.set_monsters(&kinds(), spawns, dice, limits) {
        Ok(omitted) => omitted,
        Err(error) => panic!("could not install the monsters: {error}"),
    }
}

fn enter(world: &mut World) -> PlayerId {
    let arrival = Arrival {
        name: "observer".into(),
        class: ClassKey("TestClass".into()),
        map: MAP,
        cell: cell(100, 100),
        facing: Direction::South,
    };
    match world.enter(arrival, &mut Vec::new()) {
        Ok(player) => player,
        Err(error) => panic!("could not place the observer: {error}"),
    }
}

fn births(world: &mut World) -> Vec<MonsterSighting> {
    let player = enter(world);
    let mut seen = world.monster_sightings(player);
    seen.sort_by_key(|sighting| sighting.index);
    seen
}

fn cells(world: &mut World) -> Vec<Cell> {
    births(world).iter().map(|sighting| sighting.cell).collect()
}

fn no_rolls() -> Scripted {
    Scripted::new([])
}

#[test]
fn a_point_birth_stands_on_its_cell_without_rolling() {
    let mut world = world(&[]);

    install(&mut world, &[point(cell(92, 127))], &mut no_rolls());

    let seen = births(&mut world);
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].index, seen[0].number), (1, 0));
    assert_eq!((seen[0].cell, seen[0].target), (cell(92, 127), cell(92, 127)));
}

#[test]
fn an_area_birth_can_land_on_each_of_its_corners() {
    let mut world = world(&[]);
    let mut dice = Scripted::new([0, 0, 1, 0, 0, 1, 1, 1].map(|value| (2, value)));

    install(&mut world, &[spawn(cell(180, 127), cell(181, 128), 4)], &mut dice);

    let corners = [cell(180, 127), cell(181, 127), cell(180, 128), cell(181, 128)];
    assert_eq!(cells(&mut world), corners);
}

#[test]
fn every_birth_of_a_row_may_share_one_cell() {
    let mut world = world(&[]);
    let mut dice = Scripted::new([(2, 0); 30]);

    let omitted = install(&mut world, &[spawn(cell(180, 127), cell(181, 128), 15)], &mut dice);

    assert_eq!(omitted, []);
    assert_eq!(cells(&mut world), [cell(180, 127); 15]);
}

#[test]
fn an_inverted_area_includes_both_of_its_edges() {
    let mut world = world(&[]);
    let mut dice = Scripted::new([(2, 0), (34, 0), (2, 1), (34, 33)]);

    install(&mut world, &[spawn(cell(92, 127), cell(93, 94), 2)], &mut dice);

    assert_eq!(cells(&mut world), [cell(92, 94), cell(93, 127)]);
}

#[test]
fn a_whole_map_area_reaches_the_last_row_and_column() {
    let mut world = world(&[]);
    let mut dice = Scripted::new([(256, 255), (256, 255)]);

    install(&mut world, &[spawn(cell(255, 255), cell(0, 0), 1)], &mut dice);

    assert_eq!(cells(&mut world), [cell(255, 255)]);
}

#[test]
fn a_birth_rolls_again_until_the_attribute_is_zero() {
    let mut world = world(&[(cell(10, 10), 0x01), (cell(11, 10), 0x02)]);
    let mut dice = Scripted::new([(3, 0), (1, 0), (3, 1), (1, 0), (3, 2), (1, 0)]);

    install(&mut world, &[spawn(cell(10, 10), cell(12, 10), 1)], &mut dice);

    assert_eq!(cells(&mut world), [cell(12, 10)]);
}

#[test]
fn an_area_birth_succeeds_on_the_hundredth_pair() {
    let mut world = world(&[(cell(10, 10), WALL)]);
    let misses = std::iter::repeat_n([(2, 0), (1, 0)], 99).flatten();
    let mut dice = Scripted::new(misses.chain([(2, 1), (1, 0)]));

    let omitted = install(&mut world, &[spawn(cell(10, 10), cell(11, 10), 1)], &mut dice);

    assert_eq!(omitted, []);
    assert_eq!(cells(&mut world), [cell(11, 10)]);
}

#[test]
fn an_area_birth_is_omitted_after_a_hundred_blocked_pairs() {
    let mut world = world(&[(cell(8, 11), WALL)]);
    let mut dice = Scripted::new(std::iter::repeat_n([(87, 0), (234, 0)], 100).flatten());
    let spawns = [spawn(cell(8, 11), cell(94, 244), 1), point(cell(20, 20))];

    let omitted = install(&mut world, &spawns, &mut dice);

    assert_eq!(omitted, [OmittedBirth { row: 1, ordinal: 1 }]);
    assert!(dice.0.is_empty());
    assert!(world.validate_arrival(MAP, cell(8, 11)).is_err());
    let seen = births(&mut world);
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].index, seen[0].cell), (2, cell(20, 20)));
}

#[test]
fn an_area_birth_stops_after_the_configured_two_attempts() {
    let mut world = world(&[(cell(8, 11), WALL)]);
    let limits = MonsterLimits {
        birth_attempts: NonZeroU16::MIN.saturating_add(1),
        ..monster_limits::monster_limits()
    };
    let mut dice = Scripted::new([(2, 0), (1, 0), (2, 0), (1, 0)]);
    let spawns = [spawn(cell(8, 11), cell(9, 11), 1)];
    assert_eq!(
        install_with_limits(&mut world, &spawns, &mut dice, limits),
        [OmittedBirth { row: 1, ordinal: 1 }]
    );
    assert!(dice.0.is_empty());
    assert!(births(&mut world).is_empty());
}

#[test]
fn a_blocked_point_reports_each_omitted_birth() {
    let mut world = world(&[(cell(9, 9), WALL)]);
    let spawns = [point(cell(20, 20)), spawn(cell(9, 9), cell(9, 9), 2)];

    let omitted = install(&mut world, &spawns, &mut no_rolls());

    let expected = [OmittedBirth { row: 2, ordinal: 1 }, OmittedBirth { row: 2, ordinal: 2 }];
    assert_eq!(omitted, expected);
}

#[test]
fn monster_indexes_follow_the_stationary_npcs() {
    let mut world = world(&[]);
    assert!(world.set_npcs(vec![npc(), npc()]));

    install(&mut world, &[point(cell(20, 20))], &mut no_rolls());

    assert_eq!(births(&mut world)[0].index, 3);
}

#[test]
fn a_fixed_facing_keeps_its_original_byte() {
    let mut world = world(&[]);

    install(&mut world, &[point(cell(20, 20))], &mut no_rolls());

    assert_eq!(births(&mut world)[0].facing, 254);
}

#[test]
fn rolled_facings_are_drawn_once_per_monster_before_the_row_is_placed() {
    let mut world = world(&[]);
    let mut dice = Scripted::new([(8, 3), (8, 7), (2, 0), (1, 0), (2, 1), (1, 0)]);
    let mut row = spawn(cell(10, 10), cell(11, 10), 2);
    row.facing = SpawnFacing::from(255);

    install(&mut world, &[row], &mut dice);

    let seen: Vec<_> = births(&mut world)
        .iter()
        .map(|sighting| (sighting.facing, sighting.cell))
        .collect();
    assert_eq!(seen, [(3, cell(10, 10)), (7, cell(11, 10))]);
}

#[test]
fn a_monster_is_born_with_the_life_of_its_zone_or_its_species() {
    let mut world = world(&[]);
    let mut tough = point(cell(20, 20));
    tough.life = NonZeroU32::new(900);

    install(&mut world, &[tough, point(cell(21, 20))], &mut no_rolls());

    let lives: Vec<_> = births(&mut world)
        .iter()
        .map(|sighting| world.monster_life(sighting.monster).map(NonZeroU32::get))
        .collect();
    assert_eq!(lives, [Some(900), Some(100)]);
}

#[test]
fn each_monster_keeps_its_zone_and_ordinal() {
    let mut world = world(&[]);
    let mut row = spawn(cell(20, 20), cell(20, 20), 2);
    row.id = Some("spot_001".into());

    install(&mut world, &[row], &mut no_rolls());

    let zones: Vec<_> = births(&mut world)
        .iter()
        .map(|sighting| world.monster_zone(sighting.monster))
        .collect();
    assert_eq!(zones, [Some((Some("spot_001"), 1)), Some((Some("spot_001"), 2))]);
}

#[test]
fn reinstalling_an_empty_world_forgets_the_previous_monsters() {
    let mut world = world(&[]);
    install(&mut world, &[point(cell(20, 20))], &mut no_rolls());
    let player = enter(&mut world);
    let old = world.monster_sightings(player)[0].monster;
    world.leave(player, &mut Vec::new());

    install(&mut world, &[point(cell(30, 30))], &mut no_rolls());

    assert_eq!(world.monster_life(old), None);
    assert_eq!(cells(&mut world), [cell(30, 30)]);
}

/// A rejected configuration must leave the installed monsters as they were.
fn assert_rejected(kinds: &[MonsterKind], spawns: &[Spawn], expected: &SpawnError) {
    let mut world = world(&[]);
    install(&mut world, &[point(cell(20, 20))], &mut no_rolls());

    let result = world.set_monsters(kinds, spawns, &mut no_rolls(), monster_limits::monster_limits());

    assert_eq!(result.as_ref(), Err(expected));
    assert_eq!(cells(&mut world), [cell(20, 20)]);
}

#[test]
fn a_spawn_of_an_unknown_species_is_rejected() {
    let mut unknown = point(cell(30, 30));
    unknown.monster = "missing".into();
    let expected = SpawnError::UnknownMonster {
        row: 2,
        monster: "missing".into(),
    };

    assert_rejected(&kinds(), &[point(cell(30, 30)), unknown], &expected);
}

#[test]
fn a_spawn_on_an_unknown_map_is_rejected() {
    let mut elsewhere = point(cell(30, 30));
    elsewhere.map = MapNumber(9);
    let expected = SpawnError::UnknownMap {
        row: 1,
        map: MapNumber(9),
    };

    assert_rejected(&kinds(), &[elsewhere], &expected);
}

#[test]
fn a_repeated_species_key_is_rejected() {
    let repeated = [kinds(), kinds()].concat();
    let expected = SpawnError::DuplicateMonster("bull_fighter".into());

    assert_rejected(&repeated, &[point(cell(30, 30))], &expected);
}

#[test]
fn a_repeated_zone_key_is_rejected() {
    let mut zone = point(cell(30, 30));
    zone.id = Some("spot_001".into());
    let expected = SpawnError::DuplicateZone("spot_001".into());

    assert_rejected(&kinds(), &[zone.clone(), zone], &expected);
}

#[test]
fn more_births_than_object_numbers_are_rejected() {
    let crowd = spawn(cell(30, 30), cell(30, 30), 4800);
    let expected = SpawnError::TooManyObjects(4800);

    assert_rejected(&kinds(), &[crowd], &expected);
}

#[test]
fn npcs_and_monsters_share_the_object_numbers_below_the_players() {
    let mut world = world(&[]);
    assert!(world.set_npcs(vec![npc()]));
    let fitting = [spawn(cell(30, 30), cell(30, 30), 4798)];
    let crowded = [spawn(cell(30, 30), cell(30, 30), 4799)];

    assert_eq!(
        world.set_monsters(&kinds(), &fitting, &mut no_rolls(), monster_limits::monster_limits()),
        Ok(Vec::new())
    );
    let rejected = world.set_monsters(&kinds(), &crowded, &mut no_rolls(), monster_limits::monster_limits());

    assert_eq!(rejected, Err(SpawnError::TooManyObjects(4800)));
}

#[test]
fn monsters_cannot_be_installed_in_an_occupied_world() {
    let mut world = world(&[]);
    let player = enter(&mut world);

    let result = world.set_monsters(
        &kinds(),
        &[point(cell(20, 20))],
        &mut no_rolls(),
        monster_limits::monster_limits(),
    );

    assert_eq!(result, Err(SpawnError::OccupiedWorld));
    assert_eq!(world.monster_sightings(player), []);
}

fn visitor(cell: Cell) -> Arrival {
    Arrival {
        name: "visitor".into(),
        class: ClassKey("TestClass".into()),
        map: MAP,
        cell,
        facing: Direction::South,
    }
}

#[test]
fn a_crowd_of_three_hundred_admits_only_the_first_seventy_five() {
    let mut world = world(&[]);
    let at = cell(100, 100);
    install(&mut world, &[spawn(at, at, 300)], &mut no_rolls());
    let mut facts = Vec::new();
    let player = world.enter(visitor(at), &mut facts).unwrap();
    let first = world.monster_sightings(player);
    assert!(first.iter().map(|s| s.index).eq(1..=75));
    assert_eq!(
        facts,
        [Fact::MonstersAppeared {
            to: player,
            monsters: first
        }]
    );
    world.advance(Duration::from_secs(1), &mut no_rolls(), &mut facts);
    assert_eq!(facts.len(), 1);
}

#[test]
fn a_later_drop_does_not_displace_a_monster_or_allow_a_blind_pickup() {
    let mut world = world(&[]);
    let at = cell(100, 100);
    install(&mut world, &[spawn(at, at, 300)], &mut no_rolls());
    let owner = enter(&mut world);
    let drop = world.reserve_ground_drop(owner, 42, at).unwrap();
    let mut facts = Vec::new();
    assert!(world.confirm_ground_drop(drop, &mut facts));
    assert!(facts.is_empty());
    assert!(world.ground_sightings(owner).is_empty());
    assert!(
        world
            .reserve_ground_pickup(owner, drop.key, Duration::ZERO, None)
            .is_none()
    );
    assert_eq!(world.monster_sightings(owner).len(), 75);
}

#[test]
fn an_item_uses_the_first_slot_until_pickup_admits_monster_seventy_five() {
    let mut world = world(&[]);
    let at = cell(100, 100);
    install(&mut world, &[spawn(at, at, 300)], &mut no_rolls());
    let owner = enter(&mut world);
    let drop = world.reserve_ground_drop(owner, 42, at).unwrap();
    let mut facts = Vec::new();
    assert!(world.confirm_ground_drop(drop, &mut facts));
    let newcomer = world.enter(visitor(at), &mut facts).unwrap();
    assert_eq!(world.ground_sightings(newcomer)[0].item, GroundIdentity::Stored(42));
    assert!(world.monster_sightings(newcomer).iter().map(|s| s.index).eq(1..=74));
    assert!(world.sightings(newcomer).is_empty());
    let pickup = world
        .reserve_ground_pickup(newcomer, drop.key, Duration::ZERO, None)
        .unwrap();
    facts.clear();
    assert!(world.finish_ground_pickup(pickup, true, &mut facts));
    let last = world.monster_sightings(owner)[74];
    assert_eq!(last.index, 75);
    assert_eq!(
        facts,
        [
            Fact::GroundDisappeared {
                to: newcomer,
                keys: vec![drop.key]
            },
            Fact::MonstersAppeared {
                to: newcomer,
                monsters: vec![last]
            },
        ]
    );
}

#[test]
fn the_twenty_first_direct_observer_keeps_the_monster_without_a_reverse_slot() {
    let mut world = world(&[]);
    install(&mut world, &[point(cell(100, 100))], &mut no_rolls());
    let players: Vec<_> = (0..21).map(|_| enter(&mut world)).collect();
    let monster = world.monster_sightings(players[20])[0].monster;
    assert_eq!(world.monster_observers(monster), &players[..20]);
    world.leave(players[0], &mut Vec::new());
    assert_eq!(world.monster_sightings(players[20])[0].monster, monster);
    assert_eq!(world.monster_observers(monster), &players[1..20]);
}

#[test]
fn wire_index_orders_players_and_a_released_slot_admits_the_next_player() {
    let mut world = world(&[]);
    let at = cell(100, 100);
    assert!(world.set_npcs(vec![npc()]));
    install(&mut world, &[spawn(at, at, 73)], &mut no_rolls());
    let high = world.enter_indexed(visitor(at), 4900, &mut Vec::new()).unwrap();
    let low = world.enter_indexed(visitor(at), 4800, &mut Vec::new()).unwrap();
    let viewer = enter(&mut world);
    assert_eq!(world.npc_sightings(viewer), [1]);
    assert_eq!(world.sightings(viewer)[0].player, low);
    let mut facts = Vec::new();
    world.turn(high, Direction::North, &mut facts);
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::Turned { to, .. } if *to==viewer))
    );
    world.leave(low, &mut facts);
    assert_eq!(world.sightings(viewer)[0].player, high);
}

#[test]
fn walking_across_the_boundary_announces_then_removes_a_monster_once() {
    let mut world = world_with_range(&[], 1);
    let at = cell(10, 10);
    install(&mut world, &[point(cell(12, 10))], &mut no_rolls());
    let mut facts = Vec::new();
    let observer = world.enter(visitor(at), &mut facts).unwrap();
    assert!(facts.is_empty());
    world.walk(
        observer,
        game::Path {
            from: at,
            steps: vec![Direction::East; 4],
            facing: Direction::East,
        },
        Duration::ZERO,
        &mut facts,
    );
    facts.clear();
    world.advance(Duration::from_millis(40), &mut no_rolls(), &mut facts);
    assert!(
        matches!(&facts[..], [Fact::MonstersAppeared {monsters,..},Fact::MonstersDisappeared{keys,..}]
        if monsters.len()==1 && keys==&[monsters[0].index])
    );
    assert!(world.monster_sightings(observer).is_empty());
}

fn step_east(world: &mut World, player: PlayerId) {
    let Some((_, from)) = world.where_is(player) else {
        panic!("walker must be present");
    };
    world.walk(
        player,
        game::Path {
            from,
            steps: vec![Direction::East],
            facing: Direction::East,
        },
        Duration::ZERO,
        &mut Vec::new(),
    );
}

#[test]
fn simultaneous_departures_free_reverse_slots_before_new_arrivals() {
    for first in [true, false] {
        let mut world = world_with_range(&[], 1);
        let at = cell(10, 10);
        install(&mut world, &[point(at)], &mut no_rolls());
        let (a, b) = if first { (8, 11) } else { (11, 8) };
        let one = world.enter(visitor(cell(a, 10)), &mut Vec::new()).unwrap();
        let two = world.enter(visitor(cell(b, 10)), &mut Vec::new()).unwrap();
        let (coming, leaving) = if first { (one, two) } else { (two, one) };
        let monster = world.monster_sightings(leaving)[0].monster;
        assert!(world.monster_sightings(coming).is_empty());
        for _ in 0..19 {
            world.enter(visitor(at), &mut Vec::new()).unwrap();
        }
        step_east(&mut world, one);
        step_east(&mut world, two);
        world.advance(Duration::from_millis(10), &mut no_rolls(), &mut Vec::new());
        assert_eq!(world.monster_observers(monster).len(), 20);
        assert!(world.monster_observers(monster).contains(&coming));
        assert!(!world.monster_observers(monster).contains(&leaving));
    }
}

#[test]
fn a_relocation_in_sight_keeps_the_travelers_slot_even_with_a_waiting_monster() {
    let mut world = world_with_range(&[], 2);
    let at = cell(10, 10);
    install(&mut world, &[spawn(at, at, 74), point(cell(13, 10))], &mut no_rolls());
    let traveler = world.enter(visitor(at), &mut Vec::new()).unwrap();
    let viewer = world.enter(visitor(at), &mut Vec::new()).unwrap();
    step_east(&mut world, viewer);
    world.advance(Duration::from_millis(10), &mut no_rolls(), &mut Vec::new());
    assert_eq!(world.sightings(viewer)[0].player, traveler);
    let destination = cell(12, 10);
    let mut facts = Vec::new();
    world
        .relocate(
            traveler,
            game::Location {
                map: MAP,
                cell: destination,
                facing: Direction::North,
            },
            &mut facts,
        )
        .unwrap();
    assert_eq!(world.monster_sightings(viewer).len(), 74);
    assert_eq!(world.sightings(viewer)[0].cell, destination);
    assert!(
        matches!(&facts[..], [Fact::Disappeared{to,..},Fact::Appeared{to:again,who},..] if *to==viewer && *again==viewer && who[0].cell==destination)
    );
}

#[test]
fn the_next_observer_uses_the_first_hole_even_when_moving_together() {
    let mut world = world_with_range(&[], 1);
    let at = cell(10, 10);
    install(&mut world, &[point(at)], &mut no_rolls());
    let mut players: Vec<_> = (0..20)
        .map(|_| world.enter(visitor(at), &mut Vec::new()).unwrap())
        .collect();
    let monster = world.monster_sightings(players[0])[0].monster;
    let low = world
        .enter_indexed(visitor(cell(8, 10)), 4800, &mut Vec::new())
        .unwrap();
    let high = world
        .enter_indexed(visitor(cell(8, 10)), 4801, &mut Vec::new())
        .unwrap();
    world.leave(players[2], &mut Vec::new());
    players[2] = low;
    step_east(&mut world, low);
    step_east(&mut world, high);
    world.advance(Duration::from_millis(10), &mut no_rolls(), &mut Vec::new());
    assert_eq!(world.monster_observers(monster), players);
}

#[test]
fn a_vacant_slot_finds_a_nearby_monster_after_thousands_outside_the_view() {
    let mut world = world_with_range(&[], 1);
    let at = cell(10, 10);
    let distant = cell(250, 250);
    let areas = [spawn(distant, distant, 4724), spawn(at, at, 74), point(cell(12, 10))];
    assert!(install(&mut world, &areas, &mut no_rolls()).is_empty());
    let player = world.enter(visitor(at), &mut Vec::new()).unwrap();
    assert_eq!(world.monster_sightings(player).len(), 74);
    step_east(&mut world, player);
    let mut facts = Vec::new();
    world.advance(Duration::from_millis(10), &mut no_rolls(), &mut facts);
    assert!(
        matches!(&facts[..],[Fact::MonstersAppeared {monsters,..}] if monsters.len()==1 && monsters[0].index==4799)
    );
}

#[test]
#[ignore = "measures simultaneous walks with most monsters outside the view in release mode"]
fn sparse_monster_walks() {
    let mut world = world_with_range(&[], 15);
    let distant = cell(0, 0);
    install(&mut world, &[spawn(distant, distant, 4799)], &mut no_rolls());
    let mut players = Vec::new();
    for x in 0..60 {
        for y in 0..50 {
            let at = cell(16 + 4 * x, 16 + 4 * y);
            players.push(world.enter(visitor(at), &mut Vec::new()).unwrap());
        }
    }
    for &player in &players {
        step_east(&mut world, player);
    }
    let mut facts = Vec::new();
    let start = std::time::Instant::now();
    world.advance(Duration::from_millis(10), &mut no_rolls(), &mut facts);
    println!("3000 walkers with 4799 distant monsters: {:?}", start.elapsed());
    assert!(facts.is_empty());
    assert!(players.iter().all(|&id| world.monster_sightings(id).is_empty()));
    assert_eq!(world.sightings(players[25 * 50 + 25]).len(), 48);
}

mod hit_rules;
