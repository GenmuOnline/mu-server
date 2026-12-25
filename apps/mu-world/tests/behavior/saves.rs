use std::time::{Duration, Instant};

use protocol::Packet;
use sqlx::{PgPool, Postgres, Transaction};

use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::{WAIT, session_count};
use crate::world::{OPEN_CELL, Player, seed};

mod failures;
mod recovery;
mod selection;
mod shutdown;
mod takeover;

const NEXT: [u8; 2] = [179, 116];
const FAR: [u8; 2] = [220, 110];
const FIRST_POSITION: (i16, i16, i16, i16) = (0, 178, 116, 0);
const WALKED_POSITION: (i16, i16, i16, i16) = (0, 179, 116, 7);

async fn playing(pool: &PgPool, label: &str, presence: &str) -> (Running, Player) {
    // With immediate movement the acknowledgement also marks a completed step.
    playing_with_step(pool, label, presence, 0).await
}

async fn playing_with_step(pool: &PgPool, label: &str, presence: &str, step_ms: i64) -> (Running, Player) {
    let generation = Generation::copy(label);
    let maps = include_str!("../../../../generations/season-1/content/maps.toml");
    let mut rules = maps.parse::<toml::Table>().unwrap();
    rules["step_milliseconds"] = step_ms.into();
    rules["walk_receive_milliseconds"] = 0.into();
    generation.write("content/maps.toml", &toml::to_string(&rules).unwrap());
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    let settings = format!("[presence]\nleave_seconds = 1\n{presence}");
    let running = start(pool, label, &settings, |config| {
        generation.apply(crate::support::delay_resources(config))
    })
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    (running, player)
}

async fn walk(player: &mut Player) {
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, NEXT, 0x70).await;
}

async fn request_exit(player: &mut Player, mode: u8) {
    player
        .client
        .send(Packet::encrypted_short(0xf1, &[2, mode]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0x0d);
}

async fn leave(player: &mut Player, mode: u8) {
    request_exit(player, mode).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 5, 0xf1, 2, mode]);
}

async fn reenter(player: &mut Player) {
    player.select("Knight").await;
    let entry = player.client.receive().await;
    assert_eq!(&entry.as_bytes()[..8], &[0xc3, 52, 0xf3, 3, 179, 116, 0, 7]);
    assert_eq!(player.client.receive().await.as_bytes(), [0xc4, 0, 6, 0xf3, 0x10, 0]);
    player.client.expect_empty_skill_list().await;
}

async fn return_after_logout(world: &Running) {
    let mut returned = Player::login(world, "Player", false).await;
    reenter(&mut returned).await;
}

