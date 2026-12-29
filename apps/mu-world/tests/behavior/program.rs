use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sqlx::PgPool;

use crate::characters::Generation;
use crate::support::{
    WAIT, WORLD, config_text, database_of, free_address, live_world, open_session, session_count, url_of,
    wait_for_listed, world_0,
};

mod startup;

const DATABASE_VARIABLE: &str = "MU_WORLD_BEHAVIOR_DATABASE_URL";
const DIRECTORY_ATTEMPTS: usize = 64;
const REGISTRY: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 3\n";
const COUNTDOWN: &str = "[registry]\nrenew_seconds = 90\ntakeover_seconds = 120\n\n\
                         [shutdown]\nnotice = \"Cerrará en {seconds} s\"\n";

pub(super) struct Running {
    pub(super) child: Child,
    pub(super) scratch: PathBuf,
    pub(super) address: SocketAddr,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

fn start(name: &str, database_url: Option<&str>) -> Running {
    start_with(name, database_url, REGISTRY)
}

fn start_with(name: &str, database_url: Option<&str>, settings: &str) -> Running {
    spawn(name, database_url, |address| {
        format!("{}\n{settings}", config_text(address))
    })
}

pub(super) fn spawn(name: &str, database_url: Option<&str>, config_text: impl FnOnce(SocketAddr) -> String) -> Running {
    spawn_updating(name, database_url, "apply", config_text)
}

fn directory_error(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("cannot create directory {}: {error}", path.display()),
    )
}

fn reserve_directory(name: &str, next: &AtomicUsize) -> io::Result<PathBuf> {
    let parent = std::env::temp_dir();
    fs::create_dir_all(&parent).map_err(|error| directory_error(&parent, error))?;
    reserve_in(&parent, name, next)
}

fn reserve_in(parent: &Path, name: &str, next: &AtomicUsize) -> io::Result<PathBuf> {
    let mut last = PathBuf::new();
    for _ in 0..DIRECTORY_ATTEMPTS {
        let serial = next.fetch_add(1, Ordering::Relaxed);
        let scratch = parent.join(format!("mu-world-program-{}-{name}-{serial}", std::process::id()));
        match fs::create_dir(&scratch) {
            Ok(()) => return Ok(scratch),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => last = scratch,
            Err(error) => return Err(directory_error(&scratch, error)),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        format!("cannot reserve {} after {DIRECTORY_ATTEMPTS} attempts", last.display()),
    ))
}

/// `schema_updates` is what the program is told to do with pending migrations; most tests are not about that.
pub(super) fn spawn_updating(
    name: &str,
    database_url: Option<&str>,
    schema_updates: &str,
    config_text: impl FnOnce(SocketAddr) -> String,
) -> Running {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let scratch = reserve_directory(name, &NEXT).expect("reserve world test directory");
    let config = scratch.join("mu-world.toml");
    let address = free_address();
    fs::write(
        &config,
        format!(
            "{}\n[database]\nurl_env = \"{DATABASE_VARIABLE}\"\nschema_updates = \"{schema_updates}\"\n",
            config_text(address)
        ),
    )
    .expect("write config");
    let mut command = Command::new(env!("CARGO_BIN_EXE_mu-world"));
    command
        .current_dir(&scratch)
        .arg("--config")
        .arg(&config)
        .env_remove(DATABASE_VARIABLE)
        .env_remove("MU_JOINT_RUN_FILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(url) = database_url {
        command.env(DATABASE_VARIABLE, url);
    }
    let child = command.spawn().expect("start mu-world");
    Running {
        child,
        scratch,
        address,
    }
}

pub(super) fn type_into(running: &mut Running, text: &str) {
    let stdin = running.child.stdin.as_mut().expect("piped stdin");
    stdin.write_all(text.as_bytes()).expect("type");
    stdin.flush().expect("flush");
}

