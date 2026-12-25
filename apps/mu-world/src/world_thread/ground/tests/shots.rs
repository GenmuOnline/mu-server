//! A shot on its way to the world, against what happens to the player meanwhile.

use std::collections::BTreeSet;
use std::num::NonZeroU8;
use std::time::Instant;

use game::ammunition::Shot;
use game::items::ClassRequirement;
use game::recovery::Amount;
use game::skills::{
    AreaLimits, ClientSkill, SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillRequirements,
    SkillTarget,
};
use game::{AttackReachRules, AttackSpeedMode, AttackSpeedRules, CombatAttributes, CountedHands, WeaponReach};

use super::*;
use crate::combat::PlayerCombat;
use crate::world_thread::{AreaOrder, AreaRequest, Arming, AttackRules, EquipmentChange, LooseRequest};

fn bow_skill() -> SkillKey {
    SkillKey("triple_shot".to_owned())
}

/// A bow skill the hero of the floor may use.
fn catalog() -> Arc<SkillCatalog> {
    let mut catalog = SkillCatalog::default();
    let kind = SkillKind {
        key: bow_skill(),
        client: ClientSkill { number: 24 },
        requires: SkillRequirements::default(),
        mana: 5,
        ag: 0,
        range: 6,
        classes: vec![ClassRequirement {
            key: ClassKey("dark_knight".to_owned()),
            promoted: false,
        }],
        target: SkillTarget::Listed { radius: 8 },
        action: SkillAction::Damage(SkillDamage::Bow {
            percent: 100,
            element: None,
        }),
    };
    catalog.insert(kind).expect("one skill");
    Arc::new(catalog)
}

fn rules(skills: Arc<SkillCatalog>) -> AttackRules {
    let tenths = |value| NonZeroU8::new(value).expect("a positive reach");
    let ms = Duration::from_millis;
    let speed = AttackSpeedRules::new(
        AttackSpeedMode::Observe,
        NonZeroU8::MIN,
        ms(800),
        Duration::ZERO,
        ms(200),
    );
    AttackRules {
        speed: speed.expect("valid rules"),
        reach: AttackReachRules {
            hand: tenths(18),
            spear: tenths(22),
            bow: tenths(60),
        },
        skills,
        area_skills: AreaLimits {
            window: ms(8000),
            lists_per_cast: 5,
            targets_per_list: 5,
        },
    }
}

fn attributes() -> CombatAttributes {
    CombatAttributes {
        level: 7,
        right_hand: [40, 70],
        left_hand: [40, 70],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Bow,
        magic_damage: [1, 2],
        energy: 10,
        magic_rise: 0,
        attack_rating: 1_000,
        defense: 3,
        dodge: 6,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        zen_bonus_percent: 0,
        damage_bonus: 0,
        resistances: [0; 4],
        substitutions: Default::default(),
        max_health: 110.0,
        max_mana: 20.0,
        max_ag: 25,
    }
}

fn turn(floor: &mut Floor, milliseconds: u64) {
    assert!(
        floor
            .handle
            .send(ToWorld::Time(Duration::from_millis(milliseconds)))
            .is_ok()
    );
    floor.run_inbox();
}

/// A floor whose hero holds a bow skill and twenty of mana.
async fn armed_floor() -> Floor {
    let mut floor = Floor::new(1).await;
    let skills = catalog();
    let mut book = SkillBook::new(20, BTreeSet::from([bow_skill()]));
    assert!(book.learn(&bow_skill(), 0).is_some());
    let combat = PlayerCombat::entering(attributes(), 110.0, 20.0).with_skills(book, Arc::clone(&skills));
    floor.sim.clients.get_mut(&floor.player).expect("the hero").combat = Some(combat);
    floor.sim.attacks.rules = Some(rules(skills));
    floor
}

/// An announcement that the session receives now, with an arrow in hand.
fn announcement(floor: &Floor, held: Option<oneshot::Sender<()>>) -> AreaRequest {
    AreaRequest {
        player: floor.player,
        player_index: INDEX,
        order: AreaOrder::Announce {
            skill: Some(bow_skill()),
            cell: HERO,
            heading: 0,
        },
        arming: Arming {
            shot: Ok(Some(Shot { slot: 0, remaining: 3 })),
            held,
        },
        received: Instant::now(),
    }
}

