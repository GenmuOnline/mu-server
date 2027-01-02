//! An elf summons a monster that follows and fights for her, and leaves with her.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

mod engagement_rules;
mod monster_limits;

use std::collections::BTreeMap;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32, NonZeroUsize};
use std::time::Duration;

use game::ammunition::{NoAmmunition, Shot};
use game::experience::{Progress, Recipient};
use game::items::ClassRequirement;
use game::recovery::{Amount, Shortage, Vitals};
use game::skills::{
    AreaLimits, ClientSkill, Restored, SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey, SkillKind,
    SkillPlace, SkillRequirements, SkillTarget,
};
use game::{
    AreaCast, Arrival, AttackJudges, AttackOrder, AttackRefusal, Attacker, Attribute, Cast, CastOutcome, CastRefusal,
    Caster, Cell, ClassKey, CountedHands, DamageRange, Dice, Direction, ExperienceAnswer, ExperienceProposal,
    ExperienceShare, ExperienceWaiting, Fact, Hit, Kill, LevelPoints, Location, MapNumber, MapRules, MonsterId,
    MonsterKind, MonsterRules, MonsterSighting, MonsterTarget, Pace, PhysicalDamage, PlayerId, PointTier,
    ProgressionRules, ShareMode, Spawn, SpawnFacing, Substitutions, SummonBlow, SummonOrder, SummonOutcome,
    SummonRefusal, SummonRules, SwingPace, Terrain, World,
};
use game::{AutomaticAreaTargets, Combatants, Defender, PlayerCombatTarget, PlayerDefense, Target, VersusRules};

const MAP: MapNumber = MapNumber(0);
const ELSEWHERE: MapNumber = MapNumber(3);
const ICARUS: MapNumber = MapNumber(10);
const SAFE: u8 = 0x01;
const BLOCKED: u8 = 0x04;
const GOBLIN: u8 = 30;
const HOME: Cell = Cell { x: 100, y: 100 };

/// Every die shows its lowest face: idle monsters rest and every blow lands for its minimum.
struct Lowest;