pub(super) fn wait_for_exit(running: &mut Running) -> std::process::ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = running.child.try_wait().expect("wait") {
            return status;
        }
        assert!(started.elapsed() < WAIT, "mu-world did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(super) fn read_stderr(running: &mut Running) -> String {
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

async fn wait_until_open(pool: &PgPool) {
    wait_for_listed(&database_of(pool).await, |world| world.is_accepting_players).await;
}

pub(super) async fn assert_left_closed(pool: &PgPool) {
    let listed = world_0(&database_of(pool).await).await.expect("the row stays");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

pub(super) fn send_terminate(running: &Running) {
    let status = Command::new("kill")
        .arg("-TERM")
        .arg(running.child.id().to_string())
        .status()
        .expect("kill");
    assert!(status.success());
}

pub(super) fn read_stdout(running: &mut Running) -> String {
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

#[test]
fn same_named_launches_keep_their_own_configuration() {
    let first = start_with("same-name", None, REGISTRY);
    let second = start_with("same-name", None, COUNTDOWN);
    let first_path = first.scratch.join("mu-world.toml");
    let second_path = second.scratch.join("mu-world.toml");

    let first_config = fs::read_to_string(first_path).expect("read first configuration");
    let second_config = fs::read_to_string(&second_path).expect("read second configuration");
    assert!(first_config.contains(REGISTRY), "{first_config}");
    assert!(second_config.contains(COUNTDOWN), "{second_config}");

    drop(first);
    assert_eq!(
        fs::read_to_string(second_path).expect("reread second configuration"),
        second_config
    );
}

#[test]
fn launches_on_different_threads_get_separate_directories() {
    let first = std::thread::spawn(|| spawn("shared-label", None, config_text));
    let second = spawn_updating("shared-label", None, "ask", config_text);
    let first = first.join().expect("launch on another thread");

    assert_ne!(first.scratch, second.scratch);
}

#[test]
fn a_new_run_leaves_an_existing_launch_directory_untouched() {
    let first_launch = || reserve_directory("reused-pid", &AtomicUsize::new(0)).expect("reserve launch directory");
    let previous = first_launch();
    let witness = previous.join("mu-world.toml");
    fs::write(&witness, "previous run").expect("leave a witness");

    let fresh = first_launch();
    assert_ne!(fresh, previous);
    fs::remove_dir(fresh).expect("the new directory is empty");
    assert_eq!(fs::read_to_string(witness).expect("read the witness"), "previous run");
    fs::remove_dir_all(previous).expect("remove the previous run");
}

#[cfg(unix)]
#[test]
fn launches_create_a_missing_temporary_parent() {
    let root = reserve_directory("missing-parent", &AtomicUsize::new(0)).expect("reserve test root");
    let parent = root.join("missing/tmp");
    let output = Command::new(std::env::current_exe().expect("locate behavior tests"))
        .args(["--exact", "program::same_named_launches_keep_their_own_configuration"])
        .env("TMPDIR", &parent)
        .output()
        .expect("run the launcher test with a missing TMPDIR");
    let created = parent.is_dir();
    fs::remove_dir_all(root).expect("remove test root");

    assert!(output.status.success(), "{output:?}");
    assert!(created, "the launcher did not create {}", parent.display());
}

#[test]
fn repeated_collisions_report_the_path_and_attempt_count() {
    let root = reserve_directory("collisions", &AtomicUsize::new(0)).expect("reserve test root");
    let next = AtomicUsize::new(0);
    let mut last = PathBuf::new();
    for _ in 0..DIRECTORY_ATTEMPTS {
        last = reserve_in(&root, "occupied", &next).expect("occupy a launch directory");
    }
    let result = reserve_in(&root, "occupied", &AtomicUsize::new(0));
    fs::remove_dir_all(root).expect("remove test root");

    let error = result.expect_err("stop after exhausting the directory attempts");
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    let message = error.to_string();
    assert!(message.contains("64 attempts"), "{message}");
    assert!(message.contains(&last.display().to_string()), "{message}");
}

#[sqlx::test]
async fn clears_its_sessions_and_only_then_is_listed_open(pool: PgPool) {
    let database = database_of(&pool).await;
    let old = live_world(&database, "Old", Duration::from_secs(3)).await;
    open_session(&database).await;
    database.retire_world(WORLD, old).await.expect("retire the old run");

    let mut cleanup_blocked = pool.begin().await.expect("begin transaction");
    sqlx::query("LOCK TABLE account_sessions IN SHARE MODE")
        .execute(&mut *cleanup_blocked)
        .await
        .expect("hold startup cleanup until the world is listed");
    let mut running = start("listed", Some(&url_of(&pool)));

    let listed = wait_for_listed(&database, |world| world.name == "Main").await;
    assert_eq!(
        (
            listed.name.as_str(),
            listed.address.as_str(),
            listed.port,
            listed.max_players
        ),
        ("Main", "192.0.2.10", running.address.port(), 100)
    );
    assert_eq!((listed.player_count, listed.is_accepting_players), (0, false));
    assert_eq!(session_count(&pool).await, 1);
    assert_refuses_tcp(running.address);

    cleanup_blocked.commit().await.expect("allow startup cleanup");
    wait_for_listed(&database, |world| world.is_accepting_players).await;
    assert_eq!(session_count(&pool).await, 0);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn quit_stops_it_and_leaves_the_world_closed(pool: PgPool) {
    let mut running = start("quit", Some(&url_of(&pool)));
    wait_until_open(&pool).await;

    type_into(&mut running, "quit\n");

    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn shutdown_records_that_the_world_stopped_in_the_log_file(pool: PgPool) {
    let settings = format!("{REGISTRY}\n[log]\ndirectory = \"logs\"\n");
    let mut running = start_with("shutdown-log", Some(&url_of(&pool)), &settings);
    wait_until_open(&pool).await;

    type_into(&mut running, "shutdown\n");

    assert!(wait_for_exit(&mut running).success());
    let entries = fs::read_dir(running.scratch.join("logs")).expect("the configured log directory");
    let events: String = entries
        .map(|entry| fs::read_to_string(entry.expect("log entry").path()).expect("read log file"))
        .collect();
    assert!(events.contains(r#""message":"stopped""#), "{events}");
}

#[sqlx::test]
async fn shutdown_reports_a_session_cleanup_failure(pool: PgPool) {
    let mut running = start("shutdown-cleanup-failure", Some(&url_of(&pool)));
    wait_until_open(&pool).await;
    sqlx::query("ALTER TABLE account_sessions RENAME TO unavailable_sessions")
        .execute(&pool)
        .await
        .expect("the database refuses session cleanup");

    type_into(&mut running, "shutdown\n");

    assert!(!wait_for_exit(&mut running).success());
    let error = read_stderr(&mut running);
    assert!(error.contains("cannot clean up the world"), "{error}");
    assert!(error.contains("clear_sessions_of"), "{error}");
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn piped_help_lists_world_commands_and_passes_input_to_the_parser(pool: PgPool) {
    let mut running = start("piped-help", Some(&url_of(&pool)));
    wait_until_open(&pool).await;
    type_into(&mut running, "help\ns\nshutdown soon\npanel\nstatus\nshutdown\n");
    assert!(wait_for_exit(&mut running).success());

    let answers = read_stdout(&mut running);
    assert!(
        answers.lines().any(|line| line.starts_with("shutdown [seconds]")),
        "{answers}"
    );
    assert!(answers.lines().any(|line| line.starts_with("players ")), "{answers}");
    assert!(answers.contains("unknown command `s`"), "{answers}");
    assert!(answers.contains("`soon` is not a number of seconds"), "{answers}");
    assert!(answers.contains("`panel` needs an interactive terminal"), "{answers}");
    assert!(answers.contains("players: 0 of 100, accepting players"), "{answers}");
    assert!(!answers.lines().any(|line| line.starts_with("account ")), "{answers}");
    for absent in ["worlds", "\x1b", "❯", "Tab  Complete"] {
        assert!(!answers.contains(absent), "{answers}");
    }
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn a_shutdown_with_seconds_stops_it_after_them(pool: PgPool) {
    let mut running = start("shutdown", Some(&url_of(&pool)));
    wait_until_open(&pool).await;

    type_into(&mut running, "shutdown 1\n");
    let asked = Instant::now();

    assert!(wait_for_exit(&mut running).success());
    assert!(asked.elapsed() >= Duration::from_millis(900), "{:?}", asked.elapsed());
    assert_left_closed(&pool).await;
}

fn assert_refuses_tcp(address: SocketAddr) {
    let refused = TcpStream::connect_timeout(&address, WAIT).expect_err("the listener refuses TCP");
    assert_eq!(refused.kind(), ErrorKind::ConnectionRefused);
}

fn connect_client(address: SocketAddr) -> TcpStream {
    let mut client = TcpStream::connect_timeout(&address, WAIT).expect("the open world accepts TCP");
    client.set_read_timeout(Some(WAIT)).expect("bound client reads");
    let mut greeting = [0; 12];
    client.read_exact(&mut greeting).expect("receive the connect greeting");
    assert_eq!(greeting, *b"\xc1\x0c\xf1\x00\x01\x12\xc010209");
    client
}

fn unsupported_address_family(error: &std::io::Error) -> bool {
    // Rust has no portable ErrorKind for EAFNOSUPPORT.
    let code = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "mips" | "mips64" | "mips32r6" | "mips64r6") => 124,
        ("linux", "sparc" | "sparc64") | ("macos" | "freebsd" | "openbsd" | "netbsd" | "dragonfly", _) => 47,
        ("linux", _) => 97,
        ("windows", _) => 10047,
        _ => return false,
    };
    error.raw_os_error() == Some(code)
}

#[sqlx::test]
async fn a_configured_listen_backlog_keeps_ipv4_and_ipv6_greetings(pool: PgPool) {
    for loopback in [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)] {
        let address = match TcpListener::bind((loopback, 0)) {
            Ok(listener) => listener.local_addr().unwrap(),
            Err(error) if loopback.is_ipv6() && unsupported_address_family(&error) => {
                eprintln!("skipping the IPv6 greeting on {loopback}: {error}");
                continue;
            }
            Err(error) => panic!("cannot bind to {loopback}: {error}"),
        };
        let mut running = spawn("backlog", Some(&url_of(&pool)), |_| {
            format!("{}\n[limits]\nlisten_backlog = 17\n", config_text(address))
        });
        wait_until_open(&pool).await;
        drop(connect_client(address));
        type_into(&mut running, "quit\n");
        assert!(wait_for_exit(&mut running).success());
        let log = read_stderr(&mut running);
        assert!(
            log.split_whitespace().any(|field| field == "requested_backlog=17"),
            "{log}"
        );
    }
}

#[sqlx::test]
async fn an_occupied_listener_port_leaves_the_world_closed(pool: PgPool) {
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = occupied.local_addr().unwrap();
    let mut running = spawn("busy-port", Some(&url_of(&pool)), |_| {
        format!("{}\n[limits]\nlisten_backlog = 17\n", config_text(address))
    });
    assert!(!wait_for_exit(&mut running).success());
    let error = read_stderr(&mut running);
    assert!(error.contains(&format!("cannot listen on {address}")), "{error}");
    assert_left_closed(&pool).await;
}

fn read_countdown_notice(client: &mut TcpStream) -> Vec<u8> {
    let mut header = [0; 4];
    client.read_exact(&mut header).expect("receive the countdown notice");
    assert_eq!((header[0], header[2], header[3]), (0xc1, 0x0d, 1));
    let mut body = vec![0; usize::from(header[1]).checked_sub(4).expect("valid packet length")];
    client.read_exact(&mut body).expect("receive the complete notice");
    body[9..].to_vec()
}

#[sqlx::test]
async fn a_shutdown_with_a_countdown_refuses_new_connections_at_once(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start_with("countdown", Some(&url_of(&pool)), COUNTDOWN);
    wait_for_listed(&database, |world| world.is_accepting_players).await;
    let mut client = connect_client(running.address);

    type_into(&mut running, "shutdown 30\n");

    assert_eq!(read_countdown_notice(&mut client), b"Cerrar\xe1 en 30 s\0");
    assert_refuses_tcp(running.address);
    wait_for_listed(&database, |world| !world.is_accepting_players).await;
    assert!(running.child.try_wait().expect("wait").is_none(), "mu-world stopped");

    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    client
        .read_to_end(&mut Vec::new())
        .expect("the existing connection closes");
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn the_final_countdown_reaches_the_connected_client_before_shutdown(pool: PgPool) {
    let mut running = start_with("last-notice", Some(&url_of(&pool)), COUNTDOWN);
    wait_until_open(&pool).await;
    let mut client = connect_client(running.address);
    type_into(&mut running, "shutdown 2\n");

    assert_eq!(read_countdown_notice(&mut client), b"Cerrar\xe1 en 2 s\0");
    assert_eq!(read_countdown_notice(&mut client), b"Cerrar\xe1 en 1 s\0");
    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn players_reports_the_number_of_players_in_the_world(pool: PgPool) {
    let mut running = start("players", Some(&url_of(&pool)));
    wait_until_open(&pool).await;

    type_into(&mut running, "players\nquit\n");

    assert!(wait_for_exit(&mut running).success());
    let answers = read_stdout(&mut running);
    assert!(answers.lines().any(|line| line == "players: 0 of 100"), "{answers}");
}

#[sqlx::test]
async fn a_shutdown_past_the_longest_countdown_is_refused_and_the_world_keeps_running(pool: PgPool) {
    let mut running = start("far-shutdown", Some(&url_of(&pool)));
    wait_until_open(&pool).await;

    type_into(&mut running, "shutdown 3601\nshutdown 18446744073709551615\n");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(running.child.try_wait().expect("wait").is_none(), "mu-world stopped");
    type_into(&mut running, "quit\n");

    assert!(wait_for_exit(&mut running).success());
    let answers = read_stdout(&mut running);
    assert_eq!(answers.matches("3600 s at most").count(), 2, "{answers}");
}

#[sqlx::test]
async fn sigterm_leaves_no_session_and_the_world_listed_closed(pool: PgPool) {
    let mut running = start("terminate", Some(&url_of(&pool)));
    wait_until_open(&pool).await;

    open_session(&database_of(&pool).await).await;
    assert_eq!(session_count(&pool).await, 1);

    send_terminate(&running);

    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
    assert_eq!(session_count(&pool).await, 0);
}

const DEATH_PROFILE: &str = "profiles/repack-1.02i.toml";

fn profile_without_death(name: &str) -> Generation {
    let generation = Generation::copy(name);
    let profile = fs::read_to_string(generation.path(DEATH_PROFILE)).expect("read the profile");
    let (before, rest) = profile.split_once("[death]").expect("the bundled death rules");
    let (_, progression) = rest.split_once("[progression.").expect("the progression rules");
    generation.write(DEATH_PROFILE, &format!("{before}[progression.{progression}"));
    generation
}

fn monster_free_profile_without_death(name: &str) -> Generation {
    let generation = profile_without_death(name);
    let manifest = fs::read_to_string(generation.path("generation.toml")).expect("read the manifest");
    generation.write("generation.toml", &manifest.replace("season-1", "no-monsters"));
    generation
}

#[sqlx::test]
async fn a_profile_with_monsters_requires_death_rules(pool: PgPool) {
    let generation = profile_without_death("missing-death-with-monsters");
    let mut running = spawn("missing-death-with-monsters", Some(&url_of(&pool)), |address| {
        generation.apply(config_text(address))
    });
    type_into(&mut running, "quit\n");

    let status = wait_for_exit(&mut running);
    let error = read_stderr(&mut running);

    assert!(!status.success(), "the world started without death rules");
    assert!(error.contains("mu-world.toml:10: world.game_profile"), "{error}");
    assert!(
        error.contains(generation.path(DEATH_PROFILE).to_str().unwrap()),
        "{error}"
    );
    assert!(error.contains("[death]") && error.contains("monsters"), "{error}");
}

#[sqlx::test]
async fn death_zen_module_without_death_rules_names_the_selected_profile(pool: PgPool) {
    let name = "missing-death-with-zen-module";
    let generation = profile_without_death(name);
    let module = generation.path("scripts/death_zen_loss.luau");
    generation.add_module(
        "death_zen_loss",
        include_str!("../../../../generations/season-1/scripts/death_zen_loss.luau"),
    );
    let mut running = spawn(name, Some(&url_of(&pool)), |address| {
        format!(
            "{}\n[death_zen_module]\npath = '{}'\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\n\
             concurrent_evaluations = 1\nwaiting_evaluations = 1\n",
            generation.apply(config_text(address)),
            module.display()
        )
    });
    type_into(&mut running, "quit\n");

    assert!(!wait_for_exit(&mut running).success());
    let error = read_stderr(&mut running);
    let declaration = running.scratch.join("mu-world.toml");
    assert_eq!(
        error.trim_end(),
        format!(
            "{}:10: world.game_profile: {}: the [death] table is required by the death Zen module ({}:20: death_zen_module.path: {})",
            declaration.display(),
            generation.path(DEATH_PROFILE).display(),
            declaration.display(),
            module.display(),
        )
    );
}

#[sqlx::test]
async fn a_world_without_monsters_can_omit_death_rules(pool: PgPool) {
    let generation = monster_free_profile_without_death("missing-death-no-monsters");
    let mut running = crate::login::start(&pool, "missing-death-no-monsters", "", |config| {
        generation.apply(config)
    })
    .await;

    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn a_pvp_world_without_monsters_requires_death_rules(pool: PgPool) {
    let generation = monster_free_profile_without_death("missing-death-pvp");
    let mut running = spawn("missing-death-pvp", Some(&url_of(&pool)), |address| {
        generation.apply(config_text(address).replace("pvp = false", "pvp = true"))
    });
    type_into(&mut running, "quit\n");

    let status = wait_for_exit(&mut running);
    let error = read_stderr(&mut running);

    assert!(!status.success(), "the PvP world started without death rules");
    assert!(error.contains("[death]") && error.contains("PvP"), "{error}");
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
    let first = live_world(&database, "First", Duration::from_secs(3)).await;
    let mut second = start("second", Some(&url_of(&pool)));

    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        database
            .renew_world(WORLD, first, storage::Presence::new(4, true), Duration::from_secs(3))
            .await
            .expect("renew");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    assert_eq!(world_0(&database).await.expect("listed").name, "First");
    assert!(
        second.child.try_wait().expect("wait").is_none(),
        "the second program stopped"
    );
    type_into(&mut second, "status\nquit\n");
    assert!(wait_for_exit(&mut second).success());
    let answers = read_stdout(&mut second);
    assert!(answers.contains("registration: waiting"), "{answers}");
    assert!(
        answers.contains("players: 0 of 100, not accepting players"),
        "{answers}"
    );
    assert_eq!(world_0(&database).await.expect("listed").name, "First");
}

mod schema_updates;
mod upgrade;
