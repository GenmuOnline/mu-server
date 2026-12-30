use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use game::{Hit, PlayerId, Reputation, SelfDefense, SelfDefenseRules};

use super::summons::{fence_summon_turn, queue_bare_attack, reconnect, summon_opponent_with_life};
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
        queue_bare_attack(&mut arena, attacker.player, index);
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

const PRIVATE_START: &[u8] = b"A self-defense mark has been recorded.\0";
const PRIVATE_END: &[u8] = b"A self-defense mark has ended.\0";

fn notice_count(hero: &Hero, text: &[u8]) -> usize {
    hero.seen.windows(text.len()).filter(|bytes| *bytes == text).count()
}

#[tokio::test]
async fn hitting_a_hidden_owners_summon_keeps_the_owner_private_even_on_exit() {
    for reveal_before_exit in [false, true] {
        let (mut arena, owner, mut attacker, mut owner_client) =
            summon_opponent_with_life(NonZeroU32::new(100).unwrap()).await;
        enable(&mut arena);
        let index = arena.sim.world.monster_sightings(owner)[0].index;
        assert!(arena.sim.world.set_hidden(owner, true, &mut Vec::new()));
        queue_bare_attack(&mut arena, attacker.player, index);
        arena.sim.play_movements(Default::default(), &mut Vec::new());
        assert!(protected(&arena, &owner_client, &attacker));
        fence_summon_turn(&arena, &mut owner_client, 0x65).await;
        assert_eq!(
            notice_count(&owner_client, b"Bobby is marked as the aggressor against Alice.\0"),
            1
        );

        if reveal_before_exit {
            assert!(arena.sim.world.set_hidden(owner, false, &mut Vec::new()));
        }
        arena.sim.leave(owner);
        fence_summon_turn(&arena, &mut attacker, 0x65).await;
        assert_eq!(notice_count(&attacker, PRIVATE_START), 1);
        assert_eq!(notice_count(&attacker, PRIVATE_END), 1);
        assert_eq!(
            notice_count(&attacker, b"Bobby is marked as the aggressor against Alice.\0"),
            0
        );
        assert!(!protected(&arena, &owner_client, &attacker));
    }
}

#[tokio::test]
async fn a_hidden_aggressor_stays_private_when_the_mark_expires_or_they_respawn() {
    for respawn in [false, true] {
        let mut arena = Arena::new().await;
        enable(&mut arena);
        let mut a = arena.hero("Alice", 1).await;
        let mut b = arena.hero("Bobby", 2).await;
        assert!(arena.sim.world.set_hidden(a.player, true, &mut Vec::new()));
        strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
        assert!(protected(&arena, &b, &a));
        if respawn {
            arena.hit(a.player, 500);
            arena.sim.turn(Duration::from_secs(4));
        } else {
            arena.sim.turn(Duration::from_secs(31));
        }
        fence_summon_turn(&arena, &mut a, 0x66).await;
        fence_summon_turn(&arena, &mut b, 0x66).await;
        assert_eq!(
            notice_count(&a, b"Alice is marked as the aggressor against Bobby.\0"),
            1
        );
        assert_eq!(notice_count(&a, b"The self-defense mark against Alice has ended.\0"), 1);
        assert_eq!(notice_count(&b, PRIVATE_START), 1);
        assert_eq!(notice_count(&b, PRIVATE_END), 1);
        assert_eq!(
            notice_count(&b, b"Alice is marked as the aggressor against Bobby.\0"),
            0
        );
        assert_eq!(notice_count(&b, b"The self-defense mark against Alice has ended.\0"), 0);
    }
}

#[tokio::test]
async fn returning_to_selection_retires_both_directions_before_the_exit_reply() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let mut a = arena.hero("Alice", 1).await;
    let mut b = arena.hero("Bobby", 2).await;
    let mut c = arena.hero("Carla", 3).await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    strike(&mut arena, c.player, a.player, 1, BlowOrigin::Player);
    arena.sim.stop_for_exit(a.player).unwrap();
    let (done, mut sent) = tokio::sync::oneshot::channel();
    let response = protocol::profiles::custom_1_02_09::game::CloseResult { result: 1 }
        .write()
        .unwrap();
    let reply = response.as_bytes().to_vec();
    arena.sim.finish_exit(a.player, response, done);
    assert!(sent.try_recv().unwrap());

    let mut cursor = 0;
    a.expects_after(&mut cursor, &reply).await;
    for text in [
        b"The self-defense mark against Alice has ended.\0".as_slice(),
        b"The self-defense mark against Carla has ended.\0".as_slice(),
    ] {
        assert_eq!(
            a.seen[..cursor - reply.len()]
                .windows(text.len())
                .filter(|bytes| *bytes == text)
                .count(),
            1
        );
    }
    arena.sim.turn(Duration::from_secs(31));
    fence_summon_turn(&arena, &mut b, 0x67).await;
    fence_summon_turn(&arena, &mut c, 0x67).await;
    assert_eq!(notice_count(&b, b"The self-defense mark against Alice has ended.\0"), 1);
    assert_eq!(notice_count(&c, b"The self-defense mark against Carla has ended.\0"), 1);
}

