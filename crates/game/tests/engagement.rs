#![allow(clippy::expect_used, clippy::unwrap_used, reason = "fixture helpers of a test crate")]

mod engagement_rules;
mod monster_limits;

use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::engagement::{
    Action, Blow, Candidate, EngagementRules, Hunter, Mind, Mood, Quarry, Standing, Surroundings, Tempo, Turn,
};
use game::{
    Arrival, Attribute, Cell, ClassKey, Dice, Direction, Emotion, MapNumber, MapRules, MonsterKind, PlayerId, Spawn,
    SpawnFacing, Terrain, World, path,
};
use slotmap::SlotMap;

const TEMPO: Tempo = Tempo {
    chase: Duration::from_millis(400),
    blocked: Duration::from_millis(400),
    flee: Duration::from_millis(800),
};
const ATTACK: Option<Duration> = Some(Duration::from_millis(1600));
const SPOT: Cell = Cell { x: 180, y: 127 };

struct Script(VecDeque<u32>);

impl Dice for Script {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.0.pop_front().expect("unscripted roll") % sides
    }
}

fn dice(rolls: &[u32]) -> Script {
    Script(rolls.iter().copied().collect())
}

fn bull_fighter() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::new(120).unwrap(),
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
        item_rate: NonZeroU32::new(130).unwrap(),
        money_rate: NonZeroU32::new(10).unwrap(),
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

fn terrain(marks: &[(u8, u8, u8)]) -> Terrain {
    let mut cells: Box<[u8; 65_536]> = vec![0; 65_536].into_boxed_slice().try_into().unwrap();
    for &(x, y, attribute) in marks {
        cells[usize::from(y) * 256 + usize::from(x)] = attribute;
    }
    Terrain::new(cells)
}

fn players<const N: usize>() -> [Quarry; N] {
    let mut ids = SlotMap::<PlayerId, ()>::with_key();
    std::array::from_fn(|_| Quarry::Player(ids.insert(())))
}

fn at(quarry: Quarry, x: u8, y: u8) -> Candidate {
    Candidate {
        quarry,
        cell: Cell { x, y },
        standing: Standing::Alive,
    }
}

fn standing(kind: &MonsterKind) -> Hunter<'_> {
    Hunter {
        kind,
        cell: SPOT,
        destination: SPOT,
        walking: false,
        birthplace: SPOT,
        spawn_distance: 5,
    }
}

fn turn(mind: &mut Mind, hunter: &Hunter<'_>, terrain: &Terrain, in_view: &[Candidate]) -> Turn {
    mind.turn(hunter, &Surroundings { terrain, in_view }, &TEMPO)
}

/// A mind that has noticed `quarry` standing two cells east.
fn noticing(kind: &MonsterKind, quarry: Quarry) -> Mind {
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    turn(&mut mind, &standing(kind), &terrain(&[]), &[at(quarry, 182, 127)]);
    mind
}

#[test]
fn a_player_four_cells_away_is_noticed_and_one_five_cells_away_is_not() {
    let kind = bull_fighter();
    let [player] = players();
    for (x, expected) in [(184, Some(player)), (185, None)] {
        let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
        let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(player, x, 127)]);
        assert_eq!(turn.action, Action::Rest);
        assert_eq!(mind.target(), expected, "x = {x}");
    }
}

#[test]
fn equal_truncated_distances_keep_the_first_in_the_view_list() {
    let kind = bull_fighter();
    let [diagonal, straight] = players();
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    let view = [at(diagonal, 181, 128), at(straight, 181, 127)];
    turn(&mut mind, &standing(&kind), &terrain(&[]), &view);
    assert_eq!(mind.target(), Some(diagonal));
}

#[test]
fn game_masters_teleporting_and_dead_players_are_passed_over() {
    let kind = bull_fighter();
    let [skipped, other] = players();
    for standing_of_near in [Standing::GameMaster, Standing::Teleporting, Standing::Dead] {
        let near = Candidate {
            standing: standing_of_near,
            ..at(skipped, 179, 127)
        };
        let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
        turn(&mut mind, &standing(&kind), &terrain(&[]), &[near, at(other, 183, 127)]);
        assert_eq!(mind.target(), Some(other), "{near:?}");
    }
}

