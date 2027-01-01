//! Monsters notice, chase, strike and answer players inside a running world.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

mod engagement_rules;
mod monster_limits;

use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::{
    Arrival, AttackJudges, AttackOrder, Attacker, Attribute, Cell, ClassKey, CountedHands, DamageRange, Dice,
    Direction, Fact, Hit, HitRules, Location, MapNumber, MapRules, MonsterId, MonsterKind, MonsterLimits, MonsterRules,
    Pace, Path, PhysicalDamage, PlayerId, ShareMode, Spawn, SpawnFacing, Strike, Substitutions, SummonRules, SwingPace,
    TeleportOrder, Terrain, Victim, World,
};

const MAP: MapNumber = MapNumber(0);
const OTHER_MAP: MapNumber = MapNumber(1);
const SAFE: u8 = 0x01;
const WALL: u8 = 0x04;
const DEN: Cell = Cell { x: 101, y: 100 };
const BESIDE: Cell = Cell { x: 100, y: 100 };

/// Every coin says rest and every other die shows its lowest face, unless a script is queued.
#[derive(Default)]
struct Quiet(VecDeque<(u32, u32)>);

impl Quiet {
    fn script(rolls: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(rolls.into_iter().collect())
    }
}

impl Dice for Quiet {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let Some((expected, value)) = self.0.pop_front() else {
            return 0;
        };
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

struct Unmeasured;

impl SwingPace for Unmeasured {
    fn admit(&mut self, _player: PlayerId, _now: Duration) -> Pace {
        Pace::OnTime
    }
}

fn millis(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn rules() -> MonsterRules {
    MonsterRules {
        hunt_game_masters: false,
        summon: SummonRules {
            leash_cells: NonZeroU8::MIN.saturating_add(13),
            roam_cells: NonZeroU8::MIN.saturating_add(14),
            step: millis(200),
            follow_wait: millis(1000),
        },
        decision: millis(500),
        path_step: millis(300),
        path_nodes: 14,
        path_retreats: 9,
        rest: millis(500),
        stuck_rest: millis(1000),
        destination_attempts: NonZeroU8::MIN.saturating_add(9),
        diagonal_percent: NonZeroU16::MIN.saturating_add(129),
        chase: millis(400),
        blocked: millis(400),
        flee: millis(800),
        reaction: millis(100),
        reflect_delay: millis(10),
    }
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
        move_interval: millis(400),
        attack_interval: millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

struct Arena {
    map: MapNumber,
    world: World,
    now: u64,
    dice: Quiet,
}

impl Arena {
    fn new(cells: &[(u8, u8, u8)]) -> Self {
        Self::with_kind(cells, bull_fighter())
    }

    fn with_kind(cells: &[(u8, u8, u8)], kind: MonsterKind) -> Self {
        Self::with_view(cells, kind, 15)
    }

    fn with_view(cells: &[(u8, u8, u8)], kind: MonsterKind, view_cells: u8) -> Self {
        Self::on_map(MAP, cells, kind, view_cells)
    }

    fn on_map(number: MapNumber, cells: &[(u8, u8, u8)], kind: MonsterKind, view_cells: u8) -> Self {
        Self::with_rules(
            number,
            cells,
            kind,
            view_cells,
            (monster_limits::monster_limits(), engagement_rules::engagement_rules()),
        )
    }

    fn with_rules(
        number: MapNumber,
        cells: &[(u8, u8, u8)],
        kind: MonsterKind,
        view_cells: u8,
        (limits, engagement): (MonsterLimits, game::engagement::EngagementRules),
    ) -> Self {
        let mut terrain: Box<[u8; 65_536]> = Box::new([0; 65_536]);
        for &(x, y, attribute) in cells {
            terrain[usize::from(y) * 256 + usize::from(x)] = attribute;
        }
        let map = MapRules {
            terrain: Terrain::new(terrain),
            view_cells,
            step: millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        };
        let spawn = Spawn {
            id: None,
            monster: kind.key.clone(),
            map: number,
            start: DEN,
            end: DEN,
            distance: 5,
            facing: SpawnFacing::from(0),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        };
        let maps = BTreeMap::from([(OTHER_MAP, map.clone()), (number, map)]);
        let mut world = World::new(maps, hit_rules::REPACK, engagement);
        assert_eq!(
            world.set_monsters(&[kind], &[spawn], &mut Quiet::default(), limits),
            Ok(Vec::new())
        );
        world.set_monster_rules(rules());
        Self {
            map: number,
            world,
            now: 0,
            dice: Quiet::default(),
        }
    }

    fn enter(&mut self, name: &str, cell: Cell) -> PlayerId {
        let arrival = Arrival {
            name: name.into(),
            class: ClassKey("dark_knight".into()),
            map: self.map,
            cell,
            facing: Direction::North,
        };
        self.world.enter(arrival, &mut Vec::new()).expect("the player enters")
    }

    /// Runs one decision pulse and returns what it produced.
    fn pulse(&mut self) -> Vec<Fact> {
        self.now += 500;
        let mut facts = Vec::new();
        self.world.advance(millis(self.now), &mut self.dice, &mut facts);
        facts
    }

    /// The instants, up to `until`, at which any monster struck `victim`.
    fn strikes_on(&mut self, victim: PlayerId, until: u64) -> Vec<u64> {
        let mut strikes = Vec::new();
        while self.now < until {
            let struck = self
                .pulse()
                .iter()
                .any(|fact| matches!(fact, Fact::MonsterStrike { player, .. } if *player == victim));
            strikes.extend(struck.then_some(self.now));
        }
        strikes
    }

    fn monster(&self, viewer: PlayerId) -> (MonsterId, u16, Cell) {
        let sighting = self.world.monster_sightings(viewer)[0];
        (sighting.monster, sighting.index, sighting.cell)
    }

    fn hit_monster(&mut self, player: PlayerId, at: u64) -> Hit {
        self.swing(player, at, (20, 1))
    }

    fn step_to(&mut self, player: PlayerId, facing: Direction) {
        let (_, from) = self.world.where_is(player).expect("in the world");
        let path = Path {
            from,
            steps: vec![facing],
            facing,
        };
        self.world.walk(player, path, millis(self.now), &mut Vec::new());
    }

    /// The next pulse with a swing: who saw it, the facing and, to realign, the attacker's cell.
    fn next_swing(&mut self) -> Vec<(PlayerId, Direction, Option<Cell>)> {
        for _ in 0..20 {
            let seen: Vec<_> = self
                .pulse()
                .iter()
                .filter_map(|fact| match *fact {
                    Fact::MonsterAttacked {
                        to, facing, align_at, ..
                    } => Some((to, facing, align_at)),
                    _ => None,
                })
                .collect();
            if !seen.is_empty() {
                return seen;
            }
        }
        panic!("the monster never swung");
    }

    /// The cells the monster stands on after each pulse up to `until`.
    fn trail(&mut self, viewer: PlayerId, until: u64) -> Vec<Cell> {
        let mut cells = Vec::new();
        while self.now < until {
            self.pulse();
            cells.push(self.monster(viewer).2);
        }
        cells
    }

    /// One swing of fixed weapon damage; `provocation` is the face of the die rolled from 5 damage up.
    fn swing(&mut self, player: PlayerId, at: u64, (weapon, provocation): (u32, u32)) -> Hit {
        let (_, index, _) = self.monster(player);
        let order = AttackOrder {
            player,
            target: game::Target::Monster(self.world.monster_at(player, index).expect("alive")),
            action: 0x78,
            facing: Direction::West,
            now: millis(at),
        };
        let range = DamageRange {
            min: weapon,
            max: weapon,
        };
        let archer = Attacker {
            alive: true,
            life: 100.0,
            level: 1,
            attack_rating: 42,
            reach: 80,
            share: ShareMode::Individual,
            damage: PhysicalDamage {
                right: range,
                left: range,
                counted: CountedHands::Right,
                bonus: 0,
                boosts: Vec::new(),
                ignore_defense_rate: 0,
                critical_rate: 0,
                excellent_rate: 0,
            },
            spellcasting: None,
            substitutions: Substitutions::default(),
            zen_bonus_percent: 0,
        };
        let mut dice = Quiet::script([(42, 3), (1, 0), (1, 0), (26, provocation)]);
        let judges = AttackJudges {
            combatants: &(),
            dice: &mut dice,
            pace: &mut Unmeasured,
        };
        self.world
            .attack(order, &archer, judges, &mut Vec::new())
            .expect("the hit lands")
            .hit
    }
}

#[test]
fn a_bull_fighter_strikes_an_adjacent_player_every_two_seconds() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);

    assert_eq!(arena.strikes_on(player, 5_000), [1_000, 3_000, 5_000]);
}

#[test]
fn a_teleport_does_not_delay_a_monsters_strike() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    let (monster, key, _) = arena.monster(player);
    arena.pulse();
    // One millisecond before the next decision, so any delay after the jump would miss it.
    arena.world.advance(millis(999), &mut arena.dice, &mut Vec::new());
    let across = TeleportOrder {
        to: Cell { x: 102, y: 100 },
        reach: 8,
    };
    assert_eq!(arena.world.teleport(player, across, &mut Vec::new()), Ok(()));

