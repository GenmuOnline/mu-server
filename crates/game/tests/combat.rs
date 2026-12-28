//! Basic attacks against monsters as the player and the observers see them.

mod engagement_rules;
mod monster_limits;

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU16, NonZeroU32};
use std::rc::Rc;
use std::time::Duration;

use game::{
    Arrival, AttackJudges, AttackOrder, AttackOutcome, AttackRefusal, Attacker, Attribute, Boost, Cell, ClassKey,
    CountedHands, DamageError, DamageRange, Dice, Direction, Fact, Hit, MapNumber, MapRules, MonsterKind,
    MonsterTarget, Pace, PhysicalDamage, PlayerId, ShareMode, Spawn, SpawnFacing, Substitutions, SwingPace, Terrain,
    World,
};

const MAP: MapNumber = MapNumber(0);
const SAFE: u8 = 0x01;
const ATTACK_ACTION: u8 = 0x78;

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

/// The rolls of one unarmed level 1 hit that deals one point of damage.
fn one_hit() -> Scripted {
    Scripted::new([(42, 3), (4, 3), (4, 3)])
}

fn no_rolls() -> Scripted {
    Scripted::new([])
}

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn world(view_cells: u8, attributes: &[(Cell, u8)]) -> World {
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

fn bull_fighter() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN.saturating_add(119),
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
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

fn install_monster(world: &mut World, at: Cell) {
    install_species(world, 0, at);
}

fn install_species(world: &mut World, number: u16, at: Cell) {
    let kind = MonsterKind {
        number,
        ..bull_fighter()
    };
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MAP,
        start: at,
        end: at,
        distance: 0,
        facing: SpawnFacing::from(0),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    let omitted = world.set_monsters(&[kind], &[spawn], &mut no_rolls(), monster_limits::monster_limits());
    assert_eq!(omitted, Ok(Vec::new()));
}

fn enter(world: &mut World, name: &str, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: at,
        facing: Direction::North,
    };
    world
        .enter(arrival, &mut Vec::new())
        .unwrap_or_else(|error| panic!("player could not enter: {error:?}"))
}

fn knight() -> Attacker {
    let hand = DamageRange { min: 4, max: 7 };
    Attacker {
        alive: true,
        life: 110.0,
        level: 1,
        attack_rating: 42,
        reach: 18,
        share: ShareMode::Individual,
        spellcasting: None,
        substitutions: Substitutions::default(),
        damage: PhysicalDamage {
            right: hand,
            left: hand,
            counted: CountedHands::Left,
            bonus: 0,
            boosts: Vec::new(),
            ignore_defense_rate: 0,
            critical_rate: 0,
            excellent_rate: 0,
        },
        zen_bonus_percent: 0,
    }
}

/// What the game records when it admits a request naming the monster in view.
fn monster(world: &World, player: PlayerId) -> (MonsterTarget, u16) {
    let index = world
        .monster_sightings(player)
        .first()
        .unwrap_or_else(|| panic!("empty monster view for {player:?}"))
        .index;
    let target = world
        .monster_at(player, index)
        .unwrap_or_else(|| panic!("unknown monster index {index}"));
    (target, index)
}

fn order(player: PlayerId, target: MonsterTarget, millis: u64) -> AttackOrder {
    AttackOrder {
        player,
        target: game::Target::Monster(target),
        action: ATTACK_ACTION,
        facing: Direction::South,
        now: Duration::from_millis(millis),
    }
}

/// A knight one cell away from a Bull Fighter.
fn duel() -> (World, PlayerId, MonsterTarget, u16) {
    let mut world = world(15, &[]);
    install_monster(&mut world, cell(101, 100));
    let player = enter(&mut world, "Attacker", cell(100, 100));
    let (target, index) = monster(&world, player);
    (world, player, target, index)
}

/// A policy that answers the same verdict to every swing and remembers being asked.
struct Paced {
    verdict: Pace,
    asked: Vec<(PlayerId, Duration)>,
    log: Log,
}

type Log = Rc<RefCell<Vec<&'static str>>>;

impl Paced {
    fn new(verdict: Pace) -> Self {
        let (asked, log) = (Vec::new(), Log::default());
        Self { verdict, asked, log }
    }
}

impl SwingPace for Paced {
    fn admit(&mut self, player: PlayerId, now: Duration) -> Pace {
        self.asked.push((player, now));
        self.log.borrow_mut().push("pace");
        self.verdict
    }
}

