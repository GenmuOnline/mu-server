use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::inventory::equipment::EquipmentItem;
use game::items::{ClientItem, DurabilityRules, ItemDefinition, ItemInstance, ItemKey, Requirements};
use game::skills::{Quantity, SkillKey, Terms};
use game::{
    Arrival, AttackReachRules, AttackSpeedMode, AttackSpeedRules, Attribute, Cell, ClassCombat, ClassKey,
    CombatAttributes, CombatRules, CountedHands, Dice, Direction, Fact, Hit, MapNumber, MapRules, MonsterKind,
    PlayerId, Raise, ShareMode, Spawn, SpawnFacing, Strike, Support, SupportCast, Terrain, WeaponReach, World,
};

use storage::ItemId;

use super::{Actor, AttackRequest, AttackRules, Attacks, PaidProjectile, Struck, Swing, resolve};
use crate::combat::PlayerCombat;

const MAP: MapNumber = MapNumber(0);
const ACTION: u8 = 0x78;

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

/// A level 1 Dark Knight without equipment (evidence F14 and F22).
fn knight() -> CombatAttributes {
    CombatAttributes {
        level: 1,
        right_hand: [4, 7],
        left_hand: [4, 7],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [1, 2],
        energy: 10,
        magic_rise: 0,
        attack_rating: 42,
        defense: 3,
        dodge: 6,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        equipment_recovery: Default::default(),
        zen_bonus_percent: 0,
        damage_bonus: 0,
        ammunition_damage: None,
        resistances: [0; 4],
        substitutions: Default::default(),
        max_health: 110.0,
        max_mana: 20.0,
        max_ag: 25,
    }
}

/// Two saved swings and, at the knight's speed of 1, one more every 794 ms.
fn rules(mode: AttackSpeedMode) -> AttackRules {
    let tenths = |value| NonZeroU8::new(value).expect("a positive reach");
    let ms = Duration::from_millis;
    let speed = AttackSpeedRules::new(
        mode,
        NonZeroU8::MIN.saturating_add(1),
        ms(800),
        Duration::from_micros(5_330),
        ms(200),
    );
    AttackRules {
        speed: speed.expect("valid rules"),
        reach: AttackReachRules {
            hand: tenths(18),
            spear: tenths(22),
            bow: tenths(60),
        },
        skills: Default::default(),
        area_skills: game::skills::AreaLimits {
            window: ms(8000),
            lists_per_cast: 5,
            targets_per_list: 5,
        },
    }
}

/// The rolls of one level 1 hit that deals one point of damage.
fn one_point() -> Scripted {
    Scripted::new([(42, 3), (4, 3), (4, 3)])
}

fn combat(attributes: CombatAttributes) -> PlayerCombat {
    PlayerCombat::entering(attributes, 110.0, 20.0)
}

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

/// A world with one Bull Fighter, which has defense 6, evasion 6 and 120 life.
fn world_with_monster(at: Cell) -> World {
    world_with_resistances(at, [0; 4])
}

fn world_with_resistances(at: Cell, resistances: [u8; 4]) -> World {
    let rules = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let kind = MonsterKind {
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
        move_range: 0,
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
        resistances,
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
    let mut world = World::new(
        BTreeMap::from([(MAP, rules)]),
        crate::test_monsters::HIT_RULES,
        crate::test_monsters::engagement_rules(),
    );
    assert_eq!(
        world.set_monsters(
            &[kind],
            &[spawn],
            &mut Scripted::new([]),
            crate::test_monsters::monster_limits()
        ),
        Ok(Vec::new())
    );
    world
}

fn enter(world: &mut World, name: &str, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: at,
        facing: Direction::North,
    };
    world.enter(arrival, &mut Vec::new()).expect("the player enters")
}

struct Duel {
    world: World,
    player: PlayerId,
    observer: PlayerId,
    monster: u16,
    attacks: Attacks,
}

fn duel_at(monster_cell: Cell) -> Duel {
    duel_in(world_with_monster(monster_cell))
}

fn duel_in(mut world: World) -> Duel {
    let player = enter(&mut world, "Attacker", cell(100, 100));
    let observer = enter(&mut world, "Observer", cell(100, 101));
    let monster = world
        .monster_sightings(player)
        .first()
        .expect("a monster in view")
        .index;
    Duel {
        world,
        player,
        observer,
        monster,
        attacks: Attacks::new(Some(rules(AttackSpeedMode::Observe))),
    }
}

