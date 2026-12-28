//! Support skills: what they give, who may receive it and how long it lasts.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

mod engagement_rules;
mod monster_limits;

use std::collections::BTreeMap;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::LazyLock;
use std::time::Duration;

use game::inventory::equipment::EquipmentItem;
use game::items::{ClientItem, ItemDefinition, ItemInstance, ItemKey, ItemSkill, OptionKind, Requirements};
use game::recovery::{Amount, Pool, Vitals};
use game::skills::{Quantity, SkillKey, Terms};
use game::{
    Aid, Arrival, Attribute, Barrier, Cell, ClassKey, CombatAttributes, CountedHands, CriticalIncrease, Dice,
    Direction, Fact, Fortitude, Halving, Hit, Location, MapNumber, MapRules, MonsterKind, PlayerId, Raise, Spawn,
    SpawnFacing, Substitutions, Support, SupportCast, SupportRefusal, Terrain, Victim, WeaponReach, World,
};

const MAP: MapNumber = MapNumber(0);
const VIEW: u8 = 8;
const ELF: &str = "fairy_elf";

fn world() -> World {
    let terrain = Terrain::new(Box::new([0; 65_536]));
    World::new(
        BTreeMap::from([(
            MAP,
            MapRules {
                terrain,
                view_cells: VIEW,
                step: Duration::from_millis(10),
                start_tolerance_cells: 3,
                longest_path_steps: 14,
            },
        )]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    )
}

fn enter(world: &mut World, class: &str, x: u8) -> PlayerId {
    let arrival = Arrival {
        name: format!("{class}{x}"),
        class: ClassKey(class.to_owned()),
        map: MAP,
        cell: Cell { x, y: 100 },
        facing: Direction::South,
    };
    world.enter(arrival, &mut Vec::new()).expect("open terrain")
}

fn stats(energy: u16) -> Requirements {
    Requirements {
        energy,
        ..Requirements::default()
    }
}

fn divisor(value: u16) -> Option<NonZeroU16> {
    Some(NonZeroU16::new(value).expect("a divisor"))
}

fn quantity(terms: Terms) -> Quantity {
    Quantity {
        terms,
        by_class: Vec::new(),
    }
}

fn flat(base: u16) -> Quantity {
    quantity(Terms {
        base: Some(base),
        ..Terms::default()
    })
}

fn by_energy(base: u16, energy_divisor: u16) -> Quantity {
    quantity(Terms {
        base: Some(base),
        energy_divisor: divisor(energy_divisor),
        ..Terms::default()
    })
}

fn by_level(per_level: u16, energy_divisor: u16) -> Quantity {
    quantity(Terms {
        base: Some(per_level),
        per_skill_level: Some(per_level),
        energy_divisor: divisor(energy_divisor),
        ..Terms::default()
    })
}

fn heal() -> Support {
    Support::Heal(by_level(5, 5))
}

fn cast(world: &mut World, support: &Support, pair: (PlayerId, PlayerId), energy: u16) -> Result<Aid, SupportRefusal> {
    cast_at(world, support, pair, energy, Duration::ZERO)
}

fn cast_at(
    world: &mut World,
    support: &Support,
    (caster, receiver): (PlayerId, PlayerId),
    energy: u16,
    now: Duration,
) -> Result<Aid, SupportRefusal> {
    cast_with(world, support, (caster, receiver), stats(energy), now)
}

fn cast_with(
    world: &mut World,
    support: &Support,
    (caster, receiver): (PlayerId, PlayerId),
    stats: Requirements,
    now: Duration,
) -> Result<Aid, SupportRefusal> {
    world.support(order(support, (caster, receiver), stats), now)
}

fn order(support: &Support, (caster, receiver): (PlayerId, PlayerId), stats: Requirements) -> SupportCast<'_> {
    SupportCast {
        caster,
        receiver,
        skill: key_of(support),
        support,
        stats,
        skill_level: 0,
        receiver_base_health: bare().max_health,
        left_hand: Some(worn(&SKILLED_SHIELD)),
    }
}