fn ask_to_cast(floor: &mut Floor, request: AreaRequest) {
    assert!(floor.handle.send(ToWorld::Area(request)).is_ok());
    floor.run_inbox();
}

/// A floor whose hero announced with an arrow to spend, and was told to spend it.
async fn held_shot() -> Floor {
    let mut floor = armed_floor().await;
    let (held, mut accepted) = oneshot::channel();
    let request = announcement(&floor, Some(held));
    ask_to_cast(&mut floor, request);
    turn(&mut floor, 1_000);
    assert_eq!(accepted.try_recv(), Ok(()));
    floor
}

/// The session stored the spent arrow.
fn confirm(floor: &mut Floor) {
    let request = LooseRequest {
        player: floor.player,
        player_index: INDEX,
        emptied: None,
        announced: true,
    };
    assert!(floor.handle.send(ToWorld::Loose(request)).is_ok());
    floor.run_inbox();
}

fn reserve(floor: &mut Floor) {
    assert!(floor.sim.hold_ground_player(floor.player, INDEX).is_some());
}

fn mana(floor: &Floor) -> Amount {
    let client = &floor.sim.clients[&floor.player];
    client.combat.as_ref().expect("combat").vitals().mana
}

fn take_the_bow_off(floor: &mut Floor) {
    let change = EquipmentChange {
        equipment: crate::profile::EMPTY_APPEARANCE,
        changes: Vec::new(),
        attributes: CombatAttributes {
            reach: WeaponReach::Hand,
            ..attributes()
        },
        skills: Vec::new(),
    };
    let player = floor.player;
    assert!(floor.handle.send(ToWorld::EquipmentChanged { player, change }).is_ok());
    floor.run_inbox();
}

#[tokio::test]
async fn a_waiting_skill_is_not_cast_once_the_bow_is_taken_off() {
    let mut floor = armed_floor().await;
    let asked = announcement(&floor, None);
    ask_to_cast(&mut floor, asked);

    take_the_bow_off(&mut floor);
    turn(&mut floor, 1_000);

    assert_eq!(mana(&floor), Amount::from_units(20));
}

#[tokio::test]
async fn a_held_shot_has_no_effect_once_the_bow_is_taken_off() {
    let mut floor = held_shot().await;

    confirm(&mut floor);
    take_the_bow_off(&mut floor);
    turn(&mut floor, 1_100);

    assert_eq!(mana(&floor), Amount::from_units(20));
}

#[tokio::test]
async fn a_confirmed_shot_waiting_for_its_turn_survives_a_reservation() {
    let mut floor = held_shot().await;

    confirm(&mut floor);
    reserve(&mut floor);
    turn(&mut floor, 1_100);

    assert_eq!(mana(&floor), Amount::from_units(15));
}

#[tokio::test]
async fn a_shot_confirmed_while_the_player_is_reserved_still_takes_effect() {
    let mut floor = held_shot().await;

    reserve(&mut floor);
    confirm(&mut floor);
    turn(&mut floor, 1_100);

    assert_eq!(mana(&floor), Amount::from_units(15));
}

#[tokio::test]
async fn a_skill_asked_before_a_move_to_another_map_is_not_cast_there() {
    let mut floor = armed_floor().await;
    let asked = announcement(&floor, None);
    let target = floor.staff_target();
    let mut moved = floor.queue_move(target, ELSEWHERE);

    ask_to_cast(&mut floor, asked);
    turn(&mut floor, 1_000);
    assert_eq!(moved.try_recv().ok(), Some(true));
    assert_eq!(mana(&floor), Amount::from_units(20));

    // The one place for a waiting request is free again, and the new map casts as usual.
    let fresh = announcement(&floor, None);
    ask_to_cast(&mut floor, fresh);
    turn(&mut floor, 2_000);
    assert_eq!(mana(&floor), Amount::from_units(15));
}

#[tokio::test]
async fn a_skill_asked_before_a_move_within_the_map_is_still_cast() {
    let mut floor = armed_floor().await;
    let asked = announcement(&floor, None);
    let target = floor.staff_target();
    let mut moved = floor.queue_move(target, MAP);

    ask_to_cast(&mut floor, asked);
    turn(&mut floor, 1_000);

    assert_eq!(moved.try_recv().ok(), Some(true));
    assert_eq!(mana(&floor), Amount::from_units(15));
}