    let facts = arena.pulse();

    assert!(facts.contains(&Fact::MonsterStrike { monster, player }), "{facts:?}");
    let swing = Fact::MonsterAttacked {
        to: player,
        key,
        number: 0,
        map: MAP,
        facing: Direction::East,
        align_at: None,
    };
    assert!(facts.contains(&swing), "{facts:?}");
}

#[test]
fn everyone_watching_sees_the_monster_turn_and_swing() {
    let mut arena = Arena::new(&[]);
    let victim = arena.enter("Alice", BESIDE);
    let witness = arena.enter("Bobby", Cell { x: 101, y: 108 });
    let (monster, key, _) = arena.monster(victim);

    arena.pulse();
    let facts = arena.pulse();

    for to in [victim, witness] {
        let swing = Fact::MonsterAttacked {
            to,
            key,
            number: 0,
            map: MAP,
            facing: Direction::West,
            align_at: None,
        };
        assert!(facts.contains(&swing), "{to:?} did not see the swing: {facts:?}");
    }
    let order = Fact::MonsterStrike {
        monster,
        player: victim,
    };
    assert!(facts.contains(&order));
    assert_eq!(arena.world.monster_sightings(victim)[0].facing, 7);
}

#[test]
fn a_monster_realigns_everyone_on_its_first_blow_after_a_march_only() {
    let ahead = Cell { x: 104, y: 100 };
    let mut arena = Arena::new(&[]);
    let victim = arena.enter("Alice", Cell { x: 105, y: 100 });
    let witness = arena.enter("Bobby", Cell { x: 101, y: 108 });
    let shown = |facing, align_at| [(victim, facing, align_at), (witness, facing, align_at)];
    // Its first blow after marching realigns even though it arrived facing its quarry.
    assert_eq!(arena.next_swing(), shown(Direction::East, Some(ahead)));
    assert_eq!(arena.next_swing(), shown(Direction::East, None));
    assert_eq!(arena.monster(victim).2, ahead);

    arena.step_to(victim, Direction::NorthWest);

    // Turning where it stands leaves no walk for the client to finish.
    assert_eq!(arena.next_swing(), shown(Direction::North, None));
    assert_eq!(arena.monster(victim).2, ahead);
}

#[test]
fn somebody_who_arrives_mid_march_is_told_where_the_monster_strikes_from() {
    let ahead = Cell { x: 104, y: 100 };
    let mut arena = Arena::new(&[]);
    let victim = arena.enter("Alice", Cell { x: 105, y: 100 });
    for _ in 0..6 {
        if arena.monster(victim).2 != DEN {
            break;
        }
        arena.pulse();
    }
    let joined_at = arena.monster(victim).2;
    assert!(joined_at != DEN && joined_at != ahead, "not mid march: {joined_at:?}");
    let witness = arena.enter("Bobby", Cell { x: 101, y: 108 });
    let shown = |align_at| {
        [
            (victim, Direction::East, align_at),
            (witness, Direction::East, align_at),
        ]
    };

    assert_eq!(arena.next_swing(), shown(Some(ahead)));
    assert_eq!(arena.next_swing(), shown(None));
}