fn key_of(support: &Support) -> &'static SkillKey {
    let [heal, defense, damage, fortitude, barrier, guard, critical] = &*KEYS;
    match support {
        Support::Heal(_) => heal,
        Support::RaiseDefense(_) => defense,
        Support::RaiseDamage(_) => damage,
        Support::Fortitude(_) => fortitude,
        Support::Barrier(_) => barrier,
        Support::Halving(_) => guard,
        Support::CriticalIncrease(_) => critical,
    }
}

static KEYS: LazyLock<[SkillKey; 7]> = LazyLock::new(|| {
    [
        "heal",
        "greater_defense",
        "greater_damage",
        "greater_fortitude",
        "soul_barrier",
        "defense",
        "increase_critical_damage",
    ]
    .map(|key| SkillKey(key.to_owned()))
});

static SKILLED_SHIELD: LazyLock<Held> = LazyLock::new(|| held((6, 4), Some("defense"), true));

type Held = (ItemDefinition, ItemInstance);

fn worn(held: &Held) -> EquipmentItem<'_> {
    EquipmentItem {
        definition: &held.0,
        instance: &held.1,
    }
}

fn held((group, number): (u8, u8), grants: Option<&str>, skill: bool) -> Held {
    let key = ItemKey(format!("item_{group}_{number}"));
    let definition = ItemDefinition {
        key: key.clone(),
        client: ClientItem {
            group,
            number,
            level: None,
        },
        size: [2, 2],
        durability: 20,
        base_level: 1,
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
        skill: grants.map(|key| ItemSkill::Grants(SkillKey(key.to_owned()))),
    };
    let instance = ItemInstance {
        definition: key,
        level: 0,
        durability: 20,
        options: BTreeMap::from_iter(skill.then_some((OptionKind::Skill, 1))),
    };
    (definition, instance)
}

#[test]
fn a_heal_follows_the_elfs_energy() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let friend = enter(&mut world, "dark_knight", 101);

    assert_eq!(cast(&mut world, &heal(), (elf, friend), 50), Ok(Aid::Heal(15)));
}

#[test]
fn a_heal_stops_at_the_maximum() {
    let mut vitals = Vitals::new(99, 0, 0);

    vitals.heal(15, Pool::whole(100, 0));

    assert_eq!(vitals.life, Amount::from_units(100));
}

#[test]
fn a_heal_does_not_raise_the_dead() {
    let mut vitals = Vitals::new(0, 0, 0);

    vitals.heal(15, Pool::whole(100, 0));

    assert_eq!(vitals.life, Amount::default());
}

#[test]
fn a_support_needs_a_player_in_view() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let far = enter(&mut world, ELF, 100 + VIEW + 1);

    assert_eq!(
        cast(&mut world, &heal(), (elf, far), 50),
        Err(SupportRefusal::OutOfView)
    );
}

#[test]
fn a_heal_does_not_reach_a_dead_player() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let friend = enter(&mut world, ELF, 101);
    world.set_fallen(friend, true);

    assert_eq!(
        cast(&mut world, &heal(), (elf, friend), 50),
        Err(SupportRefusal::ReceiverDead)
    );
}

#[test]
fn a_dead_caster_supports_nobody() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    world.set_fallen(elf, true);

    assert_eq!(
        cast(&mut world, &heal(), (elf, elf), 50),
        Err(SupportRefusal::CasterDead)
    );
}

fn raise(per_level: u16, energy_divisor: u16) -> Raise {
    Raise {
        amount: by_level(per_level, energy_divisor),
        seconds: flat(60),
        class_percents: vec![
            (ClassKey("dark_wizard".to_owned()), 90),
            (ClassKey("dark_knight".to_owned()), 110),
        ],
    }
}

fn greater_defense() -> Support {
    Support::RaiseDefense(raise(2, 8))
}

fn greater_damage() -> Support {
    Support::RaiseDamage(raise(3, 7))
}

fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

