//! A teleport that gets no turn is still answered, for states a client cannot time.

use game::Cell;

use super::{AT, Arena, Hero};
use crate::world_thread::{Jump, ToWorld};

fn request(arena: &mut Arena, hero: &Hero) {
    arena.sim.handle(ToWorld::Teleport {
        player: hero.player,
        player_index: 1,
        jump: Jump {
            to: Cell { x: AT.x + 2, y: AT.y },
            skill: None,
        },
    });
}

#[tokio::test]
async fn dying_answers_every_jump_that_was_waiting_before_the_death() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    request(&mut arena, &hero);
    request(&mut arena, &hero);

    arena.hit(hero.player, 500);

    // The death is sent after the refusals, so they have all arrived once it has.
    hero.expects(&[0xc1, 5, 0x17, 0, 1]).await;
    let refusals = hero.seen.windows(3).filter(|window| *window == [0xc3, 8, 0x1c]).count();
    assert_eq!(refusals, 2);
}

/// Gate 0 with the cell the character still stands on.
async fn expects_refusal(hero: &mut Hero) {
    hero.expects(&[0xc3, 8, 0x1c, 0, 0, AT.x, AT.y, 3]).await;
}

#[tokio::test]
async fn a_fallen_character_is_refused_a_teleport() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);

    request(&mut arena, &hero);

    expects_refusal(&mut hero).await;
}

#[tokio::test]
async fn a_teleport_during_a_pickup_is_refused() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    assert!(arena.sim.hold_ground_player(hero.player, 1).is_some());

    request(&mut arena, &hero);

    expects_refusal(&mut hero).await;
}

#[tokio::test]
async fn a_teleport_waiting_for_its_turn_is_answered_when_a_pickup_takes_the_player() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    request(&mut arena, &hero);

    assert!(arena.sim.hold_ground_player(hero.player, 1).is_some());

    expects_refusal(&mut hero).await;
}
