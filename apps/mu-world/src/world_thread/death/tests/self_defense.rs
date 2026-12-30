use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use game::{Hit, PlayerId, Reputation, SelfDefense, SelfDefenseRules};

use super::summons::{fence_summon_turn, queue_summon_strike, reconnect, summon_opponent_with_life};
use super::{Arena, Hero};
use crate::death::DeathCause;
use crate::world_thread::versus::BlowOrigin;

pub(super) fn enable(arena: &mut Arena) {
    arena.sim.self_defense = Some(SelfDefense::new(SelfDefenseRules {
        duration: Duration::from_secs(30),
        sweep_milliseconds: NonZeroU64::new(1000).unwrap(),
        capacity: NonZeroUsize::new(5).unwrap(),
    }));
}

fn strike(arena: &mut Arena, attacker: PlayerId, victim: PlayerId, amount: u32, origin: BlowOrigin) {
    arena.sim.land_player_blow(
        (attacker, arena.sim.clients[&victim].index.number(), 1),
        victim,
        Hit::Damaged {
            amount,
            critical: false,
            excellent: false,
            ignored_defense: false,
        },
        origin,
    );
}

fn protected(arena: &Arena, killer: &Hero, fallen: &Hero) -> bool {
    arena
        .sim
        .classify_death(fallen.player, DeathCause::Player(killer.player))
        == DeathCause::Retaliation(killer.player)
}

#[tokio::test]
async fn only_the_victim_can_kill_in_self_defense_and_the_death_records_it() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let a = arena.hero("Alice", 1).await;
    let b = arena.hero("Bobby", 2).await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    assert!(!protected(&arena, &a, &b));
    arena.sim.turn(Duration::from_secs(30));
    strike(&mut arena, b.player, a.player, 110, BlowOrigin::Player);
    let death = a.handle.inbox.pop().expect("the player fell");
    assert_eq!(death.cause, DeathCause::Retaliation(b.player));
    assert!(protected(&arena, &b, &a));
    arena.sim.turn(Duration::from_millis(30_999));
    assert!(protected(&arena, &b, &a));
    arena.sim.turn(Duration::from_secs(31));
    assert!(!protected(&arena, &b, &a));
}

#[tokio::test]
async fn only_positive_direct_damage_against_a_rank_below_outlaw_marks_aggression() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let a = arena.hero("Alice", 1).await;
    let b = arena.hero("Bobby", 2).await;
    for rank in [Reputation::Warned, Reputation::Outlaw, Reputation::Murderer] {
        let client = arena.sim.clients.get_mut(&b.player).unwrap();
        client.death = Some(b.handle.clone().ranked(rank));
        strike(&mut arena, a.player, b.player, 0, BlowOrigin::Player);
        assert!(!protected(&arena, &b, &a));
        strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
        assert_eq!(protected(&arena, &b, &a), rank == Reputation::Warned);
        arena.sim.clear_respawned_aggression(a.player);
    }
}

#[tokio::test]
async fn the_summons_kill_keeps_its_owner_without_opening_a_mark() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let a = arena.hero("Alice", 1).await;
    let b = arena.hero("Bobby", 2).await;
    strike(&mut arena, a.player, b.player, 110, BlowOrigin::Summon);
    assert!(!protected(&arena, &b, &a));
    let death = b.handle.inbox.pop().expect("the summon killed the player");
    assert_eq!(death.cause, DeathCause::Player(a.player));
}

#[tokio::test]
async fn lethal_and_nonlethal_bare_hand_hits_on_a_summon_mark_its_owner() {
    for (life, survives) in [(1, false), (100, true)] {
        let (mut arena, owner, attacker, owner_client) =
            summon_opponent_with_life(NonZeroU32::new(life).unwrap()).await;
        enable(&mut arena);
        let index = arena.sim.world.monster_sightings(owner)[0].index;
        queue_summon_strike(&mut arena, attacker.player, index);
        arena.sim.play_movements(Default::default(), &mut Vec::new());
        assert_eq!(arena.sim.world.summon_of(owner).is_some(), survives);
        assert!(protected(&arena, &owner_client, &attacker));
    }
}

#[tokio::test]
async fn a_respawn_removes_the_outgoing_mark_once_on_both_connections() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let mut a = arena.hero("Alice", 1).await;
    let mut b = arena.hero("Bobby", 2).await;
    let mut witness = arena.hero("Witness", 3).await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    assert!(protected(&arena, &b, &a));
    arena.hit(a.player, 500);
    assert!(protected(&arena, &b, &a));
    arena.sim.turn(Duration::from_secs(4));
    assert!(!protected(&arena, &b, &a));
    for (hero, count) in [(&mut a, 1), (&mut b, 1), (&mut witness, 0)] {
        fence_summon_turn(&arena, hero, 0x61).await;
        for text in [
            b"Alice is marked as the aggressor against Bobby.\0".as_slice(),
            b"The self-defense mark against Alice has ended.\0".as_slice(),
        ] {
            assert_eq!(
                hero.seen.windows(text.len()).filter(|window| *window == text).count(),
                count
            );
        }
    }
}

#[tokio::test]
async fn a_reconnection_keeps_the_deadline_and_a_new_entry_has_no_old_marks() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let a = arena.hero("Alice", 1).await;
    let mut b = arena.hero("Bobby", 2).await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.detach(a.player);
    arena.sim.turn(Duration::from_secs(29));
    let _socket = reconnect(&mut arena, a.player).await;
    arena.sim.turn(Duration::from_secs(30));
    assert!(protected(&arena, &b, &a));
    arena.sim.turn(Duration::from_secs(31));
    assert!(!protected(&arena, &b, &a));
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.leave(a.player);
    fence_summon_turn(&arena, &mut b, 0x62).await;
    let ended = b"The self-defense mark against Alice has ended.\0";
    assert_eq!(b.seen.windows(ended.len()).filter(|window| *window == ended).count(), 2);
    let next = arena.hero("Alice", 1).await;
    assert!(!protected(&arena, &b, &next));
}
