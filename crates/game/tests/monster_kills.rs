//! Deaths and reappearance of monsters as observed by players and the caller.

mod engagement_rules;
mod monster_limits;

use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Contribution, Dice, Direction, Fact, Finisher, Kill, KillRates, LifecycleRules,
    Location, MapNumber, MapRules, MonsterId, MonsterKind, MonsterTarget, PlayerId, ShareMode, Spawn, SpawnFacing,
    Strike, StrikeOutcome, StrikeRefusal, Terrain, World,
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
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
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

const OTHER_MAP: MapNumber = MapNumber(1);
const HOME: Cell = Cell { x: 100, y: 100 };

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn millis(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn two_maps() -> World {
    let rules = || MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    World::new(
        BTreeMap::from([(MAP, rules()), (OTHER_MAP, rules())]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    )
}

fn enter(world: &mut World, at: Cell) -> (PlayerId, Vec<Fact>) {
    let mut facts = Vec::new();
    let arrival = Arrival {
        name: "Hero".into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: at,
        facing: Direction::South,
    };
    let Ok(player) = world.enter(arrival, &mut facts) else {
        panic!("player could not enter at {at:?}");
    };
    (player, facts)
}

fn install(world: &mut World, life: u32, spawns: &[Spawn], dice: &mut dyn Dice) {
    let kinds = [kind("bull_fighter", 0, life)];
    let Ok(omitted) = world.set_monsters(&kinds, spawns, dice, monster_limits::monster_limits()) else {
        panic!("invalid spawns {spawns:?}");
    };
    assert!(omitted.is_empty());
}

fn first_monster(world: &World, player: PlayerId) -> MonsterTarget {
    let index = world.monster_sightings(player)[0].index;
    world
        .monster_at(player, index)
        .unwrap_or_else(|| panic!("no living monster at {index} for {player:?}"))
}

fn first_id(world: &World, player: PlayerId) -> MonsterId {
    world.monster_sightings(player)[0].monster
}

/// One monster at `HOME` and one player two cells away.
fn duel(life: u32) -> (World, PlayerId, MonsterTarget) {
    let mut world = two_maps();
    install(&mut world, life, &[point(HOME)], &mut Scripted::new([]));
    let (player, _) = enter(&mut world, cell(102, 100));
    let monster = first_monster(&world, player);
    (world, player, monster)
}

fn strike(player: PlayerId, damage: u32) -> Strike {
    Strike {
        attacker: player,
        level: 7,
        mode: ShareMode::Individual,
        damage,
    }
}

fn hit(world: &mut World, monster: MonsterTarget, strike: Strike, now: Duration) -> Vec<Fact> {
    let mut facts = Vec::new();
    world
        .strike_monster(monster, strike, now, &mut facts)
        .unwrap_or_else(|reason| panic!("hit refused at {now:?}: {reason:?}"));
    facts
}

fn kill_in(facts: &[Fact]) -> Kill {
    let kills: Vec<_> = facts
        .iter()
        .filter_map(|fact| match fact {
            Fact::MonsterKilled(kill) => Some(kill.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(kills.len(), 1, "{facts:?}");
    kills[0].clone()
}

fn advance(world: &mut World, now: Duration, dice: &mut Scripted) -> Vec<Fact> {
    let mut facts = Vec::new();
    world.advance(now, dice, &mut facts);
    assert!(dice.0.is_empty(), "rolls left over: {:?}", dice.0);
    facts
}

fn quiet() -> Scripted {
    Scripted::new([])
}

#[test]
fn two_blows_in_one_turn_on_one_life_kill_once() {
    let (mut world, player, monster) = duel(1);
    let facts = hit(&mut world, monster, strike(player, 1), secs(5));
    kill_in(&facts);
    let mut second = Vec::new();
    let refused = world.strike_monster(monster, strike(player, 1), secs(5), &mut second);
    assert_eq!(refused, Err(StrikeRefusal::TargetDead));
    assert!(second.is_empty());
}

#[test]
fn a_blow_that_leaves_life_reports_nothing() {
    let (mut world, player, monster) = duel(10);
    assert!(hit(&mut world, monster, strike(player, 9), secs(1)).is_empty());
}

#[test]
fn the_kill_fixes_what_happened_at_that_instant() {
    let (mut world, finisher, monster) = duel(10);
    let (helper, _) = enter(&mut world, cell(101, 100));
    let id = first_id(&world, finisher);
    assert!(hit(&mut world, monster, strike(helper, 8), secs(1)).is_empty());
    let last = Strike {
        level: 33,
        mode: ShareMode::Party,
        ..strike(finisher, 2)
    };
    let kill = kill_in(&hit(&mut world, monster, last, secs(2)));
    assert_eq!(kill.monster, id);
    assert_eq!((kill.number, kill.max_life.get()), (0, 10));
    assert_eq!((kill.map, kill.cell, kill.at), (MAP, HOME, secs(2)));
    assert_eq!(
        kill.finisher,
        Finisher {
            player: finisher,
            level: 33,
            summoned: false,
            zen_bonus_percent: 0,
        }
    );
    assert_eq!(kill.mode, ShareMode::Party);
    assert_eq!(kill.top_damager, Some(helper));
    assert_eq!(
        kill.contributions,
        [
            Contribution {
                player: helper,
                damage: 8
            },
            Contribution {
                player: finisher,
                damage: 2
            },
        ]
    );
    assert_eq!(kill.rates, KillRates::NEUTRAL);
}

#[test]
fn a_death_records_the_level_of_its_species() {
    let mut world = two_maps();
    let kinds = [
        kind("bull_fighter", 0, 120),
        MonsterKind {
            level: 2,
            ..kind("spider", 3, 40)
        },
    ];
    let spider = Spawn {
        monster: "spider".into(),
        ..point(cell(101, 101))
    };
    let Ok(_) = world.set_monsters(
        &kinds,
        &[point(HOME), spider],
        &mut quiet(),
        monster_limits::monster_limits(),
    ) else {
        panic!("invalid spawns");
    };
    let (player, _) = enter(&mut world, cell(102, 100));

    let levels = [(1, 120), (2, 40)].map(|(index, life)| {
        let target = world.monster_at(player, index).expect("alive");
        kill_in(&hit(&mut world, target, strike(player, life), secs(1))).monster_level
    });

    assert_eq!(levels, [6, 2]);
}

#[test]
fn a_death_records_the_object_number_the_players_saw() {
    let mut world = two_maps();
    install(&mut world, 120, &[spawn(HOME, HOME, 2)], &mut quiet());
    let (player, _) = enter(&mut world, cell(102, 100));
    let target = world.monster_at(player, 2).expect("alive");

    let facts = hit(&mut world, target, strike(player, 120), secs(1));

    assert_eq!(kill_in(&facts).object_index, 2);
    assert!(facts.contains(&Fact::MonsterDied { to: player, key: 2 }));
}

#[test]
fn a_death_records_the_whole_damage_of_the_final_blow() {
    let (mut world, player, monster) = duel(120);
    hit(&mut world, monster, strike(player, 100), secs(1));

    let kill = kill_in(&hit(&mut world, monster, strike(player, 26), secs(2)));

    assert_eq!(kill.finishing_damage, 26);
}

#[test]
fn a_new_life_records_its_own_final_blow() {
    let (mut world, player, monster) = duel(120);
    let first = kill_in(&hit(&mut world, monster, strike(player, 120), secs(1)));
    advance(&mut world, secs(13), &mut quiet());
    let monster = first_monster(&world, player);
    hit(&mut world, monster, strike(player, 101), secs(14));

    let second = kill_in(&hit(&mut world, monster, strike(player, 19), secs(15)));

    assert_eq!((first.finishing_damage, second.finishing_damage), (120, 19));
    assert_eq!((second.monster_level, second.object_index), (6, 1));
}

#[test]
fn every_viewer_hears_the_death_once_without_a_removal_that_would_cut_it_short() {
    let (mut world, player, monster) = duel(1);
    let (watcher, _) = enter(&mut world, cell(95, 100));
    let (distant, _) = enter(&mut world, cell(200, 200));
    let key = world.monster_sightings(player)[0].index;
    let id = first_id(&world, player);
    let facts = hit(&mut world, monster, strike(player, 1), secs(1));
    assert_eq!(world.monster_at(player, key), None);
    for viewer in [player, watcher] {
        let heard: Vec<_> = facts
            .iter()
            .filter(|fact| {
                matches!(fact, Fact::MonsterDied { to, .. } | Fact::MonstersDisappeared { to, .. } if *to == viewer)
            })
            .collect();
        assert_eq!(heard, [&Fact::MonsterDied { to: viewer, key }]);
        assert!(world.monster_sightings(viewer).is_empty());
    }
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterDied { to, .. } if *to == distant))
    );
    assert!(world.monster_observers(id).is_empty());
    let (late, arrival) = enter(&mut world, cell(101, 101));
    assert!(world.monster_sightings(late).is_empty());
    assert!(!arrival.iter().any(|fact| matches!(fact, Fact::MonstersAppeared { .. })));
}

#[test]
fn a_death_frees_a_view_slot_for_a_monster_that_did_not_fit() {
    let mut world = two_maps();
    install(&mut world, 1, &[spawn(HOME, HOME, 76)], &mut quiet());
    let (player, _) = enter(&mut world, HOME);
    let seen = world.monster_sightings(player);
    assert_eq!(seen.len(), 75);
    let dead = seen[0].index;
    let target = world.monster_at(player, dead).expect("alive");
    let facts = hit(&mut world, target, strike(player, 1), secs(1));
    let [
        Fact::MonsterKilled(_),
        Fact::MonsterDied { key, .. },
        Fact::MonstersAppeared { monsters, .. },
    ] = &facts[..]
    else {
        panic!("{facts:?}");
    };
    let entered: Vec<_> = monsters.iter().map(|monster| monster.index).collect();
    assert_eq!((*key, entered), (dead, vec![76]));
    assert_eq!(world.monster_sightings(player).len(), 75);
}

#[test]
fn the_forty_first_attacker_finishes_without_being_listed() {
    let mut world = two_maps();
    install(&mut world, 41, &[point(HOME)], &mut quiet());
    let players: Vec<_> = (0..41).map(|_| enter(&mut world, cell(101, 100)).0).collect();
    let monster = first_monster(&world, players[0]);
    for &player in &players[..40] {
        hit(&mut world, monster, strike(player, 1), secs(1));
    }
    let last = Strike {
        level: 90,
        mode: ShareMode::Party,
        ..strike(players[40], 1)
    };
    let kill = kill_in(&hit(&mut world, monster, last, secs(2)));
    let listed: Vec<_> = kill.contributions.iter().map(|entry| entry.player).collect();
    assert_eq!(listed, players[..40]);
    assert_eq!(
        kill.finisher,
        Finisher {
            player: players[40],
            level: 90,
            summoned: false,
            zen_bonus_percent: 0,
        }
    );
    assert_eq!(kill.mode, ShareMode::Party);
}

#[test]
fn attackers_who_left_the_map_the_world_or_the_reach_or_waited_too_long_do_not_count() {
    let (mut world, finisher, monster) = duel(100);
    let [travelled, quit, walked, idle] = [(); 4].map(|()| enter(&mut world, cell(101, 100)).0);
    hit(&mut world, monster, strike(idle, 50), secs(1));
    for player in [travelled, quit, walked] {
        hit(&mut world, monster, strike(player, 5), secs(10));
    }
    let mut facts = Vec::new();
    let away = |map, cell| Location {
        map,
        cell,
        facing: Direction::South,
    };
    world
        .relocate(travelled, away(OTHER_MAP, HOME), &mut facts)
        .expect("relocation");
    world
        .relocate(walked, away(MAP, cell(121, 100)), &mut facts)
        .expect("relocation");
    world.leave(quit, &mut facts);
    let kill = kill_in(&hit(&mut world, monster, strike(finisher, 85), secs(22)));
    assert_eq!(
        kill.contributions,
        [Contribution {
            player: finisher,
            damage: 85
        }]
    );
    assert_eq!(kill.top_damager, Some(finisher));
}

#[test]
fn a_hit_on_nothing_or_from_another_map_is_refused() {
    let (mut world, player, monster) = duel(10);
    let mut facts = Vec::new();
    let away = Location {
        map: OTHER_MAP,
        cell: HOME,
        facing: Direction::South,
    };
    world.relocate(player, away, &mut facts).expect("relocation");
    let elsewhere = world.strike_monster(monster, strike(player, 10), secs(1), &mut facts);
    assert_eq!(elsewhere, Err(StrikeRefusal::AttackerNotOnMap));
}

#[test]
fn a_monster_returns_only_after_its_period_and_a_second_even_unwatched() {
    let (mut world, player, monster) = duel(10);
    let id = first_id(&world, player);
    let mut facts = Vec::new();
    let first = kill_in(&hit(&mut world, monster, strike(player, 10), secs(5)));
    world.leave(player, &mut facts);
    assert!(advance(&mut world, secs(16), &mut quiet()).is_empty());
    assert!(advance(&mut world, secs(16) + millis(999), &mut quiet()).is_empty());
    let refused = world.strike_monster(monster, strike(player, 1), secs(16), &mut facts);
    assert_eq!(refused, Err(StrikeRefusal::TargetDead));
    advance(&mut world, secs(17), &mut quiet());
    let (player, _) = enter(&mut world, cell(102, 100));
    let monster = first_monster(&world, player);
    assert!(
        hit(&mut world, monster, strike(player, 9), secs(20)).is_empty(),
        "full life again"
    );
    let second = kill_in(&hit(&mut world, monster, strike(player, 1), secs(21)));
    assert_ne!(second.id, first.id);
    assert_eq!((first.monster, second.monster), (id, id));
    assert_eq!(second.contributions, [Contribution { player, damage: 10 }]);
}

#[test]
fn the_return_is_announced_to_nearby_players_once() {
    let (mut world, player, monster) = duel(1);
    let key = world.monster_sightings(player)[0].index;
    hit(&mut world, monster, strike(player, 1), Duration::ZERO);
    let facts = advance(&mut world, secs(12), &mut quiet());
    let [Fact::MonstersAppeared { to, monsters }] = &facts[..] else {
        panic!("{facts:?}");
    };
    assert_eq!((*to, monsters.len(), monsters[0].index), (player, 1, key));
    assert!(advance(&mut world, secs(30), &mut quiet()).is_empty());
}

#[test]
fn the_spawn_period_replaces_the_species_period() {
    let mut world = two_maps();
    let quick = Spawn {
        respawn: Some(secs(2)),
        ..point(HOME)
    };
    install(&mut world, 1, &[quick], &mut quiet());
    let (player, _) = enter(&mut world, cell(102, 100));
    let monster = first_monster(&world, player);
    hit(&mut world, monster, strike(player, 1), Duration::ZERO);
    assert!(advance(&mut world, secs(3), &mut quiet()).is_empty());
    assert!(!advance(&mut world, secs(4), &mut quiet()).is_empty());
}

#[test]
fn a_failed_return_waits_another_period_and_then_takes_a_new_origin() {
    let wall = cell(100, 100);
    let mut world = world(&[(wall, WALL)]);
    let area = spawn(cell(100, 100), cell(101, 100), 1);
    install(&mut world, 1, &[area], &mut Scripted::new([(2, 1), (1, 0)]));
    let (player, _) = enter(&mut world, cell(102, 100));
    let monster = first_monster(&world, player);
    let id = first_id(&world, player);
    assert_eq!(world.monster_origin(id), Some(cell(101, 100)));
    hit(&mut world, monster, strike(player, 1), Duration::ZERO);

    let onto_the_wall = std::iter::repeat_n([(2, 0), (1, 0)], 100).flatten();
    assert!(advance(&mut world, secs(12), &mut Scripted::new(onto_the_wall)).is_empty());
    assert!(
        advance(&mut world, secs(23), &mut quiet()).is_empty(),
        "a whole period from the failure"
    );
    let facts = advance(&mut world, secs(24), &mut Scripted::new([(2, 1), (1, 0)]));
    assert!(!facts.is_empty());
    assert_eq!(world.monster_origin(id), Some(cell(101, 100)));
}

#[test]
fn the_origin_follows_the_cell_of_each_birth() {
    let mut world = two_maps();
    let area = spawn(cell(100, 100), cell(109, 100), 1);
    install(&mut world, 1, &[area], &mut Scripted::new([(10, 2), (1, 0)]));
    let (player, _) = enter(&mut world, cell(104, 100));
    let (monster, id) = (first_monster(&world, player), first_id(&world, player));
    hit(&mut world, monster, strike(player, 1), Duration::ZERO);
    advance(&mut world, secs(12), &mut Scripted::new([(10, 7), (1, 0)]));
    assert_eq!(world.monster_origin(id), Some(cell(107, 100)));
    assert_eq!(world.monster_sightings(player)[0].cell, cell(107, 100));
}

#[test]
fn new_rates_apply_to_later_deaths_and_leave_confirmed_ones_alone() {
    let (mut world, player, monster) = duel(1);
    let rates = |factor| KillRates::new(factor, factor + 1.0, factor + 2.0).expect("valid rates");
    world.set_kill_rates(rates(5.0));
    let first = kill_in(&hit(&mut world, monster, strike(player, 1), Duration::ZERO));
    world.set_kill_rates(rates(9.0));
    advance(&mut world, secs(12), &mut quiet());
    let monster = first_monster(&world, player);
    let second = kill_in(&hit(&mut world, monster, strike(player, 1), secs(13)));
    assert_eq!((first.rates, second.rates), (rates(5.0), rates(9.0)));
}

#[test]
fn installing_monsters_again_forgets_pending_returns() {
    let (mut world, player, monster) = duel(1);
    let first = kill_in(&hit(&mut world, monster, strike(player, 1), Duration::ZERO));
    let mut facts = Vec::new();
    world.leave(player, &mut facts);
    install(&mut world, 1, &[point(HOME)], &mut quiet());
    assert!(advance(&mut world, secs(60), &mut quiet()).is_empty());
    let (player, _) = enter(&mut world, cell(102, 100));
    let monster = first_monster(&world, player);
    let second = kill_in(&hit(&mut world, monster, strike(player, 1), secs(61)));
    assert_ne!(first.id, second.id);
}

#[test]
fn a_hit_held_over_a_rebirth_does_not_reach_the_new_life() {
    let (mut world, player, held) = duel(1);
    hit(&mut world, held, strike(player, 1), Duration::ZERO);
    advance(&mut world, secs(12), &mut quiet());
    let mut facts = Vec::new();
    let late = world.strike_monster(held, strike(player, 1), secs(12), &mut facts);
    assert_eq!(late, Err(StrikeRefusal::TargetDead));
    assert!(facts.is_empty());
    let fresh = first_monster(&world, player);
    assert_ne!(fresh, held);
    kill_in(&hit(&mut world, fresh, strike(player, 1), secs(13)));
}

#[test]
fn a_hit_says_whether_it_killed() {
    let (mut world, player, monster) = duel(10);
    let mut facts = Vec::new();
    let mut blow = |damage| world.strike_monster(monster, strike(player, damage), secs(1), &mut facts);
    assert_eq!(blow(0), Ok(StrikeOutcome::Survived));
    assert_eq!(blow(9), Ok(StrikeOutcome::Survived));
    assert_eq!(blow(1), Ok(StrikeOutcome::Killed));
}

#[test]
fn hits_without_damage_take_no_slot() {
    let mut world = two_maps();
    install(&mut world, 10, &[point(HOME)], &mut quiet());
    let players: Vec<_> = (0..41).map(|_| enter(&mut world, cell(101, 100)).0).collect();
    let monster = first_monster(&world, players[0]);
    for &player in &players[..40] {
        hit(&mut world, monster, strike(player, 0), secs(1));
    }
    let kill = kill_in(&hit(&mut world, monster, strike(players[40], 10), secs(2)));
    assert_eq!(
        kill.contributions,
        [Contribution {
            player: players[40],
            damage: 10
        }]
    );
}

#[test]
fn a_disconnected_attacker_gives_up_the_slot_of_a_full_list() {
    let mut world = two_maps();
    install(&mut world, 100, &[point(HOME)], &mut quiet());
    let players: Vec<_> = (0..41).map(|_| enter(&mut world, cell(101, 100)).0).collect();
    let monster = first_monster(&world, players[0]);
    for &player in &players[..40] {
        hit(&mut world, monster, strike(player, 1), secs(1));
    }
    world.set_connected(players[5], false);
    hit(&mut world, monster, strike(players[40], 1), secs(2));
    let kill = kill_in(&hit(&mut world, monster, strike(players[0], 100), secs(3)));
    let listed: Vec<_> = kill.contributions.iter().map(|entry| entry.player).collect();
    assert_eq!(listed.len(), 40);
    assert_eq!(listed[5], players[40]);
}

#[test]
fn only_those_connected_at_the_death_share_it() {
    let (mut world, finisher, monster) = duel(100);
    let (gone, _) = enter(&mut world, cell(101, 100));
    let (back, _) = enter(&mut world, cell(101, 100));
    hit(&mut world, monster, strike(gone, 60), secs(1));
    hit(&mut world, monster, strike(back, 30), secs(1));
    world.set_connected(gone, false);
    world.set_connected(back, false);
    world.set_connected(back, true);
    let kill = kill_in(&hit(&mut world, monster, strike(finisher, 10), secs(2)));
    let listed: Vec<_> = kill.contributions.iter().map(|entry| entry.player).collect();
    assert_eq!(listed, [back, finisher]);
    assert_eq!(kill.top_damager, Some(back));
}

#[test]
fn returns_wait_for_the_state_pulse_after_the_deadline() {
    let (mut world, player, monster) = duel(1);
    hit(&mut world, monster, strike(player, 1), millis(5_300));
    for now in [millis(16_000), millis(16_350), millis(16_999)] {
        assert!(advance(&mut world, now, &mut quiet()).is_empty(), "at {now:?}");
    }
    assert!(!advance(&mut world, secs(17), &mut quiet()).is_empty());
}

#[test]
fn a_long_pause_does_not_lose_a_pending_return() {
    let (mut world, player, monster) = duel(1);
    hit(&mut world, monster, strike(player, 1), secs(5));
    assert!(!advance(&mut world, millis(100_500), &mut quiet()).is_empty());
    assert!(advance(&mut world, secs(101), &mut quiet()).is_empty());
}

#[test]
fn rates_must_be_finite_and_not_negative() {
    for bad in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(KillRates::new(bad, 1.0, 1.0), None, "{bad}");
        assert_eq!(KillRates::new(1.0, bad, 1.0), None, "{bad}");
        assert_eq!(KillRates::new(1.0, 1.0, bad), None, "{bad}");
    }
    let rates = KillRates::new(0.0, 0.5, 2500.0).expect("valid rates");
    assert_eq!(
        (
            rates.monster_experience_multiplier(),
            rates.common_chance_multiplier(),
            rates.zen_amount_multiplier()
        ),
        (0.0, 0.5, 2500.0)
    );
}

/// Timings unlike the original ones: pulses every 3 s, 5 s of grace and hits that lapse after 2 s.
fn slow() -> LifecycleRules {
    LifecycleRules {
        state_pulse: secs(3),
        respawn_grace: secs(5),
        contribution_lapse: secs(2),
        ..LifecycleRules::default()
    }
}

#[test]
fn a_return_follows_the_configured_grace_and_pulse() {
    let (mut world, player, monster) = duel(10);
    world.set_lifecycle_rules(slow());
    hit(&mut world, monster, strike(player, 10), secs(1));
    // The deadline is 1 s + 10 s of period + 5 s of grace; 18 s is the first pulse past it.
    for second in 2..18 {
        assert!(advance(&mut world, secs(second), &mut quiet()).is_empty(), "{second} s");
    }
    assert!(!advance(&mut world, secs(18), &mut quiet()).is_empty());
}

#[test]
fn hits_lapse_after_the_configured_time() {
    for (killed_at, counted) in [(secs(3), 2), (secs(3) + millis(1), 1)] {
        let (mut world, first, monster) = duel(10);
        world.set_lifecycle_rules(slow());
        let (second, _) = enter(&mut world, cell(101, 100));
        hit(&mut world, monster, strike(first, 1), secs(1));
        let kill = kill_in(&hit(&mut world, monster, strike(second, 9), killed_at));
        assert_eq!(kill.contributions.len(), counted, "killed at {killed_at:?}");
    }
}

/// Kills the monsters with these object numbers, in this order, `apart` from each other.
fn kill_in_turn(world: &mut World, player: PlayerId, indices: [u16; 2], apart: [u64; 2]) {
    let targets = indices.map(|index| {
        world
            .monster_at(player, index)
            .unwrap_or_else(|| panic!("no living monster at {index} for {player:?}"))
    });
    for (target, at) in targets.into_iter().zip(apart) {
        hit(world, target, strike(player, 10), millis(at));
    }
}

fn appeared(facts: &[Fact]) -> Vec<(PlayerId, Vec<u16>)> {
    facts
        .iter()
        .map(|fact| match fact {
            Fact::MonstersAppeared { to, monsters } => (*to, monsters.iter().map(|monster| monster.index).collect()),
            other => panic!("expected only appearances, got {other:?}"),
        })
        .collect()
}

fn seen_indices(world: &World, player: PlayerId) -> Vec<u16> {
    world.monster_sightings(player).iter().map(|seen| seen.index).collect()
}

#[test]
fn births_of_one_pulse_compete_for_a_full_screen_by_object_number() {
    let mut world = two_maps();
    install(&mut world, 10, &[spawn(HOME, HOME, 76)], &mut Scripted::new([]));
    let (player, _) = enter(&mut world, cell(102, 100));
    // The 2 dies first, so it is also the first one due; the 76 takes its place on screen.
    kill_in_turn(&mut world, player, [2, 1], [100, 900]);

    let facts = advance(&mut world, secs(12), &mut quiet());

    assert_eq!(appeared(&facts), [(player, vec![1])]);
    let expected: Vec<u16> = std::iter::once(1).chain(3..=76).collect();
    assert_eq!(seen_indices(&world, player), expected);
}

#[test]
fn every_viewer_hears_of_the_births_of_one_pulse_at_once() {
    let mut world = two_maps();
    install(&mut world, 10, &[spawn(HOME, HOME, 2)], &mut Scripted::new([]));
    let (first, _) = enter(&mut world, cell(102, 100));
    let (second, _) = enter(&mut world, cell(98, 100));
    kill_in_turn(&mut world, first, [2, 1], [100, 900]);

    let facts = advance(&mut world, secs(12), &mut quiet());

    assert_eq!(appeared(&facts), [(first, vec![1, 2]), (second, vec![1, 2])]);
}

#[test]
fn births_of_one_pulse_roll_their_cells_in_the_order_they_fell_due() {
    let mut world = two_maps();
    let area = spawn(HOME, cell(101, 100), 2);
    let born = [(2, 0), (1, 0), (2, 0), (1, 0)];
    install(&mut world, 10, &[area], &mut Scripted::new(born));
    let (player, _) = enter(&mut world, cell(102, 100));
    kill_in_turn(&mut world, player, [2, 1], [100, 900]);

    advance(
        &mut world,
        secs(12),
        &mut Scripted::new([(2, 1), (1, 0), (2, 0), (1, 0)]),
    );

    let cells: Vec<_> = world
        .monster_sightings(player)
        .iter()
        .map(|seen| (seen.index, seen.cell))
        .collect();
    assert_eq!(cells, [(1, HOME), (2, cell(101, 100))]);
}

#[test]
fn only_the_appearance_of_a_return_is_marked_newborn() {
    let (mut world, player, monster) = duel(1);
    let (latecomer, _) = enter(&mut world, cell(200, 200));
    hit(&mut world, monster, strike(player, 1), Duration::ZERO);

    let facts = advance(&mut world, secs(12), &mut quiet());

    let [Fact::MonstersAppeared { monsters, .. }] = &facts[..] else {
        panic!("{facts:?}");
    };
    assert!(monsters[0].newborn);
    assert!(!world.monster_sightings(player)[0].newborn);
    let destination = Location {
        map: MAP,
        cell: cell(98, 100),
        facing: Direction::South,
    };
    let mut arrival = Vec::new();
    world
        .relocate(latecomer, destination, &mut arrival)
        .expect("relocation");
    let later: Vec<_> = arrival
        .iter()
        .filter_map(|fact| match fact {
            Fact::MonstersAppeared { monsters, .. } => Some(monsters),
            _ => None,
        })
        .flatten()
        .map(|seen| seen.newborn)
        .collect();
    assert_eq!(later, [false]);
}

/// The original rules with a list of `slots` and a reach of `reach` cells.
fn crowd(slots: u8, reach: u8) -> LifecycleRules {
    LifecycleRules {
        contribution_slots: NonZeroU8::new(slots).unwrap_or_else(|| panic!("empty contribution list")),
        contribution_reach: reach,
        ..LifecycleRules::default()
    }
}

#[test]
fn a_full_list_has_the_configured_number_of_slots() {
    let (mut world, first, monster) = duel(100);
    world.set_lifecycle_rules(crowd(2, 20));
    let (second, _) = enter(&mut world, cell(101, 100));
    let (third, _) = enter(&mut world, cell(99, 100));
    hit(&mut world, monster, strike(first, 1), secs(1));
    hit(&mut world, monster, strike(second, 1), secs(1));
    let kill = kill_in(&hit(&mut world, monster, strike(third, 98), secs(1)));
    let listed: Vec<_> = kill.contributions.iter().map(|entry| entry.player).collect();
    assert_eq!(listed, [first, second]);
}

#[test]
fn attackers_count_within_the_configured_reach() {
    for (distance, counted) in [(3, 2), (4, 1)] {
        let (mut world, finisher, monster) = duel(10);
        world.set_lifecycle_rules(crowd(40, 3));
        let (other, _) = enter(&mut world, cell(100 + distance, 100));
        hit(&mut world, monster, strike(other, 1), secs(1));
        let kill = kill_in(&hit(&mut world, monster, strike(finisher, 9), secs(1)));
        assert_eq!(kill.contributions.len(), counted, "at {distance} cells");
    }
}

#[test]
fn a_group_death_drops_stale_attackers_before_naming_the_top_one() {
    let (mut world, finisher, monster) = duel(10);
    let (leader, _) = enter(&mut world, cell(101, 100));
    let in_party = |player, damage| Strike {
        mode: ShareMode::Party,
        ..strike(player, damage)
    };
    hit(&mut world, monster, in_party(leader, 8), secs(1));
    let kill = kill_in(&hit(&mut world, monster, in_party(finisher, 2), secs(22)));
    assert_eq!(kill.top_damager, Some(finisher));
}

mod hit_rules;