fn limited() -> Duel {
    Duel {
        attacks: Attacks::new(Some(rules(AttackSpeedMode::Limit))),
        ..duel()
    }
}

fn duel() -> Duel {
    duel_at(cell(101, 100))
}

impl Duel {
    fn admit(&self, number: u16) -> Swing {
        self.admit_at(number, 0)
    }

    /// A request the session received this long after the world started.
    fn admit_at(&self, number: u16, milliseconds: u64) -> Swing {
        let request = AttackRequest {
            player: self.player,
            player_index: 1,
            target: number,
            action: ACTION,
            facing: Direction::South,
            received: self.attacks.epoch + Duration::from_millis(milliseconds),
            aimed: None,
            weapon: WeaponReach::Hand,
            projectile: None,
            hold: None,
            emptied: None,
        };
        Swing::admit(&self.world, &request)
    }

    fn kill(&mut self) {
        let victim = self
            .world
            .monster_at(self.player, self.monster)
            .expect("a living monster");
        let lethal = Strike {
            attacker: self.observer,
            level: 1,
            mode: ShareMode::Individual,
            damage: 120,
        };
        self.world
            .strike_monster(victim, lethal, Duration::ZERO, &mut Vec::new())
            .expect("the monster dies");
    }

    fn respawn(&mut self) {
        self.world
            .advance(Duration::from_secs(12), &mut Scripted::new([]), &mut Vec::new());
    }

    fn resolve(&mut self, swing: Swing, combat: Option<&PlayerCombat>, dice: Scripted) -> Vec<Fact> {
        self.resolve_struck(swing, combat, dice).0
    }

    fn resolve_struck(
        &mut self,
        swing: Swing,
        combat: Option<&PlayerCombat>,
        mut dice: Scripted,
    ) -> (Vec<Fact>, Option<u32>) {
        let mut facts = Vec::new();
        let mut struck = Vec::new();
        let actor = Actor {
            player: self.player,
            now: Duration::from_secs(20),
            combat,
            dice: &mut dice,
            combatants: &(),
            attacks: &mut self.attacks,
            struck: &mut struck,
            purse: None,
            paid: &mut None,
        };
        resolve(&mut self.world, actor, swing, &mut facts);
        assert!(dice.0.is_empty(), "rolls left over: {:?}", dice.0);
        (facts, struck.first().map(|struck: &Struck| struck.defense))
    }

    /// One swing at the monster, received that long after the world started.
    fn strike(&mut self, milliseconds: u64, attributes: CombatAttributes, dice: Scripted) -> Vec<Fact> {
        let mut swing = self.admit_at(self.monster, milliseconds);
        swing.weapon = attributes.reach;
        self.resolve(swing, Some(&combat(attributes)), dice)
    }

    fn landed(&self) -> [Fact; 2] {
        [self.swung(), self.result(1, false)]
    }

    fn swung(&self) -> Fact {
        Fact::Attacked {
            to: self.observer,
            who: self.player,
            facing: Direction::South,
            action: ACTION,
        }
    }

    fn result(&self, amount: u32, critical: bool) -> Fact {
        Fact::AttackResult {
            to: self.player,
            target: self.monster,
            hit: Hit::Damaged {
                amount,
                critical,
                excellent: false,
                ignored_defense: false,
            },
        }
    }
}

#[test]
fn the_swing_uses_the_damage_rating_and_level_of_the_character() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    let dice = Scripted::new([(42, 3), (4, 3), (4, 3)]);

    let facts = duel.resolve(swing, Some(&combat(knight())), dice);

    // Seven damage against six defense.
    assert_eq!(facts, [duel.swung(), duel.result(1, false)]);
}

/// Gives the attacker 18 damage for 60 seconds, as an elf of 98 energy gives a knight.
fn greater_damage(duel: &mut Duel) {
    let support = Support::RaiseDamage(Raise {
        amount: Quantity {
            terms: Terms {
                base: Some(3),
                per_skill_level: Some(3),
                energy_divisor: NonZeroU16::new(7),
                ..Terms::default()
            },
            by_class: Vec::new(),
        },
        seconds: Quantity {
            terms: Terms {
                base: Some(60),
                ..Terms::default()
            },
            by_class: Vec::new(),
        },
        class_percents: vec![(ClassKey("dark_knight".to_owned()), 110)],
    });
    let skill = SkillKey("greater_damage".to_owned());
    let cast = SupportCast {
        caster: duel.observer,
        receiver: duel.player,
        skill: &skill,
        support: &support,
        stats: Requirements {
            energy: 98,
            ..Requirements::default()
        },
        skill_level: 0,
        receiver_base_health: 110.0,
        left_hand: None,
    };
    duel.world.support(cast, Duration::ZERO).expect("in view");
}

