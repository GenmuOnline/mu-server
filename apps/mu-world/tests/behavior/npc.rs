use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::login::start;
use crate::world::{Player, seed};

const SHORT_WAIT: Duration = Duration::from_millis(200);

async fn talk(player: &mut Player, key: u16) {
    player
        .client
        .send(Packet::encrypted_short(0x30, &key.to_be_bytes()).unwrap())
        .await;
}

#[sqlx::test]
async fn shop_visibility_interaction_and_admitted_movement(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-shop", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    let appearance = player.client.receive().await;
    assert_eq!(
        appearance.as_bytes(),
        [
            0xc2, 0, 21, 0x13, 1, 0, 1, 0, 251, 0, 0, 0, 0, 116, 141, 116, 141, 0x30, 0, 0, 0
        ]
    );
    talk(&mut player, 2).await;
    talk(&mut player, 4799).await;
    player.client.send(Packet::short(0x82, &[]).unwrap()).await;
    player.client.expect_silence(SHORT_WAIT).await;
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 8, 0x30, 0, 0, 0, 0, 0]);
    let stock = player.client.receive().await;
    assert_eq!(
        stock.as_bytes(),
        [
            0xc2, 0, 22, 0x31, 0, 2, 0, 0, 0, 20, 0, 0, 0, 0, 1, 0, 0, 18, 0, 0, 0x10, 0
        ]
    );
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
    player.client.send(Packet::short(0x82, &[]).unwrap()).await;
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
    player.step_east([116, 141], false).await;
    let moved = player.client.receive().await;
    assert_eq!(moved.code(), 0xd3);
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 8, 0x30, 0, 0, 0, 0, 0]);
    assert_eq!(player.client.receive().await.code(), 0x31);
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 8, 0x30, 0, 0, 0, 0, 0]);
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn a_shop_accepts_the_inclusive_distance_boundary(pool: PgPool) {
    seed(&pool, "Player", "Knight", [121, 141]).await;
    let world = start(&pool, "npc-boundary", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [121, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 8, 0x30, 0, 0, 0, 0, 0]);
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn an_in_range_vault_does_not_open_without_a_storage_load(pool: PgPool) {
    seed(&pool, "Player", "Knight", [147, 145]).await;
    let world = start(&pool, "npc-vault", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [147, 145]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 2).await;
    player.client.send(Packet::short(0x82, &[]).unwrap()).await;
    player.client.expect_silence(SHORT_WAIT).await;
}

#[sqlx::test]
async fn a_refused_walk_keeps_the_shop_open(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-refused-walk", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.code(), 0x30);
    assert_eq!(player.client.receive().await.code(), 0x31);
    player
        .client
        .send(Packet::short(0xd3, &[116, 141, 0x72, 0x77]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0xd3);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.code(), 0x30);
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn reconnecting_clears_the_open_shop_and_reintroduces_the_npc(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-reconnect", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.code(), 0x30);
    assert_eq!(player.client.receive().await.code(), 0x31);
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.enter("Knight", [116, 141]).await;
    assert_eq!(returned.client.receive().await.code(), 0x13);
    talk(&mut returned, 1).await;
    assert_eq!(returned.client.receive().await.code(), 0x30);
    assert_eq!(returned.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn a_visible_shop_outside_interaction_range_is_silent(pool: PgPool) {
    seed(&pool, "Player", "Knight", [122, 141]).await;
    let world = start(&pool, "npc-out-of-range", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [122, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
}

#[sqlx::test]
async fn a_standing_d3_turn_keeps_the_shop_open(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-standing-turn", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.code(), 0x30);
    player
        .client
        .send(Packet::short(0xd3, &[116, 141, 0x70]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0xd3);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
}

#[sqlx::test]
async fn a_shop_opened_during_a_walk_closes_when_range_is_lost(pool: PgPool) {
    seed(&pool, "Player", "Knight", [121, 141]).await;
    let world = start(&pool, "npc-walk-range", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [121, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    player
        .client
        .send(Packet::short(0xd3, &[121, 141, 0x32, 0x37]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0xd3);
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.code(), 0x30);
    talk(&mut player, 4799).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    talk(&mut player, 1).await;
    assert_eq!(player.client.receive().await.code(), 0x30);
}