#[test]
fn species_that_never_act_or_are_summons_notice_nobody() {
    let [player] = players();
    for attribute in [0, 100] {
        let kind = MonsterKind {
            attribute: Attribute(attribute),
            ..bull_fighter()
        };
        let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
        for _ in 0..2 {
            let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(player, 181, 127)]);
            assert_eq!(
                (turn.action, mind.target()),
                (Action::Rest, None),
                "attribute {attribute}"
            );
        }
    }
}

#[test]
fn an_adjacent_quarry_is_struck_at_the_attack_interval() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(player, 181, 128)]);
    assert_eq!((turn.action, turn.delay), (Action::Strike(player), ATTACK));
}

#[test]
fn a_ranged_species_reaches_two_cells_further() {
    let kind = MonsterKind {
        attack_type: 100,
        ..bull_fighter()
    };
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(player, 183, 127)]);
    assert_eq!(turn.action, Action::Strike(player));
}

#[test]
fn a_wall_between_adjacent_cells_stops_the_attack() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let wall = terrain(&[(181, 127, 4)]);
    let turn = turn(&mut mind, &standing(&kind), &wall, &[at(player, 181, 127)]);
    assert_eq!((turn.action, turn.delay), (Action::Hold, None));
}

#[test]
fn a_teleporting_quarry_in_reach_is_not_struck() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let gone = Candidate {
        standing: Standing::Teleporting,
        ..at(player, 181, 127)
    };
    let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &[gone]);
    assert_eq!(turn.action, Action::Hold);
}

#[test]
fn a_distant_quarry_is_chased_to_the_cell_beside_it() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(player, 184, 127)]);
    let beside = Cell { x: 183, y: 127 };
    assert_eq!((turn.action, turn.delay), (Action::Chase(beside), Some(TEMPO.chase)));
}

#[test]
fn a_blocked_cell_beside_the_quarry_moves_the_goal_past_it() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let ground = terrain(&[(183, 127, 2)]);
    let turn = turn(&mut mind, &standing(&kind), &ground, &[at(player, 184, 127)]);
    assert_eq!(turn.action, Action::Chase(Cell { x: 185, y: 127 }));
}

#[test]
fn a_safe_cell_beside_the_quarry_gives_no_other_goal() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let ground = terrain(&[(183, 127, 1)]);
    let turn = turn(&mut mind, &standing(&kind), &ground, &[at(player, 184, 127)]);
    assert_eq!(turn.action, Action::Detour(Emotion::Provoked));
    assert_eq!(mind.target(), Some(player));
}

#[test]
fn a_wall_on_the_way_detours_and_then_waits_ten_turns() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let ground = terrain(&[(182, 127, 4)]);
    let view = [at(player, 184, 127)];
    assert_eq!(
        turn(&mut mind, &standing(&kind), &ground, &view).action,
        Action::Detour(Emotion::Provoked)
    );
    for remaining in (0..=10).rev() {
        let waiting = turn(&mut mind, &standing(&kind), &ground, &view);
        assert_eq!((waiting.action, waiting.delay), (Action::Halt, Some(TEMPO.blocked)));
        let expected = if remaining == 0 {
            Mood::Calm
        } else {
            Mood::Blocked { turns: remaining - 1 }
        };
        assert_eq!(mind.mood(), expected);
    }
    assert_eq!(turn(&mut mind, &standing(&kind), &ground, &view).action, Action::Rest);
}

/// Thirty counted turns beside `quarry`, and the one that finds the count spent and still fights.
fn spent_temper(kind: &MonsterKind, quarry: Quarry) -> Mind {
    let mut mind = noticing(kind, quarry);
    for _ in 0..31 {
        let turn = turn(&mut mind, &standing(kind), &terrain(&[]), &[at(quarry, 181, 127)]);
        assert_eq!(turn.action, Action::Strike(quarry));
    }
    mind
}