/// Dice that note each roll next to the policy's questions.
struct Logged(Scripted, Log);

impl Dice for Logged {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.1.borrow_mut().push("roll");
        self.0.roll(sides)
    }
}

fn attack(
    world: &mut World,
    order: AttackOrder,
    attacker: &Attacker,
    dice: &mut dyn Dice,
    facts: &mut Vec<Fact>,
) -> Result<AttackOutcome, AttackRefusal> {
    let pace = &mut Paced::new(Pace::OnTime);
    world.attack(
        order,
        attacker,
        AttackJudges {
            combatants: &(),
            dice,
            pace,
        },
        facts,
    )
}

/// Refused before the swing exists: nothing rolls and nobody sees anything.
fn refused(world: &mut World, order: AttackOrder, attacker: &Attacker) -> AttackRefusal {
    let mut facts = Vec::new();
    let Err(refusal) = attack(world, order, attacker, &mut no_rolls(), &mut facts) else {
        panic!("invalid attack landed");
    };
    assert!(facts.is_empty(), "nothing is shown: {facts:?}");
    refusal
}

/// Refused after the swing: observers see it, nothing rolls and the attacker gets no result.
fn swung_in_vain(world: &mut World, order: AttackOrder, attacker: &Attacker) -> AttackRefusal {
    let observer = enter(world, "Onlooker", cell(100, 99));
    let mut facts = Vec::new();
    let Err(refusal) = attack(world, order, attacker, &mut no_rolls(), &mut facts) else {
        panic!("invalid attack landed");
    };
    let swing = Fact::Attacked {
        to: observer,
        who: order.player,
        facing: order.facing,
        action: order.action,
    };
    assert_eq!(facts, [swing]);
    assert_eq!(world.facing(order.player), Some(order.facing));
    refusal
}

fn hit_for(amount: u32) -> Hit {
    Hit::Damaged {
        amount,
        critical: false,
        excellent: false,
        ignored_defense: false,
    }
}

/// A knight whose plain hit takes all the life of a Bull Fighter.
fn executioner() -> Attacker {
    let mut attacker = knight();
    let hand = DamageRange { min: 200, max: 200 };
    attacker.damage.left = hand;
    attacker.damage.right = hand;
    attacker
}

fn lethal_rolls() -> Scripted {
    Scripted::new([(42, 3), (1, 0), (1, 0), (26, 1)])
}

#[test]
fn the_attacker_learns_the_result_and_observers_see_the_swing() {
    let (mut world, player, target, index) = duel();
    let observer = enter(&mut world, "Observer", cell(100, 101));
    let mut facts = Vec::new();

    let outcome = attack(
        &mut world,
        order(player, target, 0),
        &knight(),
        &mut one_hit(),
        &mut facts,
    );

    assert_eq!(outcome.map(|outcome| outcome.hit), Ok(hit_for(1)));
    let swing = Fact::Attacked {
        to: observer,
        who: player,
        facing: Direction::South,
        action: ATTACK_ACTION,
    };
    let result = Fact::AttackResult {
        to: player,
        target: index,
        hit: hit_for(1),
    };
    assert_eq!(facts, [swing, result]);
    assert_eq!(world.facing(player), Some(Direction::South));
}

#[test]
fn a_miss_is_also_told_to_the_attacker() {
    let (mut world, player, target, index) = duel();
    let mut facts = Vec::new();
    let mut dice = Scripted::new([(42, 2)]);

    let outcome = attack(&mut world, order(player, target, 0), &knight(), &mut dice, &mut facts);

    assert_eq!(outcome.map(|outcome| outcome.hit), Ok(Hit::Missed));
    let result = Fact::AttackResult {
        to: player,
        target: index,
        hit: Hit::Missed,
    };
    assert_eq!(facts, [result]);
}

#[test]
fn damage_that_takes_no_life_is_still_answered() {
    let (mut world, player, target, index) = duel();
    let mut facts = Vec::new();
    // Six damage against six defense leaves exactly zero.
    let mut dice = Scripted::new([(42, 3), (4, 2), (4, 2)]);

    let outcome = attack(&mut world, order(player, target, 0), &knight(), &mut dice, &mut facts);

    assert_eq!(outcome.map(|outcome| outcome.hit), Ok(hit_for(0)));
    let result = Fact::AttackResult {
        to: player,
        target: index,
        hit: hit_for(0),
    };
    assert_eq!(facts, [result]);
}