impl Dice for Lowest {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

struct Timing(Pace);

impl SwingPace for Timing {
    fn admit(&mut self, _player: PlayerId, _now: Duration) -> Pace {
        self.0
    }
}

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn millis(value: u64) -> Duration {
    Duration::from_millis(value)
}

const LIMITS: AreaLimits = AreaLimits {
    window: Duration::from_secs(3),
    lists_per_cast: 1,
    targets_per_list: 5,
};

fn summon_rules() -> SummonRules {
    SummonRules {
        leash_cells: NonZeroU8::new(14).expect("cells"),
        roam_cells: NonZeroU8::new(15).expect("cells"),
        step: millis(200),
        follow_wait: millis(1000),
    }
}

fn with_summon(summon: SummonRules) -> MonsterRules {
    MonsterRules { summon, ..rules() }
}

fn rules() -> MonsterRules {
    MonsterRules {
        hunt_game_masters: false,
        summon: summon_rules(),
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

fn kind(number: u16, key: &str, life: u32, damage: u32) -> MonsterKind {
    MonsterKind {
        key: key.to_owned(),
        number,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::new(life).expect("positive"),
        min_damage: damage,
        max_damage: damage,
        defense: 0,
        magic_defense: 0,
        accuracy: 100,
        evasion: 0,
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

/// Goblin, golem, assassin, yeti, knight, bali and soldier, in skill order.
const SPECIES: [u16; 7] = [26, 32, 21, 20, 10, 150, 151];

fn species() -> Vec<MonsterKind> {
    let mut kinds: Vec<MonsterKind> = SPECIES
        .iter()
        .map(|&number| kind(number, &format!("summon_{number}"), 60, 10))
        .collect();
    kinds.push(kind(0, "wild", 40, 20));
    kinds
}

fn key(number: u8) -> SkillKey {
    SkillKey(format!("summon_{number}"))
}

fn summon_skill(number: u8, mana: u16, species: u16) -> SkillKind {
    SkillKind {
        key: key(number),
        client: ClientSkill { number },
        requires: SkillRequirements::default(),
        mana,
        ag: 0,
        range: 0,
        classes: vec![ClassRequirement {
            key: ClassKey("fairy_elf".to_owned()),
            promoted: false,
        }],
        target: SkillTarget::Caster,
        action: SkillAction::Summon {
            monster: format!("summon_{species}"),
        },
    }
}

/// The summon skill turned into one that hits the monster the elf names.
fn hitting(target: SkillTarget) -> SkillKind {
    SkillKind {
        range: 8,
        target,
        action: SkillAction::Damage(SkillDamage::Magic { base: 0, element: None }),
        ..summon_skill(GOBLIN, 10, 26)
    }
}

fn catalog() -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    for (number, species) in (GOBLIN..).zip(SPECIES) {
        catalog
            .insert(summon_skill(number, 50, species))
            .expect("distinct skills");
    }
    catalog
}

fn elf() -> Attacker {
    let hand = DamageRange { min: 1, max: 1 };
    Attacker {
        alive: true,
        life: 200.0,
        level: 20,
        attack_rating: 100,
        reach: 80,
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
        // The elf wears a Zen bonus, so a kill by the summon shows it took none of it.
        zen_bonus_percent: 40,
    }
}

struct Arena {
    world: World,
    elf: PlayerId,
    now: u64,
    mana: u32,
    skills: SkillCatalog,
    book: SkillBook,
    facts: Vec<Fact>,
}

/// Where a wild monster stands; `count` of them share the cell.
#[derive(Clone, Copy)]
struct Den {
    at: Cell,
    count: u16,
}

impl Arena {
    fn empty() -> Self {
        Self::new(&[], &[], species())
    }

    fn with_wild(at: Cell) -> Self {
        Self::new(&[], &[Den { at, count: 1 }], species())
    }

    fn new(marks: &[(Cell, u8)], dens: &[Den], kinds: Vec<MonsterKind>) -> Self {
        let maps = [MAP, ELSEWHERE, ICARUS].map(|number| {
            let mut terrain: Box<[u8; 65_536]> = Box::new([0; 65_536]);
            for &(at, attribute) in marks {
                terrain[usize::from(at.y) * 256 + usize::from(at.x)] = attribute;
            }
            let rules = MapRules {
                terrain: Terrain::new(terrain),
                view_cells: 15,
                step: millis(10),
                start_tolerance_cells: 3,
                longest_path_steps: 14,
            };
            (number, rules)
        });
        let mut world = World::new(
            BTreeMap::from(maps),
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let spawns: Vec<Spawn> = dens
            .iter()
            .map(|den| Spawn {
                id: None,
                monster: "wild".into(),
                map: MAP,
                start: den.at,
                end: den.at,
                distance: 0,
                facing: SpawnFacing::from(0),
                count: NonZeroU16::new(den.count).expect("count"),
                life: None,
                respawn: None,
            })
            .collect();
        assert_eq!(
            world.set_monsters(&kinds, &spawns, &mut Lowest, monster_limits::monster_limits()),
            Ok(Vec::new())
        );
        world.set_monster_rules(rules());
        let mut facts = Vec::new();
        let elf = enter(&mut world, "Elf", MAP, HOME, &mut facts);
        let mut book = SkillBook::new(20, catalog().usable_by(&ClassKey("fairy_elf".into())));
        for (position, number) in (0..).zip(GOBLIN..GOBLIN + 7) {
            let place = SkillPlace {
                position,
                skill: key(number),
                level: 0,
            };
            assert_eq!(book.restore(place), Restored::Listed);
        }
        Self {
            world,
            elf,
            now: 0,
            mana: 1000,
            skills: catalog(),
            book,
            facts,
        }
    }

    fn cast(&mut self, player: PlayerId, skill: u8) -> Result<SummonOutcome, SummonRefusal> {
        self.cast_paced(player, skill, Pace::OnTime)
    }

    fn cast_paced(&mut self, player: PlayerId, skill: u8, pace: Pace) -> Result<SummonOutcome, SummonRefusal> {
        self.cast_with_pace(player, skill, &mut Timing(pace))
    }

    fn cast_with_pace(
        &mut self,
        player: PlayerId,
        skill: u8,
        pace: &mut dyn SwingPace,
    ) -> Result<SummonOutcome, SummonRefusal> {
        let attacker = elf();
        let caster = Caster {
            attacker: &attacker,
            wizardry: None,
            energy: 0,
            vitals: Vitals::new(200, self.mana, 0),
            book: &self.book,
            skills: &self.skills,
            limits: LIMITS,
            shot: Ok(None),
        };
        let skill = key(skill);
        let order = SummonOrder {
            player,
            skill: &skill,
            now: millis(self.now),
        };
        let outcome = self.world.summon(order, &caster, pace, &mut self.facts);
        if let Ok(SummonOutcome::Arrived { mana, .. }) = outcome {
            self.mana = mana.units();
        }
        outcome
    }

    fn call(&mut self) -> MonsterId {
        match self.cast(self.elf, GOBLIN) {
            Ok(SummonOutcome::Arrived { summon, .. }) => summon,
            other => panic!("no summon arrived: {other:?}"),
        }
    }

    fn seen(&self, monster: MonsterId) -> Option<MonsterSighting> {
        self.world
            .monster_sightings(self.elf)
            .into_iter()
            .find(|sighting| sighting.monster == monster)
    }

    fn wild(&self) -> MonsterSighting {
        self.world
            .monster_sightings(self.elf)
            .into_iter()
            .find(|sighting| sighting.number == 0)
            .expect("a wild monster in view")
    }

    /// Lets the clock run, keeping what happened.
    fn run(&mut self, milliseconds: u64) {
        let until = self.now + milliseconds;
        while self.now < until {
            self.now += 100;
            self.world.advance(millis(self.now), &mut Lowest, &mut self.facts);
        }
    }

    fn place_elf(&mut self, map: MapNumber, at: Cell) {
        let location = Location {
            map,
            cell: at,
            facing: Direction::South,
        };
        self.world
            .relocate(self.elf, location, &mut self.facts)
            .expect("open destination");
    }

    fn swing_at(&mut self, index: u16) {
        let target = self.world.monster_at(self.elf, index).expect("installed");
        let order = AttackOrder {
            player: self.elf,
            target: game::Target::Monster(target),
            action: 120,
            facing: Direction::South,
            now: millis(self.now),
        };
        let judges = AttackJudges {
            combatants: &(),
            dice: &mut Lowest,
            pace: &mut Timing(Pace::OnTime),
        };
        self.world
            .attack(order, &elf(), judges, &mut self.facts)
            .expect("in reach");
    }

    /// The elf casts this skill on the monster with this number.
    fn cast_on(
        &mut self,
        index: u16,
        skill: SkillKind,
        shot: Result<Option<Shot>, NoAmmunition>,
    ) -> Result<CastOutcome, CastRefusal> {
        let held = skill.key.clone();
        let mut skills = SkillCatalog::default();
        skills.insert(skill).expect("one skill");
        let attacker = elf();
        let caster = Caster {
            attacker: &attacker,
            wizardry: None,
            energy: 0,
            vitals: Vitals::new(200, self.mana, 0),
            book: &self.book,
            skills: &skills,
            limits: LIMITS,
            shot,
        };
        let cast = Cast {
            player: self.elf,
            skill: &held,
            target: game::Target::Monster(self.world.monster_at(self.elf, index).expect("installed")),
            now: millis(self.now),
        };
        let judges = AttackJudges {
            combatants: &(),
            dice: &mut Lowest,
            pace: &mut Timing(Pace::OnTime),
        };
        self.world.cast(cast, &caster, judges, &mut self.facts)
    }

    /// Lands every summon blow ordered so far, as the program does after advancing.
    fn land_summon_blows(&mut self) {
        let blows: Vec<_> = self.facts.drain(..).collect::<Vec<_>>();
        for fact in blows {
            if let Fact::SummonStrike { summon, target } = fact {
                let blow = blow(summon, target, millis(self.now));
                self.world.summon_strike(blow, &mut Lowest, &mut self.facts);
            } else {
                self.facts.push(fact);
            }
        }
    }

    /// Runs and lands summon blows until the condition holds.
    fn fight_until(&mut self, done: impl Fn(&Self) -> bool) {
        for _ in 0..600 {
            if done(self) {
                return;
            }
            self.run(100);
            self.land_summon_blows();
        }
        panic!("the fight never got there");
    }

    /// Fights until something dies and returns that death.
    fn fight_to_a_death(&mut self) -> Kill {
        self.fight_until(|arena| arena.facts.iter().any(|fact| matches!(fact, Fact::MonsterKilled(_))));
        self.facts
            .iter()
            .find_map(|fact| match fact {
                Fact::MonsterKilled(kill) => Some(kill.clone()),
                _ => None,
            })
            .expect("a death")
    }

    fn life_reports(&self) -> Vec<u8> {
        self.facts
            .iter()
            .filter_map(|fact| match fact {
                Fact::SummonLife { to, percent } if *to == self.elf => Some(*percent),
                _ => None,
            })
            .collect()
    }

    fn summon_targets(&self) -> Vec<u16> {
        self.facts
            .iter()
            .filter_map(|fact| match fact {
                Fact::SummonStrike { target, .. } => self.world.monster_index(*target),
                _ => None,
            })
            .collect()
    }
}

fn blow(summon: MonsterId, target: MonsterTarget, now: Duration) -> SummonBlow {
    SummonBlow {
        summon,
        target,
        level: 20,
        mode: ShareMode::Individual,
        now,
    }
}

fn enter(world: &mut World, name: &str, map: MapNumber, at: Cell, facts: &mut Vec<Fact>) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("fairy_elf".into()),
        map,
        cell: at,
        facing: Direction::South,
    };
    world.enter(arrival, facts).expect("open arrival")
}

#[test]
fn each_skill_summons_its_species_beside_the_elf() {
    for (skill, number) in (GOBLIN..).zip(SPECIES) {
        let mut arena = Arena::empty();

        let outcome = arena.cast(arena.elf, skill);

        let Ok(SummonOutcome::Arrived { summon, mana, .. }) = outcome else {
            panic!("skill {skill}: {outcome:?}");
        };
        let sighting = arena.seen(summon).expect("the elf sees it");
        assert_eq!(
            (sighting.number, sighting.cell),
            (number, cell(99, 101)),
            "skill {skill}"
        );
        assert_eq!(mana, Amount::from_units(950));
        assert_eq!(arena.world.summoner(summon), Some(arena.elf));
        assert_eq!(arena.life_reports(), [100]);
    }
}

#[test]
fn a_second_cast_dismisses_for_free() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    arena.facts.clear();

    let outcome = arena.cast(arena.elf, GOBLIN + 1);

    assert_eq!(outcome, Ok(SummonOutcome::Dismissed));
    assert_eq!((arena.seen(summon), arena.world.summon_of(arena.elf)), (None, None));
    assert_eq!(arena.mana, 950);
    assert_eq!(arena.life_reports(), [0]);
    let gone = arena
        .facts
        .iter()
        .any(|fact| matches!(fact, Fact::MonstersDisappeared { .. }));
    assert!(gone, "the screen drops it: {:?}", arena.facts);
}

#[test]
fn a_refused_summon_spends_nothing_and_brings_nobody() {
    let mut poor = Arena::empty();
    poor.mana = 49;
    assert_eq!(
        poor.cast(poor.elf, GOBLIN),
        Err(SummonRefusal::Cast(CastRefusal::Shortage(Shortage::Mana)))
    );
    assert_eq!((poor.world.summon_of(poor.elf), poor.mana), (None, 49));

    let mut arena = Arena::empty();
    let hasty = arena.cast_paced(arena.elf, GOBLIN, Pace::Refused);
    assert_eq!(hasty, Err(SummonRefusal::Cast(AttackRefusal::TooFast.into())));
    let unknown = arena.cast(arena.elf, 99);
    assert_eq!(unknown, Err(SummonRefusal::Cast(CastRefusal::UnknownSkill)));
    let knight = {
        let arrival = Arrival {
            name: "Knight".into(),
            class: ClassKey("dark_knight".into()),
            map: MAP,
            cell: HOME,
            facing: Direction::South,
        };
        arena.world.enter(arrival, &mut arena.facts).expect("open arrival")
    };
    assert_eq!(
        arena.cast(knight, GOBLIN),
        Err(SummonRefusal::Cast(CastRefusal::WrongClass))
    );
    assert_eq!(arena.world.summon_of(arena.elf), None);
    assert_eq!(arena.world.summon_of(knight), None);
}

#[test]
fn repeating_without_the_mana_keeps_the_summon() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    arena.mana = 49;

    let outcome = arena.cast(arena.elf, GOBLIN);

    assert_eq!(outcome, Err(SummonRefusal::Cast(CastRefusal::Shortage(Shortage::Mana))));
    assert_eq!(arena.world.summon_of(arena.elf), Some(summon));
}

#[test]
fn nothing_is_summoned_in_icarus() {
    let mut arena = Arena::empty();
    arena.place_elf(ICARUS, HOME);

    let outcome = arena.cast(arena.elf, GOBLIN);

    assert_eq!(outcome, Err(SummonRefusal::ForbiddenMap));
    assert_eq!((arena.world.summon_of(arena.elf), arena.mana), (None, 1000));
}

#[test]
fn a_monster_the_world_was_not_given_is_refused_without_charge() {
    let mut arena = Arena::new(&[], &[], vec![kind(26, "goblin", 60, 10)]);

    let outcome = arena.cast(arena.elf, GOBLIN + 1);

    assert_eq!(outcome, Err(SummonRefusal::UnknownMonster));
    assert_eq!(arena.mana, 1000);
}

#[test]
fn a_summon_skill_finds_its_monster_by_key_whatever_its_number() {
    let kinds = vec![kind(26, "another", 60, 10), kind(77, "summon_26", 60, 10)];
    let mut arena = Arena::new(&[], &[], kinds);

    let summon = arena.call();

    assert_eq!(arena.seen(summon).expect("in view").number, 77);
}

#[test]
fn a_monster_with_the_old_number_and_another_key_does_not_answer() {
    let mut arena = Arena::new(&[], &[], vec![kind(26, "another", 60, 10)]);

    let outcome = arena.cast(arena.elf, GOBLIN);

    assert_eq!(outcome, Err(SummonRefusal::UnknownMonster));
    assert_eq!(arena.mana, 1000);
}

#[test]
fn a_skill_that_summons_nothing_is_refused() {
    let mut arena = Arena::empty();
    arena.skills = SkillCatalog::default();
    arena.skills.insert(hitting(SkillTarget::Enemy)).expect("one skill");

    assert_eq!(arena.cast(arena.elf, GOBLIN), Err(SummonRefusal::NotASummon));
}

#[test]
fn a_summon_stays_at_fourteen_cells_and_returns_at_fifteen() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    // It stands at (99, 101); the elf moves so that the straight distance is 14 and then 15.
    arena.place_elf(MAP, cell(113, 101));
    arena.run(500);
    let near = arena.seen(summon).expect("in view").cell;
    assert_ne!(near, cell(114, 101), "fourteen cells is not too far");

