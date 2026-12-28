//! Area skills: what one announcement spends and which monsters it hurts.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

mod engagement_rules;
mod monster_limits;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::ammunition::{NoAmmunition, Shot};
use game::items::ClassRequirement;
use game::recovery::{Amount, Shortage, Vitals};
use game::skills::{
    AreaLimits, ClientSkill, Quantity, Restored, SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey,
    SkillKind, SkillPlace, SkillRequirements, SkillTarget, Terms,
};
use game::{
    AreaBlow, AreaCast, AreaList, AreaOutcome, Arrival, AttackJudges, AttackRefusal, Attacker, Attribute, Boost, Cast,
    CastRefusal, Caster, Cell, ClassKey, CountedHands, DamageRange, Dice, Direction, Fact, Hit, Location, MapNumber,
    MapRules, MonsterKind, MonsterRules, Pace, Path, PhysicalDamage, PlayerId, Released, ShareMode, Spawn, SpawnFacing,
    Strike, Substitutions, SummonOrder, SummonRules, SwingPace, TeleportOrder, Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const OTHER_MAP: MapNumber = MapNumber(3);
const SAFE: u8 = 0x01;
const ENERGY_BALL: &str = "energy_ball";
const TWISTING_SLASH: &str = "twisting_slash";
const EVIL_SPIRIT: &str = "evil_spirit";
const AQUA_BEAM: &str = "aqua_beam";
const TRIPLE_SHOT: &str = "triple_shot";
const COMETFALL: &str = "cometfall";
const METEORITE: &str = "meteorite";
const ICE_ARROW: &str = "ice_arrow";
const NOVA: &str = "nova";
const HELLFIRE: &str = "hellfire";
const SUMMON: &str = "summon_bull";

/// Every roll at the top of its range, so a hand of 4 to 7 always deals 1 against 6 of defense.
struct Max;

impl Dice for Max {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        sides.get() - 1
    }
}

/// Rolls nothing; a draw is a failure.
struct NoDice(VecDeque<u32>);

impl Dice for NoDice {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        self.0.pop_front().expect("unexpected roll")
    }
}

fn no_dice() -> NoDice {
    NoDice(VecDeque::new())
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

fn key(name: &str) -> SkillKey {
    SkillKey(name.to_owned())
}

fn magic() -> SkillDamage {
    SkillDamage::Magic { base: 0, element: None }
}

fn bow() -> SkillDamage {
    SkillDamage::Bow {
        percent: 100,
        element: None,
    }
}

fn kind(name: &str, number: u8, range: u8, target: SkillTarget) -> SkillKind {
    SkillKind {
        key: key(name),
        client: ClientSkill { number },
        requires: SkillRequirements::default(),
        mana: 10,
        ag: 10,
        range,
        classes: vec![ClassRequirement {
            key: ClassKey("dark_knight".to_owned()),
            promoted: false,
        }],
        target,
        action: SkillAction::Damage(magic()),
    }
}

/// 240 % of the weapon, plus a point for each 10 of energy.
fn rageful_blow() -> SkillKind {
    let percent = Quantity {
        terms: Terms {
            base: Some(240),
            energy_divisor: NonZeroU16::new(10),
            ..Terms::default()
        },
        by_class: Vec::new(),
    };
    SkillKind {
        action: SkillAction::Damage(SkillDamage::Weapon { percent, element: None }),
        ..kind("rageful_blow", 42, 3, SkillTarget::Around { radius: 4 })
    }
}

fn catalog() -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    let skills = [
        kind(ENERGY_BALL, 17, 6, SkillTarget::Enemy),
        kind(METEORITE, 2, 6, SkillTarget::Enemy),
        kind(TWISTING_SLASH, 41, 2, SkillTarget::Around { radius: 4 }),
        rageful_blow(),
        kind(NOVA, 40, 6, SkillTarget::Around { radius: 10 }),
        kind(HELLFIRE, 10, 0, SkillTarget::Listed { radius: 3 }),
        kind(EVIL_SPIRIT, 9, 6, SkillTarget::Listed { radius: 8 }),
        kind(AQUA_BEAM, 12, 6, SkillTarget::Listed { radius: 8 }),
        kind(COMETFALL, 13, 6, SkillTarget::EnemyThenListed { radius: 2 }),
        SkillKind {
            ag: 0,
            mana: 5,
            action: SkillAction::Damage(bow()),
            ..kind(TRIPLE_SHOT, 24, 6, SkillTarget::Listed { radius: 8 })
        },
        SkillKind {
            action: SkillAction::Damage(bow()),
            ..kind(ICE_ARROW, 51, 8, SkillTarget::EnemyThenListed { radius: 8 })
        },
    ];
    let summon = SkillKind {
        action: SkillAction::Summon {
            monster: "bull_fighter".into(),
        },
        ..kind(SUMMON, 30, 0, SkillTarget::Caster)
    };
    for skill in skills.into_iter().chain([summon]) {
        catalog.insert(skill).expect("distinct skills");
    }
    catalog
}

/// Knows every skill of the catalog but Meteorite.
fn book() -> SkillBook {
    let held = [
        ENERGY_BALL,
        TWISTING_SLASH,
        "rageful_blow",
        NOVA,
        HELLFIRE,
        EVIL_SPIRIT,
        AQUA_BEAM,
        COMETFALL,
        TRIPLE_SHOT,
        ICE_ARROW,
        SUMMON,
    ]
    .map(key);
    let mut book = SkillBook::new(20, BTreeSet::from(held.clone()));
    for (position, skill) in held.into_iter().enumerate() {
        let place = SkillPlace {
            position: u8::try_from(position).expect("few skills"),
            skill,
            level: 0,
        };
        assert_eq!(book.restore(place), Restored::Listed);
    }
    book
}

