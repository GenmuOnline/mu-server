//! What an elf spends by shooting, and what happens without ammunition.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::attack::{next, still_monster};
use crate::login::start;
use crate::program::Running;
use crate::world::{OPEN_CELL, Player, seed};

const ARROW_HAND: u8 = 0;
/// An object number that names no monster.
const NOBODY: [u8; 2] = [0x70, 0];

/// An elf holding a short bow in the left hand.
async fn seed_archer(pool: &PgPool, arrows: Option<i32>) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET class = 'fairy_elf', strength = 30, agility = 80 WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
    hold(pool, 1, "short_bow", 20).await;
    if let Some(units) = arrows {
        hold(pool, i16::from(ARROW_HAND), "arrow_plus_4", units).await;
    }
}

async fn hold(pool: &PgPool, slot: i16, definition: &str, durability: i32) {
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', $1, $2, 0, $3 FROM characters WHERE name = 'Knight'",
    )
    .bind(slot)
    .bind(definition)
    .bind(durability)
    .execute(pool)
    .await
    .unwrap();
}

/// An archer with one monster beside them, whose object number is returned.
async fn archer(pool: &PgPool, label: &str) -> (Running, Player, [u8; 2]) {
    still_monster(pool).await;
    let running = start(pool, label, "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    enter_archer(&mut player).await;
    let monster = appearance(&mut player).await;
    (running, player, monster)
}

async fn enter_archer(player: &mut Player) {
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
}

async fn appearance(player: &mut Player) -> [u8; 2] {
    loop {
        let packet = player.client.receive().await;
        if packet.code() == 0x13 {
            return [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
        }
    }
}

async fn attack(player: &mut Player, [high, low]: [u8; 2]) {
    player
        .client
        .send(Packet::short(0xd7, &[high, low, 0x78, 3]).unwrap())
        .await;
}

/// The next packet about an item, skipping what recovers or is recalculated.
async fn next_item(player: &mut Player) -> Vec<u8> {
    loop {
        let packet = player.client.receive().await;
        if matches!(packet.code(), 0x2a | 0x28) {
            return packet.as_bytes().to_vec();
        }
    }
}

async fn stored_arrows(pool: &PgPool) -> Option<i32> {
    sqlx::query_scalar("SELECT durability FROM items WHERE definition = 'arrow_plus_4'")
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn every_shot_spends_one_stored_arrow(pool: PgPool) {
    seed_archer(&pool, Some(255)).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-one").await;

    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 254, 0]);
    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 253, 0]);

    assert_eq!(stored_arrows(&pool).await, Some(253));
}

#[sqlx::test]
async fn a_shot_at_no_monster_spends_no_arrow(pool: PgPool) {
    seed_archer(&pool, Some(255)).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-nobody").await;

    attack(&mut player, NOBODY).await;
    player.client.expect_silence(Duration::from_millis(300)).await;
    assert_eq!(stored_arrows(&pool).await, Some(255));

    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 254, 0]);
    assert_eq!(stored_arrows(&pool).await, Some(254));
}

#[sqlx::test]
async fn the_last_arrow_leaves_the_hand_and_nothing_more_can_be_shot(pool: PgPool) {
    seed_archer(&pool, Some(1)).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-last").await;

    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 0, 0]);
    assert_eq!(next_item(&mut player).await, [0xc1, 5, 0x28, ARROW_HAND, 0]);
    let outcome = next(&mut player.client, 0xd7).await;
    assert_eq!(&outcome.as_bytes()[3..5], &monster);
    attack(&mut player, monster).await;
    player.client.expect_silence(Duration::from_millis(300)).await;
    assert_eq!(stored_arrows(&pool).await, None);
}

#[sqlx::test]
async fn a_bow_without_arrows_does_nothing(pool: PgPool) {
    seed_archer(&pool, None).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-nothing").await;

    attack(&mut player, monster).await;

    player.client.expect_silence(Duration::from_millis(300)).await;
}