#[test]
fn a_temper_that_runs_out_sends_the_monster_back_to_look_again() {
    let kind = bull_fighter();
    let [first, closer] = players();
    let cases = [
        (vec![at(first, 181, 127)], Some(first), Mood::Alert { turns: 30 }),
        (vec![at(first, 186, 127)], None, Mood::Calm),
        (
            vec![at(first, 183, 127), at(closer, 181, 128)],
            Some(closer),
            Mood::Alert { turns: 30 },
        ),
    ];
    for (view, target, mood) in cases {
        let mut mind = spent_temper(&kind, first);
        let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &view);
        assert_eq!((turn.action, mind.target(), mind.mood()), (Action::Rest, target, mood));
    }
}

#[test]
fn an_active_route_is_left_to_finish() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let walking = Hunter {
        walking: true,
        ..standing(&kind)
    };
    let turn = turn(&mut mind, &walking, &terrain(&[]), &[at(player, 184, 127)]);
    assert_eq!(turn.action, Action::KeepWalking);
}

#[test]
fn a_distant_player_in_the_safe_zone_is_noticed_and_approached() {
    let kind = bull_fighter();
    let [player] = players();
    let ground = terrain(&[(184, 127, 1)]);
    let view = [at(player, 184, 127)];
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    turn(&mut mind, &standing(&kind), &ground, &view);
    let approach = turn(&mut mind, &standing(&kind), &ground, &view);
    let beside = Cell { x: 183, y: 127 };
    assert_eq!(
        (approach.action, approach.delay),
        (Action::Chase(beside), Some(TEMPO.chase))
    );
}

#[test]
fn a_safe_quarry_is_dropped_only_once_within_reach() {
    let kind = bull_fighter();
    let [player] = players();
    let ground = terrain(&[(181, 127, 1)]);
    let view = [at(player, 181, 127)];
    let mut mind = noticing(&kind, player);
    let dropped = turn(&mut mind, &standing(&kind), &ground, &view);
    assert_eq!((dropped.action, dropped.delay), (Action::Hold, ATTACK));
    assert_eq!((mind.target(), mind.mood()), (None, Mood::Alert { turns: 30 }));
}

#[test]
fn a_route_or_a_wall_keeps_a_safe_quarry() {
    let kind = bull_fighter();
    let [player] = players();
    let view = [at(player, 181, 127)];
    let walking = Hunter {
        walking: true,
        ..standing(&kind)
    };
    let cases = [
        (walking, terrain(&[(181, 127, 1)]), Action::KeepWalking),
        (standing(&kind), terrain(&[(181, 127, 5)]), Action::Hold),
    ];
    for (hunter, ground, action) in cases {
        let mut mind = noticing(&kind, player);
        let kept = turn(&mut mind, &hunter, &ground, &view);
        assert_eq!((kept.action, kept.delay, mind.target()), (action, None, Some(player)));
    }
}

#[test]
fn a_quarry_that_dies_or_leaves_view_is_abandoned() {
    let kind = bull_fighter();
    let [player] = players();
    let dead = Candidate {
        standing: Standing::Dead,
        ..at(player, 181, 127)
    };
    for view in [vec![], vec![dead]] {
        let mut mind = noticing(&kind, player);
        let turn = turn(&mut mind, &standing(&kind), &terrain(&[]), &view);
        assert_eq!((turn.action, mind.target()), (Action::Rest, None));
    }
}

fn strike(mind: &mut Mind, hunter: &Hunter<'_>, ground: &Terrain, view: &[Candidate], (life, rolls): (u32, &[u32])) {
    let blow = Blow {
        attacker: view[0].quarry,
        summoned: false,
        life,
        max_life: hunter.kind.life,
    };
    let around = Surroundings {
        terrain: ground,
        in_view: view,
    };
    let mut script = dice(rolls);
    mind.react(hunter, &around, &blow, &mut script);
    assert!(script.0.is_empty(), "unused rolls");
}

#[test]
fn an_idle_monster_hit_from_afar_turns_on_the_attacker() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    let view = [at(player, 186, 127)];
    strike(&mut mind, &standing(&kind), &terrain(&[]), &view, (100, &[]));
    assert_eq!(mind.target(), Some(player));
    assert_eq!(mind.mood(), Mood::Alert { turns: 10 });
}

