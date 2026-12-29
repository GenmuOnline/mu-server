//! A shot held for its ammunition kills with the level its owner has by then.

use game::Progress;
use game::ammunition::Shot;
use game::skills::SkillDamage;

use super::*;
use crate::world_thread::{Arming, EquipmentChange};

const ELF: Member = ("fairy_elf", 10);

fn arrow() -> SkillKind {
    SkillKind {
        key: SkillKey("test_arrow".into()),
        client: ClientSkill { number: 24 },
        classes: vec![ClassRequirement {
            key: ClassKey("fairy_elf".into()),
            promoted: false,
        }],
        requires: Default::default(),
        mana: 0,
        ag: 0,
        range: 6,
        target: SkillTarget::Enemy,
        action: SkillAction::Damage(SkillDamage::Bow {
            percent: 100,
            element: None,
        }),
    }
}

/// The values of the leader with a bow, and the Zen their excellent armor adds.
fn archer(zen_bonus_percent: u32) -> CombatAttributes {
    CombatAttributes {
        level: ELF.1,
        reach: WeaponReach::Bow,
        zen_bonus_percent,
        ..knight()
    }
}

/// The leader changes armor, as the session tells the world.
fn wear_zen_armor(arena: &mut Arena, percent: u32) {
    arena.sim.handle(ToWorld::EquipmentChanged {
        player: arena.hero,
        change: EquipmentChange {
            equipment: crate::profile::EMPTY_APPEARANCE,
            changes: Vec::new(),
            attributes: archer(percent),
            skills: Vec::new(),
        },
    });
    arena.sim.set_weapon_items(arena.hero, bow_identity());
}

fn bow_identity() -> crate::wear::WeaponItems {
    [
        None,
        Some((
            storage::ItemId::from_u128(1),
            game::items::ClientItem {
                group: 4,
                number: 0,
                level: None,
            },
        )),
    ]
}

/// Gives the leader a bow and a skill that shoots at one monster.
fn arm(arena: &mut Arena) {
    let key = arrow().key;
    let mut catalog = SkillCatalog::default();
    catalog.insert(arrow()).expect("one skill");
    let catalog = Arc::new(catalog);
    let mut book = SkillBook::new(20, BTreeSet::from([key.clone()]));
    assert!(book.learn(&key, 0).is_some());
    let mut combat = PlayerCombat::entering(archer(0), 110.0, 20.0)
        .with_experience(0)
        .of_class(ELF.0)
        .with_skills(book, catalog.clone());
    combat.set_weapon_items(bow_identity());
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    client.combat = Some(combat);
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = catalog;
}

/// Announces the shot, which then waits for its arrow.
fn hold_shot(arena: &mut Arena) {
    let (held, mut accepted) = oneshot::channel();
    let request = CastRequest {
        player: arena.hero,
        player_index: 1,
        skill: Some(arrow().key),
        target: 1,
        received: Instant::now(),
    };
    let arming = Arming {
        shot: Ok(Some(Shot { slot: 0, remaining: 0 })),
        held: Some(held),
    };
    let cast = QueuedCast::admit(&arena.sim.world, request).armed(arming);
    push(arena, Movement::Cast(cast));
    arena.turn(1_000);
    assert_eq!(accepted.try_recv(), Ok(()), "the shot waits for its arrow");
}

fn push(arena: &mut Arena, movement: Movement) {
    arena.sim.pending.entry(arena.hero).or_default().push_back(movement);
}

fn reach_level(arena: &mut Arena, level: u16) {
    let progress = Progress {
        level,
        experience: 0,
        unspent_stat_points: 0,
    };
    assert!(arena.sim.world.set_progress(arena.hero, progress));
}

#[test]
fn a_held_shot_is_judged_with_the_finishers_level_when_it_kills() {
    let strong = MonsterKind { level: 65, ..monster() };
    let mut band = Band::facing(season_one(), strong, &[ELF, KNIGHT]);
    arm(&mut band.arena);
    hold_shot(&mut band.arena);
    reach_level(&mut band.arena, 11);
    push(
        &mut band.arena,
        Movement::Loose {
            announced: false,
            projectile: crate::world_thread::PaidProjectile {
                weapon: storage::ItemId::from_u128(1),
                grade: 0,
            },
        },
    );
    band.arena.turn(1_100);
    reach_level(&mut band.arena, 20);

    band.answer(1_150);
    band.wait_for_zen(1_100);

    assert_eq!(band.paid(), [889, 808]);
    assert_eq!(piles(&band.arena), [1_422]);
}

/// The Zen left by a shot announced with one bonus and landed with another.
fn zen_of_a_shot_across_an_armor_change(announced: u32, landing: u32) -> Vec<u32> {
    let mut band = Band::of(season_one(), &[ELF, KNIGHT]);
    arm(&mut band.arena);
    wear_zen_armor(&mut band.arena, announced);
    hold_shot(&mut band.arena);
    wear_zen_armor(&mut band.arena, landing);
    push(
        &mut band.arena,
        Movement::Loose {
            announced: false,
            projectile: crate::world_thread::PaidProjectile {
                weapon: storage::ItemId::from_u128(1),
                grade: 0,
            },
        },
    );
    band.arena.turn(1_100);
    // Changing back while the experience is awaited no longer counts.
    wear_zen_armor(&mut band.arena, announced);

    band.answer(1_150);
    band.wait_for_zen(1_100);

    piles(&band.arena)
}

#[test]
fn a_held_shot_drops_zen_with_the_bonus_worn_when_it_kills() {
    assert_eq!(zen_of_a_shot_across_an_armor_change(0, 40), [40]);
}

#[test]
fn a_held_shot_loses_the_zen_bonus_taken_off_before_it_kills() {
    assert_eq!(zen_of_a_shot_across_an_armor_change(40, 0), [31]);
}
