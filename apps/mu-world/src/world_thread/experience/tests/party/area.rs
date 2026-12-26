//! One area skill that kills two monsters, each with its own members in range.

use super::*;
use crate::world_thread::area::QueuedArea;
use crate::world_thread::{AreaOrder, AreaRequest, Arming};

/// Leaves only two monsters, one beside the leader and one three cells further east.
fn spread_monsters(band: &mut Band) {
    let spawns = [101, 104].map(|x| Spawn {
        start: Cell { x, y: 100 },
        end: Cell { x, y: 100 },
        count: NonZeroU16::MIN,
        ..four_of_them()
    });
    let world = &mut band.arena.sim.world;
    let omitted = world.set_monsters(&[monster()], &spawns, &mut Lowest);
    assert!(omitted.expect("valid spawns").is_empty());
    // Arriving again shows the leader the new monsters.
    band.place(0, MAP, HERO.x, HERO.y);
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

#[test]
fn two_monsters_killed_by_one_area_skill_are_each_shared_with_the_members_in_range() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    spread_monsters(&mut band);
    // Eleven cells from the near monster and eight from the far one.
    band.place(1, MAP, 112, 100);

    slash(&mut band.arena);
    band.answer(1_050);
    band.answer(1_100);

    assert_eq!(band.paid(), [24 + 14, 14]);
    assert_eq!(piles(&band.arena), [31, 31]);
}
