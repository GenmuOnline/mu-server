//! How idle monsters wander, as the players around them see it.

use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Dice, Direction, Fact, MapNumber, MapRules, MonsterKind, MonsterRules,
    MonsterSighting, Npc, NpcKind, Path, PlayerId, Spawn, SpawnFacing, Terrain, VisibilityUpdate, World,
};

const MAP: MapNumber = MapNumber(0);
const FAR: u8 = 255;

/// Rolls in order, each with the number of sides the game is expected to ask for.
#[derive(Default)]
struct Scripted(VecDeque<(u32, u32)>);

impl Scripted {
    /// The monster whose turn it is stays put for one decision.
    fn rest(&mut self) -> &mut Self {
        self.0.push_back((2, 0));
        self
    }

    /// The monster whose turn it is looks for somewhere to go.
    fn wander(&mut self) -> &mut Self {
        self.0.push_back((2, 1));
        self
    }

    /// One attempted destination, as an offset from the monster with a move range of three.
    fn towards(&mut self, x: i8, y: i8) -> &mut Self {
        for offset in [x, y] {
            let roll = u32::from((offset + 3).unsigned_abs());
            self.0.push_back((7, roll));
        }
        self
    }

    fn walk_by(&mut self, x: i8, y: i8) -> &mut Self {
        self.wander().towards(x, y)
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

fn rules() -> MonsterRules {
    MonsterRules {
        decision: Duration::from_millis(500),
        path_step: Duration::from_millis(300),
        path_nodes: 14,
        path_retreats: 9,
        rest: Duration::from_millis(500),
        stuck_rest: Duration::from_millis(1000),
        destination_attempts: NonZeroU8::MIN.saturating_add(9),
        diagonal_percent: NonZeroU16::MIN.saturating_add(129),
    }
}

struct Stage {
    view_cells: u8,
    rules: MonsterRules,
    attribute: u8,
    move_range: u8,
    distance: u8,
    npcs: Vec<Npc>,
    visibility: VisibilityUpdate,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            view_cells: FAR,
            rules: rules(),
            attribute: 2,
            move_range: 3,
            distance: 5,
            npcs: Vec::new(),
            visibility: VisibilityUpdate::Simultaneous,
        }
    }
}

impl Stage {
    /// A world with one Bull Fighter per birthplace and count.
    fn world(self, births: &[(Cell, u16)]) -> World {
        let maps = BTreeMap::from([(MAP, open_map(self.view_cells))]);
        let mut world = World::with_visibility(maps, self.visibility);
        assert!(world.set_npcs(self.npcs));
        let spawns: Vec<_> = births
            .iter()
            .map(|&(at, count)| spawn(at, count, self.distance))
            .collect();
        let kind = MonsterKind {
            attribute: Attribute(self.attribute),
            ..bull_fighter(self.move_range)
        };
        let omitted = world.set_monsters(&[kind], &spawns, &mut Scripted::default());
        assert_eq!(omitted, Ok(Vec::new()));
        world.set_monster_rules(self.rules);
        world
    }
}

fn open_map(view_cells: u8) -> MapRules {
    let Ok(cells): Result<Box<[u8; 65_536]>, _> = vec![0; 65_536].into_boxed_slice().try_into() else {
        panic!("terrain must have 65,536 cells");
    };
    MapRules {
        terrain: Terrain::new(cells),
        view_cells,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    }
}

fn bull_fighter(move_range: u8) -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN,
        min_damage: 1,
        max_damage: 2,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 1,
        move_range,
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

fn spawn(at: Cell, count: u16, distance: u8) -> Spawn {
    Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MAP,
        start: at,
        end: at,
        distance,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN.saturating_add(count - 1),
        life: None,
        respawn: None,
    }
}

fn enter(world: &mut World, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: "observer".into(),
        class: ClassKey("TestClass".into()),
        map: MAP,
        cell: at,
        facing: Direction::South,
    };
    match world.enter(arrival, &mut Vec::new()) {
        Ok(player) => player,
        Err(error) => panic!("could not place the player: {error}"),
    }
}