    let mut arena = Arena::empty();
    let summon = arena.call();
    arena.place_elf(MAP, cell(114, 101));
    arena.run(500);

    assert_eq!(arena.seen(summon).expect("in view").cell, cell(115, 101));
}

#[test]
fn a_summon_left_far_behind_reappears_on_the_screen() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    arena.place_elf(MAP, cell(200, 200));
    assert_eq!(arena.seen(summon), None);

    arena.run(500);

    assert_eq!(arena.seen(summon).expect("in view").cell, cell(201, 200));
}

#[test]
fn an_idle_summon_walks_after_its_elf() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    arena.place_elf(MAP, cell(108, 101));

    arena.run(5_000);

    let at = arena.seen(summon).expect("in view").cell;
    assert!(at.x.abs_diff(108) <= 1 && at.y.abs_diff(101) <= 1, "stayed at {at:?}");
}

#[test]
fn a_summon_leaves_when_its_elf_leaves_the_world() {
    let mut arena = Arena::empty();
    let watcher = enter(&mut arena.world, "Watcher", MAP, cell(101, 100), &mut arena.facts);
    let summon = arena.call();
    arena.facts.clear();

    arena.world.leave(arena.elf, &mut arena.facts);

    assert_eq!(arena.world.summoner(summon), None);
    assert!(arena.world.monster_sightings(watcher).is_empty());
}

