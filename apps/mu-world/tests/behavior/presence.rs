use std::time::{Duration, Instant};

use protocol::Packet;
use sqlx::PgPool;
use storage::{Announcement, Opening, WorldId};

use crate::login::{VERSION, greet, log_text, start};
use crate::program::{type_into, wait_for_exit};
use crate::support::{Client, PASSWORD, WAIT, account, announcement, database_of, session_count};

async fn request_login(client: &mut Client) {
    client.login("Player", PASSWORD, VERSION, true).await;
}

async fn expect_ping(client: &mut Client) {
    assert_eq!(client.receive().await.as_bytes(), [0xc1, 3, 0x71]);
}

#[sqlx::test]
async fn the_one_inside_wins_while_it_answers(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "old-socket-answers", "", |config| config).await;
    let mut first = greet(&running).await;
    request_login(&mut first).await;
    first.expect_login_result(1).await;

    let mut second = greet(&running).await;
    request_login(&mut second).await;
    expect_ping(&mut first).await;
    first.send(Packet::short(0x71, &[]).unwrap()).await;

    second.expect_login_result(3).await;
    assert_eq!(first.receive().await.code(), 0x0d);
    first.keepalive(0).await;
    first.expect_silence(Duration::from_millis(250)).await;
    assert_eq!(session_count(&pool).await, 1);
}

#[sqlx::test]
async fn the_new_one_enters_when_the_old_one_does_not_answer(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "old-socket-silent", "", |config| {
        config.replace("max_players = 100", "max_players = 1")
    })
    .await;
    let mut first = greet(&running).await;
    request_login(&mut first).await;
    first.expect_login_result(1).await;

    let mut second = greet(&running).await;
    request_login(&mut second).await;
    expect_ping(&mut first).await;
    let started = Instant::now();
    expect_ping(&mut first).await;
    second.expect_login_result(1).await;
    assert!(
        (Duration::from_millis(5900)..Duration::from_secs(7)).contains(&started.elapsed()),
        "{:?}",
        started.elapsed()
    );
    first.expect_closed(WAIT).await;
    assert_eq!(session_count(&pool).await, 1);
}

async fn open_session_in_another_world(pool: &PgPool) -> WorldId {
    let player = account(pool, "Player").await;
    let database = database_of(pool).await;
    let id = WorldId::new(1);
    let world = storage::WorldAnnouncement {
        id,
        ..announcement("Other")
    };
    assert!(matches!(
        database.announce_world(&world, Duration::from_secs(120)).await.unwrap(),
        Announcement::Started(_)
    ));
    assert!(matches!(
        database.open_session(player, id).await.unwrap(),
        Opening::Opened(_)
    ));
    id
}

async fn stop_renewing(pool: &PgPool, id: WorldId) {
    sqlx::query("UPDATE worlds SET last_seen_at = now() - interval '121 seconds' WHERE id = $1")
        .bind(id.number())
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn a_session_of_a_world_that_stopped_renewing_does_not_block(pool: PgPool) {
    let other = open_session_in_another_world(&pool).await;
    stop_renewing(&pool, other).await;
    let settings = "[registry]\nrenew_seconds = 1\n[presence]\nworld_stale_seconds = 2";
    let running = start(&pool, "stale-world", settings, |config| config).await;
    let mut client = greet(&running).await;
    client.expect_silence(Duration::from_secs(3)).await;
    request_login(&mut client).await;
    client.expect_login_result(1).await;
    assert_eq!(session_count(&pool).await, 1);
}

#[sqlx::test]
async fn an_old_heartbeat_alone_does_not_release_a_session_after_startup(pool: PgPool) {
    let other = open_session_in_another_world(&pool).await;
    stop_renewing(&pool, other).await;
    let running = start(&pool, "first-observation", "", |config| config).await;
    let mut client = greet(&running).await;
    request_login(&mut client).await;
    client.expect_login_result(3).await;
    assert_eq!(session_count(&pool).await, 0);
}

#[sqlx::test]
async fn a_shared_database_outage_does_not_count_as_a_dead_world(pool: PgPool) {
    open_session_in_another_world(&pool).await;
    let settings = "[registry]\nrenew_seconds = 1\n[presence]\nworld_stale_seconds = 6";
    let running = start(&pool, "shared-outage", settings, |config| config).await;
    let mut client = greet(&running).await;
    let mut outage = crate::support::cut_database_connections(&pool).await;
    client.expect_silence(Duration::from_secs(7)).await;
    outage.reopen().await;

    request_login(&mut client).await;
    client.expect_login_result(3).await;
    assert_eq!(session_count(&pool).await, 0);
}

#[sqlx::test]
async fn a_session_of_a_living_world_does(pool: PgPool) {
    open_session_in_another_world(&pool).await;
    let running = start(&pool, "live-world", "", |config| config).await;
    let mut client = greet(&running).await;
    request_login(&mut client).await;
    client.expect_login_result(3).await;
    assert_eq!(session_count(&pool).await, 0);
}

#[sqlx::test]
async fn a_replaced_world_refuses_logins_without_reporting_a_database_failure(pool: PgPool) {
    account(&pool, "Player").await;
    let settings = "[registry]\nrenew_seconds = 60\ntakeover_seconds = 120\n[log]\ndirectory = \"logs\"";
    let mut running = start(&pool, "world-taken", settings, |config| config).await;
    sqlx::query("UPDATE worlds SET run_id = gen_random_uuid() WHERE id = 0")
        .execute(&pool)
        .await
        .unwrap();

    for _ in 0..2 {
        let mut client = greet(&running).await;
        request_login(&mut client).await;
        client.expect_closed(WAIT).await;
    }
    assert_eq!(session_count(&pool).await, 0);
    type_into(&mut running, "quit\n");
    assert!(!wait_for_exit(&mut running).success());
    let log = log_text(&running);
    assert!(!log.contains("cannot open account session"), "{log}");
    assert_eq!(
        log.matches("refusing logins after another run took the world").count(),
        1,
        "{log}"
    );
}

#[sqlx::test]
async fn every_cut_is_logged_with_who_closed_and_the_last_message(pool: PgPool) {
    account(&pool, "Player").await;
    let mut running = start(&pool, "logged-cut", "[log]\ndirectory = \"logs\"", |config| config).await;
    let mut client = greet(&running).await;
    request_login(&mut client).await;
    client.expect_login_result(1).await;
    drop(client);
    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the closed client releases its login session");
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    let log = log_text(&running);
    assert!(
        log.lines().any(|event| {
            event.contains("\"message\":\"connection cut\"")
                && event.contains("\"closed_by\":\"client\"")
                && event.contains("\"reason\":\"peer left\"")
                && event.contains("\"player_index\":4800")
                && event.contains("\"last_message\":\"Some(241)\"")
        }),
        "{log}"
    );
}

#[sqlx::test]
async fn a_challenger_that_disconnects_cannot_displace_the_first_player(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "abandoned-challenge", "", |config| config).await;
    let mut first = greet(&running).await;
    request_login(&mut first).await;
    first.expect_login_result(1).await;

    let mut second = greet(&running).await;
    request_login(&mut second).await;
    expect_ping(&mut first).await;
    drop(second);

    first.expect_silence(Duration::from_secs(7)).await;
    first.keepalive(0).await;
    assert_eq!(session_count(&pool).await, 1);
}

