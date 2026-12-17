use std::time::{Duration, Instant};

use protocol::Packet;
use sqlx::PgPool;

use crate::login::start;
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, neighbors, seed};

const DEFAULT_EXIT_DELAY: Duration = Duration::from_secs(5);
const SETTINGS: [u8; 15] = [0, 41, 48, 22, 0, 0, 0, 0, 0, 47, 9, 0, 4, 8, 4];

async fn request_exit(player: &mut Player, mode: u8) -> Instant {
    let started = Instant::now();
    player
        .client
        .send(Packet::encrypted_short(0xf1, &[2, mode]).unwrap())
        .await;
    started
}

async fn expect_exit(player: &mut Player, mode: u8, started: Instant, delay: Duration) {
    let response = player.client.receive().await;
    assert_eq!(response.as_bytes(), [0xc3, 5, 0xf1, 2, mode]);
    assert!(
        (delay..delay + Duration::from_secs(2)).contains(&started.elapsed()),
        "close result arrived after {:?}",
        started.elapsed()
    );
}

#[sqlx::test]
async fn back_to_the_selection_answers_after_5_seconds_and_lists_again(pool: PgPool) {
    let (_running, mut first, mut watcher) = neighbors(&pool, "leave-for-selection", OPEN_CELL).await;
    let started = request_exit(&mut first, 1).await;
    watcher.client.expect_silence(Duration::from_secs(4)).await;
    expect_exit(&mut first, 1, started, DEFAULT_EXIT_DELAY).await;
    watcher.sees_leave(first.key, WAIT).await;

    first.client.send(Packet::short(0xf3, &[0]).unwrap()).await;
    let list = first.client.receive().await;
    assert_eq!(&list.as_bytes()[2..4], &[0xf3, 0]);
    assert_eq!(list.as_bytes()[6], 1);
    assert_eq!(&list.as_bytes()[8..14], b"Knight");
}

async fn exit_and_log_back_in(pool: &PgPool, name: &str, mode: u8) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(pool, name, "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;

    let started = request_exit(&mut player, mode).await;
    expect_exit(&mut player, mode, started, DEFAULT_EXIT_DELAY).await;
    player.client.expect_closed(WAIT).await;

    let _signed_in_again = Player::login(&running, "Player", false).await;
}

#[sqlx::test]
async fn closing_the_game_ends_the_session(pool: PgPool) {
    exit_and_log_back_in(&pool, "close-game", 0).await;
}

#[sqlx::test]
async fn back_to_the_world_list_ends_the_session(pool: PgPool) {
    exit_and_log_back_in(&pool, "back-to-world-list", 2).await;
}