#[test]
fn a_summon_leaves_when_its_elf_dies_or_loses_the_connection() {
    let kill: fn(&mut World, PlayerId) = |world, elf| world.set_fallen(elf, true);
    let cut: fn(&mut World, PlayerId) = |world, elf| world.set_connected(elf, false);
    for lose in [kill, cut] {
        let mut arena = Arena::empty();
        arena.call();

        lose(&mut arena.world, arena.elf);
        arena.run(100);

        assert_eq!(arena.world.summon_of(arena.elf), None);
        assert!(arena.world.monster_sightings(arena.elf).is_empty());
    }
}

#[test]
fn a_summon_follows_its_elf_to_another_map() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    let index = arena.seen(summon).expect("in view").index;

    arena.place_elf(ELSEWHERE, HOME);
    arena.run(500);

    assert_eq!(arena.world.summon_of(arena.elf), Some(summon));
    let followed = arena.seen(summon).expect("it came along");
    assert_eq!((followed.index, followed.cell), (index, cell(101, 100)));
    arena.place_elf(MAP, cell(105, 105));
    assert_eq!(arena.seen(summon).expect("and back").cell, cell(106, 105));
}

#[test]
fn moving_a_summon_preserves_its_pending_reflection_until_dispatch() {
    let mut arena = Arena::empty();
    let summon = arena.call();
    let index = arena.seen(summon).expect("in view").index;
    let target = arena.world.monster_at(arena.elf, index).expect("summon target");
    let strike = game::Strike {
        attacker: arena.elf,
        level: 1,
        mode: ShareMode::Individual,
        damage: 1,
    };

    for map in [ELSEWHERE, MAP] {
        arena.world.queue_monster_reflection(summon, strike, millis(arena.now));
        arena.place_elf(map, HOME);
        assert_eq!(arena.world.monster_at(arena.elf, index), Some(target));
        arena.facts.clear();

        arena.run(100);

        assert_eq!(arena.world.monster_at(arena.elf, index), Some(target));
        assert!(
            !arena
                .facts
                .iter()
                .any(|fact| matches!(fact, Fact::AttackResult { .. } | Fact::MonsterKilled(_)))
        );
    }
}

#[test]
fn a_summon_is_dismissed_when_its_elf_enters_icarus() {
    let mut arena = Arena::empty();
    arena.call();
    arena.facts.clear();

    arena.place_elf(ICARUS, HOME);

    assert_eq!(arena.world.summon_of(arena.elf), None);
    assert!(arena.world.monster_sightings(arena.elf).is_empty());
    assert_eq!(arena.life_reports(), vec![0]);
    arena.place_elf(MAP, HOME);
    assert!(arena.world.monster_sightings(arena.elf).is_empty());
}

#[test]
fn a_move_within_the_map_keeps_the_summon() {
    let mut arena = Arena::empty();
    let summon = arena.call();

    arena.place_elf(MAP, cell(105, 105));

    assert_eq!(arena.world.summon_of(arena.elf), Some(summon));
}

#[test]
fn a_summon_is_born_on_its_cell_even_when_nobody_can_walk_there() {
    let dens: [Den; 0] = [];
    let mut arena = Arena::new(&[(cell(99, 101), BLOCKED)], &dens, species());

    let summon = arena.call();

    assert_eq!(arena.seen(summon).expect("in view").cell, cell(99, 101));
}

#[test]
fn the_leash_comes_from_the_rules() {
    let mut arena = Arena::empty();
    arena.world.set_monster_rules(with_summon(SummonRules {
        leash_cells: NonZeroU8::new(5).expect("cells"),
        ..summon_rules()
    }));
    let summon = arena.call();
    arena.place_elf(MAP, cell(105, 101));

    arena.run(500);

    assert_eq!(arena.seen(summon).expect("in view").cell, cell(106, 101));
}

#[test]
fn the_pace_behind_the_elf_comes_from_the_rules() {
    let slow = [
        SummonRules {
            step: millis(60_000),
            ..summon_rules()
        },
        SummonRules {
            follow_wait: millis(60_000),
            ..summon_rules()
        },
    ];
    for rules in slow {
        let mut arena = Arena::empty();
        arena.world.set_monster_rules(with_summon(rules));
        let summon = arena.call();
        // Its first turn finds the elf beside it and starts the wait.
        arena.run(1_000);
        arena.place_elf(MAP, cell(108, 101));

        arena.run(5_000);

        let at = arena.seen(summon).expect("in view").cell;
        assert!(at.x <= 101, "walked to {at:?} with {rules:?}");
    }
}

#[test]
fn a_summon_never_leaves_the_object_numbers_exhausted() {
    let mut arena = Arena::empty();
    let mut previous = None;
    for round in 0..10_000 {
        arena.mana = 1000;
        let summon = arena.call();
        let index = arena.seen(summon).expect("in view").index;
        assert!(index < 4800, "round {round}: players own the numbers from 4800 on");
        assert_ne!(Some(index), previous, "round {round}: a number is not reused at once");
        previous = Some(index);
        assert_eq!(arena.cast(arena.elf, GOBLIN), Ok(SummonOutcome::Dismissed));
        arena.facts.clear();
    }
}

#[test]
fn a_full_world_refuses_the_summon_without_charge() {
    let dens = [Den {
        at: cell(200, 200),
        count: 4799,
    }];
    let mut arena = Arena::new(&[], &dens, species());

    let outcome = arena.cast(arena.elf, GOBLIN);

    assert_eq!(outcome, Err(SummonRefusal::NoFreeNumber));
    assert_eq!(arena.mana, 1000);
}

#[test]
fn a_stale_target_never_reaches_the_next_summon() {
    let mut arena = Arena::empty();
    let first = arena.call();
    let index = arena.seen(first).expect("in view").index;
    let stale = arena.world.monster_at(arena.elf, index).expect("installed");
    assert_eq!(arena.cast(arena.elf, GOBLIN), Ok(SummonOutcome::Dismissed));
    arena.call();

    assert_eq!(arena.world.monster_index(stale), None);
}

