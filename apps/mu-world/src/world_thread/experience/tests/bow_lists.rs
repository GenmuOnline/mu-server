//! A list paid with the last arrow, against the bow being taken off before its turn.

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

/// An elf with a bow who has just announced on the four monsters.
fn announced() -> (Arena, Worker) {
    let (experience, jobs, replies) = Experience::new(Arc::new(season_one()), &budget(8));
    let mut arena = arena_as(experience, monster(), "fairy_elf");
    let generation = season_skills();
    let mut book = SkillBook::new(20, BTreeSet::from([penetration()]));
    assert!(book.learn(&penetration(), 0).is_some());
    let combat = PlayerCombat::entering(archer(WeaponReach::Bow), 110.0, 20.0)
        .of_class("fairy_elf")
        .with_skills(book, generation.clone());
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    client.combat = Some(combat);
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = generation;
    let order = AreaOrder::Announce {
        skill: Some(penetration()),
        cell: Cell { x: 101, y: 100 },
        heading: 0,
    };
    queue(&mut arena, order, Ok(Some(Shot { slot: 0, remaining: 0 })));
    arena.turn(1_000);
    let combat = arena.sim.clients[&arena.hero].combat.as_ref().expect("combat");
    assert_eq!(combat.vitals().mana.units(), 13, "Penetration must be paid first");
    (arena, Worker { jobs, replies })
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
    arena
        .sim
        .pending
        .entry(arena.hero)
        .or_default()
        .push_back(Movement::Area(queued));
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
