//! Skills cast on a monster, as the player and the observers see them.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

mod engagement_rules;
mod monster_limits;

use std::collections::BTreeSet;
use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::ammunition::{NoAmmunition, Shot};
use game::durability::Stroke;
use game::inventory::equipment::EquipmentItem;
use game::items::{ClassRequirement, Requirements};
use game::items::{ClientItem, ItemDefinition, ItemInstance, ItemKey, ItemSkill, OptionKind};
use game::recovery::{Amount, Shortage, Vitals};
use game::skills::{
    AreaLimits, ClientSkill, Quantity, Restored, SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey,
    SkillKind, SkillPlace, SkillRequirements, SkillTarget, Terms, worn_skills,
};
use game::{
    AreaCast, Arrival, AttackJudges, AttackRefusal, Attacker, Attribute, Cast, CastOutcome, CastRefusal, CastTarget,
    Caster, Cell, ClassKey, CombatAttributes, CountedHands, DamageRange, Dice, Direction, Fact, Halving, Hit,
    MapNumber, MapRules, MonsterKind, MonsterTarget, Pace, PhysicalDamage, PlayerId, Raise, ShareMode, Spawn,
    SpawnFacing, Spellcasting, Substitutions, Support, SupportCast, SwingPace, Terrain, WeaponReach, Wizardry, World,
};

const MAP: MapNumber = MapNumber(0);
const SAFE: u8 = 0x01;
const FIRE_BALL: u8 = 4;
const TWISTING_SLASH: u8 = 41;
const ENERGY_BALL: u8 = 17;
const METEORITE: u8 = 2;
const FALLING_SLASH: u8 = 19;
const DEATH_STAB: u8 = 43;
const DEFENSE: u8 = 18;
const HEAL: u8 = 26;
const RAGEFUL_BLOW: u8 = 42;
const BOW_SHOT: u8 = 24;
const AREA_LIMITS: AreaLimits = AreaLimits {
    window: Duration::from_millis(8000),
    lists_per_cast: 5,
    targets_per_list: 5,
};

/// Rolls in order, each with the number of sides the game is expected to ask for.
struct Scripted(VecDeque<(u32, u32)>);

impl Scripted {
    fn new(rolls: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(rolls.into_iter().collect())
    }
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let (expected, value) = self.0.pop_front().expect("unexpected roll");
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

struct Verdict(Pace);

impl SwingPace for Verdict {
    fn admit(&mut self, _player: PlayerId, _now: Duration) -> Pace {
        self.0
    }
}

/// Saved attack turns that never come back.
struct Turns(u8);

impl SwingPace for Turns {
    fn admit(&mut self, _player: PlayerId, _now: Duration) -> Pace {
        let Some(left) = self.0.checked_sub(1) else {
            return Pace::Refused;
        };
        self.0 = left;
        Pace::OnTime
    }
}

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn kind(key: &str, number: u8, damage: u16, [mana, ag]: [u16; 2], target: SkillTarget) -> SkillKind {
    SkillKind {
        key: SkillKey(key.to_owned()),
        client: ClientSkill { number },
        requires: SkillRequirements {
            level: 1,
            ..SkillRequirements::default()
        },
        mana,
        ag,
        range: 6,
        classes: vec![class("dark_wizard"), class("magic_gladiator")],
        target,
        action: SkillAction::Damage(SkillDamage::Magic {
            base: damage,
            element: None,
        }),
    }
}

fn class(name: &str) -> ClassRequirement {
    ClassRequirement {
        key: ClassKey(name.to_owned()),
        promoted: false,
    }
}

fn only_for(class: &str, promoted: bool, number: u8) -> SkillKind {
    SkillKind {
        classes: vec![ClassRequirement {
            key: ClassKey(class.to_owned()),
            promoted,
        }],
        ..kind(class, number, 0, [0, 0], SkillTarget::Enemy)
    }
}

fn weapon_skill(key: &str, number: u8, percent: u16, [energy, gladiator]: [u16; 2], costs: [u16; 2]) -> SkillKind {
    let divided = |base, divisor| Terms {
        base,
        energy_divisor: NonZeroU16::new(divisor),
        ..Terms::default()
    };
    SkillKind {
        action: SkillAction::Damage(SkillDamage::Weapon {
            percent: Quantity {
                terms: divided(Some(percent), energy),
                by_class: vec![(ClassKey("magic_gladiator".to_owned()), divided(None, gladiator))],
            },
            element: None,
        }),
        ..kind(key, number, 0, costs, SkillTarget::Enemy)
    }
}

fn catalog() -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    for skill in [
        kind("energy_ball", ENERGY_BALL, 3, [1, 0], SkillTarget::Enemy),
        kind("fire_ball", FIRE_BALL, 8, [3, 0], SkillTarget::Enemy),
        kind("meteorite", METEORITE, 21, [12, 0], SkillTarget::Enemy),
        kind(
            "twisting_slash",
            TWISTING_SLASH,
            0,
            [10, 10],
            SkillTarget::Around { radius: 4 },
        ),
        weapon_skill("falling_slash", FALLING_SLASH, 200, [10, 30], [9, 0]),
        weapon_skill("death_stab", DEATH_STAB, 230, [10, 10], [15, 12]),
        only_for("dark_knight", false, DEFENSE),
        only_for("dark_wizard", true, RAGEFUL_BLOW),
        SkillKind {
            action: SkillAction::Damage(SkillDamage::Bow {
                percent: 100,
                element: None,
            }),
            ..kind("bow_shot", BOW_SHOT, 0, [5, 0], SkillTarget::Enemy)
        },
        SkillKind {
            action: SkillAction::Support(heal()),
            ..kind("heal", HEAL, 0, [20, 0], SkillTarget::Ally)
        },
    ] {
        catalog.insert(skill).expect("distinct skills");
    }
    catalog
}

fn flat(base: u16) -> Quantity {
    Quantity {
        terms: Terms {
            base: Some(base),
            ..Terms::default()
        },
        by_class: Vec::new(),
    }
}

fn heal() -> Support {
    Support::Heal(flat(5))
}