fn buffed_knight(duel: &Duel) -> CombatAttributes {
    duel.world.buffs(duel.player).expect("in the world").boost(knight())
}

#[test]
fn greater_damage_reaches_the_swing_until_it_expires() {
    let mut duel = duel();
    greater_damage(&mut duel);
    let dice = Scripted::new([(42, 3), (4, 3), (4, 3), (26, 1)]);

    let attributes = buffed_knight(&duel);
    let facts = duel.strike(0, attributes, dice);

    // Seven damage against six defense, then the eighteen of the buff.
    assert_eq!(facts, [duel.swung(), duel.result(19, false)]);
    duel.world.expire_buffs(duel.player, Duration::from_secs(60));
    let attributes = buffed_knight(&duel);
    let facts = duel.strike(60_000, attributes, one_point());
    assert_eq!(facts, duel.landed());
}

#[test]
fn a_critical_chance_from_the_equipment_reaches_the_swing() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    let lucky = CombatAttributes {
        critical_rate: 100,
        ..knight()
    };
    let dice = Scripted::new([(42, 3), (100, 99), (4, 0), (4, 0)]);

    let facts = duel.resolve(swing, Some(&combat(lucky)), dice);

    assert_eq!(facts, [duel.swung(), duel.result(1, true)]);
}

#[test]
fn a_higher_level_raises_the_least_damage() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    let veteran = CombatAttributes { level: 100, ..knight() };
    let dice = Scripted::new([(42, 3), (4, 0), (4, 0), (26, 1)]);

    let facts = duel.resolve(swing, Some(&combat(veteran)), dice);

    assert_eq!(facts, [duel.swung(), duel.result(10, false)]);
}

#[test]
fn both_weapons_of_a_knight_add_up() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    let armed = CombatAttributes {
        right_hand: [20, 23],
        left_hand: [30, 33],
        counted_hands: CountedHands::Both,
        ..knight()
    };
    let dice = Scripted::new([(42, 3), (4, 3), (4, 3), (26, 1)]);

    let facts = duel.resolve(swing, Some(&combat(armed)), dice);

    assert_eq!(facts, [duel.swung(), duel.result(50, false)]);
}

#[test]
fn a_request_admitted_before_a_death_never_hits_the_reborn_monster() {
    let mut duel = duel();
    let queued = duel.admit(duel.monster);
    let victim = duel
        .world
        .monster_at(duel.player, duel.monster)
        .expect("a living monster");
    let lethal = Strike {
        attacker: duel.observer,
        level: 1,
        mode: ShareMode::Individual,
        damage: 120,
    };
    duel.world
        .strike_monster(victim, lethal, Duration::ZERO, &mut Vec::new())
        .expect("the monster dies");
    duel.world
        .advance(Duration::from_secs(12), &mut Scripted::new([]), &mut Vec::new());
    assert!(duel.world.monster_at(duel.player, duel.monster).is_some(), "it is back");

    let facts = duel.resolve(queued, Some(&combat(knight())), Scripted::new([]));

    assert_eq!(facts, []);
}

const OPPONENT: u16 = 4800;

fn add_opponent(duel: &mut Duel) -> PlayerId {
    duel.world
        .enter_indexed(
            Arrival {
                name: "Opponent".into(),
                class: ClassKey("dark_knight".into()),
                map: MAP,
                cell: cell(99, 100),
                facing: Direction::North,
            },
            OPPONENT,
            &mut Vec::new(),
        )
        .expect("the opponent enters")
}

#[test]
fn a_request_binds_the_player_in_view_before_it_waits() {
    let mut duel = duel();
    add_opponent(&mut duel);

    assert!(duel.admit(OPPONENT).target.is_some());
}

#[test]
fn a_request_names_the_same_player_life_during_a_disconnect() {
    let mut duel = duel();
    let opponent = add_opponent(&mut duel);
    let initial = duel.admit(OPPONENT).target.expect("bind the live target");

    duel.world.set_connected(opponent, false);

    assert_eq!(duel.admit(OPPONENT).target, Some(initial));
}

struct DefendedOpponent;