#[test]
fn a_summon_cannot_be_attacked_through_a_monster_target() {
    let mut arena = Arena::empty();
    let other = enter(&mut arena.world, "Other", MAP, cell(99, 102), &mut arena.facts);
    let summon = arena.call();
    let index = arena.seen(summon).expect("in view").index;
    for player in [arena.elf, other] {
        let target = arena.world.monster_at(player, index).expect("installed");
        let order = AttackOrder {
            player,
            target: game::Target::Monster(target),
            action: 120,
            facing: Direction::South,
            now: millis(arena.now),
        };
        let judges = AttackJudges {
            combatants: &(),
            dice: &mut Lowest,
            pace: &mut Timing(Pace::OnTime),
        };

        let outcome = arena.world.attack(order, &elf(), judges, &mut arena.facts);

        assert_eq!(outcome, Err(AttackRefusal::Untargetable));
        assert!(arena.world.living_monster_in_view(player, index).is_none());
    }
}

#[test]
fn an_idle_summon_hunts_monsters_and_never_players() {
    let mut arena = Arena::with_wild(cell(96, 101));
    enter(&mut arena.world, "Other", MAP, cell(98, 101), &mut arena.facts);
    arena.call();
    let wild = arena.wild().index;

    arena.run(3_000);

    assert!(!arena.summon_targets().is_empty(), "it never struck");
    assert!(arena.summon_targets().iter().all(|&index| index == wild));
}

#[test]
fn an_idle_summon_only_looks_near_its_elf() {
    // Four cells from the summon, inside its view of 5, and almost six from the elf.
    let mut kinds = species();
    let wild = kinds.iter_mut().find(|kind| kind.number == 0).expect("wild");
    wild.attribute = Attribute(0);
    let den = Den {
        at: cell(95, 103),
        count: 1,
    };
    let mut arena = Arena::new(&[], &[den], kinds);
    arena.call();

    arena.run(3_000);

    assert!(arena.summon_targets().is_empty());
}

#[test]
fn a_summon_with_no_target_takes_its_elfs() {
    // Seven cells from the summon, whose view is 5, and six from the elf, whose swing reaches 8.
    let dens = [Den {
        at: cell(106, 101),
        count: 1,
    }];
    let mut arena = Arena::new(&[], &dens, species());
    arena.call();
    let distant = arena.wild().index;
    arena.run(600);
    assert!(arena.summon_targets().is_empty(), "nothing in its view");

    arena.swing_at(distant);
    arena.run(4_000);

    assert!(arena.summon_targets().contains(&distant), "it did not take the target");
}

#[test]
fn a_skill_cast_on_a_monster_is_paid_once_and_sends_the_summon_after_it() {
    let dens = [Den {
        at: cell(106, 101),
        count: 1,
    }];
    let mut arena = Arena::new(&[], &dens, species());
    arena.call();
    let distant = arena.wild().index;
    let skill = hitting(SkillTarget::EnemyThenListed { radius: 2 });

    let outcome = arena.cast_on(distant, skill, Ok(None));
    arena.run(4_000);

    assert_eq!(outcome.map(|outcome| outcome.mana), Ok(Amount::from_units(940)));
    assert!(arena.summon_targets().contains(&distant), "it did not take the target");
}

#[test]
fn a_shot_without_arrows_is_paid_hurts_nothing_and_still_sends_the_idle_summon() {
    let dens = [Den {
        at: cell(106, 101),
        count: 1,
    }];
    let mut arena = Arena::new(&[], &dens, species());
    arena.call();
    let distant = arena.wild().index;
    arena.run(600);
    assert!(arena.summon_targets().is_empty(), "the summon was not idle");
    let shot = SkillKind {
        action: SkillAction::Damage(SkillDamage::Bow {
            percent: 100,
            element: None,
        }),
        ..hitting(SkillTarget::EnemyThenListed { radius: 2 })
    };

    let outcome = arena
        .cast_on(distant, shot, Err(NoAmmunition))
        .expect("the cast counts");
    arena.run(4_000);

    assert_eq!(
        (outcome.attack.hit, outcome.shot, outcome.mana),
        (Hit::Missed, None, Amount::from_units(940))
    );
    assert!(arena.summon_targets().contains(&distant), "it did not take the target");
}

#[test]
fn a_summon_skill_is_neither_cast_on_a_target_nor_announced_on_a_cell() {
    let mut arena = Arena::with_wild(cell(101, 100));
    let attacker = elf();
    let caster = Caster {
        attacker: &attacker,
        wizardry: None,
        energy: 0,
        vitals: Vitals::new(200, arena.mana, 0),
        book: &arena.book,
        skills: &arena.skills,
        limits: LIMITS,
        shot: Ok(None),
    };
    let index = arena.wild().index;
    let skill = key(GOBLIN);
    let cast = Cast {
        player: arena.elf,
        skill: &skill,
        target: game::Target::Monster(arena.world.monster_at(arena.elf, index).expect("installed")),
        now: millis(0),
    };
    let announced = AreaCast {
        player: arena.elf,
        skill: &skill,
        cell: HOME,
        heading: 0,
        now: millis(0),
    };
    let mut pace = Timing(Pace::OnTime);

    let targeted = arena.world.cast(
        cast,
        &caster,
        AttackJudges {
            combatants: &(),
            dice: &mut Lowest,
            pace: &mut pace,
        },
        &mut arena.facts,
    );
    let area = arena.world.cast_area(
        announced,
        &caster,
        AttackJudges {
            combatants: &(),
            dice: &mut Lowest,
            pace: &mut pace,
        },
        &mut arena.facts,
    );

    assert_eq!(targeted.err(), Some(CastRefusal::NotTargeted));
    assert_eq!(area.err(), Some(CastRefusal::NotArea));
}

#[test]
fn a_summon_keeps_its_own_target_when_the_elf_changes_hers() {
    // Object numbers follow the spawns: 1 is out of the summon's view and 2 is inside it.
    let dens = [
        Den {
            at: cell(106, 101),
            count: 1,
        },
        Den {
            at: cell(96, 101),
            count: 1,
        },
    ];
    let mut arena = Arena::new(&[], &dens, species());
    arena.call();
    arena.run(600);
    arena.swing_at(1);
    arena.facts.clear();

    arena.run(3_000);

    assert!(!arena.summon_targets().is_empty(), "it never struck");
    assert!(
        arena.summon_targets().iter().all(|&index| index == 2),
        "it dropped its own"
    );
}

/// The elf beside a wild monster that hits too softly to bring the summon down before falling.
fn beside_a_weak_wild() -> Arena {
    let mut kinds = species();
    let wild = kinds.iter_mut().find(|kind| kind.number == 0).expect("wild");
    (wild.min_damage, wild.max_damage) = (1, 1);
    let den = Den {
        at: cell(98, 101),
        count: 1,
    };
    Arena::new(&[], &[den], kinds)
}