/// Puts the player behind a skilled shield, with the shield defense running.
fn guard(duel: &mut Duel) {
    let definition = ItemDefinition {
        key: ItemKey("shield".to_owned()),
        client: ClientItem {
            group: 6,
            number: 4,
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
        skill: Some(ItemSkill::Grants(skill_key(DEFENSE))),
    };
    let instance = ItemInstance {
        definition: definition.key.clone(),
        level: 0,
        durability: 20,
        options: BTreeMap::from([(OptionKind::Skill, 1)]),
    };
    let support = Support::Halving(Halving {
        percent: flat(50),
        seconds: flat(4),
    });
    let skill = skill_key(DEFENSE);
    let cast = SupportCast {
        caster: duel.player,
        receiver: duel.player,
        skill: &skill,
        support: &support,
        stats: Requirements::default(),
        skill_level: 0,
        receiver_base_health: 60.0,
        left_hand: Some(EquipmentItem {
            definition: &definition,
            instance: &instance,
        }),
    };
    duel.world.support(cast, Duration::ZERO).expect("guard");
}

fn taken_of_ten(duel: &Duel) -> u32 {
    let buffs = duel.world.buffs(duel.player).expect("in the world");
    buffs.soften(10, Amount::from_units(0)).0
}

fn skill_key(number: u8) -> SkillKey {
    let catalog = catalog();
    let mut kinds = catalog.kinds();
    kinds
        .find(|kind| kind.client.number == number)
        .expect("catalog skill")
        .key
        .clone()
}

/// Knows every skill of the catalog except Meteorite.
fn book() -> SkillBook {
    // Lists the other classes' skills too, so that the cast has to refuse them itself.
    let usable = BTreeSet::from(
        [
            ENERGY_BALL,
            FIRE_BALL,
            TWISTING_SLASH,
            FALLING_SLASH,
            DEATH_STAB,
            DEFENSE,
            RAGEFUL_BLOW,
            BOW_SHOT,
            HEAL,
        ]
        .map(skill_key),
    );
    let mut book = SkillBook::new(20, usable);
    for (position, number) in [
        (0, ENERGY_BALL),
        (1, FIRE_BALL),
        (2, TWISTING_SLASH),
        (3, FALLING_SLASH),
        (4, DEATH_STAB),
        (5, DEFENSE),
        (6, RAGEFUL_BLOW),
        (7, BOW_SHOT),
        (8, HEAL),
    ] {
        let place = SkillPlace {
            position,
            skill: skill_key(number),
            level: 0,
        };
        assert_eq!(book.restore(place), Restored::Listed);
    }
    book
}

/// A level 1 wizard with a weapon hand of 4 to 7.
fn wizard() -> Attacker {
    let hand = DamageRange { min: 4, max: 7 };
    Attacker {
        alive: true,
        life: 60.0,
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

/// Energy 30: from 3 to 7 before the skill.
const ENERGY_30: Wizardry = Wizardry {
    damage: DamageRange { min: 3, max: 7 },
    rise: 0,
    bonus: 0,
};

/// The wizard of `ENERGY_30`, as the attributes that a buff is added to.
fn wizard_attributes() -> CombatAttributes {
    CombatAttributes {
        level: 1,
        right_hand: [4, 7],
        left_hand: [4, 7],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [3, 7],
        magic_rise: 0,
        energy: 30,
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
        substitutions: Substitutions::default(),
        max_health: 60.0,
        max_mana: 60.0,
        max_ag: 20,
    }
}

/// An elf of 98 energy gives the duelling wizard 15 damage for 60 seconds.
fn greater_damage(duel: &mut Duel) {
    let elf = enter_as(&mut duel.world, "fairy_elf", "Elf", cell(100, 99));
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
        seconds: flat(60),
        class_percents: vec![(ClassKey("dark_wizard".to_owned()), 90)],
    });
    let skill = SkillKey("greater_damage".to_owned());
    let cast = SupportCast {
        caster: elf,
        receiver: duel.player,
        skill: &skill,
        support: &support,
        stats: Requirements {
            energy: 98,
            ..Requirements::default()
        },
        skill_level: 0,
        receiver_base_health: 60.0,
        left_hand: None,
    };
    duel.world.support(cast, Duration::ZERO).expect("in view");
}

/// The highest Energy Ball of the duelling wizard with whatever buffs run at that moment.
fn top_energy_ball(duel: &mut Duel, millis: u64) -> Hit {
    let buffs = duel.world.buffs(duel.player).expect("in the world");
    let attributes = buffs.boost(wizard_attributes());
    duel.attacker.damage.bonus = attributes.damage_bonus;
    duel.wizardry = Some(attributes.wizardry());
    let mut dice = Scripted::new([(42, 3), (1, 0), (6, 5), (26, 1)]);
    let outcome = duel.cast_paced(
        (ENERGY_BALL, millis),
        &mut Verdict(Pace::OnTime),
        &mut dice,
        &mut Vec::new(),
    );
    outcome.expect("cast").attack.hit
}

#[test]
fn greater_damage_adds_to_a_magic_skill_after_defense_until_it_expires() {
    let mut duel = Duel::beside();
    greater_damage(&mut duel);

    // Eleven against six defense, then the fifteen of the buff.
    assert_eq!(top_energy_ball(&mut duel, 1_000), hit_for(20));
    let early = duel.world.expire_buffs(duel.player, Duration::from_millis(59_999));
    assert!(early.is_empty());
    assert!(!duel.world.expire_buffs(duel.player, Duration::from_secs(60)).is_empty());
    assert_eq!(top_energy_ball(&mut duel, 60_000), hit_for(5));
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

fn enter(world: &mut World, name: &str, at: Cell) -> PlayerId {
    enter_as(world, "dark_wizard", name, at)
}

fn enter_as(world: &mut World, class: &str, name: &str, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey(class.into()),
        map: MAP,
        cell: at,
        facing: Direction::North,
    };
    world.enter(arrival, &mut Vec::new()).expect("player enters")
}

struct Duel {
    world: World,
    player: PlayerId,
    target: MonsterTarget,
    index: u16,
    attacker: Attacker,
    wizardry: Option<Wizardry>,
    energy: u16,
    vitals: Vitals,
    book: SkillBook,
}

impl Duel {
    /// A wizard at (100, 100) and a Bull Fighter at `monster`.
    fn at(monster: Cell, safe: &[Cell]) -> Self {
        Self::against(bull_fighter(), monster, safe)
    }

    fn against(kind: MonsterKind, monster: Cell, safe: &[Cell]) -> Self {
        let mut cells = Box::new([0; 65_536]);
        for cell in safe {
            cells[usize::from(cell.y) * 256 + usize::from(cell.x)] = SAFE;
        }
        let rules = MapRules {
            terrain: Terrain::new(cells),
            view_cells: 15,
            step: Duration::from_millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        };
        let mut world = World::new(
            BTreeMap::from([(MAP, rules)]),
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let spawn = Spawn {
            id: None,
            monster: "bull_fighter".into(),
            map: MAP,
            start: monster,
            end: monster,
            distance: 0,
            facing: SpawnFacing::from(0),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        };
        let omitted = world.set_monsters(
            &[kind],
            &[spawn],
            &mut Scripted::new([]),
            monster_limits::monster_limits(),
        );
        assert_eq!(omitted, Ok(Vec::new()));
        let player = enter(&mut world, "Caster", cell(100, 100));
        let index = world.monster_sightings(player).first().expect("in view").index;
        let target = world.monster_at(player, index).expect("known monster");
        Self {
            world,
            player,
            target,
            index,
            attacker: wizard(),
            wizardry: Some(ENERGY_30),
            energy: 30,
            book: book(),
            vitals: Vitals::new(60, 60, 20),
        }
    }

    fn beside() -> Self {
        Self::at(cell(101, 100), &[])
    }

    fn cast_paced(
        &mut self,
        (skill, millis): (u8, u64),
        pace: &mut dyn SwingPace,
        dice: &mut Scripted,
        facts: &mut Vec<Fact>,
    ) -> Result<CastOutcome, CastRefusal> {
        let skills = catalog();
        let caster = Caster {
            attacker: &self.attacker,
            wizardry: self.wizardry,
            energy: self.energy,
            vitals: self.vitals,
            book: &self.book,
            skills: &skills,
            limits: AREA_LIMITS,
            shot: Ok(None),
        };
        let key = skill_key(skill);
        let cast = Cast {
            player: self.player,
            skill: &key,
            target: game::Target::Monster(self.target),
            now: Duration::from_millis(millis),
        };
        self.world.cast(
            cast,
            &caster,
            AttackJudges {
                combatants: &(),
                dice,
                pace,
            },
            facts,
        )
    }

    fn cast(&mut self, skill: u8, dice: &mut Scripted) -> Result<CastOutcome, CastRefusal> {
        self.cast_paced((skill, 0), &mut Verdict(Pace::OnTime), dice, &mut Vec::new())
    }

    /// Refused before the attack turn is spent: nothing rolls, nobody sees it and the clock stays.
    fn refused(&mut self, skill: u8, pace: Pace) -> CastRefusal {
        let mut facts = Vec::new();
        let pace = &mut Verdict(pace);
        let swung = self.world.last_swing(self.player);
        let outcome = self.cast_paced((skill, 0), pace, &mut Scripted::new([]), &mut facts);
        assert!(facts.is_empty(), "nothing is shown: {facts:?}");
        assert_eq!(self.world.last_swing(self.player), swung);
        outcome.expect_err("the cast landed")
    }
}

fn hit_for(amount: u32) -> Hit {
    Hit::Damaged {
        amount,
        critical: false,
        excellent: false,
        ignored_defense: false,
    }
}

/// Accuracy, the draw the original discards and the point of the range.
fn magic_hit(sides: u32, point: u32) -> Scripted {
    Scripted::new([(42, 3), (1, 0), (sides, point)])
}

#[test]
fn energy_ball_starts_at_six_before_the_defense_and_costs_one_mana() {
    let mut duel = Duel::beside();

    let outcome = duel.cast(ENERGY_BALL, &mut magic_hit(6, 0)).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(0));
    assert_eq!(
        (outcome.mana, outcome.ag),
        (Amount::from_units(59), Amount::from_units(20))
    );
}

#[test]
fn energy_ball_reaches_eleven_before_the_defense() {
    let mut duel = Duel::beside();
    let mut dice = Scripted::new([(42, 3), (1, 0), (6, 5), (26, 1)]);

    let outcome = duel.cast(ENERGY_BALL, &mut dice).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(5));
}