#[test]
fn the_killing_blow_shows_the_death_and_sends_no_damage_result() {
    let (mut world, player, target, index) = duel();
    let mut facts = Vec::new();

    let outcome = attack(
        &mut world,
        order(player, target, 0),
        &executioner(),
        &mut lethal_rolls(),
        &mut facts,
    );

    assert_eq!(outcome.map(|outcome| outcome.hit), Ok(hit_for(194)));
    assert!(
        matches!(&facts[..], [Fact::MonsterKilled(kill), Fact::MonsterDied { key, .. }, ..]
            if kill.finisher.player == player && *key == index),
        "{facts:?}"
    );
    assert!(
        !facts.iter().any(|fact| matches!(fact, Fact::AttackResult { .. })),
        "{facts:?}"
    );
}

#[test]
fn damage_accumulates_across_swings_until_the_monster_dies() {
    let (mut world, player, target, _) = duel();
    let mut attacker = executioner();
    let half = DamageRange { min: 66, max: 66 };
    attacker.damage.left = half;
    attacker.damage.right = half;
    let mut facts = Vec::new();

    for (swing, millis) in [(1, 0), (2, 1000)] {
        let outcome = attack(
            &mut world,
            order(player, target, millis),
            &attacker,
            &mut lethal_rolls(),
            &mut facts,
        );
        assert_eq!(outcome.map(|outcome| outcome.hit), Ok(hit_for(60)), "swing {swing}");
    }

    let kills = facts.iter().filter(|fact| matches!(fact, Fact::MonsterKilled(_)));
    let results = facts.iter().filter(|fact| matches!(fact, Fact::AttackResult { .. }));
    assert_eq!((kills.count(), results.count()), (1, 1));
}

#[test]
fn a_request_admitted_before_a_death_never_hits_the_reborn_monster() {
    let (mut world, player, admitted, index) = duel();
    let kill = attack(
        &mut world,
        order(player, admitted, 0),
        &executioner(),
        &mut lethal_rolls(),
        &mut Vec::new(),
    );
    assert!(kill.is_ok());
    assert_eq!(
        refused(&mut world, order(player, admitted, 100), &knight()),
        AttackRefusal::TargetDead
    );
    assert_eq!(world.monster_at(player, index), None);

    world.advance(Duration::from_secs(12), &mut no_rolls(), &mut Vec::new());
    let (reborn, reborn_index) = monster(&world, player);
    assert_eq!(reborn_index, index);
    assert_eq!(
        refused(&mut world, order(player, admitted, 12_000), &knight()),
        AttackRefusal::TargetDead
    );
    let fresh = attack(
        &mut world,
        order(player, reborn, 12_000),
        &knight(),
        &mut one_hit(),
        &mut Vec::new(),
    );
    assert!(fresh.is_ok(), "{fresh:?}");
}

#[test]
fn a_monster_that_is_gone_never_passes_the_hit_to_the_one_reusing_its_number() {
    let mut world = world(15, &[]);
    install_monster(&mut world, cell(101, 100));
    let first = enter(&mut world, "Early", cell(100, 100));
    let (gone, old_index) = monster(&world, first);
    world.leave(first, &mut Vec::new());
    install_monster(&mut world, cell(101, 100));
    let player = enter(&mut world, "Attacker", cell(100, 100));
    assert_eq!(monster(&world, player).1, old_index);

    assert_eq!(
        refused(&mut world, order(player, gone, 0), &knight()),
        AttackRefusal::TargetDead
    );
}

#[test]
fn a_dead_attacker_cannot_hit() {
    let (mut world, player, target, _) = duel();
    let dead = Attacker {
        alive: false,
        ..knight()
    };

    assert_eq!(
        refused(&mut world, order(player, target, 0), &dead),
        AttackRefusal::AttackerDead
    );
}

#[test]
fn invalid_damage_neither_rolls_nor_shows() {
    let (mut world, player, target, _) = duel();
    let mut broken = knight();
    broken.damage.bonus = u32::MAX;

    let refusal = refused(&mut world, order(player, target, 0), &broken);

    assert_eq!(refusal, AttackRefusal::InvalidDamage(DamageError::Overflow));
    assert_eq!(world.last_swing(player), None);
}

