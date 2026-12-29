//! A list paid with the last arrow, against what happens to the player before its turn.

use game::MonsterTarget;
use game::ammunition::{NoAmmunition, Shot};

use super::*;
use crate::world_thread::area::QueuedArea;
use crate::world_thread::{AreaOrder, AreaRequest, Arming, EquipmentChange};

fn penetration() -> SkillKey {
    SkillKey("penetration".to_owned())
}

fn archer(reach: WeaponReach) -> CombatAttributes {
    CombatAttributes {
        level: 130,
        reach,
        ..knight()
    }
}

fn announcement() -> AreaOrder {
    AreaOrder::Announce {
        skill: Some(penetration()),
        cell: Cell { x: 101, y: 100 },
        heading: 0,
    }
}

/// An elf with a bow and the skill that shoots at a list.
fn elf() -> (Arena, Worker) {
    let (experience, jobs, replies) = Experience::new(Arc::new(season_one()), &budget(8));
    let mut arena = arena_as(experience, monster(), "fairy_elf");
    let generation = season_skills();
    let mut book = SkillBook::new(20, BTreeSet::from([penetration()]));
    assert!(book.learn(&penetration(), 0).is_some());
    let mut combat = PlayerCombat::entering(archer(WeaponReach::Bow), 110.0, 20.0)
        .of_class("fairy_elf")
        .with_skills(book, generation.clone());
    let bow = game::items::ClientItem {
        group: 4,
        number: 0,
        level: None,
    };
    combat.set_weapon_items([None, Some((storage::ItemId::from_u128(1), bow))]);
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    client.combat = Some(combat);
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = generation;
    (arena, Worker { jobs, replies })
}

/// An elf with a bow who has just announced on the four monsters.
fn announced() -> (Arena, Worker) {
    let (mut arena, worker) = elf();
    queue(&mut arena, announcement(), Ok(Some(Shot { slot: 0, remaining: 0 })));
    arena.turn(1_000);
    assert_eq!(mana(&arena), 13, "Penetration must be paid first");
    (arena, worker)
}

fn mana(arena: &Arena) -> u32 {
    let combat = arena.sim.clients[&arena.hero].combat.as_ref().expect("combat");
    combat.vitals().mana.units()
}

fn queue(arena: &mut Arena, order: AreaOrder, shot: Result<Option<Shot>, NoAmmunition>) {
    let request = AreaRequest {
        player: arena.hero,
        player_index: 1,
        order,
        arming: Arming { shot, held: None },
        received: Instant::now(),
    };
    let queued = QueuedArea::admit(&arena.sim.world, request);
    push(arena, Movement::Area(queued));
}

fn push(arena: &mut Arena, movement: Movement) {
    arena.sim.pending.entry(arena.hero).or_default().push_back(movement);
}

/// Queues the list the session read with an empty quiver.
fn list_all(arena: &mut Arena) -> Vec<MonsterTarget> {
    let order = AreaOrder::Hits {
        skill: Some(penetration()),
        targets: vec![1, 2, 3, 4],
    };
    queue(arena, order, Err(NoAmmunition));
    (1..=4)
        .filter_map(|number| arena.sim.world.monster_at(arena.hero, number))
        .collect()
}

fn alive(arena: &Arena, targets: &[MonsterTarget]) -> usize {
    targets
        .iter()
        .filter(|&&target| arena.sim.world.monster_defense(target).is_some())
        .count()
}

#[test]
fn a_list_paid_with_the_last_arrow_hits_while_the_bow_is_still_on() {
    let (mut arena, _worker) = announced();
    let targets = list_all(&mut arena);

    arena.turn(1_100);

    assert_eq!(targets.len(), 4);
    assert_eq!(alive(&arena, &targets), 0, "each monster has one life and no evasion");
}

#[test]
fn a_waiting_list_does_not_hit_once_the_bow_is_taken_off() {
    let (mut arena, _worker) = announced();
    let targets = list_all(&mut arena);

    let change = EquipmentChange {
        equipment: crate::profile::EMPTY_APPEARANCE,
        changes: Vec::new(),
        attributes: archer(WeaponReach::Hand),
        skills: Vec::new(),
    };
    arena.sim.handle(ToWorld::EquipmentChanged {
        player: arena.hero,
        change,
    });
    arena.turn(1_100);

    assert_eq!(targets.len(), 4);
    assert_eq!(alive(&arena, &targets), 4);
}

#[test]
fn a_reservation_keeps_the_waiting_list_of_a_paid_shot_and_drops_a_new_announcement() {
    let (mut arena, _worker) = announced();
    queue(&mut arena, announcement(), Ok(Some(Shot { slot: 0, remaining: 0 })));
    let targets = list_all(&mut arena);

    arena.sim.stop_reserved_walk(arena.hero);
    arena.turn(2_000);
    arena.turn(2_100);

    assert_eq!(mana(&arena), 13, "nothing new is cast");
    assert_eq!(targets.len(), 4);
    assert_eq!(alive(&arena, &targets), 0);
}

#[test]
fn a_reservation_keeps_a_spent_shot_ahead_of_its_list() {
    let (mut arena, _worker) = elf();
    let (held, mut accepted) = oneshot::channel();
    let request = AreaRequest {
        player: arena.hero,
        player_index: 1,
        order: announcement(),
        arming: Arming {
            shot: Ok(Some(Shot { slot: 0, remaining: 0 })),
            held: Some(held),
        },
        received: Instant::now(),
    };
    let queued = QueuedArea::admit(&arena.sim.world, request);
    push(&mut arena, Movement::Area(queued));
    arena.turn(1_000);
    assert_eq!(accepted.try_recv(), Ok(()));
    push(
        &mut arena,
        Movement::Loose {
            announced: true,
            projectile: crate::world_thread::PaidProjectile {
                weapon: storage::ItemId::from_u128(1),
                grade: 0,
            },
        },
    );
    let targets = list_all(&mut arena);

    arena.sim.stop_reserved_walk(arena.hero);
    // The test world takes one movement of each player a turn.
    arena.turn(1_100);
    arena.turn(1_200);

    assert_eq!(mana(&arena), 13);
    assert_eq!(targets.len(), 4);
    assert_eq!(alive(&arena, &targets), 0);
}