fn knight() -> Attacker {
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

fn spawn(at: Cell) -> Spawn {
    Spawn {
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
    }
}

/// Every roll at the bottom of its range, so idle monsters rest.
struct Min;

impl Dice for Min {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

fn monster_rules() -> MonsterRules {
    let millis = Duration::from_millis;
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

struct Field {
    world: World,
    player: PlayerId,
    attacker: Attacker,
    vitals: Vitals,
    limits: AreaLimits,
    energy: u16,
    shot: Result<Option<Shot>, NoAmmunition>,
    /// What the lists told.
    told: Vec<Fact>,
}

impl Field {
    /// A knight at (100, 100) who sees `view` cells, with a Bull Fighter on each cell.
    fn viewing(view: u8, monsters: &[Cell], safe: &[Cell]) -> Self {
        let spawns: Vec<Spawn> = monsters.iter().map(|&at| spawn(at)).collect();
        Self::with_spawns(view, &spawns, safe)
    }

    fn with_spawns(view: u8, spawns: &[Spawn], safe: &[Cell]) -> Self {
        let mut cells = Box::new([0; 65_536]);
        for cell in safe {
            cells[usize::from(cell.y) * 256 + usize::from(cell.x)] = SAFE;
        }
        let rules = |terrain| MapRules {
            terrain: Terrain::new(terrain),
            view_cells: view,
            step: Duration::from_millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        };
        let mut world = World::new(
            BTreeMap::from([(MAP, rules(cells)), (OTHER_MAP, rules(Box::new([0; 65_536])))]),
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let omitted = world.set_monsters(&[bull_fighter()], spawns, &mut Max, monster_limits::monster_limits());
        assert_eq!(omitted, Ok(Vec::new()));
        let arrival = Arrival {
            name: "Caster".into(),
            class: ClassKey("dark_knight".into()),
            map: MAP,
            cell: cell(100, 100),
            facing: Direction::North,
        };
        let player = world.enter(arrival, &mut Vec::new()).expect("player enters");
        Self {
            world,
            player,
            attacker: knight(),
            vitals: Vitals::new(60, 60, 60),
            limits: AreaLimits {
                window: Duration::from_millis(8000),
                lists_per_cast: 5,
                targets_per_list: 5,
            },
            energy: 0,
            shot: Ok(None),
            told: Vec::new(),
        }
    }

    fn with(monsters: &[Cell]) -> Self {
        Self::viewing(15, monsters, &[])
    }

    /// The object number of the monster born on the cell.
    fn index(&self, at: Cell) -> u16 {
        self.world
            .monster_sightings(self.player)
            .iter()
            .find(|sighting| sighting.cell == at)
            .expect("in view")
            .index
    }

    fn cast_at(
        &mut self,
        (skill, millis): (&str, u64),
        at: Cell,
        judges: (&mut dyn Dice, Pace),
        facts: &mut Vec<Fact>,
    ) -> Result<AreaOutcome, CastRefusal> {
        let (book, skills) = (book(), catalog());
        let caster = Caster {
            attacker: &self.attacker,
            wizardry: None,
            energy: self.energy,
            vitals: self.vitals,
            book: &book,
            skills: &skills,
            limits: self.limits,
            shot: self.shot,
        };
        let skill = key(skill);
        let cast = AreaCast {
            player: self.player,
            skill: &skill,
            cell: at,
            heading: 0x43,
            now: Duration::from_millis(millis),
        };
        let mut verdict = Verdict(judges.1);
        let judges = AttackJudges {
            combatants: &(),
            dice: judges.0,
            pace: &mut verdict,
        };
        let outcome = self.world.cast_area(cast, &caster, judges, facts);
        if let Ok(outcome) = &outcome {
            self.vitals.mana = outcome.mana;
            self.vitals.ag = outcome.ag;
        }
        outcome
    }

    /// Calls a Bull Fighter to the knight's side, on monsters that can decide.
    fn summon(&mut self) {
        self.world.set_monster_rules(monster_rules());
        let (book, skills) = (book(), catalog());
        let caster = Caster {
            attacker: &self.attacker,
            wizardry: None,
            energy: self.energy,
            vitals: self.vitals,
            book: &book,
            skills: &skills,
            limits: self.limits,
            shot: self.shot,
        };
        let skill = key(SUMMON);
        let order = SummonOrder {
            player: self.player,
            skill: &skill,
            now: Duration::ZERO,
        };
        self.world
            .summon(order, &caster, &mut Verdict(Pace::OnTime), &mut Vec::new())
            .expect("summoned");
    }

    /// The object numbers the summon orders blows against, in order, over the first seconds.
    fn summon_targets(&mut self) -> Vec<u16> {
        let mut facts = Vec::new();
        for tick in 2..60 {
            self.world
                .advance(Duration::from_millis(tick * 100), &mut Min, &mut facts);
        }
        facts
            .iter()
            .filter_map(|fact| match fact {
                Fact::SummonStrike { target, .. } => self.world.monster_index(*target),
                _ => None,
            })
            .collect()
    }

    fn announce(&mut self, skill: &str, millis: u64) -> Result<AreaOutcome, CastRefusal> {
        self.cast_at(
            (skill, millis),
            cell(100, 100),
            (&mut Max, Pace::OnTime),
            &mut Vec::new(),
        )
    }

    fn list(&mut self, skill: &str, millis: u64, targets: &[u16]) -> Vec<AreaBlow> {
        self.list_with(skill, millis, targets, &mut Max)
    }

    fn list_with(&mut self, skill: &str, millis: u64, targets: &[u16], dice: &mut dyn Dice) -> Vec<AreaBlow> {
        let (book, skills) = (book(), catalog());
        let caster = Caster {
            attacker: &self.attacker,
            wizardry: None,
            energy: self.energy,
            vitals: self.vitals,
            book: &book,
            skills: &skills,
            limits: self.limits,
            shot: self.shot,
        };
        let skill = key(skill);
        let targets: Vec<_> = targets
            .iter()
            .map(|&index| self.world.target_at(self.player, index))
            .collect();
        let list = AreaList {
            player: self.player,
            skill: &skill,
            targets: &targets,
            now: Duration::from_millis(millis),
        };
        self.world
            .area_hits(list, &caster, (dice, &()), &mut self.told)
            .expect("rollable damage")
    }

    /// Refused without spending anything: no dice, nothing shown and the attack clock stays.
    fn refused(&mut self, skill: &str, at: Cell, pace: Pace) -> CastRefusal {
        let mut facts = Vec::new();
        let swung = self.world.last_swing(self.player);
        let outcome = self.cast_at((skill, 0), at, (&mut no_dice(), pace), &mut facts);
        assert!(facts.is_empty(), "nothing is shown: {facts:?}");
        assert_eq!(self.world.last_swing(self.player), swung);
        outcome.expect_err("the cast was accepted")
    }
}

fn hit_indexes(outcome: &[AreaBlow]) -> Vec<u16> {
    outcome.iter().map(|blow| blow.index).collect()
}

fn paid(vitals: Vitals) -> (Amount, Amount) {
    (vitals.mana, vitals.ag)
}

#[test]
fn twisting_slash_hits_without_a_list_and_charges_once() {
    let (first, second) = (cell(101, 100), cell(99, 100));
    let mut field = Field::with(&[first, second]);

    let outcome = field.announce(TWISTING_SLASH, 0).expect("cast");

    assert_eq!(
        hit_indexes(&outcome.blows),
        [field.index(first), field.index(second)],
        "in key order"
    );
    for blow in &outcome.blows {
        assert_eq!(
            blow.attack.hit,
            Hit::Damaged {
                amount: 1,
                critical: false,
                excellent: false,
                ignored_defense: false
            }
        );
    }
    assert_eq!(paid(field.vitals), (Amount::from_units(50), Amount::from_units(50)));
}

#[test]
fn twisting_slash_spares_the_monster_that_enters_view_during_the_cast() {
    let crowd = Spawn {
        count: NonZeroU16::new(76).expect("spawn count"),
        life: Some(NonZeroU32::MIN),
        ..spawn(cell(100, 100))
    };
    let mut field = Field::with_spawns(15, &[crowd], &[]);
    let sightings = |field: &Field| -> Vec<_> {
        field
            .world
            .monster_sightings(field.player)
            .iter()
            .map(|monster| monster.index)
            .collect()
    };
    assert_eq!(sightings(&field), (1..=75).collect::<Vec<_>>());

    field.announce(TWISTING_SLASH, 0).expect("cast");

    assert_eq!(sightings(&field), [76]);
}

#[test]
fn the_radius_is_measured_from_the_announced_cell() {
    let (inside, outside) = (cell(106, 100), cell(106, 101));
    let mut field = Field::with(&[inside, outside]);

    // Centred two cells east of the caster: (106, 100) is 4 cells from there and (106, 101) 4.12.
    let outcome = field
        .cast_at(
            (TWISTING_SLASH, 0),
            cell(102, 100),
            (&mut Max, Pace::OnTime),
            &mut Vec::new(),
        )
        .expect("cast");

    assert_eq!(hit_indexes(&outcome.blows), [field.index(inside)]);
}

#[test]
fn a_dead_or_unseen_monster_is_skipped() {
    let (near, dead, unseen) = (cell(101, 100), cell(102, 100), cell(100, 103));
    // Two cells of view leave (100, 103) off the screen though inside the radius.
    let mut field = Field::viewing(2, &[near, dead, unseen], &[]);
    let index = field.index(dead);
    let target = field.world.monster_at(field.player, index).expect("monster");
    let strike = Strike {
        attacker: field.player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 1000,
    };
    field
        .world
        .strike_monster(target, strike, Duration::ZERO, &mut Vec::new())
        .expect("killed");

    let outcome = field.announce(TWISTING_SLASH, 0).expect("cast");

    assert_eq!(hit_indexes(&outcome.blows), [field.index(near)]);
}

#[test]
fn an_area_with_nobody_in_it_is_still_paid_and_shown() {
    let mut field = Field::with(&[cell(110, 100)]);
    let mut facts = Vec::new();

    let outcome = field
        .cast_at(
            (TWISTING_SLASH, 0),
            cell(100, 100),
            (&mut no_dice(), Pace::OnTime),
            &mut facts,
        )
        .expect("cast");

    assert_eq!(outcome.blows, []);
    assert_eq!(paid(field.vitals), (Amount::from_units(50), Amount::from_units(50)));
    assert_eq!(
        facts,
        [Fact::AreaSkillCast {
            to: field.player,
            who: field.player,
            skill: key(TWISTING_SLASH),
            cell: cell(100, 100),
            heading: 0x43,
        }]
    );
}

#[test]
fn a_fifth_target_is_not_lost() {
    let ring = [
        cell(101, 100),
        cell(99, 100),
        cell(100, 101),
        cell(100, 99),
        cell(101, 101),
    ];
    let mut field = Field::with(&ring);

    let outcome = field.announce(TWISTING_SLASH, 0).expect("cast");

    assert_eq!(outcome.blows.len(), 5);
}

#[test]
fn each_hit_pays_the_wings_from_what_the_previous_one_left() {
    let mut field = Field::with(&[cell(101, 100), cell(99, 100)]);
    field.attacker.damage.boosts = vec![Boost {
        percent: 100,
        life_cost: 1,
        plain_swing_only: false,
    }];

    let outcome = field.announce(TWISTING_SLASH, 0).expect("cast");

    let lives: Vec<f32> = outcome.blows.iter().map(|blow| blow.attack.life_left).collect();
    assert_eq!(lives, [59.0, 58.0]);
}

#[test]
fn a_far_announced_cell_is_refused() {
    let mut field = Field::with(&[cell(101, 100)]);

    let refusal = field.refused(TWISTING_SLASH, cell(130, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::OutOfRange));
}

#[test]
fn twisting_slash_cannot_be_announced_past_its_range() {
    let mut field = Field::with(&[]);

    let refusal = field.refused(TWISTING_SLASH, cell(103, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::OutOfRange));
}

#[test]
fn nova_announced_at_its_range_hits_across_its_radius() {
    // The farthest monster stands 16 cells from the caster.
    let mut field = Field::viewing(20, &[cell(116, 100)], &[]);

    let outcome = field
        .cast_at((NOVA, 0), cell(106, 100), (&mut Max, Pace::OnTime), &mut Vec::new())
        .expect("cast");

    assert_eq!(hit_indexes(&outcome.blows), [field.index(cell(116, 100))]);
}

#[test]
fn nova_cannot_be_announced_past_its_range() {
    let mut field = Field::with(&[]);

    let refusal = field.refused(NOVA, cell(107, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::OutOfRange));
}

#[test]
fn hellfire_announced_on_its_caster_hits_a_listed_target_three_cells_away() {
    let mut field = Field::with(&[cell(103, 100)]);
    let index = field.index(cell(103, 100));
    field.announce(HELLFIRE, 0).expect("cast");

    assert_eq!(hit_indexes(&field.list(HELLFIRE, 100, &[index])), [index]);
}

#[test]
fn hellfire_cannot_be_announced_away_from_its_caster() {
    let mut field = Field::with(&[]);

    let refusal = field.refused(HELLFIRE, cell(101, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::OutOfRange));
}

#[test]
fn an_area_skill_cannot_be_announced_from_a_safe_zone() {
    let mut field = Field::viewing(15, &[cell(101, 100)], &[cell(100, 100)]);

    let refusal = field.refused(TWISTING_SLASH, cell(100, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::SafeZone));
}

#[test]
fn an_unknown_skill_a_single_target_skill_and_a_dead_caster_are_refused_without_cost() {
    let mut field = Field::with(&[cell(101, 100)]);
    assert_eq!(
        field.refused(METEORITE, cell(100, 100), Pace::OnTime),
        CastRefusal::UnknownSkill
    );
    assert_eq!(
        field.refused(ENERGY_BALL, cell(100, 100), Pace::OnTime),
        CastRefusal::NotArea
    );
    field.attacker.alive = false;
    assert_eq!(
        field.refused(TWISTING_SLASH, cell(100, 100), Pace::OnTime),
        CastRefusal::Attack(AttackRefusal::AttackerDead)
    );
}

#[test]
fn cometfall_cannot_be_announced_on_a_cell() {
    let mut field = Field::with(&[cell(101, 100)]);

    let refusal = field.refused(COMETFALL, cell(100, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::NotArea);
}

#[test]
fn a_cast_that_comes_too_soon_spends_nothing() {
    let mut field = Field::with(&[cell(101, 100)]);

    let refusal = field.refused(TWISTING_SLASH, cell(100, 100), Pace::Refused);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::TooFast));
    assert_eq!(paid(field.vitals), (Amount::from_units(60), Amount::from_units(60)));
}

#[test]
fn the_announcement_of_triple_shot_counts_in_the_attack_clock() {
    let mut field = Field::with(&[cell(101, 100)]);
    field.shot = Ok(Some(Shot { slot: 0, remaining: 3 }));

    let refusal = field.refused(TRIPLE_SHOT, cell(100, 100), Pace::Refused);

    assert_eq!(refusal, CastRefusal::Attack(AttackRefusal::TooFast));
}

#[test]
fn a_cast_without_mana_spends_the_attack_turn_and_nothing_else() {
    let mut field = Field::with(&[cell(101, 100)]);
    field.vitals = Vitals::new(60, 9, 60);
    let mut facts = Vec::new();

    let refusal = field.cast_at(
        (TWISTING_SLASH, 500),
        cell(100, 100),
        (&mut no_dice(), Pace::OnTime),
        &mut facts,
    );

    assert_eq!(refusal, Err(CastRefusal::Shortage(Shortage::Mana)));
    assert!(facts.is_empty());
    assert_eq!(field.world.last_swing(field.player), Some(Duration::from_millis(500)));
}

#[test]
fn an_announcement_of_a_listed_skill_charges_and_hits_nobody_until_the_list() {
    let mut field = Field::with(&[cell(101, 100)]);
    let mut facts = Vec::new();

    let outcome = field
        .cast_at(
            (EVIL_SPIRIT, 0),
            cell(100, 100),
            (&mut no_dice(), Pace::OnTime),
            &mut facts,
        )
        .expect("cast");

    assert_eq!(outcome.blows, []);
    assert_eq!(facts.len(), 1);
    assert_eq!(paid(field.vitals), (Amount::from_units(50), Amount::from_units(50)));
}

#[test]
fn a_listed_target_is_hit_each_time_up_to_twenty_five_per_announcement() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    let hits: usize = (0..5).map(|_| field.list(EVIL_SPIRIT, 100, &[index; 5]).len()).sum();

    assert_eq!(hits, 25);
    assert_eq!(paid(field.vitals), (Amount::from_units(50), Amount::from_units(50)));
}

#[test]
fn a_monster_killed_by_a_list_takes_no_more_of_its_entries() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.attacker.damage.left = DamageRange { min: 200, max: 200 };
    field.attacker.zen_bonus_percent = 40;
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    // One blow: accuracy, both hands and the provocation.
    let mut one_blow = NoDice(VecDeque::from([41, 0, 0, 1]));

    let blows = field.list_with(EVIL_SPIRIT, 100, &[index; 5], &mut one_blow);

    assert_eq!(hit_indexes(&blows), [index]);
    let kept = |fact: &Fact| matches!(fact, Fact::MonsterKilled(kill) if kill.finisher.zen_bonus_percent == 40);
    assert!(field.told.iter().any(kept), "{:?}", field.told);
}

#[test]
fn the_sixth_list_is_ignored() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    let hits: Vec<usize> = (0..6).map(|_| field.list(EVIL_SPIRIT, 100, &[index]).len()).collect();

    assert_eq!(hits, [1, 1, 1, 1, 1, 0]);
}