impl game::Combatants for DefendedOpponent {
    fn defense(&self, _: PlayerId) -> Option<game::PlayerDefense> {
        Some(game::PlayerDefense {
            level: 6,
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
        false
    }
}

#[test]
fn a_paid_player_shot_is_discarded_after_changing_from_bow_to_crossbow() {
    let mut duel = duel();
    add_opponent(&mut duel);
    duel.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: NonZeroU16::new(6).unwrap(),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
    let bow = CombatAttributes {
        reach: WeaponReach::Bow,
        level: 6,
        ..knight()
    };
    let attacker = combat(bow);
    let mut swing = duel.admit(OPPONENT);
    swing.weapon = WeaponReach::Bow;
    let (hold, mut admitted) = tokio::sync::oneshot::channel();
    swing.hold = Some(hold);

    let mut facts = Vec::new();
    let mut struck = Vec::new();
    let mut paid = None;
    let mut dice = Scripted::new([]);
    let actor = Actor {
        player: duel.player,
        now: Duration::from_secs(1),
        combat: Some(&attacker),
        dice: &mut dice,
        combatants: &DefendedOpponent,
        attacks: &mut duel.attacks,
        struck: &mut struck,
        purse: None,
        paid: &mut paid,
    };
    resolve(&mut duel.world, actor, swing, &mut facts);
    assert_eq!(admitted.try_recv(), Ok(()));
    facts.clear();

    let switched = combat(CombatAttributes {
        reach: WeaponReach::Crossbow,
        ..bow
    });
    let released = duel
        .world
        .begin_release(
            duel.player,
            (switched.vitals(), Duration::from_secs(2), switched.attributes().reach),
            (&mut dice, &DefendedOpponent, None),
            &mut facts,
        )
        .expect("the change discards the shot");
    assert!(released.is_none());
    assert!(facts.is_empty());
}

#[test]
fn a_request_names_a_different_player_life_after_death() {
    let mut duel = duel();
    let opponent = add_opponent(&mut duel);
    let initial = duel.admit(OPPONENT).target.expect("bind the live target");

    duel.world.set_fallen(opponent, true);
    assert_eq!(duel.admit(OPPONENT).target, None);
    duel.world.set_fallen(opponent, false);

    let revived = duel.admit(OPPONENT).target.expect("bind the revived target");
    assert_ne!(revived, initial);
}

#[test]
fn a_request_shows_the_swing_when_pvp_is_disabled() {
    let mut duel = duel();
    add_opponent(&mut duel);
    let queued = duel.admit(OPPONENT);

    let facts = duel.resolve(queued, Some(&combat(knight())), Scripted::new([]));

    assert!(facts.contains(&duel.swung()));
    assert!(facts.iter().all(|fact| matches!(fact, Fact::Attacked { .. })));
}

#[test]
fn another_player_cannot_be_the_target() {
    let mut duel = duel();
    // Player numbers start above every monster number.
    let swing = duel.admit(4800);

    let facts = duel.resolve(swing, Some(&combat(knight())), Scripted::new([]));

    assert_eq!(facts, []);
}

#[test]
fn a_monster_out_of_reach_shows_the_swing_without_a_result() {
    let mut duel = duel_at(cell(102, 100));
    let swing = duel.admit(duel.monster);

    let facts = duel.resolve(swing, Some(&combat(knight())), Scripted::new([]));

    assert_eq!(facts, [duel.swung()]);
}

#[test]
fn a_character_without_life_cannot_swing() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    let dead = combat(CombatAttributes {
        max_health: 0.0,
        ..knight()
    });

    let facts = duel.resolve(swing, Some(&dead), Scripted::new([]));

    assert_eq!(facts, []);
}

#[test]
fn a_player_without_combat_values_cannot_swing() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);

    let facts = duel.resolve(swing, None, Scripted::new([]));

    assert_eq!(facts, []);
}

#[test]
fn an_observed_excess_lands_and_is_counted() {
    let mut duel = duel();

    for _ in 0..3 {
        let facts = duel.strike(0, knight(), one_point());
        assert_eq!(facts, duel.landed());
    }

    assert_eq!(duel.attacks.excess(duel.player), 1);
}

#[test]
fn a_limiting_world_drops_the_excess_without_a_trace() {
    let mut duel = limited();
    for _ in 0..2 {
        let facts = duel.strike(0, knight(), one_point());
        assert_eq!(facts, duel.landed());
    }

    assert_eq!(duel.strike(0, knight(), Scripted::new([])), []);
    assert_eq!(duel.attacks.excess(duel.player), 1);

    let facts = duel.strike(794, knight(), one_point());
    assert_eq!(facts, duel.landed());
}