#[test]
fn a_swing_names_the_map_it_happens_on() {
    let dungeon = MapNumber(18);
    let mut arena = Arena::on_map(dungeon, &[], bull_fighter(), 15);
    arena.enter("Alice", BESIDE);
    arena.pulse();

    let facts = arena.pulse();

    assert!(
        facts
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterAttacked { map, .. } if *map == dungeon)),
        "{facts:?}"
    );
}

#[test]
fn a_monster_faces_north_west_at_a_quarry_on_its_own_cell() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", DEN);

    // It was born facing north west, so there is nothing to turn.
    assert_eq!(arena.next_swing(), [(player, Direction::NorthWest, None)]);
}

#[test]
fn a_strike_uses_the_shared_accuracy_and_takes_defense_from_19_to_26() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    let (monster, ..) = arena.monster(player);
    let knight = Victim {
        evasion: 6,
        defense: 3,
        reduction: 0,
    };
    let mut judge = |rolls: &[(u32, u32)]| {
        let mut dice = Quiet::script(rolls.iter().copied());
        let mut facts = Vec::new();
        let hit = arena
            .world
            .monster_strike((monster, player), knight, &mut dice, &mut facts);
        assert!(dice.0.is_empty(), "rolls left over: {:?}", dice.0);
        (hit, facts)
    };
    let damaged = |amount| Hit::Damaged {
        amount,
        critical: false,
        excellent: false,
        ignored_defense: false,
    };

    for (rolls, expected) in [
        (vec![(30, 3), (8, 0)], damaged(16)),
        (vec![(30, 3), (8, 7)], damaged(23)),
        (vec![(30, 2)], Hit::Missed),
    ] {
        let (hit, facts) = judge(&rolls);
        assert_eq!(hit, Some(expected));
        let told = Fact::PlayerDamaged {
            to: player,
            hit: expected,
        };
        assert_eq!(facts, [told]);
    }
}

#[test]
fn a_monster_can_roll_the_maximum_of_the_full_damage_range() {
    struct HighestFace;

    impl Dice for HighestFace {
        fn roll(&mut self, sides: NonZeroU32) -> u32 {
            sides.get() - 1
        }
    }

    let kind = MonsterKind {
        min_damage: 0,
        max_damage: u32::MAX,
        ..bull_fighter()
    };
    let mut arena = Arena::with_kind(&[], kind);
    let player = arena.enter("Alice", BESIDE);
    let (monster, ..) = arena.monster(player);
    let victim = Victim {
        evasion: 0,
        defense: 0,
        reduction: 0,
    };
    let mut facts = Vec::new();

    let result = arena
        .world
        .monster_strike((monster, player), victim, &mut HighestFace, &mut facts);

    let expected = Hit::Damaged {
        amount: u32::MAX,
        critical: false,
        excellent: false,
        ignored_defense: false,
    };
    assert_eq!(result, Some(expected));
    assert_eq!(
        facts,
        [Fact::PlayerDamaged {
            to: player,
            hit: expected
        }]
    );
    let unused = (65_536, 0);
    let mut dice = Quiet::script([(30, 3), (65_536, 0x1234), (65_536, 0xabcd), unused]);
    let result = arena
        .world
        .monster_strike((monster, player), victim, &mut dice, &mut Vec::new());
    assert_eq!(
        result,
        Some(Hit::Damaged {
            amount: 0x1234_abcd,
            critical: false,
            excellent: false,
            ignored_defense: false,
        })
    );
    assert_eq!(dice.0, VecDeque::from([unused]), "unexpected extra damage roll");
}

#[test]
fn a_monster_uses_one_damage_die_for_a_range_with_u32_max_faces() {
    for (min_damage, max_damage) in [(0, u32::MAX - 1), (1, u32::MAX)] {
        let kind = MonsterKind {
            min_damage,
            max_damage,
            ..bull_fighter()
        };
        let mut arena = Arena::with_kind(&[], kind);
        let player = arena.enter("Alice", BESIDE);
        let (monster, ..) = arena.monster(player);
        let victim = Victim {
            evasion: 0,
            defense: 0,
            reduction: 0,
        };
        let unused = (u32::MAX, 0);
        let mut dice = Quiet::script([(30, 3), (u32::MAX, u32::MAX - 1), unused]);

        let hit = arena
            .world
            .monster_strike((monster, player), victim, &mut dice, &mut Vec::new());

        assert_eq!(
            hit,
            Some(Hit::Damaged {
                amount: max_damage,
                critical: false,
                excellent: false,
                ignored_defense: false,
            })
        );
        assert_eq!(dice.0, VecDeque::from([unused]), "unexpected extra damage roll");
    }
}

#[test]
fn a_monster_strike_uses_the_worlds_lucky_hit_and_damage_percentages() {
    let mut arena = Arena::new(&[]);
    arena.world.set_hit_rules(HitRules {
        lucky_hit_percent: 17,
        lucky_damage_percent: 35,
        ..hit_rules::REPACK
    });
    let player = arena.enter("Alice", BESIDE);
    let (monster, ..) = arena.monster(player);
    let victim = Victim {
        evasion: 31,
        defense: 3,
        reduction: 0,
    };
    let mut dice = Quiet::script([(100, 16), (8, 7)]);
    let hit = arena
        .world
        .monster_strike((monster, player), victim, &mut dice, &mut Vec::new());

    assert_eq!(
        hit,
        Some(Hit::Damaged {
            amount: 8,
            critical: false,
            excellent: false,
            ignored_defense: false
        })
    );
    assert!(dice.0.is_empty());
}

#[test]
fn a_player_in_view_is_chased_until_within_reach() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", Cell { x: 105, y: 100 });

    arena.pulse();
    let chase = arena.pulse();
    let strikes = arena.strikes_on(player, 4_000);

    assert!(
        chase
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterWalking { target, .. } if *target == Cell { x: 104, y: 100 })),
        "{chase:?}"
    );
    assert!(!strikes.is_empty());
    assert_eq!(arena.monster(player).2, Cell { x: 104, y: 100 });
}

#[test]
fn a_player_in_grace_is_noticed_and_struck_with_nobody_else_watching() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    arena.world.set_connected(player, false);

    assert_eq!(arena.strikes_on(player, 3_000), [1_000, 3_000]);
}

#[test]
fn a_player_in_grace_is_chased_with_nobody_else_watching() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", Cell { x: 105, y: 100 });
    arena.world.set_connected(player, false);

    assert!(!arena.strikes_on(player, 8_000).is_empty());
    assert_eq!(arena.monster(player).2, Cell { x: 104, y: 100 });
}

