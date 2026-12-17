use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sqlx::PgPool;

use crate::support::{database_of, url_of, world_0};

const DATABASE_VARIABLE: &str = "MU_WORLD_BEHAVIOR_DATABASE_URL";
const WAIT: Duration = Duration::from_secs(10);

struct Running {
    child: Child,
    scratch: PathBuf,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

fn config_text() -> String {
    format!(
        "[world]\nid = 0\nname = \"Main\"\nhost = \"192.0.2.10\"\nmax_players = 100\nlisted = true\n\n\
         [client]\nlisten = \"127.0.0.1:55901\"\n\n[registry]\nrenew_seconds = 1\ntakeover_seconds = 3\n\n\
         [database]\nurl_env = \"{DATABASE_VARIABLE}\"\n"
    )
}

fn start(name: &str, database_url: Option<&str>) -> Running {
    let scratch = std::env::temp_dir().join(format!("mu-world-program-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("temp dir");
    let config = scratch.join("mu-world.toml");
    std::fs::write(&config, config_text()).expect("write config");
    let mut command = Command::new(env!("CARGO_BIN_EXE_mu-world"));
    command
        .arg("--config")
        .arg(&config)
        .env_remove(DATABASE_VARIABLE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(url) = database_url {
        command.env(DATABASE_VARIABLE, url);
    }
    let child = command.spawn().expect("start mu-world");
    Running { child, scratch }
}

fn type_into(running: &mut Running, text: &str) {
    let stdin = running.child.stdin.as_mut().expect("piped stdin");
    stdin.write_all(text.as_bytes()).expect("type");
    stdin.flush().expect("flush");
}

fn wait_for_exit(running: &mut Running) -> std::process::ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = running.child.try_wait().expect("wait") {
            return status;
        }
        assert!(started.elapsed() < WAIT, "mu-world did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn read_stderr(running: &mut Running) -> String {
    let mut error = String::new();
    running
        .child
        .stderr
        .as_mut()
        .expect("piped stderr")
        .read_to_string(&mut error)
        .expect("stderr");
    error
}

async fn wait_until_listed(pool: &PgPool) {
    let database = database_of(pool).await;
    let started = Instant::now();
    while world_0(&database)
        .await
        .is_none_or(|world| world.seconds_since_seen.is_none())
    {
        assert!(started.elapsed() < WAIT, "the world never appeared in the table");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn assert_left_closed(pool: &PgPool) {
    let listed = world_0(&database_of(pool).await).await.expect("the row stays");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

fn send_terminate(running: &Running) {
    let status = Command::new("kill")
        .arg("-TERM")
        .arg(running.child.id().to_string())
        .status()
        .expect("kill");
    assert!(status.success());
}

fn read_stdout(running: &mut Running) -> String {
    let mut answers = String::new();
    running
        .child
        .stdout
        .as_mut()
        .expect("piped stdout")
        .read_to_string(&mut answers)
        .expect("stdout");
    answers
}

#[sqlx::test]
async fn is_listed_closed_and_empty_once_it_starts(pool: PgPool) {
    let _running = start("listed", Some(&url_of(&pool)));

    wait_until_listed(&pool).await;

    let listed = world_0(&database_of(&pool).await).await.expect("listed");
    assert_eq!(
        (
            listed.name.as_str(),
            listed.address.as_str(),
            listed.port,
            listed.max_players
        ),
        ("Main", "192.0.2.10", 55901, 100)
    );
    assert_eq!((listed.player_count, listed.is_accepting_players), (0, false));
}

#[sqlx::test]
async fn quit_stops_it_and_leaves_the_world_closed(pool: PgPool) {
    let mut running = start("quit", Some(&url_of(&pool)));
    wait_until_listed(&pool).await;

    type_into(&mut running, "quit\n");

    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn piped_help_lists_world_commands_and_passes_input_to_the_parser(pool: PgPool) {
    let mut running = start("piped-help", Some(&url_of(&pool)));
    type_into(&mut running, "help\ns\nshutdown soon\nshutdown\n");
    assert!(wait_for_exit(&mut running).success());

    let answers = read_stdout(&mut running);
    assert!(
        answers.lines().any(|line| line.starts_with("shutdown [seconds]")),
        "{answers}"
    );
    assert!(answers.contains("unknown command `s`"), "{answers}");
    assert!(answers.contains("`soon` is not a number of seconds"), "{answers}");
    for absent in ["account", "worlds", "\x1b", "❯", "Tab  Complete"] {
        assert!(!answers.contains(absent), "{answers}");
    }
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn a_shutdown_with_seconds_stops_it_after_them(pool: PgPool) {
    let mut running = start("shutdown", Some(&url_of(&pool)));
    wait_until_listed(&pool).await;

    type_into(&mut running, "shutdown 1\n");
    let asked = Instant::now();

    assert!(wait_for_exit(&mut running).success());
    assert!(asked.elapsed() >= Duration::from_millis(900), "{:?}", asked.elapsed());
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn a_shutdown_past_the_longest_countdown_is_refused_and_the_world_keeps_running(pool: PgPool) {
    let mut running = start("far-shutdown", Some(&url_of(&pool)));
    wait_until_listed(&pool).await;

    type_into(&mut running, "shutdown 3601\nshutdown 18446744073709551615\n");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(running.child.try_wait().expect("wait").is_none(), "mu-world stopped");
    type_into(&mut running, "quit\n");

    assert!(wait_for_exit(&mut running).success());
    let answers = read_stdout(&mut running);
    assert_eq!(answers.matches("3600 s at most").count(), 2, "{answers}");
}

#[sqlx::test]
async fn the_terminate_signal_leaves_the_world_closed(pool: PgPool) {
    let mut running = start("terminate", Some(&url_of(&pool)));
    wait_until_listed(&pool).await;

    send_terminate(&running);

    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn does_not_start_without_the_database_and_says_why(_pool: PgPool) {
    let mut running = start("no-database", None);

    let status = wait_for_exit(&mut running);

    let error = read_stderr(&mut running);
    assert!(!status.success());
    assert!(error.contains(DATABASE_VARIABLE), "{error}");
}

#[sqlx::test]
async fn does_not_start_when_another_world_has_its_name_and_says_why(pool: PgPool) {
    let database = database_of(&pool).await;
    let other = storage::WorldAnnouncement {
        id: storage::WorldId::new(1),
        ..crate::support::announcement("Main")
    };
    database
        .announce_world(&other, Duration::from_secs(3))
        .await
        .expect("world 1 takes the name");
    let mut running = start("name-taken", Some(&url_of(&pool)));

    let status = wait_for_exit(&mut running);

    let error = read_stderr(&mut running);
    assert!(!status.success());
    assert!(
        error.contains("refused") && error.contains("worlds_name_key"),
        "{error}"
    );
}

#[sqlx::test]
async fn the_world_a_live_one_holds_is_not_taken_by_a_new_program(pool: PgPool) {
    let database = database_of(&pool).await;
    let first = crate::support::live_world(&database, "First", Duration::from_secs(3)).await;
    let mut second = start("second", Some(&url_of(&pool)));

    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        database
            .renew_world(crate::support::WORLD, first, 4, true)
            .await
            .expect("renew");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    assert_eq!(world_0(&database).await.expect("listed").name, "First");
    assert!(
        second.child.try_wait().expect("wait").is_none(),
        "the second program stopped"
    );
    type_into(&mut second, "quit\n");
    assert!(wait_for_exit(&mut second).success());
    assert_eq!(world_0(&database).await.expect("listed").name, "First");
}

mod upgrade;