fn millis(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn bare() -> CombatAttributes {
    CombatAttributes {
        level: 1,
        right_hand: [0; 2],
        left_hand: [0; 2],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [0; 2],
        magic_rise: 0,
        energy: 0,
        attack_rating: 0,
        defense: 10,
        dodge: 0,
        attack_speed: 0,
        magic_speed: 0,
        attack_interval_speed: 0,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        equipment_recovery: Default::default(),
        zen_bonus_percent: 0,
        damage_bonus: 0,
        ammunition_damage: None,
        resistances: [0; 4],
        substitutions: Substitutions::default(),
        max_health: 1000.0,
        max_mana: 100.0,
        max_ag: 10,
    }
}

fn boosted(world: &World, player: PlayerId) -> CombatAttributes {
    world.buffs(player).expect("in the world").boost(bare())
}

#[test]
fn greater_defense_depends_on_the_receiver() {
    for (class, raised) in [(ELF, 7), ("dark_wizard", 6), ("dark_knight", 7)] {
        let mut world = world();
        let elf = enter(&mut world, ELF, 100);
        let receiver = enter(&mut world, class, 101);

        assert_eq!(
            cast(&mut world, &greater_defense(), (elf, receiver), 40),
            Ok(Aid::Buffed)
        );

        assert_eq!(boosted(&world, receiver).defense, 10 + raised, "{class}");
    }
}

#[test]
fn greater_damage_keeps_the_fraction_until_the_end() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let knight = enter(&mut world, "dark_knight", 101);

    cast(&mut world, &greater_damage(), (elf, knight), 40).expect("in view");

    assert_eq!(boosted(&world, knight).damage_bonus, 9);
}

#[test]
fn an_expired_buff_stops_counting() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");

    assert!(world.expire_buffs(elf, millis(59_999)).is_empty());
    assert_eq!(boosted(&world, elf).defense, 17);
    assert!(!world.expire_buffs(elf, seconds(60)).is_empty());
    assert_eq!(boosted(&world, elf).defense, 10);
}

#[test]
fn a_repeated_buff_renews_and_never_adds() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");
    cast_at(&mut world, &greater_defense(), (elf, elf), 40, seconds(30)).expect("self");

    assert_eq!(boosted(&world, elf).defense, 17);
    assert!(world.expire_buffs(elf, millis(89_999)).is_empty());
    assert!(!world.expire_buffs(elf, seconds(90)).is_empty());
}

/// Every die shows its highest face.
struct Highest;

impl Dice for Highest {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        sides.get() - 1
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
        respawn: seconds(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

fn blow(world: &mut World, victim: PlayerId) -> Option<Hit> {
    let monster = world.monster_sightings(victim)[0].monster;
    let attributes = boosted(world, victim);
    let opposed = Victim {
        evasion: attributes.dodge,
        defense: attributes.defense,
        reduction: attributes.damage_reduction,
    };
    let mut facts: Vec<Fact> = Vec::new();
    world.monster_strike((monster, victim), opposed, &mut Highest, &mut facts)
}

fn damage_of(hit: Option<Hit>) -> u32 {
    match hit {
        Some(Hit::Damaged { amount, .. }) => amount,
        other => panic!("expected damage, got {other:?}"),
    }
}

#[test]
fn a_defense_buff_lowers_the_damage_received_while_it_lasts() {
    let mut world = world();
    let den = Cell { x: 101, y: 100 };
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MAP,
        start: den,
        end: den,
        distance: 5,
        facing: SpawnFacing::from(0),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    world
        .set_monsters(
            &[bull_fighter()],
            &[spawn],
            &mut Highest,
            monster_limits::monster_limits(),
        )
        .expect("a free cell");
    let elf = enter(&mut world, ELF, 100);

    assert_eq!(damage_of(blow(&mut world, elf)), 16);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");
    assert_eq!(damage_of(blow(&mut world, elf)), 9);
    world.expire_buffs(elf, seconds(60));
    assert_eq!(damage_of(blow(&mut world, elf)), 16);
}

fn greater_fortitude() -> Support {
    Support::Fortitude(Fortitude {
        percent: quantity(Terms {
            base: Some(12),
            vitality_divisor: divisor(100),
            energy_divisor: divisor(60),
            ..Terms::default()
        }),
        seconds: by_energy(60, 10),
    })
}

fn cast_fortitude(world: &mut World, knight: PlayerId, now: Duration) {
    let strong = Requirements {
        vitality: 100,
        ..stats(60)
    };
    let cast = cast_with(world, &greater_fortitude(), (knight, knight), strong, now);
    assert_eq!(cast, Ok(Aid::Buffed));
}

#[test]
fn fortitude_raises_the_maximum_and_returns_it() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);