#[test]
fn fire_ball_rolls_with_its_own_damage_and_cost() {
    let mut duel = Duel::beside();
    // From 3 + 8 to 7 + 12.
    let mut dice = Scripted::new([(42, 3), (1, 0), (9, 8), (26, 1)]);

    let outcome = duel.cast(FIRE_BALL, &mut dice).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(13));
    assert_eq!(outcome.mana, Amount::from_units(57));
}

#[test]
fn a_caster_without_a_magic_count_hits_with_the_hands() {
    let mut duel = Duel::beside();
    duel.wizardry = None;
    let mut dice = Scripted::new([(42, 3), (4, 3), (4, 3)]);

    let outcome = duel.cast(ENERGY_BALL, &mut dice).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(1));
    assert_eq!(outcome.stroke, Stroke::Physical);
}

#[test]
fn a_magic_skill_strikes_with_wizardry_and_a_weapon_skill_with_the_hands() {
    let magic = Duel::beside().cast(ENERGY_BALL, &mut magic_hit(6, 0)).expect("cast");
    let blade = swordsman(50).cast(DEATH_STAB, &mut weapon_hit()).expect("cast");

    assert_eq!(magic.stroke, Stroke::Magical);
    assert_eq!(blade.stroke, Stroke::Physical);
}

#[test]
fn a_monster_has_a_physical_and_a_magic_defense() {
    let kind = MonsterKind {
        defense: 6,
        magic_defense: 9,
        ..bull_fighter()
    };
    let duel = Duel::against(kind, cell(101, 100), &[]);

    assert_eq!(duel.world.monster_defense(duel.target), Some(6));
    assert_eq!(duel.world.monster_magic_defense(duel.target), Some(9));
}

#[test]
fn a_miss_still_costs_the_mana() {
    let mut duel = Duel::beside();

    let outcome = duel.cast(ENERGY_BALL, &mut Scripted::new([(42, 2)])).expect("cast");

    assert_eq!(outcome.attack.hit, Hit::Missed);
    assert_eq!(outcome.mana, Amount::from_units(59));
}

#[test]
fn the_caster_and_the_observers_see_the_skill_and_the_caster_gets_the_damage() {
    let mut duel = Duel::beside();
    let observer = enter(&mut duel.world, "Onlooker", cell(100, 99));
    let mut facts = Vec::new();
    let mut dice = Scripted::new([(42, 3), (1, 0), (6, 5), (26, 1)]);

    duel.cast_paced((ENERGY_BALL, 700), &mut Verdict(Pace::OnTime), &mut dice, &mut facts)
        .expect("cast");

    let shown = |to| Fact::SkillCast {
        to,
        who: duel.player,
        skill: skill_key(ENERGY_BALL),
        target: CastTarget::Monster(duel.index),
        succeeded: true,
    };
    let result = Fact::AttackResult {
        to: duel.player,
        target: duel.index,
        hit: hit_for(5),
    };
    assert_eq!(facts, [shown(duel.player), shown(observer), result]);
    assert_eq!(duel.world.last_swing(duel.player), Some(Duration::from_millis(700)));
}

#[test]
fn a_hidden_caster_can_damage_a_monster_without_showing_the_cast_to_an_observer() {
    let mut duel = Duel::beside();
    let observer = enter(&mut duel.world, "Onlooker", cell(100, 99));
    duel.world.set_hidden(duel.player, true, &mut Vec::new());
    let mut facts = Vec::new();
    let mut dice = Scripted::new([(42, 3), (1, 0), (6, 5), (26, 1)]);

    let outcome = duel
        .cast_paced((ENERGY_BALL, 700), &mut Verdict(Pace::OnTime), &mut dice, &mut facts)
        .expect("hidden caster can still cast");

    assert_eq!(outcome.attack.hit, hit_for(5));
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::SkillCast { to, .. } if *to == observer))
    );
}

#[test]
fn a_missed_skill_is_still_shown_as_successful() {
    let mut duel = Duel::beside();

    let shown = echo_of(&mut duel, ENERGY_BALL, Scripted::new([(42, 2)]));

    assert_eq!(shown, ("energy_ball".to_owned(), true));
}

#[test]
fn a_skill_reaches_as_far_as_its_range() {
    let mut duel = Duel::at(cell(106, 100), &[]);
    assert!(duel.cast(ENERGY_BALL, &mut magic_hit(6, 0)).is_ok());
}

