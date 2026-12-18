use std::time::Duration;

use sqlx::PgPool;

use super::{
    FAR, FIRST_POSITION, NEXT, WALKED_POSITION, assert_version, playing, position, request_exit, return_after_logout,
    wait_for_position, walk,
};
use crate::login::{log_text, start};
use crate::program::{Running, assert_left_closed, send_terminate, wait_for_exit};
use crate::support::{WAIT, cut_database_connections, session_count};
use crate::world::{Player, seed};

async fn wait_for_disconnect(world: &Running) {
    tokio::time::timeout(WAIT, async {
        while !log_text(world).contains("connection closed") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the world must see the disconnect before shutdown");
}

async fn walk_second_player(world: &Running) -> Player {
    let mut second = Player::login(world, "Second", false).await;
    second.enter("Other", FAR).await;
    second.step_east(FAR, false).await;
    second.sees_move(second.key, [221, 110], 0x70).await;
    second
}

#[sqlx::test]
async fn a_retrying_exit_does_not_prevent_saving_other_reservations_at_shutdown(pool: PgPool) {
    seed(&pool, "Second", "Other", FAR).await;
    let settings =
        "safe_zone_seconds = 60\n[shutdown]\ntimeout_seconds = 2\n[log]\nlevel = \"debug\"\ndirectory = \"logs\"";
    let (mut world, mut first) = playing(&pool, "shutdown-retrying-exit", settings).await;
    walk(&mut first).await;
    drop(walk_second_player(&world).await);
    wait_for_disconnect(&world).await;

    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_knight CHECK (name <> 'Knight' OR save_version = 0)")
        .execute(&pool)
        .await
        .unwrap();
    request_exit(&mut first, 2).await;
    tokio::time::timeout(WAIT, async {
        while !log_text(&world).contains("cannot save final position") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Knight must be retrying before shutdown");
    send_terminate(&world);
    assert!(!wait_for_exit(&mut world).success());
    assert_eq!(position(&pool).await, FIRST_POSITION);
    let saved: (i16, i16, i16, i64) = sqlx::query_as(
        "SELECT position_x, position_y, facing_direction, save_version FROM characters WHERE name = 'Other'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(saved, (221, 110, 7, 1));
}

#[sqlx::test]
async fn sigterm_saves_both_the_retained_character_and_the_one_still_online(pool: PgPool) {
    seed(&pool, "Second", "Other", FAR).await;
    let log = "[log]\nlevel = \"debug\"\ndirectory = \"logs\"";
    let (mut world, mut first) = playing(&pool, "save-shutdown", log).await;
    walk(&mut first).await;
    drop(first);
    wait_for_disconnect(&world).await;

    let _second = walk_second_player(&world).await;
    assert_eq!(session_count(&pool).await, 2);
    send_terminate(&world);
    assert!(wait_for_exit(&mut world).success());
    assert_left_closed(&pool).await;
    assert_eq!(session_count(&pool).await, 0);

    let restarted = start(&pool, "after-save-shutdown", "", |config| config).await;
    return_after_logout(&restarted).await;
    let mut returned = Player::login(&restarted, "Second", false).await;
    returned.enter("Other", [221, 110]).await;
}

#[sqlx::test]
async fn a_failed_logout_saves_after_the_database_recovers_without_another_login(pool: PgPool) {
    let settings = "[registry]\nrenew_seconds = 1";
    let (_world, mut player) = playing(&pool, "save-outage-exit", settings).await;
    walk(&mut player).await;
    let mut outage = cut_database_connections(&pool).await;
    request_exit(&mut player, 2).await;
    let notice = player.client.receive().await;
    outage.reopen().await;
    assert_eq!(notice.code(), 0x0d);
    player.client.expect_closed(WAIT).await;

    wait_for_position(&pool, WALKED_POSITION).await;
    assert_eq!(session_count(&pool).await, 0);
}

pub(super) async fn refuse_position_writes(pool: &PgPool) {
    // A sequence identifies the attempted cell even when the transaction rolls back.
    sqlx::raw_sql(
        "CREATE SEQUENCE refused_x;
         CREATE FUNCTION refuse_position() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM setval('refused_x', NEW.position_x);
             RAISE SQLSTATE '08006';
         END $$;
         CREATE TRIGGER refuse_position BEFORE UPDATE OF save_version ON characters
         FOR EACH ROW EXECUTE FUNCTION refuse_position()",
    )
    .execute(pool)
    .await
    .unwrap();
}

pub(super) async fn lock_recovery(pool: &PgPool) -> (sqlx::Transaction<'static, sqlx::Postgres>, i32) {
    wait_for_refusal(pool, 178).await;
    let knight: i64 = sqlx::query_scalar("SELECT id FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap();
    let mut lock = pool.begin().await.unwrap();
    let blocker =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM account_sessions WHERE character_id = $1 FOR UPDATE")
            .bind(knight)
            .fetch_one(&mut *lock)
            .await
            .unwrap();
    sqlx::query("DROP TRIGGER refuse_position ON characters")
        .execute(pool)
        .await
        .unwrap();
    (lock, blocker)
}

async fn wait_for_refusal(pool: &PgPool, x: i64) {
    tokio::time::timeout(WAIT, async {
        loop {
            let attempted: i64 = sqlx::query_scalar("SELECT last_value FROM refused_x")
                .fetch_one(pool)
                .await
                .unwrap();
            if attempted == x {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the database never saw a save at x = {x}"));
}

#[sqlx::test]
async fn walking_through_failed_saves_commits_only_the_latest_cell_on_recovery(pool: PgPool) {
    let settings = "save_interval_seconds = 1\n[registry]\nrenew_seconds = 1";
    let (_world, mut player) = playing(&pool, "save-outage-walk", settings).await;
    refuse_position_writes(&pool).await;
    walk(&mut player).await;
    wait_for_refusal(&pool, 179).await;

    player.step_east(NEXT, false).await;
    player.sees_move(player.key, [180, 116], 0x70).await;
    player.step_east([180, 116], false).await;
    player.sees_move(player.key, [181, 116], 0x70).await;
    wait_for_refusal(&pool, 181).await;
    assert_eq!(position(&pool).await, FIRST_POSITION);
    sqlx::query("DROP TRIGGER refuse_position ON characters")
        .execute(&pool)
        .await
        .unwrap();

    wait_for_position(&pool, (0, 181, 116, 7)).await;
    assert_version(&pool, 1).await;
}

#[sqlx::test]
async fn a_reserved_player_keeps_periodic_saves_across_a_token_change(pool: PgPool) {
    let settings = "save_interval_seconds = 1\nreconnect_seconds = 30";
    let (world, mut player) = playing(&pool, "periodic-reconnect", settings).await;
    walk(&mut player).await;
    drop(player);
    wait_for_position(&pool, WALKED_POSITION).await;
    assert_eq!(session_count(&pool).await, 1);
    let _returned = walk_after_reconnecting(&world).await;
    wait_for_position(&pool, (0, 180, 116, 7)).await;
    assert_version(&pool, 2).await;
}

async fn walk_after_reconnecting(world: &Running) -> Player {
    let mut returned = Player::login(world, "Player", false).await;
    super::reenter(&mut returned).await;
    returned.step_east(NEXT, false).await;
    returned.sees_move(returned.key, [180, 116], 0x70).await;
    returned
}

async fn wait_for_failed_save(world: &Running) {
    tokio::time::timeout(WAIT, async {
        while !log_text(world).contains("cannot save position, retrying") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the player must still be online when a save fails");
}

const DURING_OUTAGE: &str = "save_interval_seconds = 1\n[registry]\nrenew_seconds = 1\n[log]\ndirectory = \"logs\"";

#[sqlx::test]
async fn walking_without_database_connections_recovers_the_latest_cell_once(pool: PgPool) {
    let (world, mut player) = playing(&pool, "offline-walking", DURING_OUTAGE).await;
    let mut outage = cut_database_connections(&pool).await;
    walk(&mut player).await;
    wait_for_failed_save(&world).await;
    player.step_east(NEXT, false).await;
    player.sees_move(player.key, [180, 116], 0x70).await;
    player.step_east([180, 116], false).await;
    player.sees_move(player.key, [181, 116], 0x70).await;
    let now = std::time::Instant::now();
    outage.reopen().await;
    wait_for_position(&pool, (0, 181, 116, 7)).await;
    println!("time from reopening to observed position: {:?}", now.elapsed());
    assert_version(&pool, 1).await;
    assert_eq!(session_count(&pool).await, 1);
}

#[sqlx::test]
async fn losing_the_world_during_an_outage_preserves_only_the_confirmed_position(pool: PgPool) {
    let (mut world, mut player) = playing(&pool, "lost-during-outage", DURING_OUTAGE).await;
    walk(&mut player).await;
    wait_for_position(&pool, WALKED_POSITION).await;
    let mut outage = cut_database_connections(&pool).await;
    player.step_east(NEXT, false).await;
    player.sees_move(player.key, [180, 116], 0x70).await;
    wait_for_failed_save(&world).await;
    world.child.kill().expect("kill the disposable world");
    assert!(!wait_for_exit(&mut world).success());
    outage.reopen().await;
    assert_eq!(position(&pool).await, WALKED_POSITION);
    assert_version(&pool, 1).await;
}