#[test]
fn a_target_two_cells_away_is_out_of_reach_of_a_fist() {
    let mut world = world(15, &[]);
    install_monster(&mut world, cell(102, 100));
    let player = enter(&mut world, "Attacker", cell(100, 100));
    let (target, _) = monster(&world, player);

    let refusal = swung_in_vain(&mut world, order(player, target, 0), &knight());

    assert_eq!(refusal, AttackRefusal::OutOfRange);
}

#[test]
fn a_target_the_player_does_not_see_cannot_be_hit() {
    let mut world = world(2, &[]);
    install_monster(&mut world, cell(103, 100));
    let watcher = enter(&mut world, "Watcher", cell(103, 101));
    let (target, _) = monster(&world, watcher);
    let player = enter(&mut world, "Attacker", cell(100, 100));
    let long_reach = Attacker { reach: 50, ..knight() };

    let refusal = swung_in_vain(&mut world, order(player, target, 0), &long_reach);

    assert_eq!(refusal, AttackRefusal::OutOfView);
}

#[test]
fn a_ground_item_sharing_the_number_does_not_put_the_monster_in_view() {
    let mut world = world(2, &[]);
    assert!(world.set_ground_capacity(4));
    install_monster(&mut world, cell(103, 100));
    let watcher = enter(&mut world, "Watcher", cell(103, 101));
    let (target, index) = monster(&world, watcher);
    let player = enter(&mut world, "Attacker", cell(100, 100));
    for item in 0..=u128::from(index) {
        let reservation = world
            .reserve_ground_drop(player, item, cell(100, 100))
            .expect("the ground has room");
        assert!(world.confirm_ground_drop(reservation, &mut Vec::new()));
    }
    let long_reach = Attacker { reach: 50, ..knight() };

    let outcome = attack(
        &mut world,
        order(player, target, 0),
        &long_reach,
        &mut no_rolls(),
        &mut Vec::new(),
    );

    assert_eq!(outcome.err(), Some(AttackRefusal::OutOfView));
}

#[test]
fn nobody_attacks_from_a_safe_zone() {
    let mut world = world(15, &[(cell(100, 100), SAFE)]);
    install_monster(&mut world, cell(101, 100));
    let player = enter(&mut world, "Attacker", cell(100, 100));
    let (target, _) = monster(&world, player);

    let refusal = swung_in_vain(&mut world, order(player, target, 0), &knight());

    assert_eq!(refusal, AttackRefusal::SafeZone);
}

#[test]
fn the_species_reserved_by_the_original_cannot_be_attacked() {
    for (number, targetable) in [(99, true), (100, false), (110, false), (111, true)] {
        let mut world = world(15, &[]);
        install_species(&mut world, number, cell(101, 100));
        let player = enter(&mut world, "Attacker", cell(100, 100));
        let (target, _) = monster(&world, player);
        let mut dice = if targetable { one_hit() } else { no_rolls() };

        let outcome = attack(
            &mut world,
            order(player, target, 0),
            &knight(),
            &mut dice,
            &mut Vec::new(),
        );

        let refusal = (!targetable).then_some(AttackRefusal::Untargetable);
        assert_eq!(outcome.err(), refusal, "species {number}");
    }
}

#[test]
fn a_player_beyond_the_monsters_twenty_observers_can_still_hit_it() {
    let (mut world, _, target, _) = duel();
    let mut last = None;
    for number in 0..20 {
        last = Some(enter(&mut world, &format!("Extra{number}"), cell(100, 101)));
    }
    let late = last.expect("twenty players entered");

    let outcome = attack(
        &mut world,
        order(late, target, 0),
        &knight(),
        &mut one_hit(),
        &mut Vec::new(),
    );

    assert!(outcome.is_ok(), "{outcome:?}");
}

#[test]
fn the_world_remembers_when_each_swing_was_admitted() {
    let (mut world, player, target, _) = duel();
    assert_eq!(world.last_swing(player), None);
    let mut dice = Scripted::new([(42, 2), (42, 2)]);
    for millis in [1000, 1001] {
        let outcome = attack(
            &mut world,
            order(player, target, millis),
            &knight(),
            &mut dice,
            &mut Vec::new(),
        );
        assert!(
            outcome.is_ok(),
            "the game does not decide the timing policy: {outcome:?}"
        );
        assert_eq!(world.last_swing(player), Some(Duration::from_millis(millis)));
    }
}