#[test]
fn a_target_past_the_range_is_refused() {
    let mut duel = Duel::at(cell(107, 100), &[]);
    assert_eq!(
        duel.refused(ENERGY_BALL, Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::OutOfRange)
    );
}

#[test]
fn a_skill_the_player_does_not_hold_is_refused() {
    let mut duel = Duel::beside();
    assert_eq!(duel.refused(METEORITE, Pace::OnTime), CastRefusal::UnknownSkill);
}

#[test]
fn an_area_skill_cannot_be_cast_on_one_target() {
    let mut duel = Duel::beside();
    assert_eq!(duel.refused(TWISTING_SLASH, Pace::OnTime), CastRefusal::NotTargeted);
}

#[test]
fn a_bow_skill_is_never_struck_with_the_hands() {
    let mut duel = Duel::beside();
    assert_eq!(
        duel.refused(BOW_SHOT, Pace::OnTime),
        CastRefusal::NoAmmunition(NoAmmunition)
    );
}

#[test]
fn a_support_skill_cannot_be_cast_on_a_monster() {
    let mut duel = Duel::beside();
    assert_eq!(duel.refused(HEAL, Pace::OnTime), CastRefusal::NotTargeted);
}

#[test]
fn an_accepted_cast_ends_the_shield_defense() {
    let mut duel = Duel::beside();
    guard(&mut duel);

    duel.cast(ENERGY_BALL, &mut magic_hit(6, 0)).expect("cast");

    assert_eq!(taken_of_ten(&duel), 10);
}

#[test]
fn an_announced_area_skill_ends_the_shield_defense() {
    let mut duel = Duel::beside();
    guard(&mut duel);
    let skills = catalog();
    let caster = Caster {
        attacker: &duel.attacker,
        wizardry: duel.wizardry,
        energy: duel.energy,
        vitals: duel.vitals,
        book: &duel.book,
        skills: &skills,
        limits: AREA_LIMITS,
        shot: Ok(None),
    };
    let key = skill_key(TWISTING_SLASH);
    let cast = AreaCast {
        player: duel.player,
        skill: &key,
        cell: cell(100, 100),
        heading: 0,
        now: Duration::ZERO,
    };
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut Scripted::new([(42, 2)]),
        pace: &mut Verdict(Pace::OnTime),
    };

    duel.world
        .cast_area(cast, &caster, judges, &mut Vec::new())
        .expect("announced");

    assert_eq!(taken_of_ten(&duel), 10);
}

#[test]
fn a_refused_cast_keeps_the_shield_defense() {
    let mut duel = Duel::beside();
    guard(&mut duel);

    duel.refused(TWISTING_SLASH, Pace::OnTime);

    assert_eq!(taken_of_ten(&duel), 5);
}

#[test]
fn a_cast_without_mana_spends_the_attack_turn_and_nothing_else() {
    let mut duel = Duel::beside();
    duel.vitals = Vitals::new(60, 2, 20);
    let mut turns = Turns(1);
    let mut facts = Vec::new();

    let refused = duel.cast_paced((FIRE_BALL, 700), &mut turns, &mut Scripted::new([]), &mut facts);
    let next = duel.cast_paced((ENERGY_BALL, 700), &mut turns, &mut Scripted::new([]), &mut facts);

    assert_eq!(refused, Err(CastRefusal::Shortage(Shortage::Mana)));
    assert_eq!(next, Err(CastRefusal::Attack(AttackRefusal::TooFast)));
    assert_eq!(duel.world.last_swing(duel.player), Some(Duration::from_millis(700)));
    assert!(facts.is_empty(), "nothing is shown: {facts:?}");
}

#[test]
fn a_skill_without_enough_ag_is_refused() {
    let mut duel = Duel::beside();
    duel.vitals = Vitals::new(60, 60, 11);

    let refused = duel.cast(DEATH_STAB, &mut Scripted::new([]));

    assert_eq!(refused, Err(CastRefusal::Shortage(Shortage::Ag)));
}

#[test]
fn a_cast_under_observation_reports_that_it_came_too_soon() {
    let mut duel = Duel::beside();
    let mut dice = Scripted::new([(42, 2)]);

    let outcome = duel
        .cast_paced((ENERGY_BALL, 0), &mut Verdict(Pace::Excess), &mut dice, &mut Vec::new())
        .expect("cast");

    assert_eq!(outcome.attack.pace, Pace::Excess);
}

#[test]
fn a_skill_of_another_class_is_refused() {
    let mut duel = Duel::beside();
    assert_eq!(duel.refused(DEFENSE, Pace::OnTime), CastRefusal::WrongClass);
}

#[test]
fn a_skill_of_the_evolved_class_is_refused_before_evolving() {
    let mut duel = Duel::beside();
    assert_eq!(duel.refused(RAGEFUL_BLOW, Pace::OnTime), CastRefusal::WrongClass);
}

#[test]
fn a_dead_monster_wins_over_an_unknown_skill() {
    let mut duel = Duel::beside();
    duel.attacker.zen_bonus_percent = 40;
    let facts = kill(&mut duel);
    let kept = |fact: &Fact| matches!(fact, Fact::MonsterKilled(kill) if kill.finisher.zen_bonus_percent == 40);
    assert!(facts.iter().any(kept), "{facts:?}");
    assert_eq!(
        duel.refused(METEORITE, Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::TargetDead)
    );
}

#[test]
fn damage_that_cannot_be_rolled_is_refused_before_the_attack_turn() {
    let mut duel = Duel::beside();
    duel.attacker.damage.left = DamageRange { min: 5, max: 4 };

    let refusal = duel.refused(ENERGY_BALL, Pace::OnTime);

    assert!(
        matches!(refusal, CastRefusal::Attack(AttackRefusal::InvalidDamage(_))),
        "{refusal:?}"
    );
}

#[test]
fn the_physical_bonus_does_not_count_against_the_room_of_a_magic_blow() {
    let mut duel = Duel::beside();
    duel.attacker.damage.bonus = 700_000_000;
    duel.wizardry = Some(Wizardry {
        damage: DamageRange {
            min: 3_600_000_000,
            max: 3_600_000_000,
        },
        rise: 0,
        bonus: 10,
    });
    let mut dice = Scripted::new([(42, 3), (1, 0), (2, 0), (26, 1)]);

    let outcome = duel.cast(ENERGY_BALL, &mut dice).expect("cast");

    // 3,600,000,003 minus the defense of six, plus the magic bonus alone.
    assert_eq!(outcome.attack.hit, hit_for(3_600_000_007));
}

#[test]
fn a_monster_the_caster_does_not_see_cannot_be_cast_on() {
    let mut duel = Duel::beside();
    duel.player = enter(&mut duel.world, "Far", cell(140, 100));
    assert_eq!(
        duel.refused(ENERGY_BALL, Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::OutOfView)
    );
}