async fn seed_versus_archer(pool: &PgPool, beside: [u8; 2], (level, life): (i16, f32)) {
    seed_archer(pool, Some(2)).await;
    seed(pool, "Second", "Watcher", beside).await;
    sqlx::query(
        "UPDATE characters SET level = CASE WHEN name = 'Watcher' THEN $1 ELSE 6 END,
         agility = CASE WHEN name = 'Watcher' THEN 0 ELSE agility END,
         current_health = CASE WHEN name = 'Watcher' THEN $2 ELSE current_health END",
    )
    .bind(level)
    .bind(life)
    .execute(pool)
    .await
    .unwrap();
    still_monster(pool).await;
}

async fn versus_archer(pool: &PgPool, pvp: bool, victim: (i16, f32)) -> (Running, Player, Player) {
    let beside = [OPEN_CELL[0], OPEN_CELL[1] + 1];
    seed_versus_archer(pool, beside, victim).await;
    let running = start(pool, "shoot-player", "", |config| {
        config.replace("pvp = false", &format!("pvp = {pvp}"))
    })
    .await;
    let mut archer = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    enter_archer(&mut archer).await;
    watcher.enter("Watcher", beside).await;
    crate::attack::arrivals(&mut archer.client).await;
    crate::attack::arrivals(&mut watcher.client).await;
    (running, archer, watcher)
}

#[sqlx::test]
async fn an_arrow_refused_by_the_pvp_rule_stays_in_the_quiver(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, false, (6, 110.0)).await;

    attack(&mut archer, watcher.key).await;

    let shown = next(&mut watcher.client, 0x18).await;
    assert_eq!(&shown.as_bytes()[3..5], &archer.key);
    archer.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn an_arrow_admitted_against_a_player_is_spent_once(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, true, (6, 110.0)).await;

    attack(&mut archer, watcher.key).await;

    assert_eq!(next_item(&mut archer).await, [0xc1, 6, 0x2a, ARROW_HAND, 1, 0]);
    let result = next(&mut archer.client, 0xd7).await;
    assert_eq!(&result.as_bytes()[3..5], &watcher.key);
    let received = next(&mut watcher.client, 0xd7).await;
    assert_eq!(&received.as_bytes()[3..], &result.as_bytes()[3..]);
    let damage = u16::from_be_bytes(result.as_bytes()[5..7].try_into().unwrap());
    assert!(damage > 0);
    let life = next(&mut watcher.client, 0x26).await;
    assert_eq!(
        u16::from_be_bytes(life.as_bytes()[4..6].try_into().unwrap()),
        110 - damage
    );
    assert_eq!(stored_arrows(&pool).await, Some(1));
}

#[sqlx::test]
async fn an_arrow_cannot_hurt_a_level_five_target_or_leave_the_quiver(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, true, (5, 110.0)).await;
    attack(&mut archer, watcher.key).await;
    assert_eq!(&next(&mut watcher.client, 0x18).await.as_bytes()[3..5], &archer.key);
    archer.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn an_arrow_cannot_hurt_a_party_member_or_leave_the_quiver(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, true, (6, 110.0)).await;
    archer
        .client
        .send(Packet::encrypted_short(0x40, &watcher.key).unwrap())
        .await;
    let invited = next(&mut watcher.client, 0x40).await;
    assert_eq!(&invited.as_bytes()[3..5], &archer.key);
    let [high, low] = archer.key;
    watcher
        .client
        .send(Packet::encrypted_short(0x41, &[1, high, low]).unwrap())
        .await;
    next(&mut archer.client, 0x42).await;
    attack(&mut archer, watcher.key).await;
    assert_eq!(&next(&mut watcher.client, 0x18).await.as_bytes()[3..5], &archer.key);
    archer.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn an_arrow_can_kill_a_disconnected_player_during_grace(pool: PgPool) {
    let (_running, mut archer, watcher) = versus_archer(&pool, true, (6, 1.0)).await;
    let target = watcher.key;
    drop(watcher);

    attack(&mut archer, target).await;

    assert_eq!(next_item(&mut archer).await, [0xc1, 6, 0x2a, ARROW_HAND, 1, 0]);
    let death = next(&mut archer.client, 0x17).await;
    assert_eq!(&death.as_bytes()[3..], &target);
}