#[test]
fn the_pace_runs_on_the_arrival_time_and_not_on_the_turn() {
    let mut duel = limited();

    // Every one of these is resolved in the same turn.
    for milliseconds in [0, 794, 1588, 2382, 3176] {
        let facts = duel.strike(milliseconds, knight(), one_point());
        assert_eq!(facts, duel.landed(), "{milliseconds}");
    }

    assert_eq!(duel.attacks.excess(duel.player), 0);
}

#[test]
fn a_limiting_world_hides_an_out_of_reach_swing_without_spending_credit() {
    let mut duel = Duel {
        attacks: Attacks::new(Some(rules(AttackSpeedMode::Limit))),
        ..duel_at(cell(102, 100))
    };
    for _ in 0..3 {
        assert_eq!(duel.strike(0, knight(), Scripted::new([])), []);
    }

    let spear = CombatAttributes {
        reach: WeaponReach::Spear,
        ..knight()
    };
    for _ in 0..2 {
        let facts = duel.strike(0, spear, one_point());
        assert_eq!(facts, duel.landed());
    }
    assert_eq!(duel.attacks.excess(duel.player), 0);
}

#[test]
fn a_bow_reaches_six_cells() {
    let mut duel = duel_at(cell(106, 100));
    assert_eq!(duel.strike(0, knight(), Scripted::new([])), [duel.swung()]);

    let bow = CombatAttributes {
        reach: WeaponReach::Bow,
        ..knight()
    };
    let swing = pay_arrow(duel.admit(duel.monster), 0);
    let facts = duel.resolve(swing, Some(&bow_combat(bow)), one_point());

    assert_eq!(facts, duel.landed());
}

#[test]
fn a_change_of_speed_keeps_the_wait_so_far_at_the_old_pace() {
    let mut duel = limited();
    for _ in 0..2 {
        duel.strike(0, knight(), one_point());
    }
    // Half a swing earned, and from here one swing takes 267 ms.
    let faster = CombatAttributes {
        attack_interval_speed: 100,
        ..knight()
    };
    let changed = duel.attacks.epoch + Duration::from_millis(397);
    duel.attacks.retime(duel.player, &faster, changed);

    assert_eq!(duel.strike(497, faster, Scripted::new([])), []);
    let facts = duel.strike(531, faster, one_point());
    assert_eq!(facts, duel.landed());
}

#[test]
fn a_change_of_gear_gives_no_credit_to_a_swing_that_arrived_before_it() {
    let mut duel = limited();
    for _ in 0..2 {
        duel.strike(0, knight(), one_point());
    }
    // A shield leaves the speed as it was, and the swing is still waiting for its turn.
    let changed = duel.attacks.epoch + Duration::from_millis(794);
    duel.attacks.retime(duel.player, &knight(), changed);

    assert_eq!(duel.strike(793, knight(), Scripted::new([])), []);
    assert_eq!(duel.attacks.excess(duel.player), 1);
}

#[test]
fn a_faster_weapon_pays_a_waiting_swing_at_the_pace_it_arrived_with() {
    let mut duel = limited();
    for _ in 0..2 {
        duel.strike(0, knight(), one_point());
    }
    let faster = CombatAttributes {
        attack_interval_speed: 100,
        ..knight()
    };
    let changed = duel.attacks.epoch + Duration::from_millis(794);
    duel.attacks.retime(duel.player, &faster, changed);

    assert_eq!(duel.strike(793, faster, Scripted::new([])), []);
    let facts = duel.strike(794, faster, one_point());
    assert_eq!(facts, duel.landed());
}

#[test]
fn several_changes_of_speed_in_one_turn_count_each_wait_at_its_own_pace() {
    let mut duel = limited();
    for _ in 0..2 {
        duel.strike(0, knight(), one_point());
    }
    let faster = CombatAttributes {
        attack_interval_speed: 100,
        ..knight()
    };
    // Half a swing by 397 ms, a quarter more by 464 ms, and the rest at the first pace.
    for (milliseconds, attributes) in [(397, faster), (464, knight())] {
        let changed = duel.attacks.epoch + Duration::from_millis(milliseconds);
        duel.attacks.retime(duel.player, &attributes, changed);
    }

    assert_eq!(duel.strike(396, knight(), Scripted::new([])), []);
    assert_eq!(duel.strike(661, knight(), Scripted::new([])), []);
    let facts = duel.strike(662, knight(), one_point());
    assert_eq!(facts, duel.landed());
}