#[test]
fn a_distant_attacker_behind_a_wall_blocked_cell_or_safe_ground_is_ignored() {
    let kind = bull_fighter();
    let [player] = players();
    for ground in [
        terrain(&[(183, 127, 4)]),
        terrain(&[(180, 127, 2)]),
        terrain(&[(186, 127, 1)]),
    ] {
        let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
        strike(
            &mut mind,
            &standing(&kind),
            &ground,
            &[at(player, 186, 127)],
            (100, &[]),
        );
        assert_eq!(mind.target(), None);
    }
}

#[test]
fn water_and_cells_off_the_original_line_do_not_hide_the_attacker() {
    let kind = bull_fighter();
    let [player] = players();
    // The line to (184,128) runs through (182,127) and (183,128), not (182,128).
    let ground = terrain(&[(181, 127, 8), (182, 128, 4)]);
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    strike(
        &mut mind,
        &standing(&kind),
        &ground,
        &[at(player, 184, 128)],
        (100, &[]),
    );
    assert_eq!(mind.target(), Some(player));
}

#[test]
fn an_adjacent_attacker_does_not_replace_the_quarry() {
    let kind = bull_fighter();
    let [quarry, attacker] = players();
    let mut mind = noticing(&kind, quarry);
    let view = [at(attacker, 181, 127), at(quarry, 182, 127)];
    strike(&mut mind, &standing(&kind), &terrain(&[]), &view, (100, &[]));
    assert_eq!(mind.target(), Some(quarry));
}

#[test]
fn an_idle_monster_keeps_its_quarry_when_hit_from_afar() {
    let kind = bull_fighter();
    let [quarry, attacker] = players();
    for ground in [terrain(&[]), terrain(&[(183, 127, 4)])] {
        let mut mind = noticing(&kind, quarry);
        let view = [at(attacker, 184, 127), at(quarry, 182, 127)];
        strike(&mut mind, &standing(&kind), &ground, &view, (100, &[]));
        assert_eq!(mind.target(), Some(quarry));
    }
}

#[test]
fn a_hit_between_two_blows_neither_tosses_a_coin_nor_changes_the_quarry() {
    let kind = bull_fighter();
    let [quarry, attacker] = players();
    let mut mind = noticing(&kind, quarry);
    let struck = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(quarry, 181, 127)]);
    assert_eq!(struck.action, Action::Strike(quarry));
    let view = [at(attacker, 186, 127), at(quarry, 181, 127)];
    strike(&mut mind, &standing(&kind), &terrain(&[]), &view, (100, &[]));
    assert_eq!(mind.target(), Some(quarry));
}

/// A walking monster that has noticed a player and is then hit by another.
fn hit_on_the_move(attribute: u8, life: u32, from: u8) -> (Mind, Quarry) {
    let kind = MonsterKind {
        attribute: Attribute(attribute),
        ..bull_fighter()
    };
    let [quarry, attacker] = players();
    let mut mind = noticing(&kind, quarry);
    let walking = Hunter {
        walking: true,
        ..standing(&kind)
    };
    let view = [at(attacker, from, 127), at(quarry, 182, 127)];
    strike(&mut mind, &walking, &terrain(&[]), &view, (life, &[]));
    (mind, quarry)
}

#[test]
fn a_walking_monster_never_changes_quarry() {
    for from in [181, 186] {
        let (mind, quarry) = hit_on_the_move(2, 100, from);
        assert_eq!(mind.target(), Some(quarry), "from {from}");
    }
}

#[test]
fn only_species_that_flee_and_below_half_life_run_away_even_from_an_adjacent_hit() {
    for from in [181, 186] {
        assert_eq!(hit_on_the_move(2, 59, from).0.mood(), Mood::Alert { turns: 10 });
        assert_eq!(hit_on_the_move(1, 60, from).0.mood(), Mood::Alert { turns: 10 });
        assert_eq!(hit_on_the_move(1, 59, from).0.mood(), Mood::Fleeing { turns: 2 });
    }
}