#[test]
fn the_life_paid_for_a_pet_is_returned_to_whoever_owns_it() {
    let (mut world, player, target, _) = duel();
    let mut rider = knight();
    rider.damage.boosts = vec![Boost {
        percent: 130,
        life_cost: 3,
        plain_swing_only: false,
    }];

    let outcome = attack(
        &mut world,
        order(player, target, 0),
        &rider,
        &mut one_hit(),
        &mut Vec::new(),
    );

    assert_eq!(outcome.map(|outcome| outcome.life_left), Ok(107.0));
}

#[test]
fn only_a_monster_can_be_named_by_its_object_number() {
    let (world, player, target, index) = duel();

    assert_eq!(world.monster_at(player, index), Some(target));
    // Players take numbers above every monster, so no request can name one.
    assert_eq!(world.monster_at(player, 4800), None);
}

#[test]
fn an_excess_is_reported_and_the_observed_swing_still_counts() {
    let (mut world, player, target, _) = duel();
    let mut pace = Paced::new(Pace::Excess);

    for (rolls, hit) in [(one_hit(), hit_for(1)), (Scripted::new([(42, 2)]), Hit::Missed)] {
        let (mut dice, mut facts) = (rolls, Vec::new());
        let judges = AttackJudges {
            combatants: &(),
            dice: &mut dice,
            pace: &mut pace,
        };
        let outcome = world.attack(order(player, target, 0), &knight(), judges, &mut facts);

        let outcome = outcome.expect("an observed excess changes nothing");
        assert_eq!((outcome.pace, outcome.hit), (Pace::Excess, hit));
        assert_eq!(facts.len(), 1, "the result is still told: {facts:?}");
    }
}

#[test]
fn the_pace_is_asked_once_before_any_roll() {
    let (mut world, player, target, _) = duel();
    let mut pace = Paced::new(Pace::OnTime);
    let mut dice = Logged(one_hit(), pace.log.clone());
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut pace,
    };
    let outcome = world.attack(order(player, target, 25), &knight(), judges, &mut Vec::new());

    assert_eq!(outcome.expect("the swing lands").pace, Pace::OnTime);
    assert_eq!(pace.asked, [(player, Duration::from_millis(25))]);
    assert_eq!(pace.log.borrow()[..2], ["pace", "roll"]);
}

#[test]
fn only_a_swing_with_a_valid_attacker_and_target_is_paced() {
    let (mut world, player, target, _) = duel();
    let dead = Attacker {
        alive: false,
        ..knight()
    };
    let mut broken = knight();
    broken.damage.left = DamageRange { min: 2, max: 1 };
    let mut long_gone = knight();
    long_gone.reach = 0;

    let mut pace = Paced::new(Pace::OnTime);
    for attacker in [dead, broken, long_gone] {
        let judges = AttackJudges {
            combatants: &(),
            dice: &mut no_rolls(),
            pace: &mut pace,
        };
        let refusal = world.attack(order(player, target, 0), &attacker, judges, &mut Vec::new());
        assert!(refusal.is_err());
    }
    // No refusal spends the player's credit, so none is paced.
    assert!(pace.asked.is_empty(), "{:?}", pace.asked);
}

/// Whether a swing at a monster this far is made at all with a weapon of this reach.
fn reaches(reach: u8, (dx, dy): (u8, u8)) -> bool {
    let mut world = world(15, &[]);
    install_monster(&mut world, cell(100 + dx, 100 + dy));
    let player = enter(&mut world, "Attacker", cell(100, 100));
    let (target, _) = monster(&world, player);
    let weapon = Attacker { reach, ..knight() };
    let outcome = attack(
        &mut world,
        order(player, target, 0),
        &weapon,
        &mut one_hit(),
        &mut Vec::new(),
    );
    outcome.err() != Some(AttackRefusal::OutOfRange)
}

#[test]
fn the_reach_is_a_straight_line_in_tenths_of_a_cell() {
    for (reach, inside, outside) in [(18, (1, 1), (2, 0)), (22, (2, 0), (2, 1)), (60, (4, 4), (5, 4))] {
        assert!(reaches(reach, inside), "{reach} reaches {inside:?}");
        assert!(!reaches(reach, outside), "{reach} does not reach {outside:?}");
    }
}