#[test]
fn the_sixth_entry_is_ignored() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    assert_eq!(field.list(EVIL_SPIRIT, 100, &[index; 6]).len(), 5);
}

#[test]
fn an_entry_past_the_limit_is_dropped_even_when_an_earlier_one_hits_nobody() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    let blows = field.list(EVIL_SPIRIT, 100, &[9999, index, index, index, index, index]);

    assert_eq!(blows.len(), 4);
}

#[test]
fn an_empty_list_uses_up_nothing() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    for _ in 0..5 {
        assert_eq!(field.list(EVIL_SPIRIT, 100, &[]), []);
    }

    assert_eq!(field.list(EVIL_SPIRIT, 100, &[index]).len(), 1);
}

#[test]
fn a_list_expires_after_eight_seconds() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 1000).expect("cast");

    assert_eq!(field.list(EVIL_SPIRIT, 9000, &[index]).len(), 1);
    assert_eq!(field.list_with(EVIL_SPIRIT, 9001, &[index], &mut no_dice()), []);
}

#[test]
fn a_list_older_than_its_announcement_is_ignored_and_uses_up_nothing() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    field.announce(EVIL_SPIRIT, 1000).expect("cast");

    assert_eq!(field.list_with(EVIL_SPIRIT, 999, &[index], &mut no_dice()), []);

    let hits: Vec<usize> = (0..6).map(|_| field.list(EVIL_SPIRIT, 1000, &[index]).len()).collect();
    assert_eq!(hits, [1, 1, 1, 1, 1, 0]);
}

