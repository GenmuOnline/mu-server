use std::time::Duration;

use game::PlayerId;

use super::{Arena, Hero, MIDWAY};
use crate::death::DeathCause;

// Level 50 spans 1_392_580 to 1_475_000, and a monster takes 2 % of that stretch.
const FLOOR: u64 = 1_392_580;
const AFTER_ONE_DEATH: u64 = MIDWAY - 1_648;

fn experience(arena: &mut Arena, player: PlayerId) -> Option<u64> {
    arena.sim.save_snapshot(player, false)?.condition?.experience
}

#[tokio::test]
async fn a_monster_death_takes_the_share_of_the_level_once() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);
    arena.hit(hero.player, 500);
    arena.sim.turn(Duration::from_secs(10));
    assert_eq!(experience(&mut arena, hero.player), Some(AFTER_ONE_DEATH));
}

#[tokio::test]
async fn a_death_by_a_player_keeps_the_experience() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena
        .sim
        .damage_player(hero.player, 500, DeathCause::Player(game::PlayerId::default()));
    assert_eq!(experience(&mut arena, hero.player), Some(MIDWAY));
}

#[tokio::test]
async fn a_death_stops_at_the_floor_of_the_level() {
    let mut arena = Arena::new().await;
    let hero = arena.hero_with("Alice", 1, FLOOR + 100).await;
    arena.hit(hero.player, 500);
    assert_eq!(experience(&mut arena, hero.player), Some(FLOOR));
}

#[tokio::test]
async fn a_death_never_raises_experience_stored_below_the_floor() {
    let mut arena = Arena::new().await;
    let hero = arena.hero_with("Alice", 1, FLOOR - 100).await;
    arena.hit(hero.player, 500);
    assert_eq!(experience(&mut arena, hero.player), Some(FLOOR - 100));
}

#[tokio::test]
async fn an_offline_character_loses_experience_when_a_monster_kills_it() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.sim.detach(hero.player);
    arena.hit(hero.player, 500);
    assert_eq!(experience(&mut arena, hero.player), Some(AFTER_ONE_DEATH));
}

#[tokio::test]
async fn leaving_while_fallen_saves_full_resources_and_the_reduced_experience() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);
    let saved = arena.sim.save_snapshot(hero.player, true).expect("snapshot");
    let condition = saved.condition.expect("condition");
    assert_eq!(condition.experience, Some(AFTER_ONE_DEATH));
    assert_eq!((condition.health, condition.mana), (110.0, 20.0));
}

#[tokio::test]
async fn the_respawn_packet_shows_the_reduced_experience() {
    let mut arena = Arena::new().await;
    let mut hero: Hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);
    arena.sim.turn(Duration::from_secs(4));
    hero.expects(&[0xf3, 4]).await;
    // Twelve bytes of position, resources and padding precede it.
    let field = hero.field_after(&[0xf3, 4], 12).await;
    assert_eq!(u64::from(u32::from_le_bytes(field)), AFTER_ONE_DEATH);
}

#[tokio::test]
async fn a_player_blow_kills_a_detached_character_without_reward_or_loss() {
    let mut arena = Arena::new().await;
    let killer = arena.hero("Alice", 1).await;
    let victim = arena.hero("Bobby", 2).await;
    arena.sim.attacks.rules = Some(super::summons::rules());
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: std::num::NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
    for id in [killer.player, victim.player] {
        let combat = arena.sim.clients.get_mut(&id).unwrap().combat.as_mut().unwrap();
        let mut attributes = *combat.attributes();
        attributes.level = 6;
        attributes.dodge = 0;
        combat.refit(attributes).unwrap();
    }
    assert_eq!(arena.hit(victim.player, 109), super::DamageOutcome::Hurt { life: 1 });
    arena.sim.detach(victim.player).expect("the victim stays in the world");

    use crate::world_thread::{AttackRequest, ToWorld};
    arena.sim.handle(ToWorld::Attack(AttackRequest {
        player: killer.player,
        player_index: 1,
        target: 2,
        action: 0x78,
        facing: game::Direction::East,
        received: std::time::Instant::now(),
        aimed: None,
        weapon: game::WeaponReach::Hand,
        projectile: None,
        hold: None,
        emptied: None,
    }));
    arena.sim.turn(Duration::from_millis(20));

    assert_eq!(
        victim.handle.inbox.pop().unwrap().cause,
        DeathCause::Player(killer.player)
    );
    assert!(!victim.handle.inbox.owes_zen());
    assert_eq!(experience(&mut arena, victim.player), Some(MIDWAY));
    assert_eq!(experience(&mut arena, killer.player), Some(MIDWAY));
}