#[test]
fn a_swing_dropped_for_its_pace_rolls_nothing_and_shows_nothing() {
    let (mut world, player, target, _) = duel();
    let mut pace = Paced::new(Pace::Refused);
    let (mut dice, mut facts) = (no_rolls(), Vec::new());
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut pace,
    };

    let refusal = world.attack(order(player, target, 0), &knight(), judges, &mut facts);

    assert_eq!(refusal.err(), Some(AttackRefusal::TooFast));
    assert!(facts.is_empty(), "nothing is shown: {facts:?}");
    assert_eq!(world.last_swing(player), None);
}

#[test]
fn the_kill_keeps_the_zen_bonus_of_the_hand_that_finished_it() {
    let (mut world, player, target, _) = duel();
    let attacker = Attacker {
        zen_bonus_percent: 40,
        ..executioner()
    };
    let mut facts = Vec::new();

    let landed = attack(
        &mut world,
        order(player, target, 0),
        &attacker,
        &mut lethal_rolls(),
        &mut facts,
    );

    assert!(landed.is_ok(), "{landed:?}");
    let bonus = facts.iter().find_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill.finisher.zen_bonus_percent),
        _ => None,
    });
    assert_eq!(bonus, Some(40));
}

struct Players {
    opponent_level: u16,
    together: bool,
}

impl game::Combatants for Players {
    fn defense(&self, _: PlayerId) -> Option<game::PlayerDefense> {
        Some(game::PlayerDefense {
            level: self.opponent_level,
            defender: game::Defender {
                evasion: 6,
                defense: 3,
                resistances: Default::default(),
                running: Default::default(),
            },
            reduction: 0,
        })
    }

    fn same_party(&self, _: PlayerId, _: PlayerId) -> bool {
        self.together
    }
}

fn opponent(world: &mut World, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: "Opponent".into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: at,
        facing: Direction::North,
    };
    world
        .enter_indexed(arrival, 4800, &mut Vec::new())
        .unwrap_or_else(|error| panic!("opponent could not enter: {error:?}"))
}

fn versus_swing(
    world: &mut World,
    player: PlayerId,
    target: game::Target,
    (level, others): (u16, Players),
    dice: &mut Scripted,
) -> (Result<AttackOutcome, AttackRefusal>, Vec<Fact>) {
    struct OnTime;
    impl SwingPace for OnTime {
        fn admit(&mut self, _: PlayerId, _: Duration) -> Pace {
            Pace::OnTime
        }
    }

    let attacker = Attacker {
        level,
        attack_rating: 67,
        life: 120.0,
        ..knight()
    };
    let order = AttackOrder {
        player,
        target,
        action: ATTACK_ACTION,
        facing: Direction::South,
        now: Duration::ZERO,
    };
    let mut facts = Vec::new();
    let judges = AttackJudges {
        dice,
        pace: &mut OnTime,
        combatants: &others,
    };
    let result = world.attack(order, &attacker, judges, &mut facts);
    (result, facts)
}