#[test]
fn a_cast_never_lands_on_the_next_life() {
    let mut duel = Duel::beside();
    kill(&mut duel);
    let mut facts = Vec::new();
    duel.world
        .advance(Duration::from_secs(12), &mut Scripted::new([]), &mut facts);
    assert_eq!(duel.world.monster_sightings(duel.player).len(), 1, "reborn");

    let refusal = duel.cast(ENERGY_BALL, &mut Scripted::new([]));

    assert_eq!(refusal, Err(CastRefusal::Attack(AttackRefusal::TargetDead)));
}

#[test]
fn a_dead_caster_is_refused() {
    let mut duel = Duel::beside();
    duel.attacker.alive = false;
    assert_eq!(
        duel.refused(ENERGY_BALL, Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::AttackerDead)
    );
}

#[test]
fn nobody_casts_from_a_safe_zone() {
    let mut duel = Duel::at(cell(101, 100), &[cell(100, 100)]);
    assert_eq!(
        duel.refused(ENERGY_BALL, Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::SafeZone)
    );
}

#[test]
fn a_cast_that_comes_too_soon_is_refused() {
    let mut duel = Duel::beside();
    assert_eq!(
        duel.refused(ENERGY_BALL, Pace::Refused),
        CastRefusal::Attack(AttackRefusal::TooFast)
    );
    assert_eq!(duel.world.last_swing(duel.player), None);
}

/// A weapon hand that always leaves 100 damage after the Bull Fighter's defense.
fn swordsman(energy: u16) -> Duel {
    let mut duel = Duel::beside();
    let hand = DamageRange { min: 106, max: 106 };
    duel.attacker.damage.left = hand;
    duel.attacker.damage.right = hand;
    duel.energy = energy;
    duel
}

/// Accuracy, both hands and the reaction of the monster.
fn weapon_hit() -> Scripted {
    Scripted::new([(42, 3), (1, 0), (1, 0), (26, 1)])
}

#[test]
fn a_weapon_skill_scales_the_damage_after_defense() {
    // 230 + 50 / 10 = 235 percent.
    let outcome = swordsman(50).cast(DEATH_STAB, &mut weapon_hit()).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(235));
    assert_eq!(
        (outcome.mana, outcome.ag),
        (Amount::from_units(45), Amount::from_units(8))
    );
}

#[test]
fn a_weapon_skill_also_scales_the_damage_buff() {
    let mut duel = swordsman(50);
    duel.attacker.damage.bonus = 18;

    let outcome = duel.cast(DEATH_STAB, &mut weapon_hit()).expect("cast");

    // (106 - 6 + 18) at 235 percent.
    assert_eq!(outcome.attack.hit, hit_for(277));
}

#[test]
fn a_wizard_with_a_weapon_skill_hits_with_the_hands() {
    let mut duel = swordsman(60);
    assert!(duel.wizardry.is_some());

    let outcome = duel.cast(FALLING_SLASH, &mut weapon_hit()).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(206));
}

#[test]
fn a_magic_gladiator_gains_less_from_energy() {
    let mut duel = swordsman(60);
    let gladiator = enter_as(&mut duel.world, "magic_gladiator", "Gladiator", cell(100, 100));
    duel.target = duel.world.monster_at(gladiator, duel.index).expect("in view");
    duel.player = gladiator;

    let outcome = duel.cast(FALLING_SLASH, &mut weapon_hit()).expect("cast");

    // 200 + 60 / 30 = 202 percent.
    assert_eq!(outcome.attack.hit, hit_for(202));
}

/// Leaves the monster dead with one huge Energy Ball; the clock of the caster stays where it moved.
fn kill(duel: &mut Duel) -> Vec<Fact> {
    let wizardry = duel.wizardry;
    duel.wizardry = Some(Wizardry {
        damage: DamageRange { min: 200, max: 200 },
        rise: 0,
        bonus: 0,
    });
    // From 203 to 204.
    let mut dice = Scripted::new([(42, 3), (1, 0), (2, 0), (26, 1)]);
    let mut facts = Vec::new();
    let pace = &mut Verdict(Pace::OnTime);
    duel.cast_paced((ENERGY_BALL, 0), pace, &mut dice, &mut facts)
        .expect("the killing cast");
    duel.wizardry = wizardry;
    facts
}

/// The skill and the success bit the caster is shown.
fn echo_of(duel: &mut Duel, skill: u8, mut dice: Scripted) -> (String, bool) {
    let mut facts = Vec::new();
    duel.cast_paced((skill, 0), &mut Verdict(Pace::OnTime), &mut dice, &mut facts)
        .expect("cast");
    let shown = facts.iter().find_map(|fact| match *fact {
        Fact::SkillCast {
            ref skill, succeeded, ..
        } => Some((skill.0.clone(), succeeded)),
        _ => None,
    });
    let Some(shown) = shown else {
        panic!("no skill shown: {facts:?}");
    };
    shown
}

#[test]
fn a_miss_reports_the_damage_before_the_skill_as_the_original_does() {
    let mut duel = Duel::beside();
    let mut facts = Vec::new();

    duel.cast_paced(
        (ENERGY_BALL, 0),
        &mut Verdict(Pace::OnTime),
        &mut Scripted::new([(42, 2)]),
        &mut facts,
    )
    .expect("cast");

    assert!(
        matches!(facts.as_slice(), [Fact::AttackResult { .. }, Fact::SkillCast { .. }]),
        "{facts:?}"
    );
}

#[test]
fn the_flat_magic_bonus_is_added_after_the_defense() {
    let mut duel = Duel::beside();
    duel.wizardry = Some(Wizardry { bonus: 10, ..ENERGY_30 });
    let mut dice = Scripted::new([(42, 3), (1, 0), (6, 5), (26, 1)]);

    let outcome = duel.cast(ENERGY_BALL, &mut dice).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(15));
}

/// The Crystal Sword turns one attack in twenty into ice, before the accuracy roll.
fn sword_and_hit(roll: u32) -> Scripted {
    Scripted::new([(20, roll), (42, 3), (1, 0), (1, 0), (26, 1)])
}

#[test]
fn a_crystal_sword_turns_a_weapon_skill_into_an_unscaled_ice_blow() {
    let mut duel = swordsman(60);
    duel.wizardry = None;
    duel.attacker.substitutions.crystal_sword = true;
    let mut facts = Vec::new();

    let outcome = duel
        .cast_paced(
            (FALLING_SLASH, 0),
            &mut Verdict(Pace::OnTime),
            &mut sword_and_hit(0),
            &mut facts,
        )
        .expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(100));
    // The requested skill is the one paid.
    assert_eq!(outcome.mana, Amount::from_units(51));
    assert!(
        matches!(facts.first(), Some(Fact::SkillCast { skill, .. }) if skill.0 == "ice"),
        "{facts:?}"
    );
}

#[test]
fn a_crystal_sword_that_does_not_trigger_leaves_the_skill_as_asked() {
    let mut duel = swordsman(60);
    duel.wizardry = None;
    duel.attacker.substitutions.crystal_sword = true;

    let outcome = duel.cast(FALLING_SLASH, &mut sword_and_hit(1)).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(206));
}