#[tokio::test]
async fn expiry_during_exit_save_still_notifies_the_leavers_connection() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let mut a = arena.hero("Alice", 1).await;
    let mut b = arena.hero("Bobby", 2).await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.stop_for_exit(a.player).unwrap();
    arena.sim.turn(Duration::from_secs(31));
    for hero in [&mut a, &mut b] {
        fence_summon_turn(&arena, hero, 0x68).await;
        assert_eq!(
            notice_count(hero, b"The self-defense mark against Alice has ended.\0"),
            1
        );
    }
}

#[tokio::test]
async fn a_summon_can_kill_in_self_defense_on_behalf_of_its_owner() {
    let (mut arena, owner, attacker, _) = summon_opponent_with_life(NonZeroU32::new(100).unwrap()).await;
    enable(&mut arena);
    strike(&mut arena, attacker.player, owner, 1, BlowOrigin::Player);
    arena.hit(attacker.player, 109);
    let summon = arena.sim.world.summon_of(owner).unwrap();
    let Some(game::Target::Player(target)) = arena.sim.world.target_at(owner, 2) else {
        panic!("the aggressor is visible to the summon owner");
    };
    arena.sim.land_summon_player_blows(vec![(summon, target)]);
    assert_eq!(
        attacker.handle.inbox.pop().unwrap().cause,
        DeathCause::Retaliation(owner)
    );
}

async fn duel() -> (Arena, Hero, Hero) {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    arena.sim.attacks.rules = Some(super::summons::rules());
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: std::num::NonZeroU16::new(6).unwrap(),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
    let a = arena.hero("Alice", 1).await;
    let b = arena.hero("Bobby", 2).await;
    for player in [a.player, b.player] {
        let combat = arena.sim.clients.get_mut(&player).unwrap().combat.as_mut().unwrap();
        let mut attributes = *combat.attributes();
        (attributes.level, attributes.defense, attributes.dodge) = (6, 0, 0);
        combat.refit(attributes).unwrap();
    }
    (arena, a, b)
}

#[tokio::test]
async fn a_queued_lethal_blow_uses_the_result_of_the_sweep_in_its_turn() {
    for seconds in [30, 31] {
        let (mut arena, aggressor, defender) = duel().await;
        strike(&mut arena, aggressor.player, defender.player, 1, BlowOrigin::Player);
        arena.hit(aggressor.player, 109);
        queue_bare_attack(&mut arena, defender.player, 1);
        arena.sim.turn(Duration::from_secs(seconds));
        let expected = if seconds == 30 {
            DeathCause::Retaliation(defender.player)
        } else {
            DeathCause::Player(defender.player)
        };
        assert_eq!(aggressor.handle.inbox.pop().unwrap().cause, expected);
    }
}

#[tokio::test]
async fn successive_world_attacks_renew_the_mark_from_the_later_hit() {
    let (mut arena, victim, attacker) = duel().await;
    for seconds in [2, 20] {
        let before = arena.sim.combat_of(victim.player).unwrap().life();
        queue_bare_attack(&mut arena, attacker.player, 1);
        arena.sim.turn(Duration::from_secs(seconds));
        assert!(arena.sim.combat_of(victim.player).unwrap().life() < before);
        assert!(protected(&arena, &victim, &attacker));
    }
    arena.sim.turn(Duration::from_secs(33));
    assert!(protected(&arena, &victim, &attacker));
    arena.sim.turn(Duration::from_secs(50));
    assert!(protected(&arena, &victim, &attacker));
    arena.sim.turn(Duration::from_secs(51));
    assert!(!protected(&arena, &victim, &attacker));
}

