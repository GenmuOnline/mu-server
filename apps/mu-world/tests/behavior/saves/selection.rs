use protocol::Packet;
use sqlx::PgPool;

use super::{FIRST_POSITION, WALKED_POSITION, leave, playing, position, reenter, walk};
use crate::login::{log_text, start};
use crate::program::{send_terminate, wait_for_exit};
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, seed};

#[sqlx::test]
async fn selecting_another_character_saves_the_one_held_for_reconnection(pool: PgPool) {
    let (world, mut player) = playing(&pool, "save-on-switch", "").await;
    walk(&mut player).await;
    drop(player);

    let mut returned = Player::login(&world, "Player", false).await;
    let create = Packet::short(0xf3, b"\x01Second\0\0\0\0\x10").unwrap();
    returned.client.send(create).await;
    assert_eq!(
        &returned.client.receive().await.as_bytes()[..5],
        &[0xc1, 44, 0xf3, 1, 1]
    );
    assert_eq!(position(&pool).await, FIRST_POSITION);
    returned.enter("Second", [133, 127]).await;
    assert_eq!(position(&pool).await, WALKED_POSITION);

    leave(&mut returned, 1).await;
    reenter(&mut returned).await;
}

async fn expect_refusal(pool: &PgPool, label: &str, reason: &str) {
    let mut world = start(pool, label, "[log]\ndirectory = \"logs\"", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.expect_closed(WAIT).await;
    send_terminate(&world);
    assert!(wait_for_exit(&mut world).success());
    let log = log_text(&world);
    assert!(log.contains(reason), "{log}");
}

#[sqlx::test]
async fn a_blocked_arrival_cell_is_reported_without_replacing_the_saved_position(pool: PgPool) {
    seed(&pool, "Player", "Knight", [174, 116]).await;
    expect_refusal(&pool, "save-blocked-cell", "blocked arrival cell").await;
    assert_eq!(position(&pool).await, (0, 174, 116, 0));
}

#[sqlx::test]
async fn a_missing_map_is_reported_without_replacing_the_saved_position(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET map_number = 255 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    expect_refusal(&pool, "save-missing-map", "unknown map").await;
    assert_eq!(position(&pool).await, (255, 178, 116, 0));
}