#[sqlx::test]
async fn closing_uses_the_configured_delay(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(
        &pool,
        "configured-close-delay",
        "[presence]\nleave_seconds = 1",
        |config| config,
    )
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;

    let started = request_exit(&mut player, 0).await;
    expect_exit(&mut player, 0, started, Duration::from_secs(1)).await;
    player.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn walking_cancels_nothing_but_leaving_twice_counts_once(pool: PgPool) {
    let (_running, mut first, mut watcher) = neighbors(&pool, "walk-before-exit", OPEN_CELL).await;
    let started = request_exit(&mut first, 1).await;
    first.step_east(OPEN_CELL, false).await;
    watcher.sees_move(first.key, [0xb3, 0x74], 0x70).await;
    first.sees_move(first.key, [0xb3, 0x74], 0x70).await;
    request_exit(&mut first, 1).await;
    expect_exit(&mut first, 1, started, DEFAULT_EXIT_DELAY).await;
    watcher.sees_leave(first.key, WAIT).await;
    tokio::join!(
        first.client.expect_silence(Duration::from_millis(500)),
        watcher.client.expect_silence(Duration::from_millis(500)),
    );
}

fn options_request(extra_bytes: usize) -> Packet {
    let mut body = vec![0x30];
    body.extend(SETTINGS);
    body.resize(body.len() + 9 + extra_bytes, 0);
    Packet::short(0xf3, &body).unwrap()
}

async fn stored_settings(pool: &PgPool, name: &str) -> Option<Vec<u8>> {
    sqlx::query_scalar("SELECT client_settings FROM characters WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn the_settings_come_back_after_entering_again(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "saved-client-settings", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;

    player.client.send(options_request(0)).await;
    let started = request_exit(&mut player, 1).await;
    expect_exit(&mut player, 1, started, DEFAULT_EXIT_DELAY).await;
    assert_eq!(
        stored_settings(&pool, "Knight").await.as_deref(),
        Some(SETTINGS.as_slice())
    );

    player.enter("Knight", OPEN_CELL).await;
    expect_restored_settings(&mut player).await;
}

async fn expect_restored_settings(player: &mut Player) {
    let options = player.client.receive().await;
    assert_eq!(&options.as_bytes()[..4], &[0xc1, 0x13, 0xf3, 0x30]);
    assert_eq!(options.as_bytes()[4..], SETTINGS);
}

#[sqlx::test]
async fn the_settings_come_back_after_an_unexpected_disconnect(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "reconnect-with-settings", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    player.client.send(options_request(0)).await;
    tokio::time::timeout(WAIT, async {
        while stored_settings(&pool, "Knight").await.as_deref() != Some(SETTINGS.as_slice()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the game saves the options before the connection drops");

    drop(player);
    let mut returned = Player::login(&running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    expect_restored_settings(&mut returned).await;
}

#[sqlx::test]
async fn settings_longer_than_the_field_are_refused(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "oversize-client-settings", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;

    player.client.send(options_request(1)).await;
    player.client.expect_closed(WAIT).await;
    assert_eq!(stored_settings(&pool, "Knight").await, None);
}

#[sqlx::test]
async fn the_settings_of_another_accounts_character_cannot_be_written(pool: PgPool) {
    seed(&pool, "Other", "Knight", OPEN_CELL).await;
    crate::support::account(&pool, "Player").await;
    let running = start(&pool, "write-other-client-settings", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;

    let mut select_body = vec![3];
    select_body.extend(*b"Knight\0\0\0\0");
    player
        .client
        .send_sequence([Packet::short(0xf3, &select_body).unwrap(), options_request(0)])
        .await;
    player.client.expect_closed(WAIT).await;
    assert_eq!(stored_settings(&pool, "Knight").await, None);
}

#[sqlx::test]
async fn packets_in_flight_do_not_disconnect_a_player_returning_to_selection(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "return-in-flight", "[presence]\nleave_seconds = 1", |config| {
        config
    })
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let started = request_exit(&mut player, 1).await;
    expect_exit(&mut player, 1, started, Duration::from_secs(1)).await;

    player
        .client
        .send_sequence([
            Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x71, 0x30]).unwrap(),
            Packet::encrypted_short(0xf1, &[2, 1]).unwrap(),
            Packet::short(0xf3, &[0]).unwrap(),
        ])
        .await;
    assert_eq!(&player.client.receive().await.as_bytes()[2..4], &[0xf3, 0]);
    player.step_east(OPEN_CELL, false).await;
    player.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_short_idle_timeout_cannot_interrupt_an_explicit_exit(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(
        &pool,
        "short-idle",
        "[presence]\nleave_seconds = 2\n[limits]\nidle_seconds = 1",
        |config| config,
    )
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let started = request_exit(&mut player, 1).await;
    expect_exit(&mut player, 1, started, Duration::from_secs(2)).await;
    player.client.send(Packet::short(0xf3, &[0]).unwrap()).await;
    assert_eq!(&player.client.receive().await.as_bytes()[2..4], &[0xf3, 0]);
    player.client.expect_closed(Duration::from_secs(3)).await;
}

#[sqlx::test]
async fn a_failed_session_release_does_not_confirm_return_to_the_world_list(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "exit-outage", "[presence]\nleave_seconds = 1", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let mut outage = crate::support::cut_database_connections(&pool).await;
    request_exit(&mut player, 2).await;
    let notice = player.client.receive().await;
    outage.reopen().await;
    assert_eq!(notice.code(), 0x0d);
    player.client.expect_closed(WAIT).await;
    let _returned = Player::login(&running, "Player", false).await;
}

#[sqlx::test]
async fn an_uncertain_settings_write_rechecks_the_saved_options_on_reconnection(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "settings-outage", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;

    let mut outage = crate::support::cut_database_connections(&pool).await;
    player.client.send(options_request(0)).await;
    let notice = player.client.receive().await;
    outage.reopen().await;
    assert_eq!(notice.code(), 0x0d);
    drop(player);

    // Simulate a write which committed without reaching the old connection.
    sqlx::query("UPDATE characters SET client_settings = $1 WHERE name = 'Knight'")
        .bind(SETTINGS.as_slice())
        .execute(&pool)
        .await
        .unwrap();
    let mut returned = Player::login(&running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    expect_restored_settings(&mut returned).await;
}