/// A wizard whose poison and ice skills roll from 15 to 25.
fn enchanted(duel: &mut Duel) {
    let range = DamageRange { min: 15, max: 25 };
    duel.attacker.spellcasting = Some(Spellcasting {
        poison: range,
        ice: range,
        bonus: 0,
    });
}

#[test]
fn a_transformation_ring_turns_a_magic_skill_into_poison() {
    let mut duel = Duel::beside();
    enchanted(&mut duel);
    duel.attacker.substitutions.transformation_eight = true;
    let dice = Scripted::new([(42, 3), (1, 0), (11, 10), (26, 1)]);

    let shown = echo_of(&mut duel, ENERGY_BALL, dice);

    assert_eq!(shown, ("poison".to_owned(), true));
}

#[test]
fn a_crystal_sword_takes_over_from_the_ring() {
    let mut duel = Duel::beside();
    enchanted(&mut duel);
    duel.attacker.substitutions = Substitutions {
        transformation_eight: true,
        crystal_sword: true,
    };
    let dice = Scripted::new([(20, 0), (42, 3), (1, 0), (11, 10), (26, 1)]);

    let shown = echo_of(&mut duel, ENERGY_BALL, dice);

    assert_eq!(shown, ("ice".to_owned(), true));
}

#[test]
fn a_resisted_replacement_is_shown_as_unsuccessful() {
    let kind = MonsterKind {
        resistances: [3, 0, 0, 0],
        ..bull_fighter()
    };
    let mut duel = Duel::against(kind, cell(101, 100), &[]);
    duel.attacker.substitutions.crystal_sword = true;
    enchanted(&mut duel);
    // The ice resistance of three stops it on any roll of four but zero.
    let dice = Scripted::new([(20, 0), (4, 1), (42, 2)]);

    let shown = echo_of(&mut duel, ENERGY_BALL, dice);

    assert_eq!(shown, ("ice".to_owned(), false));
}

#[test]
fn a_monster_can_be_frozen_again_while_ice_does_not_last() {
    let mut duel = Duel::beside();
    enchanted(&mut duel);
    duel.attacker.substitutions.crystal_sword = true;
    let dice = || Scripted::new([(20, 0), (42, 2)]);

    let first = echo_of(&mut duel, ENERGY_BALL, dice());
    let second = echo_of(&mut duel, ENERGY_BALL, dice());

    assert_eq!((first, second), (("ice".to_owned(), true), ("ice".to_owned(), true)));
}

/// A worn-out blade with the skill option, which gives Falling Slash.
fn worn_out_blade() -> (ItemDefinition, ItemInstance) {
    let key = ItemKey("blade".to_owned());
    let definition = ItemDefinition {
        key: key.clone(),
        client: ClientItem {
            group: 0,
            number: 5,
            level: None,
        },
        size: [1, 3],
        durability: 20,
        base_level: 20,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 13,
        upgrade_profile: None,
        options: BTreeSet::from([OptionKind::Skill]),
        resistance: [0; 4],
        skill: Some(ItemSkill::Grants(skill_key(FALLING_SLASH))),
    };
    let instance = ItemInstance {
        definition: key,
        level: 0,
        durability: 0,
        options: BTreeMap::from([(OptionKind::Skill, 1)]),
    };
    (definition, instance)
}

#[test]
fn a_skill_given_by_a_worn_out_weapon_is_still_cast_and_paid() {
    let (definition, instance) = worn_out_blade();
    let worn = [Some(EquipmentItem {
        definition: &definition,
        instance: &instance,
    })];
    let mut duel = swordsman(60);
    duel.wizardry = None;
    duel.book = SkillBook::new(20, BTreeSet::from([skill_key(FALLING_SLASH)]));
    duel.book.equip(&worn_skills(&worn));

    let outcome = duel.cast(FALLING_SLASH, &mut weapon_hit()).expect("cast");

    assert_eq!(outcome.mana, Amount::from_units(51));
}

struct KnightOpponent;

impl game::Combatants for KnightOpponent {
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

fn wizard_duel(targets: game::AutomaticAreaTargets) -> (Duel, game::Target) {
    let mut duel = Duel::at(cell(112, 100), &[]);
    duel.attacker.level = 6;
    duel.attacker.attack_rating = 61;
    duel.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: targets,
    }));
    let opponent = Arrival {
        name: "Opponent".into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: cell(101, 100),
        facing: Direction::North,
    };
    duel.world
        .enter_indexed(opponent, 4800, &mut Vec::new())
        .expect("opponent enters");
    let target = duel.world.target_at(duel.player, 4800).expect("visible opponent");
    (duel, target)
}

#[test]
fn energy_ball_hits_a_player_with_the_same_magic_formula() {
    let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
    let skill = skill_key(ENERGY_BALL);
    let caster = Caster {
        attacker: &duel.attacker,
        wizardry: duel.wizardry,
        energy: duel.energy,
        vitals: duel.vitals,
        book: &duel.book,
        skills: &catalog(),
        limits: AREA_LIMITS,
        shot: Ok(None),
    };
    for (point, damage) in [(0, 3), (5, 8)] {
        let request = Cast {
            player: duel.player,
            skill: &skill,
            target,
            now: Duration::ZERO,
        };
        let mut dice = Scripted::new([(61, 3), (1, 0), (6, point)]);
        let mut facts = Vec::new();
        let judges = AttackJudges {
            dice: &mut dice,
            pace: &mut Verdict(Pace::OnTime),
            combatants: &KnightOpponent,
        };
        let result = duel.world.cast(request, &caster, judges, &mut facts).unwrap();
        assert_eq!(result.attack.hit, hit_for(damage));
        assert_eq!(result.mana, Amount::from_units(59));
        assert!(
            facts
                .iter()
                .any(|fact| matches!(fact, Fact::PlayerBlow { index: 4800, hit, .. } if *hit == hit_for(damage)))
        );
    }
}

#[test]
fn a_refused_bow_skill_never_waits_for_an_arrow() {
    let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
    duel.world.set_versus_rules(None);
    let skill = skill_key(BOW_SHOT);
    let caster = Caster {
        attacker: &duel.attacker,
        wizardry: duel.wizardry,
        energy: duel.energy,
        vitals: duel.vitals,
        book: &duel.book,
        skills: &catalog(),
        limits: AREA_LIMITS,
        shot: Ok(Some(Shot { slot: 0, remaining: 3 })),
    };
    let request = Cast {
        player: duel.player,
        skill: &skill,
        target,
        now: Duration::ZERO,
    };
    let mut pace = Verdict(Pace::OnTime);
    let mut dice = Scripted::new([]);
    let mut facts = Vec::new();
    let judges = AttackJudges {
        dice: &mut dice,
        pace: &mut pace,
        combatants: &KnightOpponent,
    };

    assert_eq!(
        duel.world.hold_cast(request, &caster, judges, &mut facts),
        Err(CastRefusal::Attack(AttackRefusal::PvpDisabled))
    );
    let released = duel
        .world
        .release(
            duel.player,
            (duel.vitals, Duration::ZERO, game::WeaponReach::Bow),
            (&mut dice, &KnightOpponent),
            &mut facts,
        )
        .unwrap();
    assert!(released.is_none());
}