#[test]
fn a_list_without_announcement_is_ignored() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));

    assert_eq!(field.list_with(EVIL_SPIRIT, 0, &[index], &mut no_dice()), []);
}

#[test]
fn a_list_for_a_server_chosen_skill_is_ignored() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(TWISTING_SLASH, 0).expect("cast");

    assert_eq!(field.list_with(TWISTING_SLASH, 100, &[index], &mut no_dice()), []);
}

#[test]
fn a_list_for_another_skill_is_ignored() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    assert_eq!(field.list_with(AQUA_BEAM, 100, &[index], &mut no_dice()), []);
    assert_eq!(field.list(EVIL_SPIRIT, 100, &[index]).len(), 1);
}

#[test]
fn a_new_announcement_replaces_the_window() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    let mut hits = 0;
    for _ in 0..2 {
        hits += field.list(EVIL_SPIRIT, 100, &[index]).len();
    }
    field.announce(EVIL_SPIRIT, 200).expect("cast");
    for _ in 0..6 {
        hits += field.list(EVIL_SPIRIT, 300, &[index]).len();
    }

    assert_eq!(hits, 7);
    assert_eq!(paid(field.vitals), (Amount::from_units(40), Amount::from_units(40)));
}

#[test]
fn a_server_chosen_announcement_closes_the_window_of_a_listed_one() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    field.announce(TWISTING_SLASH, 100).expect("cast");

    assert_eq!(field.list_with(EVIL_SPIRIT, 200, &[index], &mut no_dice()), []);
}