    cast_fortitude(&mut world, knight, Duration::ZERO);

    assert_eq!(boosted(&world, knight).max_health, 1140.0);
    assert!(world.expire_buffs(knight, millis(65_999)).is_empty());
    assert!(!world.expire_buffs(knight, seconds(66)).is_empty());
    assert_eq!(boosted(&world, knight).max_health, 1000.0);
}

#[test]
fn renewing_fortitude_never_adds_to_the_maximum() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);

    cast_fortitude(&mut world, knight, Duration::ZERO);
    cast_fortitude(&mut world, knight, seconds(10));

    assert_eq!(boosted(&world, knight).max_health, 1140.0);
}

fn soul_barrier() -> Support {
    Support::Barrier(Barrier {
        percent: quantity(Terms {
            base: Some(5),
            agility_divisor: divisor(2000),
            energy_divisor: divisor(900),
            ..Terms::default()
        }),
        mana_cost_percent: 2,
        seconds: by_energy(5, 100),
    })
}

fn shield_defense() -> Support {
    Support::Halving(Halving {
        percent: flat(50),
        seconds: flat(4),
    })
}

fn cast_barrier(world: &mut World, wizard: PlayerId) {
    let skilled = Requirements {
        agility: 18,
        ..stats(300)
    };
    cast_with(world, &soul_barrier(), (wizard, wizard), skilled, Duration::ZERO).expect("self");
}

fn softened(world: &World, player: PlayerId, damage: u32, mana: u32) -> (u32, Amount) {
    let buffs = world.buffs(player).expect("in the world");
    buffs.soften(damage, Amount::from_units(mana))
}

#[test]
fn a_barrier_spends_two_percent_of_mana() {
    let mut world = world();
    let wizard = enter(&mut world, "dark_wizard", 100);

    cast_barrier(&mut world, wizard);

    assert_eq!(softened(&world, wizard, 100, 100), (95, Amount::from_units(98)));
}

#[test]
fn a_barrier_lasts_longer_with_more_energy() {
    let mut world = world();
    let wizard = enter(&mut world, "dark_wizard", 100);

    cast_barrier(&mut world, wizard);

    assert!(world.expire_buffs(wizard, millis(7_999)).is_empty());
    assert!(!world.expire_buffs(wizard, seconds(8)).is_empty());
    assert_eq!(softened(&world, wizard, 100, 100), (100, Amount::from_units(100)));
}

#[test]
fn a_barrier_without_mana_does_not_protect() {
    let mut world = world();
    let wizard = enter(&mut world, "dark_wizard", 100);

    cast_barrier(&mut world, wizard);

    assert_eq!(softened(&world, wizard, 100, 0), (100, Amount::default()));
}

#[test]
fn a_blow_without_damage_costs_no_mana() {
    let mut world = world();
    let wizard = enter(&mut world, "dark_wizard", 100);

    cast_barrier(&mut world, wizard);

    assert_eq!(softened(&world, wizard, 0, 100), (0, Amount::from_units(100)));
}

#[test]
fn a_barrier_only_protects_its_caster_without_a_party() {
    let mut world = world();
    let wizard = enter(&mut world, "dark_wizard", 100);
    let friend = enter(&mut world, "dark_wizard", 101);

    let on_friend = cast(&mut world, &soul_barrier(), (wizard, friend), 300);

    assert_eq!(on_friend, Err(SupportRefusal::OnlyOnSelf));
    assert_eq!(softened(&world, friend, 100, 100), (100, Amount::from_units(100)));
    assert_eq!(
        cast(&mut world, &soul_barrier(), (wizard, wizard), 300),
        Ok(Aid::Buffed)
    );
}

#[test]
fn defense_halves_damage_above_one() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);

    cast(&mut world, &shield_defense(), (knight, knight), 0).expect("self");

    assert_eq!(softened(&world, knight, 1, 0).0, 1);
    assert_eq!(softened(&world, knight, 9, 0).0, 4);
}

#[test]
fn the_shield_defense_lasts_four_seconds() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);

    cast(&mut world, &shield_defense(), (knight, knight), 0).expect("self");

    assert!(world.expire_buffs(knight, millis(3_999)).is_empty());
    assert!(!world.expire_buffs(knight, seconds(4)).is_empty());
}