#[test]
fn a_player_who_loses_the_connection_stays_the_quarry() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);

    arena.world.set_connected(player, false);

    assert_eq!(arena.strikes_on(player, 5_000), [3_000, 5_000]);
}

#[test]
fn a_quarry_out_of_view_is_not_recovered_while_somebody_else_keeps_the_monster_awake() {
    let mut arena = Arena::with_view(&[], bull_fighter(), 3);
    let alice = arena.enter("Alice", BESIDE);
    let watcher = arena.enter("Bob", Cell { x: 98, y: 100 });
    arena.world.set_game_master(watcher, true);
    assert_eq!(arena.strikes_on(alice, 1_000), [1_000]);
    let away = Location {
        map: MAP,
        cell: Cell { x: 105, y: 100 },
        facing: Direction::West,
    };
    arena
        .world
        .relocate(alice, away, &mut Vec::new())
        .expect("open destination");

    assert!(arena.strikes_on(alice, 8_000).is_empty());
    assert_eq!(arena.monster(watcher).2, DEN);
}

#[test]
fn a_fallen_player_is_released_until_they_stand_again() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);

    arena.world.set_fallen(player, true);
    assert_eq!(arena.strikes_on(player, 6_000), []);
    let (monster, ..) = arena.monster(player);
    let knight = Victim {
        evasion: 6,
        defense: 3,
        reduction: 0,
    };
    let refused = arena
        .world
        .monster_strike((monster, player), knight, &mut Quiet::default(), &mut Vec::new());
    assert_eq!(refused, None);

    arena.world.set_fallen(player, false);
    assert!(!arena.strikes_on(player, 9_000).is_empty());
}

#[test]
fn a_game_master_is_never_noticed() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Admin", BESIDE);
    arena.world.set_game_master(player, true);

    assert_eq!(arena.strikes_on(player, 6_000), []);
}

#[test]
fn a_game_master_whose_role_is_gone_is_noticed_again() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Admin", BESIDE);
    arena.world.set_game_master(player, true);
    assert_eq!(arena.strikes_on(player, 3_000), []);

    arena.world.set_game_master(player, false);

    assert!(!arena.strikes_on(player, 8_000).is_empty());
}

#[test]
fn a_role_granted_to_a_hunted_player_releases_them() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);

    arena.world.set_game_master(player, true);

    assert_eq!(arena.strikes_on(player, 8_000), []);
}

#[test]
fn a_player_on_safe_ground_is_never_struck() {
    let mut arena = Arena::new(&[(BESIDE.x, BESIDE.y, SAFE)]);
    let player = arena.enter("Alice", BESIDE);

    assert_eq!(arena.strikes_on(player, 8_000), []);
}

#[test]
fn a_wall_between_them_stops_the_strikes() {
    // A rooted monster reaching two cells, so only the wall can stand between the blow and the player.
    let spearman = || MonsterKind {
        attack_range: 2,
        move_range: 0,
        ..bull_fighter()
    };
    let two_away = Cell { x: 99, y: 100 };
    let mut open = Arena::with_kind(&[], spearman());
    let mut walled = Arena::with_kind(&[(100, 100, WALL)], spearman());
    let seen = open.enter("Alice", two_away);
    let hidden = walled.enter("Alice", two_away);

    assert!(!open.strikes_on(seen, 8_000).is_empty());
    assert_eq!(walled.strikes_on(hidden, 8_000), []);
}

#[test]
fn a_hit_from_beyond_its_sight_is_answered_after_the_reaction_delay() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Archer", Cell { x: 108, y: 100 });
    arena.pulse();
    arena.hit_monster(player, 950);

    // The reaction falls due at 1050, so the pulse at 1000 still finds nothing to answer.
    let early = arena.pulse();
    assert!(!early.iter().any(|fact| matches!(fact, Fact::MonsterWalking { .. })));
    let strikes = arena.strikes_on(player, 8_000);

    assert!(!strikes.is_empty());
    assert_eq!(arena.monster(player).2, Cell { x: 107, y: 100 });
}

#[test]
fn a_hit_changes_nothing_before_it_is_due() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Archer", Cell { x: 108, y: 100 });
    arena.pulse();
    arena.hit_monster(player, 900);

    // Due exactly at 1000: the original waits until the clock is past it.
    let exact = arena.pulse();

    assert!(!exact.iter().any(|fact| matches!(fact, Fact::MonsterWalking { .. })));
}

#[test]
fn a_reborn_monster_has_forgotten_whom_it_was_after() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);
    let (_, index, _) = arena.monster(player);
    let target = arena.world.monster_at(player, index).expect("alive");
    let lethal = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 120,
    };
    arena
        .world
        .strike_monster(target, lethal, millis(1_000), &mut Vec::new())
        .expect("it dies");
    // The death leaves it nowhere to strike from.
    while arena.world.monster_at(player, index).is_none() {
        assert!(arena.strikes_on(player, arena.now + 500).is_empty());
    }
    let reborn = arena.now;

    let strikes = arena.strikes_on(player, reborn + 2_000);

    // The first turn only notices the player again.
    assert_eq!(strikes, [reborn + 1_000]);
}

#[test]
fn a_provoking_hit_interrupts_the_first_attack() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    arena.pulse();
    arena.swing(player, 550, (20, 0));

    assert_eq!(arena.strikes_on(player, 4_000), [2_500]);
}

#[test]
fn an_interruption_needs_one_of_the_same_queue_places_its_hit_uses() {
    // Seven damage deals one point past the defense of 6, too little to provoke.
    for (limit, earlier, first_strike) in [(10, 8, 2_500), (10, 9, 1_000), (3, 1, 2_500), (3, 2, 1_000)] {
        let limits = MonsterLimits {
            pending_messages: NonZeroU8::MIN.saturating_add(limit - 1),
            ..monster_limits::monster_limits()
        };
        let mut arena = Arena::with_rules(
            MAP,
            &[],
            bull_fighter(),
            15,
            (limits, engagement_rules::engagement_rules()),
        );
        let player = arena.enter("Alice", BESIDE);
        arena.pulse();
        for _ in 0..earlier {
            arena.swing(player, 550, (7, 1));
        }
        arena.swing(player, 550, (20, 0));

        let strikes = arena.strikes_on(player, 3_000);

        assert_eq!(
            strikes.first(),
            Some(&first_strike),
            "{earlier} earlier hits with a queue of {limit}"
        );
    }
}