/// Turns the world every 50 ms up to and including `until`, keeping what it reports.
fn run(world: &mut World, dice: &mut Scripted, from: u64, until: u64) -> Vec<Fact> {
    let mut facts = Vec::new();
    for now in (from..=until).step_by(50) {
        world.advance(Duration::from_millis(now), dice, &mut facts);
    }
    assert_eq!(dice.0.len(), 0, "rolls left unused by {until} ms");
    facts
}

fn at(world: &mut World, dice: &mut Scripted, now: u64) -> Vec<Fact> {
    let mut facts = Vec::new();
    world.advance(Duration::from_millis(now), dice, &mut facts);
    assert_eq!(dice.0.len(), 0, "rolls left unused at {now} ms");
    facts
}

fn seen(world: &World, player: PlayerId) -> MonsterSighting {
    let monsters = world.monster_sightings(player);
    assert_eq!(monsters.len(), 1);
    monsters[0]
}

fn walking(to: PlayerId, target: Cell, facing: Direction) -> Fact {
    Fact::MonsterWalking {
        to,
        key: 1,
        target,
        facing,
    }
}

#[test]
fn a_resting_monster_decides_again_at_the_next_decision_pulse() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    assert_eq!(run(&mut world, &mut dice, 0, 450), []);
    assert_eq!(at(&mut world, dice.rest(), 500), []);
    assert_eq!(run(&mut world, &mut dice, 550, 950), []);
    assert_eq!(at(&mut world, dice.rest(), 1000), []);
}

#[test]
fn a_chosen_destination_is_announced_with_the_facing_of_the_last_step() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    let facts = at(&mut world, dice.walk_by(2, 1), 500);

    let heading = seen(&world, player);
    assert_eq!((heading.cell, heading.target), (cell(180, 127), cell(182, 128)));
    assert!(matches!(facts[..], [Fact::MonsterWalking { to, key: 1, target, .. }]
        if to == player && target == cell(182, 128)));
}

#[test]
fn a_monster_with_no_acceptable_destination_waits_a_second_after_ten_attempts() {
    let stage = Stage {
        distance: 0,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    dice.wander();
    for _ in 0..10 {
        dice.towards(1, 0);
    }
    assert_eq!(at(&mut world, &mut dice, 500), []);
    assert_eq!(run(&mut world, &mut dice, 550, 1450), []);
    assert_eq!(at(&mut world, dice.rest(), 1500), []);
}

#[test]
fn a_monster_with_no_move_range_looks_for_no_destination() {
    let stage = Stage {
        move_range: 0,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    assert_eq!(at(&mut world, dice.wander(), 500), []);
    assert_eq!(at(&mut world, dice.rest(), 1000), []);
}

#[test]
fn the_profile_limits_how_far_a_route_reaches() {
    let stage = Stage {
        rules: MonsterRules {
            path_nodes: 2,
            ..rules()
        },
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    assert_eq!(at(&mut world, dice.walk_by(3, 0), 500), []);
    assert_eq!(seen(&world, player).target, cell(180, 127));
}

/// The F04 Bull Fighter walks three cells east, rests and then draws (186,127) before (185,129).
fn wander_twice() -> (Vec<Fact>, MonsterSighting, PlayerId) {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    let mut facts = at(&mut world, dice.walk_by(3, 0), 500);
    dice.rest().rest().rest();
    facts.extend(run(&mut world, &mut dice, 550, 2450));
    assert_eq!(seen(&world, player).cell, cell(183, 127));
    dice.walk_by(3, 0).towards(2, 2);
    facts.extend(at(&mut world, &mut dice, 2500));
    (facts, seen(&world, player), player)
}

#[test]
fn a_destination_too_far_from_the_birthplace_is_drawn_again() {
    let (facts, monster, player) = wander_twice();

    assert_eq!(monster.target, cell(185, 129));
    assert_eq!(
        facts,
        [
            walking(player, cell(183, 127), Direction::East),
            walking(player, cell(185, 129), Direction::SouthEast),
        ]
    );
}

#[test]
fn the_same_rolls_clock_and_orders_give_the_same_facts() {
    assert_eq!(wander_twice(), wander_twice());
}

/// A walk of one cell prepared at 500 ms, seen at the last pulse that must wait and the first that moves.
fn first_step(path_step: u64, offset: (i8, i8), still_at: u64, moved_at: u64) {
    let stage = Stage {
        rules: MonsterRules {
            path_step: Duration::from_millis(path_step),
            ..rules()
        },
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(offset.0, offset.1), 500);
    let target = seen(&world, player).target;

    // Every decision before the step rests.
    for _ in 0..(still_at - 500) / 500 {
        dice.rest();
    }
    run(&mut world, &mut dice, 550, still_at);
    at(&mut world, &mut dice, still_at);
    assert_eq!(seen(&world, player).cell, cell(180, 127));

    if moved_at / 500 > still_at / 500 {
        dice.rest();
    }
    run(&mut world, &mut dice, moved_at, moved_at);
    assert_eq!(seen(&world, player).cell, target);
}

#[test]
fn a_straight_step_needs_more_than_the_move_interval() {
    first_step(100, (1, 0), 900, 1000);
}

#[test]
fn a_diagonal_step_needs_more_than_thirteen_tenths_of_the_move_interval() {
    first_step(20, (1, 1), 1020, 1040);
}

#[test]
fn a_new_route_restarts_the_wait_for_the_first_step() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(1, 0), 500);
    dice.rest().rest().rest();
    run(&mut world, &mut dice, 550, 2450);

    at(&mut world, dice.walk_by(1, 0), 2500);
    run(&mut world, &mut dice, 2550, 2700);
    assert_eq!(seen(&world, player).cell, cell(181, 127));

    run(&mut world, dice.rest(), 2750, 3000);
    assert_eq!(seen(&world, player).cell, cell(182, 127));
}

#[test]
fn a_late_turn_moves_a_monster_a_single_step() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(3, 0), 500);

    at(&mut world, dice.rest(), 5000);

    assert_eq!(seen(&world, player).cell, cell(181, 127));
}