async fn position(pool: &PgPool) -> (i16, i16, i16, i16) {
    sqlx::query_as("SELECT map_number, position_x, position_y, facing_direction FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn returning_to_selection_saves_the_walk_before_the_reply(pool: PgPool) {
    let (_world, mut player) = playing(&pool, "save-selection", "").await;
    walk(&mut player).await;
    leave(&mut player, 1).await;

    assert_eq!(position(&pool).await, WALKED_POSITION);
    assert_eq!(session_count(&pool).await, 1);
    reenter(&mut player).await;
}

async fn verify_logout(pool: &PgPool, label: &str, mode: u8) {
    let (world, mut player) = playing(pool, label, "").await;
    walk(&mut player).await;
    leave(&mut player, mode).await;

    assert_eq!(position(pool).await, WALKED_POSITION);
    assert_eq!(session_count(pool).await, 0);
    player.client.expect_closed(WAIT).await;
    return_after_logout(&world).await;
}

#[sqlx::test]
async fn closing_the_game_keeps_the_walk_for_the_next_login(pool: PgPool) {
    verify_logout(&pool, "save-close", 0).await;
}

#[sqlx::test]
async fn returning_to_the_world_list_keeps_the_walk_for_the_next_login(pool: PgPool) {
    verify_logout(&pool, "save-world-list", 2).await;
}

#[sqlx::test]
async fn the_reservation_expires_with_the_last_walk_saved(pool: PgPool) {
    let (world, mut player) = playing(&pool, "save-expiry", "reconnect_seconds = 1").await;
    walk(&mut player).await;
    assert_eq!(session_count(&pool).await, 1);
    let disconnected = Instant::now();
    drop(player);

    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the expired reservation should release the session");
    assert!(disconnected.elapsed() >= Duration::from_secs(1));
    assert_eq!(position(&pool).await, WALKED_POSITION);
    return_after_logout(&world).await;
}

#[sqlx::test]
async fn a_reconnected_character_saves_the_live_cell_under_the_new_session(pool: PgPool) {
    let (world, mut player) = playing(&pool, "save-reconnected", "").await;
    walk(&mut player).await;
    assert_eq!(position(&pool).await, FIRST_POSITION);
    drop(player);

    let mut returned = Player::login(&world, "Player", false).await;
    reenter(&mut returned).await;
    leave(&mut returned, 1).await;
    assert_eq!(position(&pool).await, WALKED_POSITION);
    reenter(&mut returned).await;
}

async fn wait_for_position(pool: &PgPool, expected: (i16, i16, i16, i16)) {
    tokio::time::timeout(WAIT, async {
        while position(pool).await != expected {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the database never recorded position {expected:?}"));
}

#[sqlx::test]
async fn periodic_saves_commit_a_turn_and_then_a_walk_before_the_player_leaves(pool: PgPool) {
    let (_world, mut player) = playing(&pool, "save-periodic", "save_interval_seconds = 1").await;
    let turn = Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x30]).unwrap();
    player.client.send(turn).await;
    player.sees_move(player.key, OPEN_CELL, 0x30).await;
    wait_for_position(&pool, (0, 178, 116, 3)).await;

    walk(&mut player).await;
    wait_for_position(&pool, WALKED_POSITION).await;
    assert_eq!(session_count(&pool).await, 1);
    leave(&mut player, 1).await;
    reenter(&mut player).await;
}

async fn lock_character(pool: &PgPool) -> (Transaction<'static, Postgres>, i32) {
    let mut lock = pool.begin().await.unwrap();
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    (lock, blocker)
}

async fn blocked_save(pool: &PgPool, blocker: i32) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE datname = current_database()
         AND $1 = ANY(pg_blocking_pids(pid)))",
    )
    .bind(blocker)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn wait_for_blocked_save(pool: &PgPool, blocker: i32) {
    tokio::time::timeout(WAIT, async {
        while !blocked_save(pool, blocker).await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the save should be waiting on the character row");
}

#[sqlx::test]
async fn another_player_can_walk_while_a_save_is_blocked(pool: PgPool) {
    seed(&pool, "Second", "Other", FAR).await;
    let (world, mut player) = playing(&pool, "save-blocked", "").await;
    let mut other = Player::login(&world, "Second", false).await;
    other.enter("Other", FAR).await;
    walk(&mut player).await;
    let (lock, blocker) = lock_character(&pool).await;

    request_exit(&mut player, 1).await;
    wait_for_blocked_save(&pool, blocker).await;
    other.step_east(FAR, false).await;
    other.sees_move(other.key, [221, 110], 0x70).await;
    player.client.expect_silence(Duration::from_millis(50)).await;

    lock.commit().await.unwrap();
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    assert_eq!(position(&pool).await, WALKED_POSITION);
}

async fn observe_stop(watcher: &mut Player, [high, low]: [u8; 2]) -> u8 {
    // A timed-out SQL write can still be waiting on the row in PostgreSQL.
    let correction = watcher.client.receive_within(Duration::from_secs(4)).await;
    let x = correction.as_bytes()[5];
    assert_eq!(correction.as_bytes(), [0xc1, 8, 0xd3, high, low, x, 116, 0x30]);
    assert!(
        (179..192).contains(&x),
        "the player must stop partway through the walk at x = {x}"
    );
    x
}

#[sqlx::test]
async fn leaving_stops_the_walk_while_an_earlier_periodic_save_is_still_blocked(pool: PgPool) {
    exit_while_blocked(&pool, "stop-before-save", Blocked::Write).await;
}

#[sqlx::test]
async fn exiting_while_recovering_a_failed_save_skips_the_periodic_retry(pool: PgPool) {
    exit_while_blocked(&pool, "stop-before-retry", Blocked::Recovery).await;
}

enum Blocked {
    Write,
    Recovery,
}

async fn block_periodic_save(
    pool: &PgPool,
    player: &mut Player,
    watcher: &mut Player,
    blocked: Blocked,
) -> (Transaction<'static, Postgres>, i32, i64) {
    let write = match blocked {
        Blocked::Write => Some(lock_character(pool).await),
        Blocked::Recovery => {
            recovery::refuse_position_writes(pool).await;
            None
        }
    };
    player
        .client
        .send(Packet::short(0xd3, &[178, 116, 0x30]).unwrap())
        .await;
    player.sees_move(player.key, OPEN_CELL, 0x30).await;
    watcher.sees_move(player.key, OPEN_CELL, 0x30).await;
    if let Some((lock, blocker)) = write {
        return (lock, blocker, 2);
    }
    let (lock, blocker) = recovery::lock_recovery(pool).await;
    (lock, blocker, 1)
}

async fn playing_near_a_watcher(pool: &PgPool, label: &str) -> (Running, Player, Player) {
    let nearby = [178, 117];
    seed(pool, "Second", "Watcher", nearby).await;
    let (world, mut player) = playing_with_step(pool, label, "save_interval_seconds = 1", 500).await;
    let mut watcher = Player::login(&world, "Second", false).await;
    watcher.enter("Watcher", nearby).await;
    assert_eq!(player.client.receive().await.code(), 0x12);
    assert_eq!(watcher.client.receive().await.code(), 0x12);
    (world, player, watcher)
}

async fn leave_mid_walk(player: &mut Player, watcher: &mut Player) -> u8 {
    // Fourteen eastward steps take longer than the countdown and SQL timeout combined.
    let path = [178, 116, 0x3e, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33];
    player.client.send(Packet::short(0xd3, &path).unwrap()).await;
    player.sees_move(player.key, [192, 116], 0x30).await;
    watcher.sees_move(player.key, [192, 116], 0x30).await;
    let requested = Instant::now();
    request_exit(player, 1).await;
    let stopped_at = observe_stop(watcher, player.key).await;
    assert!(requested.elapsed() >= Duration::from_secs(1));
    stopped_at
}

async fn check_final_position(pool: &PgPool, player: &mut Player, watcher: &mut Player, stopped_at: u8) {
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    watcher.sees_leave(player.key, WAIT).await;
    assert_eq!(position(pool).await, (0, i16::from(stopped_at), 116, 3));
}

async fn release_after_two_deadlines(pool: &PgPool, blocker: i32, release_at: tokio::time::Instant) {
    tokio::time::sleep_until(release_at).await;
    assert!(blocked_save(pool, blocker).await, "the walk waited for SQL");
}

async fn exit_while_blocked(pool: &PgPool, label: &str, blocked: Blocked) {
    let (_world, mut player, mut watcher) = playing_near_a_watcher(pool, label).await;
    let (lock, blocker, expected) = block_periodic_save(pool, &mut player, &mut watcher, blocked).await;
    wait_for_blocked_save(pool, blocker).await;
    // Hold the periodic write across two more deadlines, even if the player exits sooner.
    let release_at = tokio::time::Instant::now() + Duration::from_secs(2);

    let stopped_at = leave_mid_walk(&mut player, &mut watcher).await;
    release_after_two_deadlines(pool, blocker, release_at).await;
    lock.commit().await.unwrap();
    check_final_position(pool, &mut player, &mut watcher, stopped_at).await;
    assert_version(pool, expected).await;
}

async fn assert_version(pool: &PgPool, expected: i64) {
    let version: i64 = sqlx::query_scalar("SELECT save_version FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(version, expected);
}
