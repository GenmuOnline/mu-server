use std::fs;
use std::time::{Duration, Instant};

use protocol::Packet;
use sqlx::PgPool;
use tokio::task::JoinSet;

use crate::program::{read_stdout, type_into, wait_for_exit};
use crate::support::{PASSWORD, WAIT, account};

use crate::program::{Running, spawn};
use crate::support::{Client, config_text, database_of, try_wait_for_listed, url_of, wait_for_listed, world_0};

pub(super) const VERSION: &[u8; 5] = b"10209";

pub(super) async fn start(pool: &PgPool, name: &str, settings: &str, amend: impl FnOnce(String) -> String) -> Running {
    let database = database_of(pool).await;
    let previous_run = world_0(&database).await.and_then(|world| world.run);
    let database_url = url_of(pool);
    let mut running = spawn(name, Some(&database_url), |address| {
        let config = crate::support::delay_resources(amend(config_text(address)));
        format!("{config}\n{settings}")
    });
    let port = running.address.port();
    if let Err((elapsed, last_world)) = try_wait_for_listed(&database, |world| {
        world.run != previous_run && world.port == port && world.is_accepting_players
    })
    .await
    {
        let output = running.startup_output(&database_url, &pool.connect_options());
        panic!(
            "the world never reached the expected state in the list: {elapsed:?}\n\
             expected port {port}, last observed world: {last_world:?}\n{output}"
        );
    }
    running
}

pub(super) async fn greet(running: &Running) -> Client {
    let mut client = Client::connect(running.address, false).await;
    let hello = client.receive().await;
    assert_eq!(&hello.as_bytes()[..5], &[0xc1, 12, 0xf1, 0, 1]);
    client
}

#[sqlx::test]
async fn a_listing_timeout_reports_the_world_that_could_not_bind(pool: PgPool) {
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").expect("hold the port");
    let address = occupied.local_addr().expect("held address");
    let (expected, expected_port) = tokio::sync::oneshot::channel();
    let startup = tokio::spawn(async move {
        start(
            &pool,
            "bad-listener-diagnostics",
            "[log]\nlevel = \"error\"",
            |config| {
                let listen = config
                    .lines()
                    .find_map(|line| line.strip_prefix("listen = "))
                    .expect("configured listener");
                let reserved: std::net::SocketAddr = listen.trim_matches('"').parse().expect("reserved address");
                expected.send(reserved.port()).expect("test reads the port");
                config.replace(listen, &format!("\"{address}\""))
            },
        )
        .await
    });
    let Err(error) = startup.await else {
        panic!("the occupied port cannot start a world");
    };
    let panic = error.into_panic().downcast::<String>().expect("startup report");
    let expected_port = expected_port.await.expect("expected port");
    assert!(panic.contains(&format!("expected port {expected_port}")), "{panic}");
    assert!(panic.contains("last observed world"), "{panic}");
    assert!(panic.contains(&format!("port: {}", address.port())), "{panic}");
    assert!(panic.contains("is_accepting_players: false"), "{panic}");
    assert!(panic.contains("child exited with code 1"), "{panic}");
    assert!(panic.contains("stdout:"), "{panic}");
    assert!(panic.contains("stderr:"), "{panic}");
    assert!(panic.contains(&format!("cannot listen on {address}")), "{panic}");
}

#[sqlx::test]
async fn greets_with_the_version_of_the_configuration(pool: PgPool) {
    let running = start(&pool, "configured-version", "", |config| {
        config.replace("10209", "10208")
    })
    .await;
    let mut client = Client::connect(running.address, false).await;
    let hello = client.receive().await;
    assert_eq!(hello.as_bytes(), b"\xc1\x0c\xf1\x00\x01\x12\xc010208");
}

#[sqlx::test]
async fn a_wrong_password_and_an_unknown_account_get_the_same_answer(pool: PgPool) {
    let running = start(&pool, "same-credentials-answer", "", |config| config).await;
    account(&pool, "Player").await;
    let mut client = greet(&running).await;
    for name in ["Player", "Missing"] {
        client.login(name, b"wrong", VERSION, true).await;
        client.expect_login_result(0).await;
    }
}

#[sqlx::test]
async fn the_right_password_enters(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "right-password", "", |config| config).await;
    let mut client = greet(&running).await;
    client.login("Player", PASSWORD, VERSION, true).await;
    client.expect_login_result(1).await;
}