#[test]
fn a_player_who_leaves_takes_their_count_and_credit() {
    let mut duel = limited();
    for _ in 0..2 {
        duel.strike(0, knight(), one_point());
    }
    duel.strike(0, knight(), Scripted::new([]));

    duel.attacks.forget(duel.player);

    assert_eq!(duel.attacks.excess(duel.player), 0);
    let facts = duel.strike(0, knight(), one_point());
    assert_eq!(facts, duel.landed());
}

#[test]
fn a_world_without_attack_rules_resolves_no_swing() {
    let mut duel = Duel {
        attacks: Attacks::new(None),
        ..duel()
    };

    assert_eq!(duel.strike(0, knight(), Scripted::new([])), []);
}

#[test]
fn a_blow_that_deals_damage_reports_the_defense_that_wears_the_weapon() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    let dice = Scripted::new([(42, 3), (4, 3), (4, 3)]);

    let (_, struck) = duel.resolve_struck(swing, Some(&combat(knight())), dice);

    assert_eq!(struck, Some(6));
}

#[test]
fn a_blow_without_damage_wears_nothing() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    // No attack rating against six evasion: a roll of 99 misses.
    let weak = CombatAttributes {
        attack_rating: 0,
        ..knight()
    };
    let dice = Scripted::new([(100, 99)]);

    let (_, struck) = duel.resolve_struck(swing, Some(&combat(weak)), dice);

    assert_eq!(struck, None);
}

#[test]
fn a_blow_that_only_the_level_floor_saves_wears_nothing() {
    let mut duel = duel();
    let swing = duel.admit(duel.monster);
    // Four damage against six defense, raised to one by the floor.
    let dice = Scripted::new([(42, 3), (4, 0), (4, 0)]);

    let (_, struck) = duel.resolve_struck(swing, Some(&combat(knight())), dice);

    assert_eq!(struck, None);
}

/// Values that hit for fifty with a +2 arrow, where an unarmed knight hits for one.
fn loaded() -> CombatAttributes {
    CombatAttributes {
        right_hand: [20, 23],
        left_hand: [28, 31],
        counted_hands: CountedHands::Both,
        reach: WeaponReach::Bow,
        ..knight()
    }
}

fn bow_combat(attributes: CombatAttributes) -> PlayerCombat {
    let mut combat = combat(attributes);
    let bow = ClientItem {
        group: 4,
        number: 0,
        level: None,
    };
    combat.set_weapon_items([None, Some((ItemId::from_u128(1), bow))]);
    combat
}

fn pay_arrow(mut swing: Swing, grade: u8) -> Swing {
    swing.weapon = WeaponReach::Bow;
    swing.projectile = Some(PaidProjectile {
        weapon: ItemId::from_u128(1),
        grade,
    });
    swing
}

#[test]
fn the_shots_paid_before_the_hand_emptied_keep_its_values() {
    let mut duel = duel();
    let earlier = pay_arrow(duel.admit(duel.monster), 2);
    let last = pay_arrow(duel.admit(duel.monster), 2);
    let character = bow_combat(loaded());

    for swing in [earlier, last] {
        let dice = Scripted::new([(42, 3), (4, 3), (4, 3), (26, 1)]);
        let facts = duel.resolve(swing, Some(&character), dice);
        assert_eq!(facts, [duel.swung(), duel.result(50, false)]);
    }
}

#[test]
fn an_unarmed_swing_cannot_use_a_spear_equipped_before_its_turn() {
    let mut duel = duel_at(cell(102, 100));
    let swing = duel.admit(duel.monster);
    let mut character = combat(knight());
    character
        .refit(CombatAttributes {
            reach: WeaponReach::Spear,
            ..knight()
        })
        .expect("equip the spear");

    assert_eq!(duel.resolve(swing, Some(&character), Scripted::new([])), []);
}

#[test]
fn an_unarmed_swing_cannot_use_a_bow_equipped_before_its_turn() {
    let mut duel = duel_at(cell(104, 100));
    let swing = duel.admit(duel.monster);
    let mut character = combat(knight());
    character
        .refit(CombatAttributes {
            reach: WeaponReach::Bow,
            ..knight()
        })
        .expect("equip the bow");

    let facts = duel.resolve(swing, Some(&character), Scripted::new([]));

    assert_eq!(facts, []);
}