#[test]
fn a_summons_kill_belongs_to_its_elf() {
    let mut arena = beside_a_weak_wild();
    arena.call();

    let kill = arena.fight_to_a_death();

    assert_eq!((kill.finisher.player, kill.finisher.level), (arena.elf, 20));
    assert!(kill.finisher.summoned);
    assert_eq!(kill.finisher.zen_bonus_percent, 0);
    assert_eq!(kill.top_damager, Some(arena.elf));
    let paid: Vec<_> = kill.contributions.iter().map(|one| one.player).collect();
    assert_eq!(paid, [arena.elf]);
}

/// Lets the world level up its elves and records what this one has grown.
fn track_progress(arena: &mut Arena, progress: Progress) {
    let points = LevelPoints::new(vec![PointTier {
        from_level: 2,
        points: 5,
    }]);
    let rules = ProgressionRules {
        maximum_level: 400,
        maximum_stat_value: 64_000,
        stat_points: BTreeMap::from([(ClassKey("fairy_elf".into()), points.expect("ordered tiers"))]),
    };
    let waiting = ExperienceWaiting {
        capacity: NonZeroUsize::MIN,
        wait: millis(200),
    };
    arena.world.set_progression_rules(rules, waiting);
    assert!(arena.world.set_progress(arena.elf, progress));
}

#[test]
fn a_summons_kill_pays_its_elf_experience_and_a_level() {
    let mut arena = beside_a_weak_wild();
    let level = elf().level;
    // Level 20 is left behind at 116,000 experience.
    let short_of_the_level = Progress {
        level,
        experience: 115_900,
        unspent_stat_points: 0,
    };
    track_progress(&mut arena, short_of_the_level);
    arena.call();
    let kill = arena.fight_to_a_death();
    assert_eq!((kill.finisher.summoned, kill.finisher.level), (true, level));
    let proposal = ExperienceProposal {
        kill: kill.id,
        shares: vec![ExperienceShare {
            recipient: arena.elf,
            base_experience: 100,
        }],
        party_total: None,
    };
    let recipients = [Recipient {
        player: arena.elf,
        level,
        vip_bonus_percent: 0,
    }];
    let answer = ExperienceAnswer {
        party: &[],
        proposal: &proposal,
        recipients: &recipients,
    };

    let mut told = Vec::new();

    let settled = arena
        .world
        .apply_experience(&kill, answer, millis(arena.now), &mut told)
        .expect("a valid proposal");

    assert!(settled.left.is_empty(), "{settled:?}");
    let [
        Fact::ExperienceGained {
            to: paid, experience, ..
        },
        Fact::LeveledUp {
            to: raised,
            level: reached,
            unspent_stat_points,
        },
    ] = told[..]
    else {
        panic!("one award and one level: {told:?}");
    };
    assert_eq!((paid, experience), (arena.elf, 100));
    assert_eq!((raised, reached, unspent_stat_points), (arena.elf, level + 1, 5));
    let leveled = Progress {
        level: level + 1,
        experience: 116_000,
        unspent_stat_points: 5,
    };
    assert_eq!(arena.world.progress(arena.elf), Some(leveled));
}

#[test]
fn a_summon_in_a_safe_zone_takes_no_life() {
    let marks = [(cell(99, 101), SAFE)];
    let mut arena = Arena::new(
        &marks,
        &[Den {
            at: cell(98, 101),
            count: 1,
        }],
        species(),
    );
    arena.call();
    let target = arena
        .world
        .monster_at(arena.elf, arena.wild().index)
        .expect("installed");
    let summon = arena.world.summon_of(arena.elf).expect("summoned");

    let order = blow(summon, target, millis(0));
    let hit = arena.world.summon_strike(order, &mut Lowest, &mut arena.facts);

    assert_eq!(hit, None);
}

/// A summon that notices nothing, so only the wild monster could start a fight.
fn blind_species() -> Vec<MonsterKind> {
    let mut kinds = species();
    for summonable in kinds.iter_mut().filter(|kind| kind.number != 0) {
        summonable.view_range = 0;
    }
    kinds
}

#[test]
fn monsters_notice_and_attack_a_summon_that_has_not_struck() {
    // Five cells from the elf, out of the wild monster's view; four from the summon, inside it.
    let den = Den {
        at: cell(95, 101),
        count: 1,
    };
    let mut arena = Arena::new(&[], &[den], blind_species());
    let summon = arena.call();
    arena.facts.clear();

    arena.run(5_000);

    assert!(
        arena.life_reports().iter().any(|&percent| percent < 100),
        "it left the summon alone: {:?}",
        arena.facts
    );
    assert!(arena.seen(summon).is_some() || arena.life_reports().last() == Some(&0));
    let struck_the_elf = arena
        .facts
        .iter()
        .any(|fact| matches!(fact, Fact::MonsterStrike { .. }));
    assert!(!struck_the_elf);
}

#[test]
fn a_wild_monster_strikes_back_at_an_adjacent_summon_without_rolling_for_attention() {
    let mut kinds = blind_species();
    let wild = kinds.iter_mut().find(|kind| kind.number == 0).expect("wild species");
    wild.view_range = 0;
    wild.move_range = 0;
    let den = Den {
        at: cell(99, 102),
        count: 1,
    };
    let mut arena = Arena::new(&[], &[den], kinds);
    let summon = arena.call();
    assert_eq!(arena.seen(summon).expect("summon in view").cell, cell(99, 101));
    let wild = arena.wild();
    let target = arena.world.monster_at(arena.elf, wild.index).expect("wild opponent");
    arena.facts.clear();

    let mut rest = GoblinRolls(vec![(2, 1)]);
    arena.world.advance(millis(500), &mut rest, &mut arena.facts);
    assert!(rest.0.is_empty());
    assert!(arena.life_reports().is_empty());

    let mut attack = GoblinRolls(vec![(26, 1), (1, 0), (100, 0)]);
    let hit = arena
        .world
        .summon_strike(blow(summon, target, millis(500)), &mut attack, &mut arena.facts);
    assert!(matches!(hit, Some(Hit::Damaged { amount: 10, .. })));
    assert!(attack.0.is_empty());
    arena
        .world
        .advance(millis(600), &mut GoblinRolls(Vec::new()), &mut arena.facts);
    assert!(arena.life_reports().is_empty());

    let mut retaliation = GoblinRolls(vec![(26, 1), (1, 0), (100, 0)]);
    arena.world.advance(millis(1000), &mut retaliation, &mut arena.facts);

    assert!(retaliation.0.is_empty());
    assert_eq!(arena.life_reports(), [66]);
}

/// One wild monster right below the summon.
fn beside_the_summon(marks: &[(Cell, u8)]) -> Arena {
    let den = Den {
        at: cell(99, 102),
        count: 1,
    };
    Arena::new(marks, &[den], species())
}