#[sqlx::test]
async fn the_one_inside_can_answer_after_a_blocked_character_list(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(
        &pool,
        "probe-during-character-list",
        "[presence]\nping_wait_seconds = 1",
        |config| config,
    )
    .await;
    let mut first = greet(&running).await;
    request_login(&mut first).await;
    first.expect_login_result(1).await;
    let mut locked = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE characters IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *locked)
        .await
        .unwrap();
    first.send(Packet::short(0xf3, &[0]).unwrap()).await;
    tokio::time::timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM pg_locks WHERE relation = 'characters'::regclass AND NOT granted)",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    let mut second = greet(&running).await;
    request_login(&mut second).await;
    expect_ping(&mut first).await;
    first.send(Packet::short(0x71, &[]).unwrap()).await;
    second.expect_silence(Duration::from_millis(2200)).await;
    locked.rollback().await.unwrap();

    assert_eq!(&first.receive().await.as_bytes()[2..4], &[0xf3, 0]);
    second.expect_login_result(3).await;
}

#[sqlx::test]
async fn a_shutdown_countdown_refuses_a_second_login_without_disturbing_the_first(pool: PgPool) {
    account(&pool, "Player").await;
    let mut running = start(
        &pool,
        "closed-to-transfers",
        "[presence]\nping_wait_seconds = 1",
        |config| config,
    )
    .await;
    let mut first = greet(&running).await;
    request_login(&mut first).await;
    first.expect_login_result(1).await;
    let mut second = greet(&running).await;
    type_into(&mut running, "shutdown 30\n");
    assert_eq!(first.receive().await.code(), 0x0d);
    assert_eq!(second.receive().await.code(), 0x0d);

    request_login(&mut second).await;

    second.expect_login_result(4).await;
    first.expect_silence(Duration::from_millis(250)).await;
    assert_eq!(session_count(&pool).await, 1);
}

#[sqlx::test]
async fn a_shutdown_countdown_stops_a_transfer_waiting_for_the_database(pool: PgPool) {
    account(&pool, "Player").await;
    let mut running = start(
        &pool,
        "shutdown-during-transfer",
        "[presence]\nping_wait_seconds = 1",
        |config| config,
    )
    .await;
    let mut first = greet(&running).await;
    request_login(&mut first).await;
    first.expect_login_result(1).await;
    let mut second = greet(&running).await;
    let mut lock = pool.begin().await.unwrap();
    let blocker =
        sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid() FROM account_sessions WHERE world_id = 0 FOR UPDATE")
            .fetch_one(&mut *lock)
            .await
            .unwrap();
    request_login(&mut second).await;
    expect_ping(&mut first).await;
    expect_ping(&mut first).await;
    wait_for_transfer(&pool, blocker).await;

    type_into(&mut running, "shutdown 30\n");
    assert_eq!(first.receive().await.code(), 0x0d);
    assert_eq!(second.receive().await.code(), 0x0d);
    lock.commit().await.unwrap();

    second.expect_login_result(4).await;
    first.expect_silence(Duration::from_millis(250)).await;
    assert_eq!(session_count(&pool).await, 1);
}

async fn wait_for_transfer(pool: &PgPool, blocker: i32) {
    tokio::time::timeout(WAIT, async {
        loop {
            let waiting = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE datname = current_database()
                 AND $1 = ANY(pg_blocking_pids(pid)))",
            )
            .bind(blocker)
            .fetch_one(pool)
            .await
            .unwrap();
            if waiting {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a transfer must be waiting for the locked session");
}