#[test]
fn a_player_list_refuses_batch_resolution_before_rolling() {
    let mut dice = Scripted::new([(61, 3), (1, 0), (54, 0), (61, 3), (1, 0), (54, 53)]);
    let (result, _) = with_evil_spirit_list(2, |world, list, caster, facts| {
        world.area_hits(list, caster, (&mut dice, &KnightOpponent), facts)
    });

    assert_eq!(result, Err(AttackRefusal::PlayerAreaNeedsSettlement));
    assert_eq!(dice.0.len(), 6);
}

#[test]
fn a_listed_area_skill_uses_the_player_target_and_charges_only_the_announcement() {
    let (hits, _) = evil_spirit_list(120, 1, &mut Scripted::new([(61, 3), (1, 0), (54, 0)]));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].attack.hit, hit_for(66));
    let (hits, _) = evil_spirit_list(120, 1, &mut Scripted::new([(61, 3), (1, 0), (54, 53)]));
    assert_eq!(hits[0].attack.hit, hit_for(119));
}

#[test]
fn repeated_area_entries_each_hit_the_same_surviving_player() {
    let mut dice = Scripted::new([(61, 3), (1, 0), (54, 0), (61, 3), (1, 0), (54, 53)]);
    let (hits, _) = evil_spirit_list(200, 2, &mut dice);
    assert_eq!(
        hits.iter().map(|blow| blow.attack.hit).collect::<Vec<_>>(),
        [hit_for(66), hit_for(119)]
    );
}

#[test]
fn a_lethal_list_entry_leaves_no_second_blow_or_wear_against_that_life() {
    let (hits, facts) = evil_spirit_list(66, 2, &mut Scripted::new([(61, 3), (1, 0), (54, 0)]));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].attack.hit, hit_for(66));
    assert!(hits[0].attack.base_damaged);
    assert_eq!(
        facts
            .iter()
            .filter(|fact| matches!(fact, Fact::PlayerBlow { .. }))
            .count(),
        1
    );
}

fn evil_spirit_list(life: u32, entries: usize, dice: &mut Scripted) -> (Vec<game::AreaBlow>, Vec<Fact>) {
    with_evil_spirit_list(entries, |world, list, caster, facts| {
        let mut area = world
            .begin_area_hits(list, caster)
            .expect("the list belongs to the announced Evil Spirit")
            .expect("the list was accepted");
        let mut vitals = Vitals::new(life, 0, 0);
        let mut hits = Vec::new();
        while let Some(blow) = world
            .next_area_hit(&mut area, (dice, &KnightOpponent), facts)
            .expect("a valid hit")
        {
            hits.push(blow);
            if let Some(Fact::PlayerBlow {
                target,
                hit: Hit::Damaged { amount, .. },
                ..
            }) = facts.last()
                && vitals.take_damage(*amount)
            {
                world.set_fallen(target.player, true);
            }
        }
        hits
    })
}

fn with_evil_spirit_list<Output>(
    entries: usize,
    resolve: impl FnOnce(&mut World, game::AreaList<'_>, &Caster<'_>, &mut Vec<Fact>) -> Output,
) -> (Output, Vec<Fact>) {
    let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
    let spell = kind("evil_spirit", 9, 45, [90, 0], SkillTarget::Listed { radius: 8 });
    let skill = spell.key.clone();
    let mut skills = SkillCatalog::default();
    skills.insert(spell).expect("the fixture has one skill");
    let mut book = SkillBook::new(20, BTreeSet::from([skill.clone()]));
    assert_eq!(
        book.restore(SkillPlace {
            position: 0,
            skill: skill.clone(),
            level: 0
        }),
        Restored::Listed
    );
    let caster = Caster {
        attacker: &duel.attacker,
        wizardry: Some(Wizardry {
            damage: DamageRange { min: 24, max: 55 },
            ..ENERGY_30
        }),
        energy: 220,
        vitals: Vitals::new(60, 100, 20),
        book: &book,
        skills: &skills,
        limits: AREA_LIMITS,
        shot: Ok(None),
    };
    let cast = AreaCast {
        player: duel.player,
        skill: &skill,
        cell: cell(100, 100),
        heading: 0,
        now: Duration::ZERO,
    };
    let mut facts = Vec::new();
    let mut empty = Scripted::new([]);
    let judges = AttackJudges {
        dice: &mut empty,
        pace: &mut Verdict(Pace::OnTime),
        combatants: &KnightOpponent,
    };
    let announcement = duel
        .world
        .cast_area(cast, &caster, judges, &mut facts)
        .expect("the caster can afford Evil Spirit");
    assert_eq!(announcement.mana, Amount::from_units(10));
    assert!(announcement.blows.is_empty());

    let list = game::AreaList {
        player: duel.player,
        skill: &skill,
        targets: &vec![Some(target); entries],
        now: Duration::from_millis(10),
    };
    let result = resolve(&mut duel.world, list, &caster, &mut facts);
    (result, facts)
}

#[test]
fn automatic_areas_select_players_only_when_the_policy_includes_them() {
    use game::AutomaticAreaTargets::{MonstersAndPlayers, MonstersOnly};

    let spell = kind("around", 9, 3, [1, 0], SkillTarget::Around { radius: 2 });
    let skill = spell.key.clone();
    let mut skills = SkillCatalog::default();
    skills.insert(spell).unwrap();
    let mut book = SkillBook::new(20, BTreeSet::from([skill.clone()]));
    assert_eq!(
        book.restore(SkillPlace {
            position: 0,
            skill: skill.clone(),
            level: 0
        }),
        Restored::Listed
    );

    for (policy, rolls) in [
        (MonstersOnly, Vec::new()),
        (MonstersAndPlayers, vec![(61, 3), (1, 0), (6, 0)]),
    ] {
        let (mut duel, _) = wizard_duel(policy);
        let caster = Caster {
            attacker: &duel.attacker,
            wizardry: duel.wizardry,
            energy: duel.energy,
            vitals: duel.vitals,
            book: &book,
            skills: &skills,
            limits: AREA_LIMITS,
            shot: Ok(None),
        };
        let cast = AreaCast {
            player: duel.player,
            skill: &skill,
            cell: cell(100, 100),
            heading: 0,
            now: Duration::ZERO,
        };
        let mut dice = Scripted::new(rolls);
        let judges = AttackJudges {
            dice: &mut dice,
            pace: &mut Verdict(Pace::OnTime),
            combatants: &KnightOpponent,
        };
        let outcome = duel.world.cast_area(cast, &caster, judges, &mut Vec::new()).unwrap();

        let indexes: Vec<_> = outcome.blows.iter().map(|blow| blow.index).collect();
        let expected: &[u16] = if policy == MonstersOnly { &[] } else { &[4800] };
        assert_eq!(indexes, expected);
    }
}

struct PartyMate;

impl game::Combatants for PartyMate {
    fn defense(&self, player: PlayerId) -> Option<game::PlayerDefense> {
        game::Combatants::defense(&KnightOpponent, player)
    }