#[test]
fn an_arrow_cannot_pay_for_a_crossbow_equipped_before_the_shot() {
    let mut duel = duel();
    let swing = pay_arrow(duel.admit(duel.monster), 2);
    let mut character = bow_combat(loaded());
    character
        .refit(CombatAttributes {
            reach: WeaponReach::Crossbow,
            ..knight()
        })
        .expect("equip a crossbow");

    let facts = duel.resolve(swing, Some(&character), Scripted::new([]));

    assert_eq!(facts, []);
}

#[test]
fn a_shot_with_compatible_ammunition_uses_the_current_equipment() {
    let mut duel = duel();
    let swing = pay_arrow(duel.admit(duel.monster), 0);
    let mut character = bow_combat(loaded());
    character
        .refit(CombatAttributes {
            reach: WeaponReach::Bow,
            critical_rate: 100,
            ..knight()
        })
        .expect("equipment changes");

    let dice = Scripted::new([(42, 3), (100, 99), (4, 0), (4, 0)]);
    let facts = duel.resolve(swing, Some(&character), dice);

    assert_eq!(facts, [duel.swung(), duel.result(1, true)]);
}

#[test]
fn only_a_living_monster_on_screen_can_be_paid_for() {
    let mut duel = duel();
    let sighted = |duel: &Duel, number| duel.world.living_monster_in_view(duel.player, number);

    assert_eq!(
        sighted(&duel, duel.monster),
        duel.world.monster_at(duel.player, duel.monster)
    );
    assert!(sighted(&duel, duel.monster).is_some());
    // Player numbers start above every monster number.
    assert_eq!(sighted(&duel, 4800), None);
    duel.kill();
    assert_eq!(sighted(&duel, duel.monster), None);
}

#[test]
fn a_monster_off_screen_cannot_be_paid_for() {
    let number = duel().monster;
    let mut world = world_with_monster(cell(140, 100));
    let player = enter(&mut world, "Attacker", cell(100, 100));

    assert!(world.monster_at(player, number).is_some());
    assert_eq!(world.living_monster_in_view(player, number), None);
}

#[test]
fn a_life_that_ended_while_the_arrow_was_paid_is_not_replaced_by_the_next() {
    let mut duel = duel();
    let aimed = duel.world.living_monster_in_view(duel.player, duel.monster);
    duel.kill();
    duel.respawn();

    let request = AttackRequest {
        player: duel.player,
        player_index: 1,
        target: duel.monster,
        action: ACTION,
        facing: Direction::South,
        received: duel.attacks.epoch,
        aimed: aimed.map(game::Target::Monster),
        weapon: WeaponReach::Bow,
        projectile: Some(PaidProjectile {
            weapon: ItemId::from_u128(1),
            grade: 0,
        }),
        hold: None,
        emptied: None,
    };
    let swing = Swing::admit(&duel.world, &request);
    let facts = duel.resolve(swing, Some(&bow_combat(loaded())), Scripted::new([]));

    assert_eq!(facts, []);
}

const CRYSTAL_SWORD: (u8, u8) = (2, 5);
const TRANSFORMATION_RING: (u8, u8) = (13, 10);

/// Test equipment with only the identity and level that decide a substitution.
fn test_item((group, number): (u8, u8), level: u8) -> (ItemDefinition, ItemInstance) {
    let key = ItemKey(format!("test_{group}_{number}"));
    let definition = ItemDefinition {
        key: key.clone(),
        client: ClientItem {
            group,
            number,
            level: None,
        },
        size: [1, 1],
        durability: 50,
        base_level: 0,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 15,
        upgrade_profile: None,
        options: Default::default(),
        resistance: [0; 4],
        skill: None,
    };
    let instance = ItemInstance {
        definition: key,
        level,
        durability: 50,
        options: BTreeMap::new(),
    };
    (definition, instance)
}

/// The level 1 knight of `knight()`, calculated by the game from what they wear.
fn wearing(worn: &[(usize, (u8, u8), u8)]) -> CombatAttributes {
    let items: Vec<_> = worn
        .iter()
        .map(|&(slot, identity, level)| (slot, test_item(identity, level)))
        .collect();
    let mut equipment = [None; 12];
    for (slot, (definition, instance)) in &items {
        equipment[*slot] = Some(EquipmentItem { definition, instance });
    }
    let stats = Requirements {
        level: 1,
        strength: 28,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
    };
    let durability = DurabilityRules {
        normal_bonus: [0; 16],
        excellent_bonus: 0,
    };
    CombatAttributes::of(&knight_class(), stats, &equipment, &durability).expect("valid test equipment")
}