#[sqlx::test]
async fn a_banned_account_is_told_so(pool: PgPool) {
    let player = account(&pool, "Player").await;
    database_of(&pool).await.ban_account(player, None).await.unwrap();
    let running = start(&pool, "banned-account", "", |config| config).await;
    let mut client = greet(&running).await;
    client.login("Player", PASSWORD, VERSION, true).await;
    client.expect_login_result(5).await;
}

#[sqlx::test]
async fn another_client_version_is_refused_and_closed(pool: PgPool) {
    let running = start(&pool, "other-version", "", |config| config).await;
    let mut client = greet(&running).await;
    client.login("Player", PASSWORD, b"10208", true).await;
    client.expect_login_result(6).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn the_fourth_attempt_is_closed_even_with_the_right_password(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "fourth-attempt", "", |config| config).await;
    let mut client = greet(&running).await;
    for _ in 0..3 {
        client.login("Player", b"wrong", VERSION, true).await;
        client.expect_login_result(0).await;
    }
    client.login("Player", PASSWORD, VERSION, true).await;
    client.expect_login_result(8).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn too_many_failures_for_an_account_refuse_it_from_any_connection(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "account-limit", "[login]\nfailures_per_account = 2", |config| {
        config
    })
    .await;
    for name in ["Player", "player"] {
        let mut client = greet(&running).await;
        client.login(name, b"wrong", VERSION, true).await;
        client.expect_login_result(0).await;
    }
    let mut client = greet(&running).await;
    client.login("PLAYER", PASSWORD, VERSION, true).await;
    client.expect_login_result(8).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_login_in_clear_is_closed(pool: PgPool) {
    let running = start(&pool, "clear-login", "", |config| config).await;
    let mut client = greet(&running).await;
    client.login("Player", PASSWORD, VERSION, false).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_client_greeted_before_the_countdown_cannot_log_in_during_it(pool: PgPool) {
    account(&pool, "Player").await;
    let mut running = start(&pool, "login-during-shutdown", "", |config| config).await;
    let mut client = greet(&running).await;
    type_into(&mut running, "shutdown 30\n");
    assert_eq!(client.receive().await.code(), 0x0d);

    client.login("Player", PASSWORD, VERSION, true).await;

    client.expect_login_result(4).await;
    let world = wait_for_listed(&database_of(&pool).await, |world| !world.is_accepting_players).await;
    assert_eq!(world.player_count, 0);
}

#[sqlx::test]
async fn a_full_world_says_so(pool: PgPool) {
    account(&pool, "First").await;
    account(&pool, "Second").await;
    let running = start(&pool, "full-world", "", |config| {
        config.replace("max_players = 100", "max_players = 1")
    })
    .await;
    let mut first = greet(&running).await;
    first.login("First", PASSWORD, VERSION, true).await;
    first.expect_login_result(1).await;

    let mut second = greet(&running).await;
    second.login("Second", PASSWORD, VERSION, true).await;
    second.expect_login_result(4).await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.player_count == 1).await;
    drop(first);
    wait_for_listed(&database, |world| world.player_count == 0).await;
}

#[sqlx::test]
async fn a_stopped_database_is_named_and_is_not_a_missing_account(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "unavailable-accounts", "", |config| config).await;
    let mut client = greet(&running).await;
    let mut administrator = crate::support::cut_database_connections(&pool).await;
    client.login("Player", PASSWORD, VERSION, true).await;
    assert_eq!(client.receive().await.code(), 0x0d);
    client.expect_login_result(7).await;

    administrator.reopen().await;
    client.login("Player", PASSWORD, VERSION, true).await;
    client.expect_login_result(1).await;
}

#[sqlx::test]
async fn a_notice_with_an_accent_arrives_in_the_encoding_of_the_server(pool: PgPool) {
    let settings = "[login]\ndatabase_notice = \"Conexión con la base interrumpida\"";
    let running = start(&pool, "encoded-notice", settings, |config| config).await;
    let mut client = greet(&running).await;
    sqlx::query("ALTER TABLE accounts RENAME TO unavailable_accounts")
        .execute(&pool)
        .await
        .unwrap();
    client.login("Player", PASSWORD, VERSION, true).await;
    let notice = client.receive().await;
    assert_eq!(notice.code(), 0x0d);
    assert_eq!(&notice.as_bytes()[13..], b"Conexi\xf3n con la base interrumpida\0");
}

#[sqlx::test]
async fn a_password_the_encoding_cannot_read_is_a_wrong_password(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "invalid-password-encoding", "", |config| {
        config.replace("windows-1252", "utf-8")
    })
    .await;
    let mut client = greet(&running).await;
    client.login("Player", b"\xe9", VERSION, true).await;
    client.expect_login_result(0).await;
    client.login("Player", PASSWORD, VERSION, true).await;
    client.expect_login_result(1).await;
}