    fn same_party(&self, _: PlayerId, _: PlayerId) -> bool {
        true
    }
}

#[test]
fn a_held_bow_skill_lands_after_the_target_joins_the_party() {
    let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
    let skills = catalog();
    let caster = bow_caster(&duel.attacker, &duel.book, &skills);
    let skill = skill_key(BOW_SHOT);
    let cast = Cast {
        player: duel.player,
        skill: &skill,
        target,
        now: Duration::ZERO,
    };
    let mut facts = Vec::new();
    let mut dice = Scripted::new([(61, 3), (4, 0), (4, 0)]);
    let judges = AttackJudges {
        dice: &mut dice,
        pace: &mut Verdict(Pace::OnTime),
        combatants: &KnightOpponent,
    };
    assert_eq!(duel.world.hold_cast(cast, &caster, judges, &mut facts), Ok(None));

    let released = duel.world.release(
        duel.player,
        (duel.vitals, Duration::ZERO, game::WeaponReach::Bow),
        (&mut dice, &PartyMate),
        &mut facts,
    );
    let shot = released
        .expect("an admitted shot keeps its eligibility")
        .expect("one held shot");
    assert_eq!(shot.blows[0].attack.hit, hit_for(1));
    assert_eq!(shot.mana, Amount::from_units(55));
}

#[test]
fn a_held_basic_shot_lands_after_the_target_joins_the_party() {
    let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
    let order = game::AttackOrder {
        player: duel.player,
        target,
        action: 0x78,
        facing: Direction::East,
        now: Duration::ZERO,
    };
    let mut dice = Scripted::new([(61, 3), (4, 0), (4, 0)]);
    let mut facts = Vec::new();
    let judges = AttackJudges {
        dice: &mut dice,
        pace: &mut Verdict(Pace::OnTime),
        combatants: &KnightOpponent,
    };
    assert_eq!(
        duel.world
            .hold_swing(order, (&duel.attacker, game::WeaponReach::Bow), judges, &mut facts),
        Ok(())
    );

    let released = duel.world.release(
        duel.player,
        (duel.vitals, Duration::ZERO, game::WeaponReach::Bow),
        (&mut dice, &PartyMate),
        &mut facts,
    );
    let shot = released
        .expect("an admitted shot keeps its eligibility")
        .expect("one held shot");
    assert_eq!(shot.blows[0].attack.hit, hit_for(1));
}

fn bow_caster<'a>(attacker: &'a Attacker, book: &'a SkillBook, skills: &'a SkillCatalog) -> Caster<'a> {
    Caster {
        attacker,
        wizardry: None,
        energy: 30,
        vitals: Vitals::new(60, 60, 20),
        book,
        skills,
        limits: AREA_LIMITS,
        shot: Ok(Some(Shot { slot: 0, remaining: 3 })),
    }
}

#[test]
fn a_pvp_refusal_still_shows_the_targeted_skill_without_charging() {
    for refusal in [
        AttackRefusal::PvpDisabled,
        AttackRefusal::LevelTooLow,
        AttackRefusal::SameParty,
    ] {
        let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
        let opponents: &dyn game::Combatants = match refusal {
            AttackRefusal::PvpDisabled => {
                duel.world.set_versus_rules(None);
                &KnightOpponent
            }
            AttackRefusal::LevelTooLow => {
                duel.attacker.level = 5;
                &KnightOpponent
            }
            _ => &PartyMate,
        };
        let game::Target::Player(opponent) = target else {
            panic!("player target");
        };
        check_costly_targeted_refusal(&mut duel, target, opponents, refusal);
        let skills = catalog();
        let caster = bow_caster(&duel.attacker, &duel.book, &skills);
        let skill = skill_key(BOW_SHOT);
        let cast = Cast {
            player: duel.player,
            skill: &skill,
            target,
            now: Duration::ZERO,
        };
        let mut facts = Vec::new();
        let mut dice = Scripted::new([]);
        let judges = AttackJudges {
            dice: &mut dice,
            pace: &mut Verdict(Pace::OnTime),
            combatants: opponents,
        };
        assert_eq!(
            duel.world.hold_cast(cast, &caster, judges, &mut facts),
            Err(refusal.into())
        );
        assert!(facts.iter().any(|fact| matches!(fact, Fact::SkillCast { to, target: CastTarget::Player(player), succeeded: false, .. } if *to == opponent.player && *player == opponent.player)));
        assert!(facts.iter().all(|fact| matches!(fact, Fact::SkillCast { .. })));
        assert_eq!(
            duel.world.release(
                duel.player,
                (duel.vitals, Duration::ZERO, game::WeaponReach::Bow),
                (&mut dice, opponents),
                &mut facts
            ),
            Ok(None)
        );
    }
}

fn check_costly_targeted_refusal(
    duel: &mut Duel,
    target: game::Target,
    opponents: &dyn game::Combatants,
    refusal: AttackRefusal,
) {
    let skills = catalog();
    let caster = Caster {
        shot: Ok(None),
        ..bow_caster(&duel.attacker, &duel.book, &skills)
    };
    let skill = skill_key(DEATH_STAB);
    let cast = Cast {
        player: duel.player,
        skill: &skill,
        target,
        now: Duration::ZERO,
    };
    let mut facts = Vec::new();
    let judges = AttackJudges {
        dice: &mut Scripted::new([]),
        pace: &mut Verdict(Pace::OnTime),
        combatants: opponents,
    };

    // Without a successful direct cast the host receives no new mana or AG balance.
    assert_eq!(duel.world.cast(cast, &caster, judges, &mut facts), Err(refusal.into()));
    assert!(!facts.is_empty());
    assert!(
        facts
            .iter()
            .all(|fact| matches!(fact, Fact::SkillCast { succeeded: false, .. }))
    );
}

mod hit_rules;

#[test]
fn a_limiting_policy_hides_a_targeted_skill_refused_by_pvp_without_spending_credit() {
    struct Limiting;

    impl SwingPace for Limiting {
        fn shows_refused(&self) -> bool {
            false
        }

        fn admit(&mut self, _player: PlayerId, _now: Duration) -> Pace {
            panic!("a forbidden target cannot spend an attack credit");
        }
    }

    let (mut duel, target) = wizard_duel(game::AutomaticAreaTargets::MonstersOnly);
    duel.world.set_versus_rules(None);
    let skills = catalog();
    let caster = bow_caster(&duel.attacker, &duel.book, &skills);
    let skill = skill_key(BOW_SHOT);
    let cast = Cast {
        player: duel.player,
        skill: &skill,
        target,
        now: Duration::ZERO,
    };
    let judges = AttackJudges {
        dice: &mut Scripted::new([]),
        pace: &mut Limiting,
        combatants: &KnightOpponent,
    };
    let mut facts = Vec::new();

    assert_eq!(
        duel.world.hold_cast(cast, &caster, judges, &mut facts),
        Err(AttackRefusal::PvpDisabled.into())
    );
    assert!(facts.is_empty());
    assert_eq!(duel.world.last_swing(duel.player), None);
}
