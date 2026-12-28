//! A support skill asked by a player: who may be named, what is refused and what it costs.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

mod engagement_rules;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use game::ammunition::NoAmmunition;
use game::items::{ClassRequirement, Requirements};
use game::recovery::{Amount, Shortage, Vitals};
use game::skills::{
    AreaLimits, ClientSkill, Quantity, Restored, SkillAction, SkillBook, SkillCatalog, SkillKey, SkillKind, SkillPlace,
    SkillRequirements, SkillTarget, Terms,
};
use game::{
    Aid, Aided, Arrival, AttackRefusal, Attacker, Bearer, CastRefusal, CastTarget, Caster, Cell, ClassKey,
    CountedHands, DamageRange, Direction, Fact, Location, MapNumber, MapRules, Pace, PhysicalDamage, PlayerId,
    PlayerTarget, ShareMode, Substitutions, Support, SupportOrder, SupportRefusal, SwingPace, Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const AWAY: MapNumber = MapNumber(1);
const HEAL: &str = "heal";

/// Attack turns that never come back.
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

fn enter(world: &mut World, index: u16, x: u8) -> PlayerId {
    let arrival = Arrival {
        name: format!("elf{index}"),
        class: ClassKey("fairy_elf".to_owned()),
        map: MAP,
        cell: Cell { x, y: 100 },
        facing: Direction::South,
    };
    world
        .enter_indexed(arrival, index, &mut Vec::new())
        .expect("open terrain")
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

fn heal_kind() -> SkillKind {
    SkillKind {
        key: SkillKey(HEAL.to_owned()),
        client: ClientSkill { number: 26 },
        classes: vec![ClassRequirement {
            key: ClassKey("fairy_elf".to_owned()),
            promoted: false,
        }],
        requires: SkillRequirements::default(),
        mana: 20,
        ag: 0,
        range: 6,
        target: SkillTarget::Ally,
        action: SkillAction::Support(Support::Heal(flat(5))),
    }
}

/// The elf numbered 1 at x 100, with a friend numbered 2 at `friend`.
struct Scene {
    world: World,
    elf: PlayerId,
    friend: PlayerId,
    catalog: SkillCatalog,
    book: SkillBook,
    mana: u32,
}

impl Scene {
    fn new(friend: u8) -> Self {
        let rules = || MapRules {
            terrain: Terrain::new(Box::new([0; 65_536])),
            view_cells: 8,
            step: Duration::from_millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        };
        let mut world = World::new(
            BTreeMap::from([(MAP, rules()), (AWAY, rules())]),
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let elf = enter(&mut world, 1, 100);
        let friend = enter(&mut world, 2, friend);
        let heal = SkillKey(HEAL.to_owned());
        let mut book = SkillBook::new(20, BTreeSet::from([heal.clone()]));
        let place = SkillPlace {
            position: 0,
            skill: heal,
            level: 0,
        };
        assert_eq!(book.restore(place), Restored::Listed);
        let mut catalog = SkillCatalog::default();
        catalog.insert(heal_kind()).expect("one skill");
        Self {
            world,
            elf,
            friend,
            catalog,
            book,
            mana: 100,
        }
    }

    /// The player that number names to the elf now.
    fn aim(&self, number: u16) -> PlayerTarget {
        self.world.player_at(self.elf, 1, number).expect("in view")
    }

    fn cast(&mut self, receiver: PlayerTarget, turns: &mut Turns) -> (Result<Aided, CastRefusal>, Vec<Fact>) {
        let hand = DamageRange { min: 1, max: 2 };
        let attacker = Attacker {
            alive: true,
            life: 60.0,
            level: 1,
            attack_rating: 1,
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
        };
        let caster = Caster {
            attacker: &attacker,
            wizardry: None,
            energy: 0,
            vitals: Vitals::new(60, self.mana, 20),
            book: &self.book,
            skills: &self.catalog,
            limits: AreaLimits {
                window: Duration::from_secs(8),
                lists_per_cast: 5,
                targets_per_list: 5,
            },
            shot: Err(NoAmmunition),
        };
        let bearer = Bearer {
            stats: Requirements::default(),
            receiver_base_health: 60.0,
            left_hand: None,
        };
        let skill = SkillKey(HEAL.to_owned());
        let order = SupportOrder {
            player: self.elf,
            skill: &skill,
            receiver,
            now: Duration::ZERO,
        };
        let mut facts = Vec::new();
        let outcome = self.world.cast_support(order, (&caster, bearer), (turns, &mut facts));
        (outcome, facts)
    }
}

fn shown(to: PlayerId, who: PlayerId, receiver: PlayerId) -> Fact {
    Fact::SkillCast {
        to,
        who,
        skill: SkillKey(HEAL.to_owned()),
        target: CastTarget::Player(receiver),
        succeeded: true,
    }
}

#[test]
fn a_heal_is_paid_and_shown_to_the_elf_and_those_who_see_her() {
    let mut scene = Scene::new(101);

    let (outcome, facts) = scene.cast(scene.aim(2), &mut Turns(1));

    let aided = outcome.expect("accepted");
    assert_eq!((aided.aid, aided.paid.mana), (Aid::Heal(5), Amount::from_units(80)));
    let shown = [scene.elf, scene.friend].map(|to| shown(to, scene.elf, scene.friend));
    assert_eq!(facts, shown);
}

#[test]
fn a_receiver_who_cannot_see_the_elf_is_still_told_the_cast_succeeded() {
    let mut scene = Scene::new(105);
    let caster_at = |map| Location {
        map,
        cell: Cell { x: 100, y: 100 },
        facing: Direction::South,
    };
    scene
        .world
        .relocate(scene.elf, caster_at(AWAY), &mut Vec::new())
        .expect("caster leaves");
    for index in 3..=77 {
        enter(&mut scene.world, index, 109);
    }
    scene
        .world
        .relocate(scene.elf, caster_at(MAP), &mut Vec::new())
        .expect("caster returns");

    assert!(!scene.world.player_observers(scene.elf).contains(&scene.friend));
    let (outcome, facts) = scene.cast(scene.aim(2), &mut Turns(1));
    outcome.expect("accepted");
    assert_eq!(
        facts,
        [scene.elf, scene.friend].map(|to| shown(to, scene.elf, scene.friend))
    );
}

/// The refused cast shows nothing and leaves the only attack turn for the next one.
fn assert_refused_without_cost(scene: &mut Scene, target: PlayerTarget, refusal: CastRefusal) {
    let mut turns = Turns(1);

    let (outcome, facts) = scene.cast(target, &mut turns);

    assert_eq!(outcome.map(|aided| aided.aid), Err(refusal));
    assert_eq!(facts, []);
    assert_eq!(turns.0, 1);
}

#[test]
fn a_skill_the_elf_does_not_hold_is_refused() {
    let mut scene = Scene::new(101);
    scene.book = SkillBook::new(20, BTreeSet::new());
    let target = scene.aim(2);

    assert_refused_without_cost(&mut scene, target, CastRefusal::UnknownSkill);
}

#[test]
fn a_friend_seven_cells_away_is_past_the_range_of_heal() {
    let mut scene = Scene::new(107);
    let target = scene.aim(2);

    assert_refused_without_cost(&mut scene, target, CastRefusal::Attack(AttackRefusal::OutOfRange));
}

/// The friend is named, something happens to them, and only then does the cast get its turn.
fn assert_refused_after(happening: impl FnOnce(&mut World, PlayerId), refusal: SupportRefusal) {
    let mut scene = Scene::new(101);
    let target = scene.aim(2);
    happening(&mut scene.world, scene.friend);

    assert_refused_without_cost(&mut scene, target, CastRefusal::Support(refusal));
}

#[test]
fn a_friend_without_a_connection_is_refused() {
    assert_refused_after(
        |world, friend| world.set_connected(friend, false),
        SupportRefusal::ReceiverChanged,
    );
}

#[test]
fn a_friend_who_died_and_stood_up_is_not_the_one_aimed_at() {
    let happening = |world: &mut World, friend| {
        world.set_fallen(friend, true);
        world.set_fallen(friend, false);
    };

    assert_refused_after(happening, SupportRefusal::ReceiverChanged);
}

#[test]
fn a_friend_who_came_back_on_another_connection_is_not_the_one_aimed_at() {
    let happening = |world: &mut World, friend| {
        world.set_connected(friend, false);
        world.set_connected(friend, true);
    };

    assert_refused_after(happening, SupportRefusal::ReceiverChanged);
}

#[test]
fn a_friend_who_left_the_map_and_returned_is_not_the_one_aimed_at() {
    let happening = |world: &mut World, friend| {
        for map in [AWAY, MAP] {
            let to = Location {
                map,
                cell: Cell { x: 101, y: 100 },
                facing: Direction::South,
            };
            world.relocate(friend, to, &mut Vec::new()).expect("open terrain");
        }
    };

    assert_refused_after(happening, SupportRefusal::ReceiverChanged);
}

#[test]
fn a_shortage_of_mana_takes_the_turn_and_shows_nothing() {
    let mut scene = Scene::new(101);
    scene.mana = 19;
    let mut turns = Turns(1);

    let (outcome, facts) = scene.cast(scene.aim(2), &mut turns);

    assert_eq!(
        outcome.map(|aided| aided.aid),
        Err(CastRefusal::Shortage(Shortage::Mana))
    );
    assert_eq!((facts, turns.0), (Vec::new(), 0));
}

#[test]
fn a_heal_that_comes_too_fast_is_refused() {
    let mut scene = Scene::new(101);

    let (outcome, facts) = scene.cast(scene.aim(2), &mut Turns(0));

    assert_eq!(
        outcome.map(|aided| aided.aid),
        Err(CastRefusal::Attack(AttackRefusal::TooFast))
    );
    assert_eq!(facts, []);
}

#[test]
fn a_number_names_the_player_themselves_or_one_in_view() {
    let scene = Scene::new(101);

    let named = [1, 2, 3].map(|number| scene.world.player_at(scene.elf, 1, number).map(|target| target.player));

    assert_eq!(named, [Some(scene.elf), Some(scene.friend), None]);
}

// After a return the connection has a number of its own, and others keep seeing the first one.
#[test]
fn a_returned_player_names_themselves_by_their_new_number_only() {
    let scene = Scene::new(101);

    let named = [3, 1].map(|number| scene.world.player_at(scene.elf, 3, number).map(|target| target.player));

    assert_eq!(named, [Some(scene.elf), None]);
}

#[test]
fn a_number_does_not_name_a_player_out_of_view_or_without_a_connection() {
    let far = Scene::new(120);
    let mut gone = Scene::new(101);
    gone.world.set_connected(gone.friend, false);

    assert_eq!(far.world.player_at(far.elf, 1, 2), None);
    assert_eq!(gone.world.player_at(gone.elf, 1, 2), None);
}

mod hit_rules;