#[test]
fn a_fleeing_monster_backs_three_cells_away_for_three_turns() {
    let (mut mind, quarry) = hit_on_the_move(1, 59, 186);
    let kind = bull_fighter();
    let view = [at(quarry, 182, 129)];
    for _ in 0..3 {
        let flight = turn(&mut mind, &standing(&kind), &terrain(&[]), &view);
        let away = Cell { x: 177, y: 124 };
        assert_eq!((flight.action, flight.delay), (Action::Flee(away), Some(TEMPO.flee)));
    }
    assert_eq!(mind.mood(), Mood::Calm);
}

#[test]
fn a_blocked_monster_can_still_lose_heart() {
    let kind = MonsterKind {
        attribute: Attribute(1),
        ..bull_fighter()
    };
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let ground = terrain(&[(182, 127, 4)]);
    let view = [at(player, 184, 127)];
    turn(&mut mind, &standing(&kind), &ground, &view);
    let walking = Hunter {
        walking: true,
        ..standing(&kind)
    };
    strike(&mut mind, &walking, &ground, &view, (59, &[]));
    assert_eq!(mind.mood(), Mood::Fleeing { turns: 2 });
}

#[test]
fn a_species_without_reaction_attribute_ignores_blows() {
    let kind = MonsterKind {
        attribute: Attribute(0),
        ..bull_fighter()
    };
    let [player] = players();
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    strike(
        &mut mind,
        &standing(&kind),
        &terrain(&[]),
        &[at(player, 186, 127)],
        (100, &[]),
    );
    assert_eq!((mind.target(), mind.mood()), (None, Mood::Calm));
}

#[test]
fn a_game_master_hitting_from_afar_is_turned_on() {
    let kind = bull_fighter();
    let [player] = players();
    let master = Candidate {
        standing: Standing::GameMaster,
        ..at(player, 186, 127)
    };
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    strike(&mut mind, &standing(&kind), &terrain(&[]), &[master], (100, &[]));
    assert_eq!(mind.target(), Some(player));
}

#[test]
fn a_hit_while_fleeing_starts_the_flight_over() {
    let (mut mind, quarry) = hit_on_the_move(1, 59, 186);
    let kind = MonsterKind {
        attribute: Attribute(1),
        ..bull_fighter()
    };
    let walking = Hunter {
        walking: true,
        ..standing(&kind)
    };
    let view = [at(quarry, 182, 127)];
    turn(&mut mind, &walking, &terrain(&[]), &view);
    assert_eq!(mind.mood(), Mood::Fleeing { turns: 1 });
    strike(&mut mind, &walking, &terrain(&[]), &view, (40, &[]));
    assert_eq!(mind.mood(), Mood::Fleeing { turns: 2 });
}

#[test]
fn a_chase_goal_beside_the_quarry_is_walked_straight_to() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    let chase = turn(&mut mind, &standing(&kind), &terrain(&[]), &[at(player, 184, 127)]);
    let Action::Chase(goal) = chase.action else {
        panic!("expected a chase, got {:?}", chase.action);
    };
    let route = path::walk(&terrain(&[]), SPOT, goal, path::Limits { nodes: 14, retreats: 9 }).expect("open ground");
    assert_eq!(route.steps, [Direction::East; 3]);
}

#[test]
fn the_twenty_first_viewer_of_a_monster_is_not_hunted_even_when_adjacent() {
    let map = MapNumber(0);
    let rules = MapRules {
        terrain: terrain(&[]),
        view_cells: 15,
        step: Duration::from_millis(400),
        start_tolerance_cells: 2,
        longest_path_steps: 15,
    };
    let engagement = engagement_rules::engagement_rules();
    let mut world = World::new(BTreeMap::from([(map, rules)]), hit_rules::REPACK, engagement);
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map,
        start: SPOT,
        end: SPOT,
        distance: 5,
        facing: SpawnFacing::from(3),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    let kind = bull_fighter();
    let limits = monster_limits::monster_limits();
    world
        .set_monsters(std::slice::from_ref(&kind), &[spawn], &mut dice(&[]), limits)
        .expect("a valid spawn");
    let mut facts = Vec::new();
    let mut enter = |x| {
        let arrival = Arrival {
            name: "player".into(),
            class: ClassKey("dark_knight".into()),
            map,
            cell: Cell { x, y: 127 },
            facing: Direction::South,
        };
        world.enter(arrival, &mut facts).expect("open ground")
    };
    let first = enter(184);
    for _ in 1..20 {
        enter(184);
    }
    let late = enter(181);
    let monster = world.monster_sightings(late)[0].monster;
    let view: Vec<_> = world
        .monster_observers(monster)
        .into_iter()
        .map(|player| {
            let (_, cell) = world.where_is(player).expect("in the world");
            at(Quarry::Player(player), cell.x, cell.y)
        })
        .collect();
    let mut mind = Mind::with_rules(engagement);
    turn(&mut mind, &standing(&kind), &terrain(&[]), &view);
    assert_eq!(mind.target(), Some(Quarry::Player(first)));
}