#[test]
fn a_monster_nobody_sees_neither_rolls_nor_moves_and_decides_once_on_return() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let mut dice = Scripted::default();
    assert_eq!(run(&mut world, &mut dice, 0, 60_000), []);
    let player = enter(&mut world, cell(100, 100));
    assert_eq!(seen(&world, player).cell, cell(180, 127));

    assert_eq!(run(&mut world, &mut dice, 60_050, 60_450), []);
    assert_eq!(at(&mut world, dice.rest(), 60_500), []);
    assert_eq!(run(&mut world, &mut dice, 60_550, 60_950), []);
}

#[test]
fn a_walk_in_progress_ends_after_the_last_player_leaves() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(3, 0), 500);
    run(&mut world, dice.rest().rest(), 550, 1800);
    assert_eq!(seen(&world, player).cell, cell(182, 127));
    world.leave(player, &mut Vec::new());

    assert_eq!(run(&mut world, &mut dice, 1850, 60_000), []);
    let returned = enter(&mut world, cell(100, 100));

    let monster = seen(&world, returned);
    assert_eq!((monster.cell, monster.target), (cell(183, 127), cell(183, 127)));
}

#[test]
fn a_monster_keeps_deciding_while_one_of_two_players_stays() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let first = enter(&mut world, cell(100, 100));
    enter(&mut world, cell(101, 100));
    world.leave(first, &mut Vec::new());
    let mut dice = Scripted::default();

    assert_eq!(at(&mut world, dice.rest(), 500), []);
}

#[test]
fn the_twenty_first_player_alone_keeps_a_monster_wandering_and_hears_of_it() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let players: Vec<_> = (0..21).map(|_| enter(&mut world, cell(100, 100))).collect();
    let monster = seen(&world, players[20]).monster;
    for &player in &players[..20] {
        world.leave(player, &mut Vec::new());
    }
    assert_eq!(world.monster_observers(monster), []);
    let mut dice = Scripted::default();

    let facts = at(&mut world, dice.walk_by(1, 0), 500);

    assert_eq!(facts, [walking(players[20], cell(181, 127), Direction::East)]);
}