#[test]
fn a_critical_increase_raises_the_left_hand_once_until_the_last_cast_ends() {
    let mut world = world();
    let lord = enter(&mut world, "dark_lord", 100);
    let increase = Support::CriticalIncrease(CriticalIncrease {
        percent: flat(150),
        seconds: flat(60),
    });
    let armed = CombatAttributes {
        left_hand: [40, 100],
        ..bare()
    };
    let left_hand = |world: &World| world.buffs(lord).expect("in the world").boost(armed).left_hand;

    cast(&mut world, &increase, (lord, lord), 0).expect("self");
    cast_at(&mut world, &increase, (lord, lord), 0, seconds(30)).expect("self");

    assert_eq!(left_hand(&world), [40, 150]);
    assert!(world.expire_buffs(lord, millis(89_999)).is_empty());
    assert!(!world.expire_buffs(lord, seconds(90)).is_empty());
    assert_eq!(left_hand(&world), [40, 100]);
}

#[test]
fn buffs_end_with_death() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");

    world.set_fallen(elf, true);
    world.set_fallen(elf, false);

    assert_eq!(boosted(&world, elf).defense, 10);
}

#[test]
fn buffs_do_not_follow_a_character_out_of_the_world() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");

    world.leave(elf, &mut Vec::new());
    let back = enter(&mut world, ELF, 100);

    assert!(world.buffs(elf).is_none());
    assert_eq!(boosted(&world, back).defense, 10);
}

#[test]
fn buffs_survive_a_move_inside_the_world() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");
    let there = Location {
        map: MAP,
        cell: Cell { x: 20, y: 20 },
        facing: Direction::South,
    };

    world.relocate(elf, there, &mut Vec::new()).expect("open terrain");

    assert_eq!(boosted(&world, elf).defense, 17);
}

#[test]
fn fortitude_only_reaches_its_caster_without_a_party() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    let stranger = enter(&mut world, "dark_knight", 101);
    cast_fortitude(&mut world, stranger, Duration::ZERO);

    let taken = cast(&mut world, &greater_fortitude(), (knight, stranger), 0);

    assert_eq!(taken, Err(SupportRefusal::OnlyOnSelf));
    assert_eq!(boosted(&world, stranger).max_health, 1140.0);
}

#[test]
fn fortitude_is_a_share_of_the_base_health_not_of_the_total() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    cast_fortitude(&mut world, knight, Duration::ZERO);
    let geared = CombatAttributes {
        max_health: 1100.0,
        ..bare()
    };

    let buffs = world.buffs(knight).expect("in the world");

    assert_eq!(buffs.boost(geared).max_health, 1240.0);
}

#[test]
fn fortitude_needs_a_real_base_health() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    cast_fortitude(&mut world, knight, Duration::ZERO);

    for health in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
        let fortitude = greater_fortitude();
        let order = SupportCast {
            receiver_base_health: health,
            ..order(&fortitude, (knight, knight), stats(0))
        };

        assert_eq!(
            world.support(order, seconds(1)),
            Err(SupportRefusal::NoBaseHealth),
            "{health}"
        );
    }
    assert_eq!(boosted(&world, knight).max_health, 1140.0);
}

#[test]
fn a_disconnected_player_neither_receives_nor_casts_support() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let friend = enter(&mut world, ELF, 101);
    cast(&mut world, &greater_defense(), (elf, friend), 40).expect("in view");

    world.set_connected(friend, false);
    let renewal = cast_at(&mut world, &greater_defense(), (elf, friend), 40, seconds(30));
    let from_away = cast(&mut world, &heal(), (friend, friend), 50);

    assert_eq!(renewal, Err(SupportRefusal::ReceiverDisconnected));
    assert_eq!(from_away, Err(SupportRefusal::CasterDisconnected));
    assert_eq!(boosted(&world, friend).defense, 17);
    assert!(!world.expire_buffs(friend, seconds(60)).is_empty());
}

#[test]
fn a_buff_that_would_last_no_time_is_not_applied() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    cast(&mut world, &shield_defense(), (knight, knight), 0).expect("self");
    let instant = Support::Halving(Halving {
        percent: flat(100),
        seconds: flat(0),
    });

    let refused = cast(&mut world, &instant, (knight, knight), 0);

    assert_eq!(refused, Err(SupportRefusal::NoDuration));
    assert_eq!(softened(&world, knight, 9, 0).0, 4);
}