fn knight_class() -> ClassCombat {
    let divisor = |value| NonZeroU16::new(value).expect("divisor");
    ClassCombat {
        rules: CombatRules {
            damage_uses_agility: false,
            damage_divisors: [divisor(7), divisor(4)],
            defense_agility_divisor: divisor(3),
            dodge_agility_divisor: divisor(3),
            attack_speed_agility_divisor: divisor(15),
            magic_speed_agility_divisor: divisor(20),
            interval_uses_magic_speed: false,
            dual_wield_percent: Some(55),
            set_first_slot: 2,
            set_numbers: Vec::new(),
        },
        initial_vitality: 25,
        initial_energy: 10,
        health: 110.0,
        mana: 20.0,
        health_per_level: 2.0,
        mana_per_level: 0.5,
        health_per_vitality: 3.0,
        mana_per_energy: 1.0,
        bp_weights: [15, 20, 30, 100, 0],
    }
}

/// One swing against ice 3 and poison 5, whose dice tell which ailment was tried.
fn substituted_swing(attributes: CombatAttributes, before_accuracy: &[(u32, u32)]) {
    let mut duel = duel_in(world_with_resistances(cell(101, 100), [3, 5, 0, 0]));
    let hit = [(42, 3), (4, 3), (4, 3)];
    let dice = Scripted::new(before_accuracy.iter().copied().chain(hit));

    let facts = duel.strike(0, attributes, dice);

    assert_eq!(facts, duel.landed());
}

#[test]
fn a_crystal_sword_in_either_hand_rolls_before_accuracy() {
    for hand in [0, 1] {
        let sword = wearing(&[(hand, CRYSTAL_SWORD, 0)]);
        substituted_swing(sword, &[(20, 0), (4, 1)]);
        substituted_swing(sword, &[(20, 1)]);
    }
}

#[test]
fn a_transformation_ring_tries_poison_unless_the_sword_turns_it_to_ice() {
    for ring in [10, 11] {
        let ringed = wearing(&[(ring, TRANSFORMATION_RING, 3)]);
        substituted_swing(ringed, &[(6, 1)]);
    }
    let both = wearing(&[(0, CRYSTAL_SWORD, 0), (10, TRANSFORMATION_RING, 3)]);
    substituted_swing(both, &[(20, 0), (4, 1)]);
    substituted_swing(both, &[(20, 1), (6, 1)]);
}

#[test]
fn equipment_without_a_substitution_rolls_only_the_hit() {
    substituted_swing(wearing(&[]), &[]);
    substituted_swing(wearing(&[(10, TRANSFORMATION_RING, 5)]), &[]);
}

#[test]
fn gear_changes_cannot_pay_an_older_queued_swing() {
    let mut duel = limited();
    for _ in 0..2 {
        duel.strike(0, knight(), one_point());
    }
    let oldest = duel.attacks.epoch + Duration::from_millis(793);
    let mut gear = knight();
    for i in 0..32 {
        duel.attacks
            .before_refit(duel.player, gear.attack_interval_speed, Some(oldest));
        gear.attack_interval_speed = 20 + i;
        duel.attacks
            .retime(duel.player, &gear, oldest + Duration::from_millis(u64::from(i) + 1));
    }
    assert_eq!(duel.strike(793, gear, Scripted::new([])), []);
    duel.attacks.before_refit(duel.player, gear.attack_interval_speed, None);
    assert!(duel.attacks.paces[&duel.player].changes.is_empty());
}

#[test]
fn a_swing_turned_into_a_skill_wears_no_sword() {
    let sword = wearing(&[(0, CRYSTAL_SWORD, 0)]);
    for (roll, expected) in [(0, None), (1, Some(6))] {
        let mut duel = duel();
        let swing = duel.admit(duel.monster);
        let dice = Scripted::new([(20, roll), (42, 3), (4, 3), (4, 3)]);

        let (_, struck) = duel.resolve_struck(swing, Some(&combat(sword)), dice);

        assert_eq!(struck, expected, "roll {roll}");
    }
}

#[test]
fn a_limiting_world_hides_a_swing_refused_by_pvp() {
    let mut duel = limited();
    add_opponent(&mut duel);
    let queued = duel.admit(OPPONENT);

    assert_eq!(duel.resolve(queued, Some(&combat(knight())), Scripted::new([])), []);
    for _ in 0..2 {
        let facts = duel.strike(0, knight(), one_point());
        assert_eq!(facts.last(), Some(&duel.result(1, false)));
    }
}