#[tokio::test]
async fn an_area_blow_marks_the_summons_owner() {
    use super::equipment::{prepare_wear_attacker, queue_area};

    let (mut arena, owner, attacker, owner_client) = summon_opponent_with_life(NonZeroU32::new(100).unwrap()).await;
    enable(&mut arena);
    assert!(arena.sim.world.set_hidden(owner, true, &mut Vec::new()));
    let skill = prepare_wear_attacker(
        &mut arena,
        attacker.player,
        game::skills::SkillTarget::Around { radius: 4 },
    );
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: std::num::NonZeroU16::new(6).unwrap(),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersAndPlayers,
    }));
    queue_area(&mut arena, attacker.player, skill, false);
    arena.sim.turn(Duration::from_millis(1020));
    assert!(protected(&arena, &owner_client, &attacker));
    assert_eq!(arena.sim.combat_of(owner).unwrap().life(), 110.0);
}

#[tokio::test]
async fn expiry_skips_a_detached_connection() {
    let mut arena = Arena::new().await;
    enable(&mut arena);
    let mut a = arena.hero("Alice", 1).await;
    let mut b = arena.hero("Bobby", 2).await;
    let old = arena.sim.clients[&a.player].connection().unwrap().outbox.clone();
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.detach(a.player);
    arena.sim.turn(Duration::from_secs(31));

    old.push(protocol::Packet::short(0xfb, &[0x69]).unwrap()).unwrap();
    a.expects(&[0xc1, 4, 0xfb, 0x69]).await;
    fence_summon_turn(&arena, &mut b, 0x69).await;
    let ended = b"The self-defense mark against Alice has ended.\0";
    assert_eq!(notice_count(&a, ended), 0);
    assert_eq!(notice_count(&b, ended), 1);
}

#[tokio::test]
async fn revealing_the_aggressor_does_not_name_the_anonymous_blow_at_retirement() {
    for respawn in [false, true] {
        let (mut arena, a, mut b) = duel().await;
        assert!(arena.sim.world.set_hidden(a.player, true, &mut Vec::new()));
        strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
        assert!(arena.sim.world.set_hidden(a.player, false, &mut Vec::new()));
        if respawn {
            arena.hit(a.player, 500);
            arena.sim.turn(Duration::from_secs(4));
        } else {
            arena.sim.turn(Duration::from_secs(31));
        }
        fence_summon_turn(&arena, &mut b, 0x6a).await;
        assert_eq!(notice_count(&b, PRIVATE_START), 1);
        assert_eq!(notice_count(&b, PRIVATE_END), 1);
        assert_eq!(notice_count(&b, b"The self-defense mark against Alice has ended.\0"), 0);
    }
}

#[tokio::test]
async fn a_hidden_renewal_stays_private_until_retirement_and_a_new_mark_starts_fresh() {
    let (mut arena, mut a, mut b) = duel().await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.turn(Duration::from_secs(1));
    assert!(arena.sim.world.set_hidden(a.player, true, &mut Vec::new()));
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.turn(Duration::from_secs(2));
    assert!(arena.sim.world.set_hidden(a.player, false, &mut Vec::new()));
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.turn(Duration::from_secs(33));
    fence_summon_turn(&arena, &mut a, 0x6b).await;
    fence_summon_turn(&arena, &mut b, 0x6b).await;

    let started = b"Alice is marked as the aggressor against Bobby.\0";
    let ended = b"The self-defense mark against Alice has ended.\0";
    assert_eq!(notice_count(&b, started), 1);
    assert_eq!(notice_count(&b, PRIVATE_START), 0);
    assert_eq!(notice_count(&b, PRIVATE_END), 1);
    assert_eq!(notice_count(&b, ended), 0);
    assert_eq!(notice_count(&a, ended), 1);

    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    arena.sim.turn(Duration::from_secs(64));
    fence_summon_turn(&arena, &mut b, 0x6c).await;
    assert_eq!(notice_count(&b, started), 2);
    assert_eq!(notice_count(&b, ended), 1);
    assert_eq!(notice_count(&b, PRIVATE_END), 1);
}

#[tokio::test]
async fn hiding_after_the_last_blow_still_keeps_the_retirement_notice_private() {
    let (mut arena, a, mut b) = duel().await;
    strike(&mut arena, a.player, b.player, 1, BlowOrigin::Player);
    assert!(arena.sim.world.set_hidden(a.player, true, &mut Vec::new()));
    arena.sim.turn(Duration::from_secs(31));
    fence_summon_turn(&arena, &mut b, 0x6d).await;
    assert_eq!(
        notice_count(&b, b"Alice is marked as the aggressor against Bobby.\0"),
        1
    );
    assert_eq!(notice_count(&b, PRIVATE_END), 1);
    assert_eq!(notice_count(&b, b"The self-defense mark against Alice has ended.\0"), 0);
}