#[test]
fn casting_another_support_ends_the_shield_defense() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    cast(&mut world, &shield_defense(), (knight, knight), 0).expect("self");

    cast_fortitude(&mut world, knight, seconds(1));

    assert_eq!(softened(&world, knight, 9, 0).0, 9);
}

#[test]
fn a_refused_cast_and_a_received_support_keep_the_shield_defense() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    let elf = enter(&mut world, ELF, 101);
    cast(&mut world, &shield_defense(), (knight, knight), 0).expect("self");

    cast(&mut world, &greater_fortitude(), (knight, elf), 0).expect_err("only on self");
    cast(&mut world, &greater_defense(), (elf, knight), 40).expect("in view");

    assert_eq!(softened(&world, knight, 9, 0).0, 4);
}

#[test]
fn the_shield_defense_needs_a_skilled_shield_in_the_left_hand() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    let unfit = [
        held((6, 0), None, true),
        held((6, 4), Some("defense"), false),
        held((0, 5), Some("cyclone"), true),
    ];
    let defense = shield_defense();

    for left_hand in std::iter::once(None).chain(unfit.iter().map(|item| Some(worn(item)))) {
        let order = SupportCast {
            left_hand,
            ..order(&defense, (knight, knight), stats(0))
        };

        assert_eq!(
            world.support(order, Duration::ZERO),
            Err(SupportRefusal::NoShield),
            "{left_hand:?}"
        );
    }
    assert_eq!(softened(&world, knight, 9, 0).0, 9);
    assert_eq!(cast(&mut world, &defense, (knight, knight), 0), Ok(Aid::Buffed));
}

#[test]
fn an_expiry_names_the_skills_that_ended() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    cast(&mut world, &greater_defense(), (elf, elf), 40).expect("self");
    cast_at(&mut world, &greater_damage(), (elf, elf), 40, seconds(30)).expect("self");

    assert_eq!(
        world.expire_buffs(elf, seconds(60)),
        [SkillKey("greater_defense".to_owned())]
    );
    assert_eq!(
        world.expire_buffs(elf, seconds(90)),
        [SkillKey("greater_damage".to_owned())]
    );
}

#[test]
fn a_heal_gives_back_exactly_its_amount() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let mut vitals = Vitals::new(50, 0, 0);

    let Ok(Aid::Heal(points)) = cast(&mut world, &heal(), (elf, elf), 50) else {
        panic!("expected a heal");
    };
    vitals.heal(points, Pool::whole(100, 0));

    assert_eq!(vitals.life, Amount::from_units(65));
}

#[test]
fn a_heal_reaches_the_maximum_with_its_additions() {
    let mut vitals = Vitals::new(99, 0, 0);

    vitals.heal(15, Pool::whole(90, 20));

    assert_eq!(vitals.life, Amount::from_units(110));
}

#[test]
fn a_heal_grows_with_the_skill_level_up_to_the_seventh() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let heal = heal();

    for (skill_level, points) in [(0, 15), (7, 50), (8, 15)] {
        let order = SupportCast {
            skill_level,
            ..order(&heal, (elf, elf), stats(50))
        };

        assert_eq!(
            world.support(order, Duration::ZERO),
            Ok(Aid::Heal(points)),
            "level {skill_level}"
        );
    }
}

#[test]
fn greater_defense_drops_the_energy_fraction_before_the_class_share() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let knight = enter(&mut world, "dark_knight", 101);

    cast(&mut world, &greater_defense(), (elf, knight), 44).expect("in view");

    assert_eq!(boosted(&world, knight).defense, 17);
}

#[test]
fn a_shield_defense_removes_its_percentage_of_each_blow() {
    let mut world = world();
    let knight = enter(&mut world, "dark_knight", 100);
    let guard = Support::Halving(Halving {
        percent: flat(30),
        seconds: flat(4),
    });

    cast(&mut world, &guard, (knight, knight), 0).expect("self");

    assert_eq!(softened(&world, knight, 10, 0).0, 7);
}

mod hit_rules;
