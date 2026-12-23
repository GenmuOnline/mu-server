//! Skills cast on a monster, as the player and the observers see them.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::items::ClassRequirement;
use game::recovery::{Shortage, Vitals};
use game::skills::{SkillBook, SkillCatalog, SkillEffect, SkillKind, SkillPlace, WeaponScaling};
use game::{
    Arrival, AttackJudges, AttackRefusal, Attacker, Attribute, Cast, CastOutcome, CastRefusal, Caster, Cell, ClassKey,
    CountedHands, DamageRange, Dice, Direction, Fact, Hit, MapNumber, MapRules, MonsterKind, MonsterTarget, Pace,
    PhysicalDamage, PlayerId, ShareMode, Spawn, SpawnFacing, Substitutions, SwingPace, Terrain, Wizardry, World,
};

const MAP: MapNumber = MapNumber(0);
const SAFE: u8 = 0x01;
const FIRE_BALL: u8 = 4;
const TWISTING_SLASH: u8 = 41;
const ENERGY_BALL: u8 = 17;
const METEORITE: u8 = 2;
const FALLING_SLASH: u8 = 19;
const DEATH_STAB: u8 = 43;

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

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn kind(key: &str, number: u8, damage: u16, [mana, ag]: [u16; 2], effect: SkillEffect) -> SkillKind {
    SkillKind {
        key: key.to_owned(),
        number,
        required_level: 1,
        damage,
        mana,
        ag,
        range: 6,
        classes: vec![ClassRequirement {
            key: ClassKey("dark_wizard".to_owned()),
            promoted: false,
        }],
        effect,
        weapon_scaling: None,
    }
}

fn weapon_skill(key: &str, number: u8, percent: u16, [energy, gladiator]: [u16; 2]) -> SkillKind {
    let divisor = |value| NonZeroU16::new(value).expect("divisor");
    SkillKind {
        weapon_scaling: Some(WeaponScaling {
            percent,
            energy_divisor: divisor(energy),
            magic_gladiator_energy_divisor: divisor(gladiator),
        }),
        ..kind(key, number, 0, [0, 0], SkillEffect::Targeted)
    }
}

fn catalog() -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    for skill in [
        kind("energy_ball", ENERGY_BALL, 3, [1, 0], SkillEffect::Targeted),
        kind("fire_ball", FIRE_BALL, 8, [3, 0], SkillEffect::Targeted),
        kind("meteorite", METEORITE, 21, [12, 0], SkillEffect::Targeted),
        kind("twisting_slash", TWISTING_SLASH, 0, [10, 10], SkillEffect::Area),
        weapon_skill("falling_slash", FALLING_SLASH, 200, [10, 30]),
        weapon_skill("death_stab", DEATH_STAB, 230, [10, 10]),
    ] {
        catalog.insert(skill).expect("distinct skills");
    }
    catalog
}

/// Knows every skill of the catalog except Meteorite.
fn book() -> SkillBook {
    let mut book = SkillBook::new(20);
    for (position, number) in [
        (0, ENERGY_BALL),
        (1, FIRE_BALL),
        (2, TWISTING_SLASH),
        (3, FALLING_SLASH),
        (4, DEATH_STAB),
    ] {
        let place = SkillPlace {
            position,
            number,
            level: 0,
        };
        assert!(book.restore(place, true));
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
    }
}

/// Energy 30: from 3 to 7 before the skill.
const ENERGY_30: Wizardry = Wizardry {
    damage: DamageRange { min: 3, max: 7 },
    rise: 0,
};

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
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("dark_wizard".into()),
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
    magic_gladiator: bool,
    vitals: Vitals,
}