#[test]
fn a_step_takes_a_monster_into_and_out_of_a_players_view() {
    let stage = Stage {
        view_cells: 5,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(106, 100), 1)]);
    let near = enter(&mut world, cell(100, 100));
    enter(&mut world, cell(110, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(-1, 0), 500);

    let arrived = run(&mut world, dice.rest(), 550, 1200);
    assert!(matches!(&arrived[..], [Fact::MonstersAppeared { to, monsters }]
        if *to == near && monsters[0].cell == cell(105, 100)));

    run(&mut world, dice.rest().rest(), 1250, 2450);
    at(&mut world, dice.walk_by(1, 0), 2500);
    let left = run(&mut world, dice.rest(), 2550, 3000);
    assert_eq!(
        left,
        [Fact::MonstersDisappeared {
            to: near,
            keys: vec![1],
        }]
    );
}

fn guard(at: Cell) -> Npc {
    Npc {
        key: "guard".into(),
        kind: NpcKind::Vault,
        map: MAP,
        cell: at,
        facing: Direction::South,
        class: 240,
        interaction_range: 3,
    }
}

/// Queues one decision per monster, in object number order.
fn decisions(dice: &mut Scripted, choices: impl IntoIterator<Item = Option<(i8, i8)>>) {
    for choice in choices {
        match choice {
            Some((x, y)) => dice.walk_by(x, y),
            None => dice.rest(),
        };
    }
}

#[test]
fn actors_never_keep_a_monster_from_crossing_or_reaching_their_cell() {
    let stage = Stage {
        npcs: vec![guard(cell(179, 127))],
        ..Stage::default()
    };
    // Fifteen share a cell and a visitor comes from two cells west.
    let mut world = stage.world(&[(cell(180, 127), 15), (cell(178, 127), 1)]);
    let player = enter(&mut world, cell(181, 127));
    let mut dice = Scripted::default();
    let visitor_only = |step| (0..16).map(move |monster| (monster == 15).then_some(step));

    decisions(&mut dice, visitor_only((2, 0)));
    decisions(&mut dice, [None; 32]);
    run(&mut world, &mut dice, 0, 1950);
    decisions(&mut dice, (0..16).map(|monster| (monster == 0).then_some((1, 0))));
    decisions(&mut dice, [None; 16]);
    run(&mut world, &mut dice, 2000, 2950);
    decisions(&mut dice, visitor_only((1, 0)));
    decisions(&mut dice, [None; 16]);
    run(&mut world, &mut dice, 3000, 3950);
    decisions(
        &mut dice,
        (0..16).map(|monster| (1..15).contains(&monster).then_some((1, 0))),
    );
    decisions(&mut dice, [None; 16]);
    run(&mut world, &mut dice, 4000, 4950);

    let monsters = world.monster_sightings(player);
    assert_eq!(monsters.len(), 16);
    assert!(monsters.iter().all(|monster| monster.cell == cell(181, 127)));
}

#[test]
fn a_new_route_turns_the_monster_the_way_it_will_arrive() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    assert_eq!(seen(&world, player).facing, 254);

    at(&mut world, dice.walk_by(2, 1), 500);
    assert_eq!(seen(&world, player).facing, 3);

    run(&mut world, dice.rest(), 550, 1200);
    assert_eq!(
        (seen(&world, player).cell, seen(&world, player).facing),
        (cell(181, 128), 4)
    );

    run(&mut world, dice.rest(), 1250, 1800);
    assert_eq!(
        (seen(&world, player).cell, seen(&world, player).facing),
        (cell(182, 128), 3)
    );
}

#[test]
fn a_route_chosen_mid_walk_starts_from_the_cell_reached_and_waits_anew() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(3, 0), 500);
    run(&mut world, dice.rest(), 550, 1450);

    let facts = at(&mut world, dice.walk_by(0, 2), 1500);

    assert_eq!(facts, [walking(player, cell(181, 129), Direction::South)]);
    // The replaced route would have stepped at 1800.
    run(&mut world, &mut dice, 1550, 1800);
    assert_eq!(seen(&world, player).cell, cell(181, 127));
    run(&mut world, dice.rest(), 1850, 2100);
    assert_eq!(seen(&world, player).cell, cell(181, 128));
}