#[test]
fn a_blow_ordered_before_the_summon_returns_to_its_elf_misses_it() {
    let mut arena = beside_the_summon(&[(cell(115, 101), SAFE)]);
    let summon = arena.call();
    // The wild monster notices the summon; its blow is due on the next decision.
    arena.run(500);
    arena.facts.clear();
    arena.place_elf(MAP, cell(114, 101));

    arena.run(500);

    let swung = arena
        .facts
        .iter()
        .any(|fact| matches!(fact, Fact::MonsterAttacked { .. }));
    assert!(swung, "no blow was ordered: {:?}", arena.facts);
    assert_eq!(arena.seen(summon).expect("in view").cell, cell(115, 101));
    assert!(arena.life_reports().is_empty(), "{:?}", arena.facts);
}

#[test]
fn a_monster_lets_go_of_a_summon_whose_elf_left_its_view() {
    let mut arena = beside_the_summon(&[]);
    // A leash long enough for the summon to stay while its elf goes out of view.
    arena.world.set_monster_rules(with_summon(SummonRules {
        leash_cells: NonZeroU8::new(40).expect("cells"),
        ..summon_rules()
    }));
    let watcher = enter(&mut arena.world, "Watcher", MAP, cell(99, 104), &mut arena.facts);
    arena.world.set_game_master(watcher, true);
    arena.call();
    arena.run(1_000);
    assert!(
        arena.life_reports().iter().any(|&percent| percent < 100),
        "never struck"
    );
    arena.place_elf(MAP, cell(130, 101));
    arena.facts.clear();

    arena.run(5_000);

    assert!(arena.life_reports().is_empty(), "{:?}", arena.facts);
}

#[test]
fn nothing_is_summoned_while_the_connection_is_lost() {
    let mut arena = Arena::empty();
    arena.world.set_connected(arena.elf, false);
    arena.facts.clear();
    // Neither the pace nor the cost gets a say.
    arena.mana = 0;

    let hurried = arena.cast_paced(arena.elf, GOBLIN, Pace::Refused);
    let outcome = arena.cast(arena.elf, GOBLIN);

    assert_eq!(hurried, Err(SummonRefusal::CannotCommand));
    assert_eq!(outcome, Err(SummonRefusal::CannotCommand));
    assert!(arena.facts.is_empty(), "{:?}", arena.facts);
    assert_eq!(arena.world.last_swing(arena.elf), None);
    assert_eq!(arena.world.summon_of(arena.elf), None);
    assert!(arena.world.monster_sightings(arena.elf).is_empty());

    arena.world.set_connected(arena.elf, true);
    arena.mana = 1000;
    let summon = arena.call();

    assert_eq!(arena.world.summon_of(arena.elf), Some(summon));
    assert_eq!(arena.mana, 950);
}

#[test]
fn a_dead_summon_leaves_nothing_and_never_returns() {
    let mut kinds = species();
    let wild = kinds.iter_mut().find(|kind| kind.number == 0).expect("wild");
    wild.life = NonZeroU32::new(4_000).expect("positive");
    let mut arena = Arena::new(
        &[],
        &[Den {
            at: cell(98, 101),
            count: 1,
        }],
        kinds,
    );
    let summon = arena.call();
    let key = arena.seen(summon).expect("in view").index;
    arena.facts.clear();

    // The wild monster answers the summon that strikes it, until the summon falls.
    arena.fight_until(|arena| arena.world.summon_of(arena.elf).is_none());

    assert!(arena.facts.contains(&Fact::MonsterDied { to: arena.elf, key }));
    let removed = arena
        .facts
        .iter()
        .any(|fact| matches!(fact, Fact::MonstersDisappeared { keys, .. } if keys.contains(&key)));
    assert!(!removed, "the screen plays the death: {:?}", arena.facts);
    assert_eq!(arena.life_reports().last(), Some(&0));
    assert!(!arena.facts.iter().any(|fact| matches!(fact, Fact::MonsterKilled(_))));
    arena.run(30_000);
    assert_eq!(arena.seen(summon), None);
    assert_eq!(arena.world.monster_sightings(arena.elf).len(), 1);
}

