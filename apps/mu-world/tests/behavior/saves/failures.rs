use std::time::Duration;

use sqlx::PgPool;

use super::{FAR, WALKED_POSITION, playing, position, request_exit, wait_for_position, walk};
use crate::login::log_text;
use crate::program::{send_terminate, wait_for_exit};
use crate::support::{WAIT, database_of, session_count, wait_for_listed};
use crate::world::Player;

const LOG: &str = "[log]\ndirectory = \"logs\"";

#[sqlx::test]
async fn a_conflicting_revision_refuses_the_exit_and_keeps_the_stored_position(pool: PgPool) {
    let (mut world, mut player) = playing(&pool, "save-conflict", LOG).await;
    walk(&mut player).await;
    sqlx::query(
        "UPDATE characters SET position_x = 220, position_y = 110, facing_direction = 3,
         save_version = save_version + 1 WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();

    request_exit(&mut player, 1).await;
    player.client.expect_closed(WAIT).await;
    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the refused exit must release its session");
    assert_eq!(position(&pool).await, (0, 220, 110, 3));
    let version: i64 = sqlx::query_scalar("SELECT save_version FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(version, 1);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.enter("Knight", FAR).await;
    send_terminate(&world);
    assert!(wait_for_exit(&mut world).success());
    let log = log_text(&world);
    let conflicts = log
        .lines()
        .filter(|line| line.contains("Knight") && line.contains("discard") && line.contains("revision"))
        .count();
    assert_eq!(conflicts, 1, "{log}");
}

#[sqlx::test]
async fn a_refused_exit_leaves_the_replacement_session_selected(pool: PgPool) {
    let (_world, mut player) = playing(&pool, "save-replaced", "").await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.player_count == 1).await;
    walk(&mut player).await;
    sqlx::query("UPDATE account_sessions SET token = gen_random_uuid()")
        .execute(&pool)
        .await
        .unwrap();

    request_exit(&mut player, 1).await;
    player.client.expect_closed(WAIT).await;
    wait_for_listed(&database, |world| world.player_count == 0).await;
    let selected: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM account_sessions JOIN characters ON character_id = characters.id
         WHERE characters.name = 'Knight')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(selected);
    assert_eq!(position(&pool).await, super::FIRST_POSITION);
}

#[sqlx::test]
async fn the_save_interval_caps_even_the_first_retry_after_expiry(pool: PgPool) {
    let settings = format!("reconnect_seconds = 1\nsave_interval_seconds = 1\n[registry]\nrenew_seconds = 20\n{LOG}");
    let (world, mut player) = playing(&pool, "save-retry-cap", &settings).await;
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_saves CHECK (save_version = 0)")
        .execute(&pool)
        .await
        .unwrap();
    walk(&mut player).await;
    drop(player);
    tokio::time::timeout(WAIT, async {
        while !log_text(&world).contains("cannot save final position") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the final save must fail before the database recovers");
    assert_eq!(session_count(&pool).await, 1);

    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_saves")
        .execute(&pool)
        .await
        .unwrap();
    wait_for_position(&pool, WALKED_POSITION).await;
    assert_eq!(session_count(&pool).await, 0);
}
