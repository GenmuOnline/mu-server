use crate::login::{log_text, start};
use crate::program::{Running, assert_left_closed, read_stderr, send_terminate, wait_for_exit};
use crate::support::{WAIT, database_of, session_count, wait_for_listed};
use crate::world::{OPEN_CELL, Player, seed};
use sqlx::PgPool;
use std::time::Duration;

const REGISTRY: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 2";
const PLAYERS: [(&str, &str); 2] = [("Player", "Knight"), ("Other", "Wizard")];

async fn enter_both(running: &Running) -> Vec<Player> {
    let mut inside = Vec::new();
    for (account, character) in PLAYERS {
        let mut client = Player::login(running, account, false).await;
        client.enter(character, OPEN_CELL).await;
        inside.push(client);
    }
    inside
}

async fn occupied(pool: &PgPool, name: &str) -> (Running, Vec<Player>) {
    for (account, character) in PLAYERS {
        seed(pool, account, character, OPEN_CELL).await;
    }
    let running = start(pool, name, REGISTRY, |c| c).await;
    let players = enter_both(&running).await;
    assert_eq!(session_count(pool).await, 2);
    (running, players)
}

#[sqlx::test]
async fn sigterm_with_players_inside_leaves_no_session_and_the_world_closed(pool: PgPool) {
    let (mut running, _players) = occupied(&pool, "occupied").await;
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
    assert_eq!(session_count(&pool).await, 0);
}

#[sqlx::test]
async fn after_a_kill_9_the_world_comes_back_and_everyone_can_enter(pool: PgPool) {
    let (mut running, _players) = occupied(&pool, "killed").await;
    running.child.kill().expect("SIGKILL");
    assert!(!wait_for_exit(&mut running).success());
    assert_eq!(session_count(&pool).await, 2);
    let mut replacement = start(&pool, "restart", REGISTRY, |c| c).await;
    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("old sessions removed");
    wait_for_listed(&database_of(&pool).await, |w| w.is_accepting_players).await;
    let _back = enter_both(&replacement).await;
    assert_eq!(session_count(&pool).await, 2);
    send_terminate(&replacement);
    assert!(wait_for_exit(&mut replacement).success());
}

#[sqlx::test]
async fn startup_warns_when_the_turn_interval_reaches_the_watchdog_limit(pool: PgPool) {
    let settings =
        "[limits]\nturn_milliseconds = 60000\n[supervision]\nwatchdog_seconds = 60\n[log]\ndirectory = \"logs\"";
    let mut running = start(&pool, "short-watchdog", settings, |c| c).await;
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let log = log_text(&running);
    assert!(
        log.lines().any(|line| line.contains("WARN")
            && line.contains("watchdog_seconds")
            && line.contains("turn_milliseconds")),
        "{log}"
    );
}

#[sqlx::test]
async fn a_world_that_stops_turning_ends_as_stalled_with_its_last_message(pool: PgPool) {
    let settings = "[limits]\nturn_milliseconds = 60000\n[supervision]\nwatchdog_seconds = 2\ncrash_drain_seconds = 1";
    let mut running = start(&pool, "stalled", settings, |c| c).await;
    let result = wait_for_exit(&mut running);
    let error = read_stderr(&mut running);
    assert!(!result.success());
    assert!(error.contains("stalled") && error.contains("turn"), "{error}");
    assert_left_closed(&pool).await;
}