#[test]
fn a_chase_goes_around_a_safe_cell() {
    let safe = Cell { x: 103, y: 100 };
    let mut arena = Arena::new(&[(safe.x, safe.y, SAFE)]);
    let player = arena.enter("Alice", Cell { x: 105, y: 100 });

    let trail = arena.trail(player, 6_000);

    assert!(!trail.contains(&safe), "{trail:?}");
    assert_eq!(trail.last(), Some(&Cell { x: 104, y: 100 }));
}

#[test]
fn a_quarry_that_flees_to_safety_ends_a_chase_already_walking() {
    let mut arena = Arena::new(&[(106, 100, SAFE)]);
    let player = arena.enter("Alice", Cell { x: 105, y: 100 });
    arena.pulse();
    arena.pulse();
    arena.step_to(player, Direction::East);
    arena.pulse();
    let (.., stopped) = arena.monster(player);

    let trail = arena.trail(player, 6_000);

    assert_ne!(stopped, Cell { x: 104, y: 100 });
    assert!(trail.iter().all(|&cell| cell == stopped), "{stopped:?} then {trail:?}");
}

#[test]
fn a_quarry_that_leaves_safety_again_is_hunted_again() {
    let mut arena = Arena::new(&[(106, 100, SAFE)]);
    let player = arena.enter("Alice", Cell { x: 105, y: 100 });
    arena.pulse();
    arena.pulse();
    arena.step_to(player, Direction::East);
    assert_eq!(arena.strikes_on(player, 4_000), []);

    arena.step_to(player, Direction::West);

    assert!(!arena.strikes_on(player, 9_000).is_empty());
}

#[test]
fn a_wandering_route_over_safe_ground_is_dropped_on_noticing_a_player() {
    let safe = Cell { x: 103, y: 100 };
    let mut arena = Arena::new(&[(safe.x, safe.y, SAFE)]);
    let player = arena.enter("Alice", Cell { x: 101, y: 103 });
    // Not resting, then the destination three cells east.
    arena.dice = Quiet::script([(2, 1), (7, 6), (7, 3)]);

    let trail = arena.trail(player, 4_000);

    assert!(!trail.contains(&safe), "{trail:?}");
}

#[test]
fn a_reflection_cannot_hit_a_monsters_next_life() {
    let mut kind = bull_fighter();
    kind.life = NonZeroU32::MIN;
    kind.respawn = millis(1);
    let mut arena = Arena::with_kind(&[], kind);
    arena.world.set_lifecycle_rules(game::LifecycleRules {
        state_pulse: millis(2),
        respawn_grace: Duration::ZERO,
        ..game::LifecycleRules::default()
    });
    let player = arena.enter("Alice", BESIDE);
    let (monster, key, _) = arena.monster(player);
    let strike = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 1,
    };
    arena.world.queue_monster_reflection(monster, strike, Duration::ZERO);
    let target = arena.world.monster_at(player, key).expect("first life");
    assert_eq!(
        arena
            .world
            .strike_monster(target, strike, Duration::ZERO, &mut Vec::new()),
        Ok(game::StrikeOutcome::Killed)
    );

    arena.world.advance(millis(2), &mut arena.dice, &mut Vec::new());
    let reborn = arena
        .world
        .monster_at(player, key)
        .expect("reborn before the reflection");
    assert_ne!(target, reborn);
    let mut facts = Vec::new();
    arena.world.advance(millis(11), &mut arena.dice, &mut facts);
    assert_eq!(arena.world.monster_at(player, key), Some(reborn));
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::AttackResult { .. } | Fact::MonsterKilled(_)))
    );
}

#[test]
fn an_old_reflection_neither_uses_nor_releases_the_reborn_monsters_slot() {
    let mut kind = bull_fighter();
    kind.life = NonZeroU32::MIN.saturating_add(1);
    kind.respawn = millis(1);
    let limits = MonsterLimits {
        pending_messages: NonZeroU8::MIN,
        ..monster_limits::monster_limits()
    };
    let mut arena = Arena::with_rules(MAP, &[], kind, 15, (limits, engagement_rules::engagement_rules()));
    arena.world.set_lifecycle_rules(game::LifecycleRules {
        state_pulse: millis(2),
        respawn_grace: Duration::ZERO,
        ..game::LifecycleRules::default()
    });
    let player = arena.enter("Alice", BESIDE);
    let (monster, key, _) = arena.monster(player);
    let strike = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 1,
    };
    arena.world.queue_monster_reflection(monster, strike, Duration::ZERO);
    let target = arena.world.monster_at(player, key).expect("first life");
    let lethal = Strike { damage: 2, ..strike };
    assert_eq!(
        arena
            .world
            .strike_monster(target, lethal, Duration::ZERO, &mut Vec::new()),
        Ok(game::StrikeOutcome::Killed)
    );

    arena.world.advance(millis(2), &mut arena.dice, &mut Vec::new());
    assert_ne!(arena.world.monster_at(player, key), Some(target));
    arena.world.queue_monster_reflection(monster, strike, millis(2));
    let mut facts = Vec::new();
    arena.world.advance(millis(11), &mut arena.dice, &mut facts);
    assert!(!facts.iter().any(|fact| matches!(fact, Fact::AttackResult { .. })));
    // The previous life expired, but the new reflection still holds the only slot.
    arena.world.queue_monster_reflection(monster, strike, millis(11));
    arena.world.advance(millis(13), &mut arena.dice, &mut facts);
    assert!(
        facts
            .iter()
            .any(|fact| matches!(fact, Fact::AttackResult { to, .. } if *to == player))
    );
    arena.world.advance(millis(22), &mut arena.dice, &mut facts);
    assert!(arena.world.living_monster_in_view(player, key).is_some());
}