#[test]
fn noticing_a_quarry_a_hit_and_an_interruption_use_the_selected_counters() {
    let rules = EngagementRules {
        noticed_turns: NonZeroU8::MIN.saturating_add(3),
        hit_turns: NonZeroU8::MIN.saturating_add(4),
        interrupted_turns: NonZeroU8::MIN.saturating_add(2),
        ..engagement_rules::engagement_rules()
    };
    let mut mind = Mind::with_rules(rules);
    let kind = bull_fighter();
    let hunter = standing(&kind);
    let [player] = players();
    let view = [at(player, 182, 127)];
    let ground = terrain(&[]);
    turn(&mut mind, &hunter, &ground, &view);
    assert_eq!(mind.mood(), Mood::Alert { turns: 4 });

    strike(&mut mind, &hunter, &ground, &view, (120, &[]));
    assert_eq!(mind.mood(), Mood::Alert { turns: 5 });
    mind.interrupt();
    assert_eq!(mind.mood(), Mood::Interrupted { turns: 3 });
    for _ in 0..4 {
        assert_eq!(turn(&mut mind, &hunter, &ground, &view).action, Action::Hold);
    }
    assert_eq!(turn(&mut mind, &hunter, &ground, &view).action, Action::Rest);
}

#[test]
fn an_interrupted_monster_holds_for_two_turns_even_on_the_move() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = noticing(&kind, player);
    mind.interrupt();
    let walking = Hunter {
        walking: true,
        ..standing(&kind)
    };
    let view = [at(player, 181, 127)];
    for _ in 0..2 {
        let held = turn(&mut mind, &walking, &terrain(&[]), &view);
        assert_eq!((held.action, held.delay), (Action::Hold, Some(TEMPO.blocked)));
    }
    assert_eq!(turn(&mut mind, &walking, &terrain(&[]), &view).action, Action::Rest);
}

#[test]
fn a_monster_without_a_quarry_can_be_interrupted() {
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());
    mind.interrupt();
    let view = [at(player, 181, 127)];
    let held = turn(&mut mind, &standing(&kind), &terrain(&[]), &view);
    assert_eq!((held.action, mind.target()), (Action::Hold, None));
}

#[test]
fn only_the_ownerless_neighbor_rolls_to_draw_the_monsters_attention() {
    let kind = bull_fighter();
    let ground = terrain(&[]);
    let mut ids = SlotMap::<game::MonsterId, ()>::with_key();
    let [quarry] = players();
    for (summoned, face, previous, takes_attention) in [
        (false, 1, None, false),
        (true, 1, None, true),
        (false, 0, Some(quarry), true),
    ] {
        let rules = EngagementRules {
            summon_neighbor_one_in: NonZeroU32::new(7).unwrap(),
            ..engagement_rules::engagement_rules()
        };
        let mut mind = Mind::with_rules(rules);
        let attacker = Quarry::Monster(ids.insert(()));
        if let Some(previous) = previous {
            mind.take(previous);
        }
        let view = [at(attacker, 181, 127), at(quarry, 180, 128)];
        let around = Surroundings {
            terrain: &ground,
            in_view: &view,
        };
        let blow = Blow {
            attacker,
            summoned,
            life: 100,
            max_life: kind.life,
        };
        let mut rolls = Vec::new();
        mind.react(
            &standing(&kind),
            &around,
            &blow,
            &mut NeighborDie {
                rolls: &mut rolls,
                face,
            },
        );
        let expected_rolls: &[u32] = if summoned { &[] } else { &[7] };
        assert_eq!(rolls, expected_rolls, "summoned={summoned}, face={face}");
        assert_eq!(
            mind.target(),
            if takes_attention { Some(attacker) } else { previous },
            "summoned={summoned}, face={face}"
        );
    }
}

