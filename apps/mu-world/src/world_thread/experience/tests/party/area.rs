//! One area skill that kills two monsters, each with its own members in range.

use super::*;
use crate::world_thread::area::QueuedArea;
use crate::world_thread::{AreaOrder, AreaRequest, Arming};

/// Only two monsters: one beside the leader and one three cells further east.
fn two_apart() -> [Spawn; 2] {
    [101, 104].map(|x| Spawn {
        start: Cell { x, y: 100 },
        end: Cell { x, y: 100 },
        count: NonZeroU16::MIN,
        ..four_of_them()
    })
}

/// Casts the season's Twisting Slash between the two monsters in one turn.
fn slash(arena: &mut Arena) {
    let key = SkillKey("twisting_slash".into());
    let catalog = season_skills();
    let mut book = SkillBook::new(20, BTreeSet::from([key.clone()]));
    assert!(book.learn(&key, 0).is_some());
    let attributes = CombatAttributes {
        level: KNIGHT.1,
        ..knight()
    };
    let combat = PlayerCombat::entering(attributes, 110.0, 20.0)
        .with_experience(0)
        .with_skills(book, catalog.clone());
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    client.combat = Some(combat);
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = catalog;
    let request = AreaRequest {
        player: arena.hero,
        player_index: 1,
        order: AreaOrder::Announce {
            skill: Some(key),
            cell: Cell { x: 102, y: 100 },
            heading: 0,
        },
        arming: Arming {
            shot: Ok(None),
            held: None,
        },
        received: Instant::now(),
    };
    let queued = QueuedArea::admit(&arena.sim.world, request);
    let queue = arena.sim.pending.entry(arena.hero).or_default();
    queue.push_back(Movement::Area(queued));
    arena.turn(1_000);
}

/// The replies of both deaths, the near monster's first whichever died first.
fn near_then_far(band: &mut Band) -> [Reply; 2] {
    let mut replies = [band.worker.evaluate_next(), band.worker.evaluate_next()];
    let experience = band.arena.sim.experience.as_ref().expect("experience");
    replies.sort_by_key(|reply| experience.pending[&reply.ticket.kill].kill.cell.x);
    replies
}

#[test]
fn two_monsters_killed_by_one_area_skill_are_each_shared_with_the_members_in_range() {
    let mut band = Band::among(season_one(), monster(), &[KNIGHT, KNIGHT], &two_apart());
    // Eleven cells from the near monster and eight from the far one.
    band.place(1, MAP, 112, 100);

    slash(&mut band.arena);
    let [near, far] = near_then_far(&mut band);
    band.worker.answer(near);
    band.arena.turn(1_050);

    assert_eq!(band.paid(), [24, 0]);
    assert_eq!(piles(&band.arena), [31]);
    band.worker.answer(far);
    band.arena.turn(1_100);

    assert_eq!(band.paid(), [24 + 14, 14]);
    assert_eq!(piles(&band.arena), [31, 31]);
}