pub(super) fn log_text(running: &Running) -> String {
    fs::read_dir(running.scratch.join("logs"))
        .expect("the configured log directory")
        .map(|entry| fs::read_to_string(entry.unwrap().path()).expect("read log file"))
        .collect()
}

#[sqlx::test]
async fn the_password_never_reaches_the_log(pool: PgPool) {
    let mut running = start(
        &pool,
        "secret-redaction",
        "[log]\nlevel = \"trace\"\ndirectory = \"logs\"",
        |config| config,
    )
    .await;
    let mut client = greet(&running).await;
    client.login("Player", b"Bad7Secret", VERSION, true).await;
    client.expect_login_result(0).await;
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    let log = log_text(&running);
    assert!(log.contains("stopped"), "{log}");
    assert!(!log.contains("Bad7Secret"), "{log}");
    assert!(!read_stdout(&mut running).contains("Bad7Secret"));
}

#[sqlx::test]
async fn a_walk_before_the_login_closes_the_connection(pool: PgPool) {
    let running = start(&pool, "walk-before-login", "", |config| config).await;
    let mut client = greet(&running).await;
    client
        .send(Packet::short(0xd3, &[0xb6, 0x73, 0x73, 0x76, 0x70]).unwrap())
        .await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_connection_that_never_logs_in_is_closed_after_30_seconds(pool: PgPool) {
    let running = start(&pool, "login-deadline", "", |config| config).await;
    let mut client = greet(&running).await;
    let started = Instant::now();
    client.keepalive(1).await;
    client.expect_closed(Duration::from_secs(35)).await;
    assert!(started.elapsed() >= Duration::from_secs(29), "{:?}", started.elapsed());
}

#[sqlx::test]
async fn the_keepalive_renews_the_idle_limit(pool: PgPool) {
    account(&pool, "Silent").await;
    account(&pool, "Active").await;
    let running = start(&pool, "keepalive-renews", "", |config| config).await;
    let mut silent = greet(&running).await;
    silent.login("Silent", PASSWORD, VERSION, true).await;
    silent.expect_login_result(1).await;
    let started = Instant::now();

    let mut active = greet(&running).await;
    active.login("Active", PASSWORD, VERSION, true).await;
    active.expect_login_result(1).await;
    active.keepalive(0).await;

    let check_active = async {
        for tick in [20_000, 40_000, 60_000] {
            active.expect_silence(Duration::from_secs(20)).await;
            active.keepalive(tick).await;
        }
        active.expect_silence(Duration::from_secs(1)).await;
    };
    let check_silent = async {
        silent.expect_closed(Duration::from_secs(65)).await;
        assert!(started.elapsed() >= Duration::from_secs(59), "{:?}", started.elapsed());
    };
    tokio::join!(check_active, check_silent);
}

#[sqlx::test]
async fn a_flood_of_logins_checks_few_passwords_at_once(pool: PgPool) {
    let mut running = start(
        &pool,
        "bounded-checks",
        "[log]\nlevel = \"trace\"\ndirectory = \"logs\"\n[login]\nconcurrent_password_checks = 2",
        |config| config,
    )
    .await;
    let mut clients = JoinSet::new();
    for index in 0..12 {
        let mut client = greet(&running).await;
        clients.spawn(async move {
            client.login(&format!("Missing{index}"), b"wrong", VERSION, true).await;
            let reply = client.receive_within(Duration::from_secs(30)).await;
            assert_eq!(reply.as_bytes(), [0xc1, 5, 0xf1, 1, 0]);
        });
    }
    type_into(&mut running, "status\n");
    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;
    while let Some(result) = clients.join_next().await {
        result.expect("a login receives its reply");
    }
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    assert!(read_stdout(&mut running).contains("accepting players"));
    let log = log_text(&running);
    let active_counts: Vec<_> = log
        .lines()
        .filter(|event| event.contains("checking password"))
        .map(password_checks_active)
        .collect();
    assert_eq!(active_counts.len(), 12);
    assert!(
        active_counts.iter().all(|count| (1..=2).contains(count)),
        "{active_counts:?}"
    );
}

fn password_checks_active(event: &str) -> usize {
    let (_, count) = event
        .split_once("\"active\":")
        .expect("the trace reports the active count");
    let count = count.split([',', '}']).next().unwrap();
    count.parse().expect("the active count is numeric")
}