#[test]
fn ten_pending_reflections_leave_room_for_a_monsters_reaction() {
    let mut arena = Arena::new(&[]);
    arena.world.set_monster_rules(MonsterRules {
        reflect_delay: millis(1_000),
        ..rules()
    });
    let player = arena.enter("Archer", Cell { x: 108, y: 100 });
    arena.pulse();
    let (monster, ..) = arena.monster(player);
    let reflected = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 1,
    };
    for _ in 0..10 {
        arena.world.queue_monster_reflection(monster, reflected, millis(500));
    }

    // A regular hit requests a reaction without interrupting the next decision.
    assert!(matches!(arena.hit_monster(player, 550), Hit::Damaged { .. }));

    let reaction = arena.pulse();
    assert!(
        reaction
            .iter()
            .any(|fact| { matches!(fact, Fact::MonsterWalking { target, .. } if *target == Cell { x: 107, y: 100 }) })
    );
    let mut facts = Vec::new();
    arena.world.advance(millis(1_501), &mut arena.dice, &mut facts);
    assert_eq!(
        facts
            .iter()
            .filter(|fact| matches!(fact, Fact::AttackResult { to, .. } if *to == player))
            .count(),
        10
    );
}

#[test]
fn moving_to_another_map_cancels_a_pending_reflection() {
    let mut kind = bull_fighter();
    kind.life = NonZeroU32::MIN;
    let mut arena = Arena::with_kind(&[], kind);
    let player = arena.enter("Alice", BESIDE);
    let observer = arena.enter("Bobby", BESIDE);
    let (monster, index, _) = arena.monster(player);
    let aim = arena.world.monster_at(observer, index);
    let reflected = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 1,
    };
    arena.world.queue_monster_reflection(monster, reflected, Duration::ZERO);
    let destination = Location {
        map: OTHER_MAP,
        cell: BESIDE,
        facing: Direction::North,
    };
    arena.world.relocate(player, destination, &mut Vec::new()).unwrap();

    let mut facts = Vec::new();
    arena.world.advance(millis(11), &mut arena.dice, &mut facts);

    assert!(aim.is_some());
    assert_eq!(arena.world.monster_at(observer, index), aim);
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::AttackResult { .. } | Fact::MonsterKilled(_)))
    );
}

#[test]
fn excellent_reduction_cannot_push_a_monster_blow_below_its_level_floor() {
    let mut kind = bull_fighter();
    kind.level = 60;
    kind.min_damage = 10;
    kind.max_damage = 10;
    let mut arena = Arena::with_kind(&[], kind);
    let player = arena.enter("Alice", BESIDE);
    let (monster, ..) = arena.monster(player);
    // Nine after defense becomes five after reduction. The level-sixty floor raises it to six.
    let shield = Victim {
        evasion: 6,
        defense: 1,
        reduction: 50,
    };
    let mut dice = Quiet::script([(30, 3), (1, 0)]);
    let hit = arena
        .world
        .monster_strike((monster, player), shield, &mut dice, &mut Vec::new());

    assert!(matches!(hit, Some(Hit::Damaged { amount: 6, .. })));
}

#[test]
fn a_one_message_queue_keeps_the_reaction_and_drops_its_interruption() {
    let limits = MonsterLimits {
        pending_messages: NonZeroU8::MIN,
        ..monster_limits::monster_limits()
    };
    let mut arena = Arena::with_rules(
        MAP,
        &[],
        bull_fighter(),
        15,
        (limits, engagement_rules::engagement_rules()),
    );
    let player = arena.enter("Archer", Cell { x: 108, y: 100 });
    arena.pulse();
    arena.swing(player, 550, (20, 0));

    let reaction = arena.pulse();

    assert!(
        reaction
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterWalking { target, .. }
        if *target == Cell { x: 107, y: 100 }))
    );
}

#[test]
fn a_reborn_monster_hunts_for_the_configured_four_noticed_turns() {
    let rules = game::engagement::EngagementRules {
        noticed_turns: NonZeroU8::MIN.saturating_add(3),
        ..engagement_rules::engagement_rules()
    };
    let mut arena = Arena::with_rules(MAP, &[], bull_fighter(), 15, (monster_limits::monster_limits(), rules));
    let player = arena.enter("Alice", BESIDE);
    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);
    let (_, index, _) = arena.monster(player);
    let target = arena.world.monster_at(player, index).expect("alive");
    let lethal = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 120,
    };
    arena
        .world
        .strike_monster(target, lethal, millis(1_000), &mut Vec::new())
        .expect("it dies");
    while arena.world.monster_at(player, index).is_none() {
        assert!(arena.now < 13_000, "the monster is overdue to respawn");
        assert!(arena.strikes_on(player, arena.now + 500).is_empty());
    }
    let reborn = arena.now;

    let strikes = arena.strikes_on(player, reborn + 11_500);

    // Four counted attacks, the zero-counter attack, then an idle pulse to notice the quarry again.
    assert_eq!(
        strikes,
        [1_000, 3_000, 5_000, 7_000, 9_000, 11_500].map(|after| reborn + after)
    );
}

#[test]
fn a_hunter_drops_a_player_who_hides() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", BESIDE);
    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);

    arena.world.set_hidden(player, true, &mut Vec::new());

    assert_eq!(arena.strikes_on(player, 8_000), []);
}

#[test]
fn with_the_hunt_rule_a_monster_strikes_a_visible_game_master() {
    let mut arena = Arena::new(&[]);
    arena.world.set_monster_rules(MonsterRules {
        hunt_game_masters: true,
        ..rules()
    });
    let player = arena.enter("Admin", BESIDE);
    arena.world.set_game_master(player, true);

    assert_eq!(arena.strikes_on(player, 1_000), [1_000]);
}

#[test]
fn a_hidden_player_can_hit_a_monster_without_giving_it_a_quarry() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Archer", Cell { x: 108, y: 100 });
    arena.world.set_hidden(player, true, &mut Vec::new());
    arena.pulse();

    assert!(matches!(
        arena.hit_monster(player, 950),
        Hit::Damaged { amount: 14, .. }
    ));

    assert!(arena.strikes_on(player, 8_000).is_empty());
    assert_eq!(arena.monster(player).2, DEN);
}

#[test]
fn a_hit_landed_while_hidden_does_not_provoke_after_unhiding() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Archer", Cell { x: 108, y: 100 });
    arena.world.set_game_master(player, true);
    arena.world.set_hidden(player, true, &mut Vec::new());
    arena.pulse();
    assert!(matches!(
        arena.hit_monster(player, 950),
        Hit::Damaged { amount: 14, .. }
    ));
    arena.world.set_hidden(player, false, &mut Vec::new());

    assert!(arena.strikes_on(player, 8_000).is_empty());
    assert_eq!(arena.monster(player).2, DEN);
}