#[test]
fn a_listed_target_outside_the_radius_of_the_announced_cell_is_not_hurt() {
    let (inside, outside) = (cell(108, 100), cell(108, 101));
    let mut field = Field::with(&[inside, outside]);
    let listed = [field.index(outside), field.index(inside)];
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    let blows = field.list(EVIL_SPIRIT, 100, &listed);

    assert_eq!(hit_indexes(&blows), [field.index(inside)]);
}

#[test]
fn changing_map_closes_the_window() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    let home = Location {
        map: MAP,
        cell: cell(100, 100),
        facing: Direction::North,
    };
    let away = Location { map: OTHER_MAP, ..home };
    for destination in [away, home] {
        field
            .world
            .relocate(field.player, destination, &mut Vec::new())
            .expect("relocates");
    }

    assert_eq!(field.list_with(EVIL_SPIRIT, 100, &[index], &mut no_dice()), []);
}

#[test]
fn a_teleport_within_the_map_keeps_the_window() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    let order = TeleportOrder {
        to: cell(104, 100),
        reach: 8,
    };
    field
        .world
        .teleport(field.player, order, &mut Vec::new())
        .expect("jumps");

    assert_eq!(field.list(EVIL_SPIRIT, 100, &[index]).len(), 1);
}

/// The damage of Rageful Blow with a hand that tops at 21 against 6 of defense.
fn rageful_blow_damage(energy: u16) -> Vec<Hit> {
    let mut field = Field::with(&[cell(101, 100)]);
    field.attacker.damage.left = DamageRange { min: 20, max: 21 };
    field.energy = energy;
    let outcome = field.announce("rageful_blow", 0).expect("cast");
    outcome.blows.iter().map(|blow| blow.attack.hit).collect()
}