struct Opponent;
impl Combatants for Opponent {
    fn defense(&self, _: PlayerId) -> Option<PlayerDefense> {
        Some(PlayerDefense {
            level: 6,
            defender: Defender {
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

struct GoblinRolls(Vec<(u32, u32)>);
impl Dice for GoblinRolls {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let (expected, roll) = self.0.pop().expect("evidenced roll");
        assert_eq!(sides.get(), expected);
        roll
    }
}

fn fighting_summon(marks: &[(Cell, u8)]) -> (Arena, MonsterId, PlayerCombatTarget) {
    let mut kinds = species();
    kinds[0].min_damage = 9;
    kinds[0].max_damage = 11;
    kinds[0].accuracy = 15;
    kinds[0].level = 3;
    let mut arena = Arena::new(marks, &[], kinds);
    let summon = arena.call();
    let arrival = Arrival {
        name: "Opponent".into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: arena.seen(summon).expect("summon in view").cell,
        facing: Direction::North,
    };
    arena
        .world
        .enter_indexed(arrival, 4800, &mut arena.facts)
        .expect("opponent enters");
    let target = arena.world.target_at(arena.elf, 4800).expect("visible opponent");
    let Target::Player(named) = target else {
        panic!("player target");
    };

    (arena, summon, named)
}

fn enable_pvp(arena: &mut Arena) {
    arena.world.set_versus_rules(Some(VersusRules {
        minimum_level: NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: AutomaticAreaTargets::MonstersOnly,
    }));
}

#[test]
fn a_summon_needs_pvp_and_an_owner_of_level_six_to_hit_a_player() {
    let (mut arena, summon, named) = fighting_summon(&[]);
    let mut empty = GoblinRolls(Vec::new());
    assert_eq!(
        arena
            .world
            .summon_player_strike((summon, named), (6, &Opponent), &mut empty),
        None
    );
    enable_pvp(&mut arena);
    assert_eq!(
        arena
            .world
            .summon_player_strike((summon, named), (5, &Opponent), &mut empty),
        None
    );
}

fn point_at_opponent(arena: &mut Arena, named: PlayerCombatTarget) {
    let order = AttackOrder {
        player: arena.elf,
        target: Target::Player(named),
        action: 0x78,
        facing: Direction::North,
        now: Duration::ZERO,
    };
    let attacker = Attacker {
        level: 6,
        reach: 60,
        ..elf()
    };
    arena
        .world
        .attack(
            order,
            &attacker,
            AttackJudges {
                dice: &mut Lowest,
                pace: &mut Timing(Pace::OnTime),
                combatants: &Opponent,
            },
            &mut arena.facts,
        )
        .expect("the owner points at an eligible target");
}

#[test]
fn a_summon_follows_its_owners_player_target_and_strikes_with_its_own_damage() {
    let (mut arena, summon, named) = fighting_summon(&[]);
    enable_pvp(&mut arena);
    point_at_opponent(&mut arena, named);
    assert_goblin_hits_player(arena, summon, named);
}

#[test]
fn a_summon_can_damage_a_visible_game_master_pointed_out_by_its_owner() {
    let (mut arena, summon, target) = fighting_summon(&[]);
    enable_pvp(&mut arena);
    arena.world.set_game_master(target.player, true);
    point_at_opponent(&mut arena, target);
    assert_goblin_hits_player(arena, summon, target);
}

fn assert_goblin_hits_player(mut arena: Arena, summon: MonsterId, named: PlayerCombatTarget) {
    arena.run(3_000);
    assert!(arena.facts.iter().any(
        |fact| matches!(fact, Fact::SummonPlayerStrike { summon: who, target } if *who == summon && *target == named)
    ));
    let mut dice = GoblinRolls(vec![(3, 0), (15, 3)]);
    let (owner, index, hit) = arena
        .world
        .summon_player_strike((summon, named), (6, &Opponent), &mut dice)
        .expect("the goblin strikes the named player");

    assert!(dice.0.is_empty());
    assert_eq!((owner, index), (arena.elf, 4800));
    assert!(matches!(hit, Hit::Damaged { amount: 6, .. }));
}

struct SameParty;

impl Combatants for SameParty {
    fn defense(&self, player: PlayerId) -> Option<PlayerDefense> {
        Opponent.defense(player)
    }

    fn same_party(&self, _: PlayerId, _: PlayerId) -> bool {
        true
    }
}

#[test]
fn a_summon_stops_attacking_a_player_who_joins_the_owners_party() {
    let (mut arena, summon, target) = fighting_summon(&[]);
    enable_pvp(&mut arena);
    point_at_opponent(&mut arena, target);
    arena.run(3_000);
    assert!(arena.facts.iter().any(
        |fact| matches!(fact, Fact::SummonPlayerStrike { summon: who, target: aimed } if *who == summon && *aimed == target)
    ));

    assert_eq!(
        arena
            .world
            .summon_player_strike((summon, target), (6, &SameParty), &mut GoblinRolls(Vec::new()),),
        None
    );
    arena.facts.clear();
    arena.run(7_000);
    assert!(
        !arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonPlayerStrike { .. } | Fact::MonsterAttacked { .. }))
    );
}

#[test]
fn a_summon_drops_a_player_who_enters_safety_or_leaves_the_owners_view() {
    let safe = cell(HOME.x, HOME.y - 1);
    for refuge in [safe, cell(HOME.x + 20, HOME.y)] {
        let (mut arena, summon, opponent) = fighting_summon(&[(safe, SAFE)]);
        enable_pvp(&mut arena);
        let open = arena.seen(summon).expect("summon in view").cell;
        point_at_opponent(&mut arena, opponent);
        for position in [refuge, open] {
            let location = Location {
                map: MAP,
                cell: position,
                facing: Direction::North,
            };
            arena
                .world
                .relocate(opponent.player, location, &mut arena.facts)
                .expect("opponent moves");
            arena.run(2_000);
        }

        arena.facts.clear();
        arena.run(5_000);
        assert!(
            !arena
                .facts
                .iter()
                .any(|fact| matches!(fact, Fact::SummonPlayerStrike { .. } | Fact::MonsterAttacked { .. })),
            "the summon kept the opponent after it moved to {refuge:?}"
        );
    }
}

mod hit_rules;

#[path = "summon_tests/foreign.rs"]
mod foreign;

#[test]
fn a_murderer_and_their_summon_can_hit_monsters_without_pvp() {
    let mut arena = beside_a_weak_wild();
    arena.world.set_reputation(arena.elf, game::Reputation::Murderer);
    assert!(!arena.world.pvp_enabled());
    arena.swing_at(1);
    assert!(arena.facts.iter().any(|fact| matches!(fact, Fact::AttackResult {
        to, target: 1, hit: Hit::Damaged { amount: 1.., .. }
    } if *to == arena.elf)));
    arena.call();
    let kill = arena.fight_to_a_death();
    assert_eq!(kill.finisher.player, arena.elf);
    assert!(kill.finisher.summoned);
}

struct OneCredit(bool);

impl SwingPace for OneCredit {
    fn admit(&mut self, _: PlayerId, _: Duration) -> Pace {
        if std::mem::replace(&mut self.0, false) {
            Pace::OnTime
        } else {
            Pace::Refused
        }
    }
}

#[test]
fn a_forbidden_map_leaves_the_summon_credit_for_a_valid_map() {
    let mut arena = Arena::empty();
    let mut credit = OneCredit(true);

    arena.place_elf(ICARUS, HOME);
    assert_eq!(
        arena.cast_with_pace(arena.elf, GOBLIN, &mut credit),
        Err(SummonRefusal::ForbiddenMap)
    );
    arena.place_elf(MAP, HOME);

    assert!(matches!(
        arena.cast_with_pace(arena.elf, GOBLIN, &mut credit),
        Ok(SummonOutcome::Arrived { .. })
    ));
}

#[test]
fn an_unknown_summon_species_leaves_the_credit_for_a_known_one() {
    let mut arena = Arena::new(&[], &[], vec![kind(26, "summon_26", 60, 10)]);
    let mut credit = OneCredit(true);

    assert_eq!(
        arena.cast_with_pace(arena.elf, GOBLIN + 1, &mut credit),
        Err(SummonRefusal::UnknownMonster)
    );

    assert!(matches!(
        arena.cast_with_pace(arena.elf, GOBLIN, &mut credit),
        Ok(SummonOutcome::Arrived { .. })
    ));
}

#[test]
fn exhausted_numbers_leave_the_summon_credit_until_one_is_available() {
    let almost_full = [Den {
        at: cell(200, 200),
        count: 4798,
    }];
    let mut arena = Arena::new(&[], &almost_full, species());
    let other = enter(&mut arena.world, "Other Elf", MAP, HOME, &mut arena.facts);
    let mut credit = OneCredit(true);

    assert!(matches!(arena.cast(other, GOBLIN), Ok(SummonOutcome::Arrived { .. })));
    assert_eq!(
        arena.cast_with_pace(arena.elf, GOBLIN, &mut credit),
        Err(SummonRefusal::NoFreeNumber)
    );
    assert_eq!(arena.cast(other, GOBLIN), Ok(SummonOutcome::Dismissed));

    assert!(matches!(
        arena.cast_with_pace(arena.elf, GOBLIN, &mut credit),
        Ok(SummonOutcome::Arrived { .. })
    ));
}