#[test]
fn a_hidden_view_does_not_wake_a_monster_even_during_grace() {
    let mut arena = Arena::new(&[]);
    let player = arena.enter("Alice", Cell { x: 108, y: 100 });
    assert!(arena.world.set_hidden(player, true, &mut Vec::new()));
    arena.dice = Quiet::script([(2, 1), (7, 6), (7, 3)]);

    assert!(arena.pulse().is_empty());
    assert_eq!(arena.dice.0.len(), 3);
    arena.world.set_connected(player, false);
    assert!(arena.pulse().is_empty());
    assert_eq!(arena.dice.0.len(), 3);

    arena.world.set_connected(player, true);
    assert!(arena.world.set_hidden(player, false, &mut Vec::new()));
    assert!(
        arena
            .pulse()
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterWalking { .. }))
    );
    assert!(arena.dice.0.is_empty());
}

mod hit_rules;

fn sentinel_arena(pvp: bool) -> Arena {
    sentinel_arena_with_timing(pvp, millis(400), engagement_rules::engagement_rules())
}

fn sentinel_arena_with_timing(
    pvp: bool,
    move_interval: Duration,
    engagement: game::engagement::EngagementRules,
) -> Arena {
    let kind = MonsterKind {
        key: "waypost_sentinel".into(),
        number: 400,
        move_range: 0,
        move_interval,
        ..bull_fighter()
    };
    let mut arena = Arena::with_rules(
        MAP,
        &[(106, 100, SAFE)],
        kind,
        15,
        (monster_limits::monster_limits(), engagement),
    );
    arena.world.set_reputation_enforcement(
        Some(game::ReputationEnforcement {
            guard_species: vec!["waypost_sentinel".into()],
            guard_targets: vec![game::Reputation::Outlaw, game::Reputation::Murderer],
            ..Default::default()
        }),
        pvp,
    );
    arena
}

#[test]
fn a_sentinel_chases_the_outlaw_and_drops_the_route_at_safe_ground() {
    let mut arena = sentinel_arena(true);
    let outlaw = arena.enter("Outlaw", Cell { x: 105, y: 100 });
    arena.world.set_reputation(outlaw, game::Reputation::Outlaw);
    arena.pulse();
    assert!(
        arena
            .pulse()
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterWalking { .. }))
    );
    arena.step_to(outlaw, Direction::East);
    arena.pulse();
    let (.., stopped) = arena.monster(outlaw);
    assert_eq!(arena.strikes_on(outlaw, 6_000), []);
    assert_eq!(arena.monster(outlaw).2, stopped);
    arena.step_to(outlaw, Direction::West);
    assert!(!arena.strikes_on(outlaw, 12_000).is_empty());
}

#[test]
fn a_sentinel_ignores_unlisted_ranks_and_is_passive_without_pvp() {
    for (pvp, rank) in [
        (true, game::Reputation::Commoner),
        (true, game::Reputation::Warned),
        (false, game::Reputation::Murderer),
    ] {
        let mut arena = sentinel_arena(pvp);
        let player = arena.enter("Nearby", BESIDE);
        arena.world.set_reputation(player, rank);
        assert_eq!(arena.strikes_on(player, 6_000), []);
        assert_eq!(arena.monster(player).2, DEN);
    }
}

#[test]
fn a_sentinel_chooses_the_nearest_eligible_reputation() {
    let mut arena = sentinel_arena(true);
    arena.enter("Commoner", DEN);
    let farther = arena.enter("Farther", Cell { x: 98, y: 100 });
    let nearer = arena.enter("Nearer", BESIDE);
    arena.world.set_reputation(farther, game::Reputation::Outlaw);
    arena.world.set_reputation(nearer, game::Reputation::Murderer);

    assert_eq!(arena.strikes_on(nearer, 1_000), [1_000]);
    arena.world.set_reputation(nearer, game::Reputation::Warned);
    assert_eq!(arena.strikes_on(nearer, 5_000), []);
    assert!(!arena.strikes_on(farther, 9_000).is_empty());
}

#[test]
fn a_sentinel_stops_its_route_when_its_quarry_takes_the_last_view() {
    for change_map in [false, true] {
        check_sentinel_route_after_losing_view(change_map);
    }
}

fn check_sentinel_route_after_losing_view(change_map: bool) {
    let mut arena = sentinel_arena(true);
    let outlaw = arena.enter("Outlaw", Cell { x: 105, y: 100 });
    arena.world.set_reputation(outlaw, game::Reputation::Outlaw);
    arena.pulse();
    assert!(
        arena
            .pulse()
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterWalking { .. }))
    );
    let (guard, _, stopped) = arena.monster(outlaw);
    let order = TeleportOrder {
        to: Cell { x: 140, y: 100 },
        reach: 40,
    };
    if change_map {
        let destination = Location {
            map: OTHER_MAP,
            cell: BESIDE,
            facing: Direction::North,
        };
        arena
            .world
            .relocate(outlaw, destination, &mut Vec::new())
            .expect("outlaw changes maps");
    } else {
        arena
            .world
            .teleport(outlaw, order, &mut Vec::new())
            .expect("outlaw leaves the viewport");
    }
    assert!(arena.world.monster_sightings(outlaw).is_empty());

    let victim = Victim {
        evasion: 0,
        defense: 0,
        reduction: 0,
    };
    assert_eq!(
        arena
            .world
            .monster_strike((guard, outlaw), victim, &mut arena.dice, &mut Vec::new()),
        None
    );
    for _ in 0..6 {
        arena.pulse();
    }
    let witness = arena.enter("Witness", BESIDE);
    assert_eq!(arena.monster(witness).2, stopped);
}

#[test]
fn a_hit_can_interrupt_a_sentinel_without_selecting_a_new_quarry() {
    let mut arena = sentinel_arena(true);
    let outlaw = arena.enter("Outlaw", BESIDE);
    let warned = arena.enter("Warned", Cell { x: 102, y: 100 });
    arena.world.set_reputation(outlaw, game::Reputation::Outlaw);
    arena.world.set_reputation(warned, game::Reputation::Warned);
    arena.pulse();
    arena.swing(warned, 550, (20, 0));

    assert_eq!(arena.strikes_on(outlaw, 4_000), [2_500]);
    assert_eq!(arena.strikes_on(warned, 7_000), []);
}