#[test]
fn a_species_without_attribute_neither_rolls_nor_moves() {
    let stage = Stage {
        attribute: 0,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    enter(&mut world, cell(100, 100));

    assert_eq!(run(&mut world, &mut Scripted::default(), 0, 2000), []);
}

#[test]
fn attribute_one_hundred_without_an_owner_tosses_the_coin_and_stays() {
    let stage = Stage {
        attribute: 100,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();

    assert_eq!(at(&mut world, dice.rest(), 500), []);
    assert_eq!(at(&mut world, dice.wander(), 1000), []);

    assert_eq!(seen(&world, player).target, cell(180, 127));
}

#[test]
fn a_late_turn_measures_waits_and_steps_from_the_moment_it_ran() {
    let mut world = Stage::default().world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(1, 0), 1499);

    assert_eq!(at(&mut world, &mut dice, 1500), []);

    assert_eq!(seen(&world, player).cell, cell(180, 127));
    run(&mut world, dice.rest(), 2000, 2000);
    run(&mut world, &mut dice, 2100, 2100);
    assert_eq!(seen(&world, player).cell, cell(181, 127));
}

fn walk_one(world: &mut World, player: PlayerId, direction: Direction, now: u64) {
    let Some((_, from)) = world.where_is(player) else {
        panic!("walker must be present");
    };
    let path = Path {
        from,
        steps: vec![direction],
        facing: direction,
    };
    world.walk(player, path, Duration::from_millis(now), &mut Vec::new());
}

/// Who entered or left a player's view, in the order it was reported.
fn view_changes(facts: &[Fact], viewer: PlayerId) -> Vec<(bool, Vec<u16>)> {
    facts
        .iter()
        .filter_map(|fact| match fact {
            Fact::MonstersAppeared { to, monsters } if *to == viewer => {
                Some((true, monsters.iter().map(|monster| monster.index).collect()))
            }
            Fact::MonstersDisappeared { to, keys } if *to == viewer => Some((false, keys.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_player_and_the_monsters_stepping_together_are_compared_once() {
    let stage = Stage {
        view_cells: 1,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(11, 10), 1), (cell(10, 10), 930)]);
    let player = enter(&mut world, cell(10, 10));
    let mut dice = Scripted::default();
    for _ in 0..75 {
        dice.walk_by(-1, 0);
    }
    at(&mut world, &mut dice, 500);
    for _ in 0..75 {
        dice.rest();
    }
    at(&mut world, &mut dice, 1000);
    walk_one(&mut world, player, Direction::West, 1190);

    let facts = at(&mut world, &mut dice, 1200);

    assert_eq!(view_changes(&facts, player), []);
    let seen: Vec<_> = world
        .monster_sightings(player)
        .iter()
        .map(|monster| monster.index)
        .collect();
    assert_eq!(seen, (1..=75).collect::<Vec<u16>>());
}

/// Monster 1 walks into the view of the player at (10, 10) as monster 2 walks out of it.
fn swapping_monsters(visibility: VisibilityUpdate) -> Vec<(bool, Vec<u16>)> {
    let stage = Stage {
        view_cells: 1,
        visibility,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(12, 10), 1), (cell(9, 10), 1)]);
    let viewer = enter(&mut world, cell(10, 10));
    enter(&mut world, cell(12, 10));
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(-1, 0).walk_by(-1, 0), 500);
    let facts = run(&mut world, dice.rest().rest(), 550, 1200);
    view_changes(&facts, viewer)
}

#[test]
fn simultaneous_monster_steps_report_departures_before_arrivals() {
    let changes = swapping_monsters(VisibilityUpdate::Simultaneous);

    assert_eq!(changes, [(false, vec![2]), (true, vec![1])]);
}

#[test]
fn sequential_monster_steps_report_each_change_in_object_order() {
    let changes = swapping_monsters(VisibilityUpdate::Sequential);

    assert_eq!(changes, [(true, vec![1]), (false, vec![2])]);
}

#[test]
fn a_reverse_slot_freed_by_a_monster_step_goes_to_the_newcomer() {
    let stage = Stage {
        view_cells: 1,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(10, 10), 1)]);
    let coming = enter(&mut world, cell(12, 10));
    let leaving = enter(&mut world, cell(9, 10));
    for _ in 0..19 {
        enter(&mut world, cell(10, 10));
    }
    let monster = seen(&world, leaving).monster;
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(1, 0), 500);

    run(&mut world, dice.rest(), 550, 1200);

    assert_eq!(seen(&world, coming).cell, cell(11, 10));
    assert_eq!(world.monster_observers(monster).len(), 20);
    assert!(world.monster_observers(monster).contains(&coming));
    assert!(!world.monster_observers(monster).contains(&leaving));
}