struct NeighborDie<'a> {
    rolls: &'a mut Vec<u32>,
    face: u32,
}

impl Dice for NeighborDie<'_> {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.rolls.push(sides.get());
        self.face
    }
}

#[test]
fn a_stationary_monster_hit_below_half_life_after_a_strike_stays_alert() {
    let kind = MonsterKind {
        attribute: Attribute(1),
        ..bull_fighter()
    };
    let [quarry, attacker] = players();
    let mut mind = noticing(&kind, quarry);
    let hunter = standing(&kind);
    let ground = terrain(&[]);
    let view = [at(attacker, 181, 127), at(quarry, 180, 128)];
    assert_eq!(turn(&mut mind, &hunter, &ground, &view).action, Action::Strike(quarry));

    strike(&mut mind, &hunter, &ground, &view, (59, &[]));

    assert_eq!(mind.mood(), Mood::Alert { turns: 10 });
    assert_eq!(mind.target(), Some(quarry));
}

#[test]
fn a_moving_monster_flees_with_the_configured_counter_and_without_rolling() {
    let rules = EngagementRules {
        flee_turns: NonZeroU8::new(4).unwrap(),
        ..engagement_rules::engagement_rules()
    };
    let kind = MonsterKind {
        attribute: Attribute(1),
        ..bull_fighter()
    };
    let [quarry, attacker] = players();
    let mut mind = Mind::with_rules(rules);
    mind.take(quarry);
    let hunter = Hunter {
        walking: true,
        ..standing(&kind)
    };
    let view = [at(attacker, 181, 127), at(quarry, 182, 127)];

    strike(&mut mind, &hunter, &terrain(&[]), &view, (59, &[]));

    assert_eq!(mind.mood(), Mood::Fleeing { turns: 4 });
    assert_eq!(mind.target(), Some(quarry));
}

#[test]
fn a_wall_consumes_four_configured_blocked_turns_before_the_zero_pulse() {
    let rules = EngagementRules {
        blocked_turns: NonZeroU8::new(4).unwrap(),
        ..engagement_rules::engagement_rules()
    };
    let kind = bull_fighter();
    let [player] = players();
    let mut mind = Mind::with_rules(rules);
    mind.take(player);
    let ground = terrain(&[(182, 127, 4)]);
    let view = [at(player, 184, 127)];

    assert_eq!(
        turn(&mut mind, &standing(&kind), &ground, &view).action,
        Action::Detour(Emotion::Provoked)
    );
    assert_eq!(mind.mood(), Mood::Blocked { turns: 4 });
    for turns in [3, 2, 1, 0] {
        let waiting = turn(&mut mind, &standing(&kind), &ground, &view);
        assert_eq!((waiting.action, waiting.delay), (Action::Halt, Some(TEMPO.blocked)));
        assert_eq!(mind.mood(), Mood::Blocked { turns });
    }
    assert_eq!(turn(&mut mind, &standing(&kind), &ground, &view).action, Action::Halt);
    assert_eq!(mind.mood(), Mood::Calm);
}

#[test]
fn a_hidden_player_is_not_noticed() {
    let kind = bull_fighter();
    let [player] = players();
    let hidden = Candidate {
        standing: Standing::Hidden,
        ..at(player, 181, 127)
    };
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());

    turn(&mut mind, &standing(&kind), &terrain(&[]), &[hidden]);

    assert_eq!(mind.target(), None);
}

#[test]
fn a_hidden_player_hitting_from_afar_is_not_turned_on() {
    let kind = bull_fighter();
    let [player] = players();
    let hidden = Candidate {
        standing: Standing::Hidden,
        ..at(player, 186, 127)
    };
    let mut mind = Mind::with_rules(engagement_rules::engagement_rules());

    strike(&mut mind, &standing(&kind), &terrain(&[]), &[hidden], (100, &[]));

    assert_eq!(mind.target(), None);
}

mod hit_rules;