#[test]
fn a_sentinel_stops_the_old_route_when_its_quarry_leaves_and_returns_between_pulses() {
    for away in [(MAP, Cell { x: 140, y: 100 }), (OTHER_MAP, BESIDE)] {
        check_sentinel_after_quick_return(away);
    }
}

fn check_sentinel_after_quick_return(away: (MapNumber, Cell)) {
    let mut arena = sentinel_arena(true);
    let outlaw = arena.enter("Outlaw", Cell { x: 105, y: 100 });
    let witness = arena.enter("Witness", BESIDE);
    arena.world.set_reputation(outlaw, game::Reputation::Outlaw);
    arena.pulse();
    arena.pulse();
    let (_, key, origin) = arena.monster(witness);
    assert_eq!(
        arena.world.monster_sightings(witness)[0].target,
        Cell { x: 104, y: 100 }
    );

    let lost = move_sentinel_quarry(&mut arena, outlaw, away);
    assert!(arena.world.monster_sightings(outlaw).is_empty());
    move_sentinel_quarry(&mut arena, outlaw, (MAP, Cell { x: 101, y: 104 }));
    assert!(!arena.world.monster_sightings(outlaw).is_empty());
    assert_eq!(arena.world.monster_sightings(witness)[0].target, origin);
    assert!(lost.iter().any(|fact| matches!(
        fact, Fact::MonsterWalking { to, key: stopped, target, .. }
            if *to == witness && *stopped == key && *target == origin
    )));

    arena.pulse();
    assert_eq!(arena.monster(witness).2, origin);
    assert!(arena.pulse().iter().any(|fact| matches!(
        fact, Fact::MonsterWalking { to, key: walking, target, .. }
            if *to == witness && *walking == key && *target == Cell { x: 101, y: 103 }
    )));
}

fn move_sentinel_quarry(arena: &mut Arena, player: PlayerId, (map, cell): (MapNumber, Cell)) -> Vec<Fact> {
    let mut facts = Vec::new();
    if arena.world.where_is(player).expect("quarry is in the world").0 == map {
        arena
            .world
            .teleport(player, TeleportOrder { to: cell, reach: 50 }, &mut facts)
            .expect("quarry teleports within the map");
    } else {
        arena
            .world
            .relocate(
                player,
                Location {
                    map,
                    cell,
                    facing: Direction::North,
                },
                &mut facts,
            )
            .expect("quarry changes maps");
    }
    facts
}

#[test]
fn a_sentinel_keeps_its_route_when_the_quarry_stays_in_view_during_relocation() {
    let mut arena = sentinel_arena(true);
    let outlaw = arena.enter("Outlaw", Cell { x: 105, y: 100 });
    let witness = arena.enter("Witness", BESIDE);
    arena.world.set_reputation(outlaw, game::Reputation::Outlaw);
    arena.pulse();
    arena.pulse();

    let destination = Location {
        map: MAP,
        cell: Cell { x: 104, y: 101 },
        facing: Direction::North,
    };
    let mut facts = Vec::new();
    arena
        .world
        .relocate(outlaw, destination, &mut facts)
        .expect("quarry remains in view");
    assert_eq!(
        arena.world.monster_sightings(witness)[0].target,
        Cell { x: 104, y: 100 }
    );
    assert!(!facts.iter().any(|fact| matches!(fact, Fact::MonsterWalking { .. })));
    arena.pulse();
    assert_eq!(arena.monster(witness).2, Cell { x: 102, y: 100 });
}

#[test]
fn a_sentinel_stops_the_previous_route_when_its_alert_expires_and_it_selects_another_quarry() {
    let engagement = game::engagement::EngagementRules {
        noticed_turns: NonZeroU8::MIN,
        ..engagement_rules::engagement_rules()
    };
    let mut arena = sentinel_arena_with_timing(true, millis(1_200), engagement);
    let first = arena.enter("Outlaw", Cell { x: 105, y: 100 });
    let second = arena.enter("Murderer", Cell { x: 101, y: 105 });
    let witness = arena.enter("Witness", BESIDE);
    arena.world.set_reputation(first, game::Reputation::Outlaw);
    arena.world.set_reputation(second, game::Reputation::Murderer);
    let (_, key, _) = arena.monster(witness);

    arena.pulse();
    let chase = arena.pulse();
    assert_sentinel_route(&chase, witness, key, Cell { x: 104, y: 100 });
    move_sentinel_quarry(&mut arena, second, (MAP, Cell { x: 101, y: 102 }));
    assert!(!arena.world.monster_sightings(first).is_empty());
    assert!(!arena.world.monster_sightings(second).is_empty());

    arena.pulse();
    assert_eq!(arena.monster(witness).2, DEN);
    assert_eq!(
        arena.world.monster_sightings(witness)[0].target,
        Cell { x: 104, y: 100 }
    );
    let change = arena.pulse();
    arena.world.advance(millis(2_400), &mut arena.dice, &mut Vec::new());
    assert_eq!(arena.monster(witness).2, DEN);
    assert_sentinel_route(&change, witness, key, DEN);
    assert_eq!(arena.world.monster_sightings(witness)[0].target, DEN);
    assert_sentinel_route(&arena.pulse(), witness, key, Cell { x: 101, y: 101 });

    arena.pulse();
    let same_quarry = arena.pulse();
    assert!(
        !same_quarry
            .iter()
            .any(|fact| matches!(fact, Fact::MonsterWalking { .. }))
    );
    assert_eq!(
        arena.world.monster_sightings(witness)[0].target,
        Cell { x: 101, y: 101 }
    );
}

fn assert_sentinel_route(facts: &[Fact], observer: PlayerId, key: u16, destination: Cell) {
    assert!(
        facts.iter().any(|fact| matches!(
            fact, Fact::MonsterWalking { to, key: walking, target, .. }
                if *to == observer && *walking == key && *target == destination
        )),
        "expected a route to {destination:?} for {observer:?}: {facts:?}"
    );
}