fn plain_hit(amount: u32) -> Hit {
    Hit::Damaged {
        amount,
        critical: false,
        excellent: false,
        ignored_defense: false,
    }
}

#[test]
fn a_weapon_area_skill_scales_what_is_left_after_defense() {
    // 21 less 6, at 240 %.
    assert_eq!(rageful_blow_damage(0), [plain_hit(36)]);
}

#[test]
fn a_weapon_area_skill_grows_with_the_casters_energy() {
    // 21 less 6, at 240 + 200 / 10 = 260 %.
    assert_eq!(rageful_blow_damage(200), [plain_hit(39)]);
}

#[test]
fn dying_closes_the_window() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    field.world.set_fallen(field.player, true);
    field.world.set_fallen(field.player, false);

    assert_eq!(field.list_with(EVIL_SPIRIT, 100, &[index], &mut no_dice()), []);
}

#[test]
fn a_dead_caster_hits_nobody() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    field.attacker.alive = false;

    assert_eq!(field.list_with(EVIL_SPIRIT, 100, &[index], &mut no_dice()), []);
}

#[test]
fn an_announced_skill_needs_arrows_and_spends_one_for_the_whole_cast() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    let last = Shot { slot: 0, remaining: 0 };
    field.shot = Ok(Some(last));

    let outcome = field.announce(TRIPLE_SHOT, 0).expect("cast");

    assert_eq!(outcome.shot, Some(last));
    assert_eq!(field.list(TRIPLE_SHOT, 100, &[index; 3]).len(), 3);
}

#[test]
fn a_list_after_the_bow_is_taken_off_hurts_nobody() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.shot = Ok(Some(Shot { slot: 0, remaining: 3 }));
    field.announce(TRIPLE_SHOT, 0).expect("cast");

    field.shot = Ok(None);

    assert_eq!(field.list_with(TRIPLE_SHOT, 100, &[index], &mut no_dice()), []);
}

#[test]
fn a_list_after_the_last_arrow_still_hits_without_paying_again() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.shot = Ok(Some(Shot { slot: 0, remaining: 0 }));
    field.announce(TRIPLE_SHOT, 0).expect("cast");

    field.shot = Err(NoAmmunition);

    assert_eq!(field.list(TRIPLE_SHOT, 100, &[index]).len(), 1);
    assert_eq!(paid(field.vitals), (Amount::from_units(55), Amount::from_units(60)));
}

#[test]
fn the_first_valid_target_of_a_list_sends_the_idle_summon_after_it() {
    // Both stand beyond the view of the summon; the second is nearer and would be noticed first.
    let (first, second) = (cell(108, 100), cell(94, 100));
    let mut field = Field::with(&[first, second]);
    let (first, second) = (field.index(first), field.index(second));
    field.summon();
    field.shot = Ok(Some(Shot { slot: 0, remaining: 3 }));
    field.announce(TRIPLE_SHOT, 0).expect("cast");

    let blows = field.list(TRIPLE_SHOT, 100, &[u16::MAX, first, second]);

    assert_eq!(hit_indexes(&blows), [first, second]);
    assert_eq!(field.summon_targets().first(), Some(&first));
}

#[test]
fn a_skill_that_shoots_is_refused_without_a_bow() {
    let mut field = Field::with(&[cell(101, 100)]);
    field.shot = Ok(None);

    let refusal = field.refused(TRIPLE_SHOT, cell(100, 100), Pace::OnTime);

    assert_eq!(refusal, CastRefusal::NoAmmunition(NoAmmunition));
}

#[test]
fn an_announcement_with_an_empty_quiver_is_paid_and_shown_but_its_lists_hurt_nobody() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    field.shot = Err(NoAmmunition);
    let mut facts = Vec::new();

    let outcome = field
        .cast_at(
            (TRIPLE_SHOT, 100),
            cell(100, 100),
            (&mut no_dice(), Pace::OnTime),
            &mut facts,
        )
        .expect("counts as used");

    assert_eq!((outcome.shot, outcome.blows), (None, Vec::new()));
    assert_eq!(facts.len(), 1);
    assert_eq!(paid(field.vitals), (Amount::from_units(45), Amount::from_units(50)));
    assert_eq!(field.list_with(TRIPLE_SHOT, 200, &[index], &mut no_dice()), []);
    assert_eq!(field.list_with(EVIL_SPIRIT, 200, &[index], &mut no_dice()), []);
}

#[test]
fn a_targeted_cast_with_an_empty_quiver_is_paid_and_hurts_nobody() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    let target = field.world.monster_at(field.player, index).expect("monster");
    let (book, skills) = (book(), catalog());
    let caster = Caster {
        attacker: &field.attacker,
        wizardry: None,
        energy: 0,
        vitals: field.vitals,
        book: &book,
        skills: &skills,
        limits: field.limits,
        shot: Err(NoAmmunition),
    };
    let skill = key(ICE_ARROW);
    let cast = Cast {
        player: field.player,
        skill: &skill,
        target: game::Target::Monster(target),
        now: Duration::ZERO,
    };
    let (mut dice, mut pace) = (no_dice(), Verdict(Pace::OnTime));
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut pace,
    };

    let outcome = field
        .world
        .cast(cast, &caster, judges, &mut Vec::new())
        .expect("counts as used");

    assert_eq!((outcome.attack.hit, outcome.shot), (Hit::Missed, None));
    assert_eq!(
        (outcome.mana, outcome.ag),
        (Amount::from_units(50), Amount::from_units(50))
    );
    assert_eq!(field.list_with(ICE_ARROW, 100, &[index], &mut no_dice()), []);
}