#[test]
fn monsters_on_different_maps_roll_in_object_number_order() {
    let other = MapNumber(3);
    let maps = BTreeMap::from([(MAP, open_map(FAR)), (other, open_map(FAR))]);
    let mut world = World::new(maps);
    let births = [
        Spawn {
            map: other,
            ..spawn(cell(180, 127), 1, 5)
        },
        spawn(cell(180, 127), 1, 5),
    ];
    let omitted = world.set_monsters(&[bull_fighter(3)], &births, &mut Scripted::default());
    assert_eq!(omitted, Ok(Vec::new()));
    world.set_monster_rules(rules());
    let [first, _] = [other, MAP].map(|map| {
        let arrival = Arrival {
            name: "observer".into(),
            class: ClassKey("TestClass".into()),
            map,
            cell: cell(100, 100),
            facing: Direction::South,
        };
        world
            .enter(arrival, &mut Vec::new())
            .unwrap_or_else(|error| panic!("{error}"))
    });
    let mut dice = Scripted::default();

    let facts = at(&mut world, dice.walk_by(1, 0).rest(), 500);

    assert_eq!(facts, [walking(first, cell(181, 127), Direction::East)]);
}

fn one_monster(rules: MonsterRules, distance: u8) -> (World, PlayerId) {
    let stage = Stage {
        rules,
        distance,
        ..Stage::default()
    };
    let mut world = stage.world(&[(cell(180, 127), 1)]);
    let player = enter(&mut world, cell(100, 100));
    (world, player)
}

#[test]
fn each_world_rests_as_long_as_its_rules_say() {
    let patient = MonsterRules {
        rest: Duration::from_millis(1500),
        ..rules()
    };
    let (mut slow, _) = one_monster(patient, 5);
    let (mut usual, _) = one_monster(rules(), 5);
    let mut dice = Scripted::default();

    at(&mut slow, dice.rest(), 500);
    at(&mut usual, dice.rest(), 500);

    assert_eq!(run(&mut slow, &mut dice, 550, 1950), []);
    run(&mut usual, dice.rest().rest(), 550, 1950);
    at(&mut slow, dice.rest(), 2000);
}

#[test]
fn the_profile_sets_how_many_destinations_are_tried_and_how_long_it_then_waits() {
    let hurried = MonsterRules {
        destination_attempts: NonZeroU8::MIN.saturating_add(1),
        stuck_rest: Duration::from_millis(2000),
        ..rules()
    };
    let (mut world, _) = one_monster(hurried, 0);
    let mut dice = Scripted::default();

    at(&mut world, dice.wander().towards(1, 0).towards(1, 0), 500);

    assert_eq!(run(&mut world, &mut dice, 550, 2450), []);
    at(&mut world, dice.rest(), 2500);
}

#[test]
fn the_profile_sets_how_much_longer_a_diagonal_step_takes() {
    let level = MonsterRules {
        path_step: Duration::from_millis(20),
        diagonal_percent: NonZeroU16::MIN.saturating_add(99),
        ..rules()
    };
    let (mut world, player) = one_monster(level, 5);
    let mut dice = Scripted::default();
    at(&mut world, dice.walk_by(1, 1), 500);

    at(&mut world, &mut dice, 900);
    assert_eq!(seen(&world, player).cell, cell(180, 127));
    at(&mut world, &mut dice, 920);

    assert_eq!(seen(&world, player).cell, cell(181, 128));
}