fn players_at((from, to): (Cell, Cell), terrain: &[(Cell, u8)]) -> (World, PlayerId, PlayerId, game::Target) {
    let mut world = world(15, terrain);
    world.set_versus_rules(Some(game::VersusRules {
        minimum_level: NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
    let player = enter(&mut world, "Attacker", from);
    let opponent = opponent(&mut world, to);
    let Some(target) = world.target_at(player, 4800) else {
        panic!("the opponent must be visible");
    };
    (world, player, opponent, target)
}

#[test]
fn level_six_players_can_hit_using_their_dodge_and_defense() {
    let (mut world, player, opponent, target) = players_at((cell(100, 100), cell(101, 100)), &[]);
    let levels = || {
        (
            6,
            Players {
                opponent_level: 6,
                together: false,
            },
        )
    };
    let (missed, _) = versus_swing(&mut world, player, target, levels(), &mut Scripted::new([(67, 2)]));
    assert_eq!(missed.unwrap().hit, Hit::Missed);

    let mut dice = Scripted::new([(67, 3), (4, 3), (4, 0)]);
    let (landed, facts) = versus_swing(&mut world, player, target, levels(), &mut dice);
    assert!(dice.0.is_empty());
    let hit = Hit::Damaged {
        amount: 1,
        critical: false,
        excellent: false,
        ignored_defense: false,
    };
    assert_eq!(landed.unwrap().hit, hit);
    assert!(facts.iter().any(|fact| matches!(fact, Fact::PlayerBlow { attacker, target, index: 4800, hit: shown, .. } if *attacker == player && target.player == opponent && *shown == hit)));
    assert!(!facts.iter().any(|fact| matches!(fact, Fact::MonsterKilled(_))));
    let mut dice = Scripted::new([(67, 3), (4, 0), (4, 3)]);
    let (upper, _) = versus_swing(&mut world, player, target, levels(), &mut dice);
    assert!(matches!(upper.unwrap().hit, Hit::Damaged { amount: 4, .. }));
}

#[test]
fn a_player_can_damage_a_visible_game_master() {
    let (mut world, player, game_master, target) = players_at((cell(100, 100), cell(101, 100)), &[]);
    world.set_game_master(game_master, true);
    let levels = (
        6,
        Players {
            opponent_level: 6,
            together: false,
        },
    );

    let (hit, facts) = versus_swing(
        &mut world,
        player,
        target,
        levels,
        &mut Scripted::new([(67, 3), (4, 3), (4, 0)]),
    );

    assert!(matches!(
        hit.expect("the visible GM can be hit").hit,
        Hit::Damaged { amount: 1, .. }
    ));
    assert!(facts.iter().any(|fact| matches!(
        fact, Fact::PlayerBlow { target, hit: Hit::Damaged { amount: 1, .. }, .. }
            if target.player == game_master
    )));
}

#[test]
fn both_players_must_reach_level_six() {
    let (mut world, player, _, target) = players_at((cell(100, 100), cell(101, 100)), &[]);

    for (level, opponent_level) in [(5, 6), (6, 5)] {
        let (result, facts) = versus_swing(
            &mut world,
            player,
            target,
            (
                level,
                Players {
                    opponent_level,
                    together: false,
                },
            ),
            &mut no_rolls(),
        );
        assert_eq!(result, Err(AttackRefusal::LevelTooLow));
        assert!(matches!(&facts[..], [Fact::Attacked { .. }]));
    }
}

#[test]
fn party_members_cannot_damage_each_other() {
    let (mut world, player, _, target) = players_at((cell(100, 100), cell(101, 100)), &[]);
    let (result, facts) = versus_swing(
        &mut world,
        player,
        target,
        (
            6,
            Players {
                opponent_level: 6,
                together: true,
            },
        ),
        &mut no_rolls(),
    );

    assert_eq!(result, Err(AttackRefusal::SameParty));
    assert!(matches!(&facts[..], [Fact::Attacked { .. }]));
}

#[test]
fn either_end_of_a_player_blow_is_protected_by_a_safe_cell() {
    let (from, to) = (cell(100, 100), cell(101, 100));
    for safe in [from, to] {
        let (mut world, player, _, target) = players_at((from, to), &[(safe, SAFE)]);
        let (result, facts) = versus_swing(
            &mut world,
            player,
            target,
            (
                6,
                Players {
                    opponent_level: 6,
                    together: false,
                },
            ),
            &mut no_rolls(),
        );
        assert_eq!(result, Err(AttackRefusal::SafeZone));
        assert!(matches!(&facts[..], [Fact::Attacked { .. }]));
    }
}

#[test]
fn the_same_player_can_be_hit_during_a_disconnect_but_not_in_a_new_life() {
    let (mut world, player, opponent, target) = players_at((cell(100, 100), cell(101, 100)), &[]);
    let levels = || {
        (
            6,
            Players {
                opponent_level: 6,
                together: false,
            },
        )
    };
    world.set_connected(opponent, false);
    let (hit, _) = versus_swing(
        &mut world,
        player,
        target,
        levels(),
        &mut Scripted::new([(67, 3), (4, 0), (4, 0)]),
    );
    assert!(matches!(hit.unwrap().hit, Hit::Damaged { amount: 1, .. }));

    world.set_fallen(opponent, true);
    world.set_fallen(opponent, false);
    let (result, facts) = versus_swing(&mut world, player, target, levels(), &mut no_rolls());
    assert_eq!(result, Err(AttackRefusal::TargetDead));
    assert!(facts.is_empty());
}

mod hit_rules;