#[test]
fn a_skill_that_shoots_nothing_does_not_ask_for_arrows() {
    let mut field = Field::with(&[cell(101, 100)]);
    field.shot = Err(NoAmmunition);

    let outcome = field.announce(TWISTING_SLASH, 0).expect("cast");

    assert_eq!(outcome.shot, None);
}

#[test]
fn a_targeted_cast_of_cometfall_opens_a_window_around_the_monster() {
    let (aimed, beside, far) = (cell(103, 100), cell(103, 102), cell(100, 101));
    let mut field = Field::with(&[aimed, beside, far]);
    let listed = [field.index(beside), field.index(far)];
    let target = field
        .world
        .monster_at(field.player, field.index(aimed))
        .expect("monster");
    let (book, skills) = (book(), catalog());
    let caster = Caster {
        attacker: &field.attacker,
        wizardry: None,
        energy: 0,
        vitals: field.vitals,
        book: &book,
        skills: &skills,
        limits: field.limits,
        shot: Ok(None),
    };
    let skill = key(COMETFALL);
    let cast = Cast {
        player: field.player,
        skill: &skill,
        target: game::Target::Monster(target),
        now: Duration::ZERO,
    };
    let (mut dice, mut pace) = (Max, Verdict(Pace::OnTime));
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut pace,
    };
    field.world.cast(cast, &caster, judges, &mut Vec::new()).expect("cast");

    let blows = field.list(COMETFALL, 100, &listed);

    assert_eq!(hit_indexes(&blows), [field.index(beside)]);
}

#[test]
fn a_targeted_skill_without_a_list_leaves_the_window_alone() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.announce(EVIL_SPIRIT, 0).expect("cast");
    let target = field.world.monster_at(field.player, index).expect("monster");
    let (book, skills) = (book(), catalog());
    let caster = Caster {
        attacker: &field.attacker,
        wizardry: None,
        energy: 0,
        vitals: field.vitals,
        book: &book,
        skills: &skills,
        limits: field.limits,
        shot: Ok(None),
    };
    let skill = key(ENERGY_BALL);
    let cast = Cast {
        player: field.player,
        skill: &skill,
        target: game::Target::Monster(target),
        now: Duration::ZERO,
    };
    let (mut dice, mut pace) = (Max, Verdict(Pace::OnTime));
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut pace,
    };
    field.world.cast(cast, &caster, judges, &mut Vec::new()).expect("cast");

    assert_eq!(field.list(EVIL_SPIRIT, 100, &[index]).len(), 1);
}

#[test]
fn a_targeted_skill_that_shoots_is_refused_without_a_bow() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    let target = field.world.monster_at(field.player, index).expect("monster");
    let (book, skills) = (book(), catalog());
    let caster = Caster {
        attacker: &field.attacker,
        wizardry: None,
        energy: 0,
        vitals: field.vitals,
        book: &book,
        skills: &skills,
        limits: field.limits,
        shot: Ok(None),
    };
    let skill = key(ICE_ARROW);
    let cast = Cast {
        player: field.player,
        skill: &skill,
        target: game::Target::Monster(target),
        now: Duration::ZERO,
    };
    let (mut dice, mut pace) = (no_dice(), Verdict(Pace::OnTime));
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut pace,
    };

    let refusal = field.world.cast(cast, &caster, judges, &mut Vec::new());

    assert_eq!(refusal, Err(CastRefusal::NoAmmunition(NoAmmunition)));
    assert_eq!(field.world.last_swing(field.player), None);
}

#[test]
fn the_limits_of_the_lists_come_from_the_configuration() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    field.limits = AreaLimits {
        window: Duration::from_millis(100),
        lists_per_cast: 2,
        targets_per_list: 3,
    };
    field.announce(EVIL_SPIRIT, 0).expect("cast");

    let hits: Vec<usize> = (0..3)
        .map(|_| field.list(EVIL_SPIRIT, 100, &[index; 5]).len())
        .collect();

    assert_eq!(hits, [3, 3, 0]);
    field.announce(EVIL_SPIRIT, 1000).expect("cast");
    assert_eq!(field.list_with(EVIL_SPIRIT, 1101, &[index], &mut no_dice()), []);
}

#[test]
fn a_player_in_view_sees_the_announcement() {
    let mut field = Field::with(&[]);
    let arrival = Arrival {
        name: "Watcher".into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: cell(102, 100),
        facing: Direction::North,
    };
    let watcher = field.world.enter(arrival, &mut Vec::new()).expect("player enters");
    let mut facts = Vec::new();

    field
        .cast_at(
            (TWISTING_SLASH, 0),
            cell(100, 100),
            (&mut no_dice(), Pace::OnTime),
            &mut facts,
        )
        .expect("cast");

    let told: Vec<PlayerId> = facts
        .iter()
        .filter_map(|fact| match fact {
            Fact::AreaSkillCast { to, .. } => Some(*to),
            _ => None,
        })
        .collect();
    assert_eq!(told, [field.player, watcher]);
}

/// Announces Triple Shot with an arrow to spend, and keeps it waiting.
fn hold_triple_shot(field: &mut Field, facts: &mut Vec<Fact>) {
    let (book, skills) = (book(), catalog());
    let caster = Caster {
        attacker: &field.attacker,
        wizardry: None,
        energy: field.energy,
        vitals: field.vitals,
        book: &book,
        skills: &skills,
        limits: field.limits,
        shot: Ok(Some(Shot { slot: 0, remaining: 3 })),
    };
    let skill = key(TRIPLE_SHOT);
    let cast = AreaCast {
        player: field.player,
        skill: &skill,
        cell: cell(100, 100),
        heading: 0x43,
        now: Duration::ZERO,
    };
    let mut verdict = Verdict(Pace::OnTime);
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut no_dice(),
        pace: &mut verdict,
    };
    let outcome = field.world.hold_area(cast, &caster, judges, facts).expect("accepted");
    assert_eq!(outcome, None, "it waits for the arrow");
}