impl Duel {
    /// A wizard at (100, 100) and a Bull Fighter at `monster`.
    fn at(monster: Cell, safe: &[Cell]) -> Self {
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
        let mut world = World::new(BTreeMap::from([(MAP, rules)]));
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
        let omitted = world.set_monsters(&[bull_fighter()], &[spawn], &mut Scripted::new([]));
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
            magic_gladiator: false,
            vitals: Vitals::new(60, 60, 20),
        }
    }

    fn beside() -> Self {
        Self::at(cell(101, 100), &[])
    }

    fn cast_paced(
        &mut self,
        skill: u8,
        (millis, pace): (u64, Pace),
        dice: &mut Scripted,
        facts: &mut Vec<Fact>,
    ) -> Result<CastOutcome, CastRefusal> {
        let (book, skills) = (book(), catalog());
        let caster = Caster {
            attacker: &self.attacker,
            wizardry: self.wizardry,
            energy: self.energy,
            magic_gladiator: self.magic_gladiator,
            vitals: self.vitals,
            book: &book,
            skills: &skills,
        };
        let cast = Cast {
            player: self.player,
            skill,
            target: self.target,
            now: Duration::from_millis(millis),
        };
        let judges = AttackJudges {
            dice,
            pace: &mut Verdict(pace),
        };
        self.world.cast(cast, &caster, judges, facts)
    }

    fn cast(&mut self, skill: u8, dice: &mut Scripted) -> Result<CastOutcome, CastRefusal> {
        self.cast_paced(skill, (0, Pace::OnTime), dice, &mut Vec::new())
    }

    /// Refused: nothing rolls, nobody sees anything and the clock is not moved.
    fn refused(&mut self, skill: u8, pace: Pace) -> CastRefusal {
        let mut facts = Vec::new();
        let outcome = self.cast_paced(skill, (0, pace), &mut Scripted::new([]), &mut facts);
        assert!(facts.is_empty(), "nothing is shown: {facts:?}");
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
    assert_eq!(outcome.paid, Vitals::new(60, 59, 20));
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
    assert_eq!(outcome.paid, Vitals::new(60, 57, 20));
}

#[test]
fn a_caster_without_a_magic_count_hits_with_the_hands() {
    let mut duel = Duel::beside();
    duel.wizardry = None;
    let mut dice = Scripted::new([(42, 3), (4, 3), (4, 3)]);

    let outcome = duel.cast(ENERGY_BALL, &mut dice).expect("cast");

    assert_eq!(outcome.attack.hit, hit_for(1));
}

#[test]
fn a_miss_still_costs_the_mana() {
    let mut duel = Duel::beside();

    let outcome = duel.cast(ENERGY_BALL, &mut Scripted::new([(42, 2)])).expect("cast");

    assert_eq!(outcome.attack.hit, Hit::Missed);
    assert_eq!(outcome.paid, Vitals::new(60, 59, 20));
}

#[test]
fn the_caster_and_the_observers_see_the_skill_and_the_caster_gets_the_damage() {
    let mut duel = Duel::beside();
    let observer = enter(&mut duel.world, "Onlooker", cell(100, 99));
    let mut facts = Vec::new();
    let mut dice = Scripted::new([(42, 3), (1, 0), (6, 5), (26, 1)]);

    duel.cast_paced(ENERGY_BALL, (700, Pace::OnTime), &mut dice, &mut facts)
        .expect("cast");

    let shown = |to| Fact::SkillCast {
        to,
        who: duel.player,
        skill: ENERGY_BALL,
        target: duel.index,
        landed: true,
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
fn a_missed_skill_is_shown_as_not_landed() {
    let mut duel = Duel::beside();
    let mut facts = Vec::new();
    let mut dice = Scripted::new([(42, 2)]);

    duel.cast_paced(ENERGY_BALL, (0, Pace::OnTime), &mut dice, &mut facts)
        .expect("cast");

    let shown = Fact::SkillCast {
        to: duel.player,
        who: duel.player,
        skill: ENERGY_BALL,
        target: duel.index,
        landed: false,
    };
    assert_eq!(facts.first(), Some(&shown));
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
fn a_skill_without_enough_mana_is_refused() {
    let mut duel = Duel::beside();
    duel.vitals = Vitals::new(60, 2, 20);
    assert_eq!(
        duel.refused(FIRE_BALL, Pace::OnTime),
        CastRefusal::Shortage(Shortage::Mana)
    );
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
fn a_dead_monster_is_refused() {
    let mut duel = Duel::beside();
    duel.wizardry = Some(Wizardry {
        damage: DamageRange { min: 200, max: 200 },
        rise: 0,
    });
    // From 203 to 204.
    let mut dice = Scripted::new([(42, 3), (1, 0), (2, 0), (26, 1)]);
    duel.cast(ENERGY_BALL, &mut dice).expect("the killing cast");

    assert_eq!(
        duel.refused(ENERGY_BALL, Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::TargetDead)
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
    duel.magic_gladiator = true;

    let outcome = duel.cast(FALLING_SLASH, &mut weapon_hit()).expect("cast");

    // 200 + 60 / 30 = 202 percent.
    assert_eq!(outcome.attack.hit, hit_for(202));
}
