use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::login::{greet, start};
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, neighbors, seed};

#[sqlx::test]
async fn a_standing_turn_is_seen_by_observers_without_an_echo(pool: PgPool) {
    let (_running, mut player, mut observer) = neighbors(&pool, "standing-facing", OPEN_CELL).await;
    player.client.send(Packet::short(0x18, &[3, 0x7a]).unwrap()).await;

    let [high, low] = player.key;
    assert_eq!(
        observer.client.receive().await.as_bytes(),
        [0xc1, 7, 0x18, high, low, 3, 0x7a]
    );
    player.client.expect_silence(Duration::from_millis(150)).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn a_standing_turn_uses_the_original_clients_transport(pool: PgPool) {
    let (_running, mut player, mut observer) =
        crate::world::neighbors_with_mode(&pool, "facing-original-transport", OPEN_CELL, true).await;
    player.client.send(Packet::short(0x18, &[7, 0x7a]).unwrap()).await;

    let [high, low] = player.key;
    assert_eq!(
        observer.client.receive().await.as_bytes(),
        [0xc1, 7, 0x18, high, low, 7, 0x7a]
    );
}

#[sqlx::test]
async fn an_invalid_standing_direction_closes_only_its_connection(pool: PgPool) {
    let (_running, mut player, mut observer) = neighbors(&pool, "facing-invalid-direction", OPEN_CELL).await;
    player.client.send(Packet::short(0x18, &[8, 0x7a]).unwrap()).await;

    player.client.expect_closed(WAIT).await;
    observer.client.send(Packet::encrypted_short(0xa0, &[]).unwrap()).await;
    assert_eq!(observer.client.receive().await.as_bytes(), [0xc1, 4, 0xa0, 0]);
}

#[sqlx::test]
async fn a_truncated_action_closes_the_connection(pool: PgPool) {
    let (_running, mut player, _observer) = neighbors(&pool, "facing-truncated", OPEN_CELL).await;
    player.client.send(Packet::short(0x18, &[3]).unwrap()).await;
    player.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn an_overlong_action_closes_the_connection(pool: PgPool) {
    let (_running, mut player, _observer) = neighbors(&pool, "facing-overlong", OPEN_CELL).await;
    player.client.send(Packet::short(0x18, &[3, 0x7a, 0]).unwrap()).await;
    player.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn unimplemented_actions_are_not_forwarded(pool: PgPool) {
    let (_running, mut player, mut observer) = neighbors(&pool, "facing-unsupported-action", OPEN_CELL).await;
    player.client.send(Packet::short(0x18, &[3, 0x93]).unwrap()).await;
    observer.client.expect_silence(Duration::from_millis(150)).await;

    player.client.send(Packet::short(0x18, &[5, 0x7a]).unwrap()).await;
    let [high, low] = player.key;
    assert_eq!(
        observer.client.receive().await.as_bytes(),
        [0xc1, 7, 0x18, high, low, 5, 0x7a]
    );
}

#[sqlx::test]
async fn a_standing_turn_does_not_delay_an_immediate_walk(pool: PgPool) {
    let (_running, mut player, mut observer) = neighbors(&pool, "facing-before-walk", OPEN_CELL).await;
    player
        .client
        .send_sequence([
            Packet::short(0x18, &[3, 0x7a]).unwrap(),
            Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x71, 0x30]).unwrap(),
        ])
        .await;

    assert_eq!(observer.client.receive().await.code(), 0x18);
    observer.sees_move(player.key, [179, 116], 0x70).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
}

#[sqlx::test]
async fn a_standing_turn_before_login_closes_the_connection(pool: PgPool) {
    let running = start(&pool, "facing-before-login", "", |config| config).await;
    let mut client = greet(&running).await;
    client.send(Packet::short(0x18, &[3, 0x7a]).unwrap()).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_standing_turn_without_a_selected_character_closes_the_connection(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "facing-before-selection", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.client.send(Packet::short(0x18, &[3, 0x7a]).unwrap()).await;
    player.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_standing_turn_is_not_sent_outside_the_view(pool: PgPool) {
    seed(&pool, "Distant", "FarAway", [220, 110]).await;
    let (running, mut player, mut observer) = neighbors(&pool, "facing-outside-view", OPEN_CELL).await;
    let mut distant = Player::login(&running, "Distant", false).await;
    distant.enter("FarAway", [220, 110]).await;
    player.client.send(Packet::short(0x18, &[3, 0x7a]).unwrap()).await;

    assert_eq!(observer.client.receive().await.code(), 0x18);
    distant.client.expect_silence(Duration::from_millis(150)).await;
}

#[sqlx::test]
async fn a_standing_turn_is_saved_before_returning_to_selection(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let running = start(
        &pool,
        "save-standing-facing",
        "[presence]\nleave_seconds = 1",
        |config| config,
    )
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    let mut observer = Player::login(&running, "Second", false).await;
    player.enter("Knight", OPEN_CELL).await;
    observer.enter("Watcher", [178, 117]).await;
    assert_eq!(player.client.receive().await.code(), 0x12);
    assert_eq!(observer.client.receive().await.code(), 0x12);
    player.client.send(Packet::short(0x18, &[6, 0x7a]).unwrap()).await;
    assert_eq!(observer.client.receive().await.as_bytes()[5..], [6, 0x7a]);

    player
        .client
        .send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0x0d);
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    let saved: (i16, i16, i16) =
        sqlx::query_as("SELECT position_x, position_y, facing_direction FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(saved, (178, 116, 6));
    assert_eq!(observer.client.receive().await.code(), 0x14);

    player.select("Knight").await;
    let entry = player.client.receive().await;
    assert_eq!(entry.as_bytes()[4..8], [178, 116, 0, 6]);
    assert_eq!(player.client.receive().await.code(), 0xf3);
    player.client.expect_empty_skill_list().await;
    assert_eq!(observer.client.receive().await.as_bytes()[45] >> 4, 6);
}