fn release(field: &mut Field, facts: &mut Vec<Fact>) -> Option<Released> {
    let order = (field.vitals, Duration::from_millis(100), game::WeaponReach::Bow);
    field
        .world
        .release(field.player, order, (&mut no_dice(), &()), facts)
        .expect("released")
}

#[test]
fn a_held_area_skill_shows_and_charges_only_once_it_is_released() {
    let mut field = Field::with(&[cell(101, 100)]);
    let mut facts = Vec::new();
    hold_triple_shot(&mut field, &mut facts);
    assert!(facts.is_empty(), "{facts:?}");

    let released = release(&mut field, &mut facts).expect("held");

    assert_eq!(
        (released.mana, released.ag),
        (Amount::from_units(55), Amount::from_units(60))
    );
    assert!(matches!(facts.as_slice(), [Fact::AreaSkillCast { .. }]), "{facts:?}");
    assert_eq!(release(&mut field, &mut facts), None);
}

#[test]
fn dying_while_the_arrow_is_spent_drops_the_held_skill() {
    let mut field = Field::with(&[cell(101, 100)]);
    let index = field.index(cell(101, 100));
    let mut facts = Vec::new();
    hold_triple_shot(&mut field, &mut facts);
    field.world.set_fallen(field.player, true);
    field.world.set_fallen(field.player, false);

    assert_eq!(release(&mut field, &mut facts), None);
    assert_eq!(field.list_with(TRIPLE_SHOT, 100, &[index], &mut no_dice()), []);
}

/// Announces or casts while the arrow is still to be spent.
fn hold_shot(field: &mut Field, skill: &str, target: Option<u16>) {
    let (book, skills) = (book(), catalog());
    let caster = Caster {
        attacker: &field.attacker,
        wizardry: None,
        energy: field.energy,
        vitals: field.vitals,
        book: &book,
        skills: &skills,
        limits: field.limits,
        shot: Ok(Some(Shot { slot: 0, remaining: 3 })),
    };
    let skill = key(skill);
    let (mut dice, mut verdict) = (no_dice(), Verdict(Pace::OnTime));
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut dice,
        pace: &mut verdict,
    };
    let held = match target {
        Some(index) => {
            let cast = Cast {
                player: field.player,
                skill: &skill,
                target: game::Target::Monster(field.world.monster_at(field.player, index).expect("monster")),
                now: Duration::ZERO,
            };
            let outcome = field.world.hold_cast(cast, &caster, judges, &mut Vec::new());
            outcome.expect("accepted").is_none()
        }
        None => {
            let cast = AreaCast {
                player: field.player,
                skill: &skill,
                cell: cell(106, 100),
                heading: 0x43,
                now: Duration::ZERO,
            };
            let outcome = field.world.hold_area(cast, &caster, judges, &mut Vec::new());
            outcome.expect("accepted").is_none()
        }
    };
    assert!(held, "it waits for the arrow");
}

/// The knight at (100, 100) finishes a step one cell west.
fn step_west(field: &mut Field) {
    let path = Path {
        from: cell(100, 100),
        steps: vec![Direction::West],
        facing: Direction::West,
    };
    field.world.walk(field.player, path, Duration::ZERO, &mut Vec::new());
    field
        .world
        .advance(Duration::from_millis(10), &mut Min, &mut Vec::new());
    assert_eq!(field.world.where_is(field.player), Some((MAP, cell(99, 100))));
}

/// The release is refused, shows and hits nothing and leaves no window for a list.
fn assert_dropped(field: &mut Field, skill: &str, index: u16, why: AttackRefusal) {
    let mut facts = Vec::new();
    let order = (field.vitals, Duration::from_millis(100), game::WeaponReach::Bow);

    let released = field
        .world
        .release(field.player, order, (&mut no_dice(), &()), &mut facts);

    assert_eq!(released, Err(CastRefusal::Attack(why)));
    assert!(facts.is_empty(), "{facts:?}");
    field.shot = Ok(Some(Shot { slot: 0, remaining: 3 }));
    assert_eq!(field.list_with(skill, 200, &[index], &mut no_dice()), []);
}

#[test]
fn a_held_ice_arrow_is_dropped_when_a_step_leaves_the_target_out_of_range() {
    let mut field = Field::with(&[cell(108, 100)]);
    let index = field.index(cell(108, 100));
    hold_shot(&mut field, ICE_ARROW, Some(index));

    step_west(&mut field);

    assert_dropped(&mut field, ICE_ARROW, index, AttackRefusal::OutOfRange);
}

#[test]
fn a_held_ice_arrow_is_dropped_when_a_step_enters_a_safe_zone() {
    let mut field = Field::viewing(15, &[cell(102, 100)], &[cell(99, 100)]);
    let index = field.index(cell(102, 100));
    hold_shot(&mut field, ICE_ARROW, Some(index));

    step_west(&mut field);

    assert_dropped(&mut field, ICE_ARROW, index, AttackRefusal::SafeZone);
}

#[test]
fn a_held_announcement_is_dropped_when_a_step_leaves_its_cell_out_of_range() {
    let mut field = Field::with(&[cell(106, 100)]);
    let index = field.index(cell(106, 100));
    hold_shot(&mut field, TRIPLE_SHOT, None);

    step_west(&mut field);

    assert_dropped(&mut field, TRIPLE_SHOT, index, AttackRefusal::OutOfRange);
}

mod hit_rules;
