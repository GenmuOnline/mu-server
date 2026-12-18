use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use storage::{Announcement, Database, PoolLimits, RunId, WorldAnnouncement, WorldId};

use crate::support::{LIST_REQUEST, SELECT_WORLD_0, WORLD_0_ADDRESS};

const ADDRESS_LENGTH: usize = 22;
pub(super) const DATABASE_VARIABLE: &str = "MU_LOGIN_BEHAVIOR_DATABASE_URL";
const WAIT: Duration = Duration::from_secs(10);

pub(super) struct Running {
    pub(super) child: Child,
    pub(super) address: SocketAddr,
    _scratch: Scratch,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A folder for one run's files, removed when the test ends.
pub(super) struct Scratch {
    pub(super) path: PathBuf,
}

impl Scratch {
    pub(super) fn path_of(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mu-login-program-{}-{name}", std::process::id()))
    }

    pub(super) fn new(name: &str) -> Self {
        let path = Self::path_of(name);
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub(super) fn free_address() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a free port");
    listener.local_addr().expect("local address")
}

/// The configuration of a run: it reads the database named by `DATABASE_VARIABLE` every second.
pub(super) fn config_text(address: SocketAddr) -> String {
    let obfuscation = cfg!(feature = "obfuscation");
    format!(
        "[client]\nlisten = \"{address}\"\nobfuscation = {obfuscation}\nlauncher_version = \"0.97.02\"\n\n\
         [database]\nurl_env = \"{DATABASE_VARIABLE}\"\n\n[worlds]\nrefresh_seconds = 1\nseen_within_seconds = 4\n"
    )
}

/// The address of the `#[sqlx::test]` database, with the credentials of `DATABASE_URL`.
pub(super) fn url_of(pool: &PgPool) -> String {
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL names the server of the tests");
    let (server, _) = base.rsplit_once('/').expect("an address with a database");
    let name = pool
        .connect_options()
        .get_database()
        .expect("a database name")
        .to_owned();
    format!("{server}/{name}")
}

/// World 0 of the recording, accepting players, with `player_count` of its 100 places taken.
pub(super) async fn announce_world_0(pool: &PgPool, player_count: u32) -> (Database, RunId) {
    let limits = PoolLimits {
        connections: 2,
        acquire: Duration::from_secs(5),
    };
    let database = Database::connect_lazy(&url_of(pool), limits).expect("a valid address");
    database.migrate().await.expect("migrate");
    let world = WorldAnnouncement {
        id: WorldId::new(0),
        name: "Main".to_owned(),
        address: "192.0.2.10".to_owned(),
        port: 55901,
        max_players: 100,
        is_listed: true,
    };
    let run = match database
        .announce_world(&world, Duration::from_secs(30))
        .await
        .expect("announce")
    {
        Announcement::Started(run) => run,
        Announcement::Occupied { .. } => panic!("world 0 is taken"),
    };
    database
        .renew_world(
            world.id,
            run,
            storage::Presence::new(player_count, true),
            Duration::from_secs(30),
        )
        .await
        .expect("renew");
    (database, run)
}

/// Keeps world 0 seen while a test runs for longer than the time it can go unseen.
pub(super) async fn renew_world_0(database: &Database, run: RunId, accepting: bool) {
    database
        .renew_world(
            WorldId::new(0),
            run,
            storage::Presence::new(1, accepting),
            Duration::from_secs(30),
        )
        .await
        .expect("renew");
}

/// The list of world 0 as the client of this build receives it.
pub(super) fn list_of_world_0(load: u8) -> Vec<u8> {
    if cfg!(feature = "obfuscation") {
        vec![0xC2, 0x00, 0x0A, 0xF4, 0x02, 0x01, 0x00, 0x00, load, 0xCC]
    } else {
        vec![0xC2, 0x00, 0x0B, 0xF4, 0x06, 0x00, 0x01, 0x00, 0x00, load, 0x00]
    }
}

/// Without a database: the variable of the configuration is not set.
pub(super) fn start(name: &str, config_for: impl Fn(SocketAddr) -> String) -> Running {
    start_with_env(name, &[], config_for)
}

pub(super) fn start_on(name: &str, database_url: &str, config_for: impl Fn(SocketAddr) -> String) -> Running {
    start_with_env(name, &[(DATABASE_VARIABLE, database_url)], config_for)
}

/// `variables` are given to the program on top of what the test itself has.
pub(super) fn start_with_env(
    name: &str,
    variables: &[(&str, &str)],
    config_for: impl Fn(SocketAddr) -> String,
) -> Running {
    let address = free_address();
    let scratch = Scratch::new(name);
    let config = scratch.path.join("mu-login.toml");
    std::fs::write(&config, config_for(address)).expect("write config");
    let child = Command::new(env!("CARGO_BIN_EXE_mu-login"))
        .arg("--config")
        .arg(&config)
        .envs(variables.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start mu-login");
    Running {
        child,
        address,
        _scratch: scratch,
    }
}

fn connect(address: SocketAddr) -> TcpStream {
    let started = Instant::now();
    loop {
        match TcpStream::connect(address) {
            Ok(stream) => {
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .expect("read timeout");
                return stream;
            }
            Err(error) => assert!(started.elapsed() < WAIT, "mu-login never listened: {error}"),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(super) fn greeted(address: SocketAddr) -> TcpStream {
    let mut stream = connect(address);
    let mut hello = [0; 4];
    stream.read_exact(&mut hello).expect("hello");
    stream
}

pub(super) fn ask_on(stream: &mut TcpStream, answer_length: usize) -> Vec<u8> {
    stream.write_all(&LIST_REQUEST).expect("ask");
    let mut list = vec![0; answer_length];
    stream.read_exact(&mut list).expect("the list");
    list
}

pub(super) fn ask_for_the_list(address: SocketAddr, answer_length: usize) -> Vec<u8> {
    ask_on(&mut greeted(address), answer_length)
}

/// Asks again until the list is `expected`; a shorter or different answer just means the list is not there yet.
pub(super) fn wait_for_the_list(address: SocketAddr, expected: &[u8]) {
    let started = Instant::now();
    while read_list(address) != expected {
        assert!(started.elapsed() < WAIT, "the list never became {expected:02X?}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn read_list(address: SocketAddr) -> Vec<u8> {
    let mut stream = greeted(address);
    stream.write_all(&LIST_REQUEST).expect("ask");
    let mut list = [0; 64];
    let read = stream.read(&mut list).unwrap_or(0);
    list[..read].to_vec()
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
        assert!(started.elapsed() < WAIT, "mu-login did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[sqlx::test]
async fn the_recorded_conversation_gives_the_same_bytes_from_the_database(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    let mut running = start_on("lifecycle", &url_of(&pool), config_text);
    wait_for_the_list(running.address, &list_of_world_0(1));
    renew_world_0(&database, run, false).await;
    wait_for_the_list(running.address, &list_of_world_0(128));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

fn full_world_config(address: SocketAddr) -> String {
    config_text(address).replace("seen_within_seconds = 4", "seen_within_seconds = 30")
}

#[sqlx::test]
async fn a_full_world_is_unavailable_by_default(pool: PgPool) {
    announce_world_0(&pool, 100).await;
    let mut running = start_on("full-by-default", &url_of(&pool), full_world_config);
    let list = list_of_world_0(100);
    wait_for_the_list(running.address, &list);
    let mut stream = greeted(running.address);
    stream.write_all(&SELECT_WORLD_0).expect("choose a full world");
    assert_eq!(ask_on(&mut stream, list.len()), list);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn a_full_world_can_be_chosen_when_enabled(pool: PgPool) {
    announce_world_0(&pool, 100).await;
    let mut running = start_on("choose-full", &url_of(&pool), |address| {
        full_world_config(address) + "allow_full_world_selection = true\n"
    });
    wait_for_the_list(running.address, &list_of_world_0(99));
    let mut stream = greeted(running.address);
    stream
        .write_all(&SELECT_WORLD_0)
        .expect("choose without requesting a list");
    let mut address = [0; ADDRESS_LENGTH];
    stream.read_exact(&mut address).expect("the address of a full world");
    assert_eq!(address, WORLD_0_ADDRESS);
    type_into(&mut running, "worlds\nquit\n");
    assert!(wait_for_exit(&mut running).success());
    let mut answers = String::new();
    running
        .child
        .stdout
        .as_mut()
        .expect("piped stdout")
        .read_to_string(&mut answers)
        .expect("stdout");
    assert!(answers.contains("Main  192.0.2.10:55901  full"), "{answers}");
}

#[sqlx::test]
async fn a_full_world_expires_before_the_next_scheduled_read(pool: PgPool) {
    announce_world_0(&pool, 100).await;
    let mut running = start_on("full-expires", &url_of(&pool), |address| {
        config_text(address).replace("refresh_seconds = 1", "refresh_seconds = 60")
            + "allow_full_world_selection = true\n"
    });
    wait_for_the_list(running.address, &list_of_world_0(99));
    let mut stream = greeted(running.address);
    let closed = list_of_world_0(128);
    wait_for_the_list(running.address, &closed);
    stream.write_all(&SELECT_WORLD_0).expect("choose the stale world");
    assert_eq!(ask_on(&mut stream, closed.len()), closed);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn a_change_in_the_database_reaches_a_client_that_was_already_connected(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    let mut running = start_on("already-connected", &url_of(&pool), config_text);
    wait_for_the_list(running.address, &list_of_world_0(1));
    let mut stream = greeted(running.address);
    let closed = list_of_world_0(128);
    renew_world_0(&database, run, false).await;
    let started = Instant::now();
    while ask_on(&mut stream, closed.len()) != closed {
        assert!(started.elapsed() < WAIT, "the open connection never saw the new list");
        std::thread::sleep(Duration::from_millis(100));
    }
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn keeps_the_last_list_while_the_database_does_not_answer(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let mut running = start_on("keeps-last", &url_of(&pool), config_text);
    let open = list_of_world_0(1);
    wait_for_the_list(running.address, &open);
    sqlx::query!("ALTER TABLE worlds RENAME TO worlds_unreachable")
        .execute(&pool)
        .await
        .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        ask_for_the_list(running.address, open.len()),
        open,
        "the list vanished at once"
    );
    wait_for_the_list(running.address, &list_of_world_0(128));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

/// Holds every read of the worlds table until the transaction ends, as a migration waiting for a lock would.
pub(super) async fn block_the_worlds_table(pool: &PgPool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut lock = pool.begin().await.expect("begin");
    sqlx::query!("LOCK TABLE worlds IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .expect("lock");
    lock
}

#[sqlx::test]
async fn the_list_grows_older_while_a_read_hangs(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let mut running = start_on("read-hangs", &url_of(&pool), config_text);
    wait_for_the_list(running.address, &list_of_world_0(1));

    let _lock = block_the_worlds_table(&pool).await;

    wait_for_the_list(running.address, &list_of_world_0(128));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn quits_at_once_while_a_read_hangs(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let mut running = start_on("quit-while-hanging", &url_of(&pool), config_text);
    wait_for_the_list(running.address, &list_of_world_0(1));
    let _lock = block_the_worlds_table(&pool).await;
    std::thread::sleep(Duration::from_millis(1500));

    let asked = Instant::now();
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    assert!(
        asked.elapsed() < Duration::from_secs(5),
        "quit took {:?}",
        asked.elapsed()
    );
}

#[test]
fn starts_without_a_database_and_lists_no_world() {
    let mut running = start("no-database", |address| {
        config_text(address).replace("obfuscation = true", "obfuscation = false")
    });
    let mut stream = greeted(running.address);
    assert_eq!(ask_on(&mut stream, 7), [0xC2, 0x00, 0x07, 0xF4, 0x06, 0x00, 0x00]);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[test]
fn piped_help_lists_login_commands_and_passes_input_to_the_parser() {
    let mut running = start("piped-help", config_text);
    type_into(&mut running, "help\nban Nora 7\nquit\n");
    assert!(wait_for_exit(&mut running).success());

    let mut answers = String::new();
    running
        .child
        .stdout
        .as_mut()
        .expect("piped stdout")
        .read_to_string(&mut answers)
        .expect("stdout");
    for usage in [
        "account create <account>",
        "account show <account>",
        "account password <account>",
        "account ban <account> [days]",
        "account unban <account>",
        "character restore <name>",
    ] {
        assert!(answers.lines().any(|line| line.starts_with(usage)), "{answers}");
    }
    assert!(answers.contains("unknown command `ban`"), "{answers}");
    for absent in ["shutdown", "\x1b", "❯", "Tab  Complete"] {
        assert!(!answers.contains(absent), "{answers}");
    }
}

#[test]
fn a_broken_file_stops_it_at_the_start_and_names_the_line() {
    let mut running = start("broken", |address| {
        format!("[client]\nlisten = \"{address}\"\nbogus = 1\n")
    });
    let status = wait_for_exit(&mut running);
    let mut message = String::new();
    running
        .child
        .stderr
        .as_mut()
        .expect("piped stderr")
        .read_to_string(&mut message)
        .expect("stderr");
    assert!(!status.success());
    assert!(message.contains("line 3"), "{message}");
}

#[cfg(unix)]
#[test]
fn stops_cleanly_on_the_terminate_signal() {
    let mut running = start("terminate", config_text);
    greeted(running.address);
    type_into(&mut running, "status\n");
    let sent = Command::new("kill")
        .args(["-TERM", &running.child.id().to_string()])
        .status()
        .expect("run kill");
    assert!(sent.success());
    assert!(wait_for_exit(&mut running).success());
}

fn choose_world_0(address: SocketAddr) {
    let mut stream = connect(address);
    let mut hello = [0; 4];
    stream.read_exact(&mut hello).expect("hello");
    stream.write_all(&SELECT_WORLD_0).expect("choose");
    let mut world_address = [0; ADDRESS_LENGTH];
    stream.read_exact(&mut world_address).expect("the address of world 0");
    hang_up(stream);
}

/// Leaves and waits until the server closes its side, so a later quit cannot be the reason.
fn hang_up(mut stream: TcpStream) {
    stream.shutdown(std::net::Shutdown::Write).expect("hang up");
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).expect("the server closes");
}

fn send_garbage(address: SocketAddr) {
    let mut stream = connect(address);
    let mut hello = [0; 4];
    stream.read_exact(&mut hello).expect("hello");
    stream.write_all(b"GET / HTTP/1.1\r\n\r\n").expect("send garbage");
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).expect("the server closes");
}

fn choose_with_a_byte_missing(address: SocketAddr) {
    let mut stream = connect(address);
    let mut hello = [0; 4];
    stream.read_exact(&mut hello).expect("hello");
    stream.write_all(&[0xC1, 0x05, 0xF4, 0x03, 0x00]).expect("choose");
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).expect("the server closes");
}

/// Starts with a debug log in a folder, lets one client do its part, quits, and gives back the events of the file.
async fn events_of_one_client(name: &str, pool: &PgPool, client: impl Fn(SocketAddr)) -> Vec<serde_json::Value> {
    announce_world_0(pool, 0).await;
    let logs = Scratch::path_of(name).join("logs");
    let with_log = |address| {
        let log = format!("\n[log]\nlevel = \"debug\"\ndirectory = \"{}\"\n", logs.display());
        config_text(address) + &log
    };
    let mut running = start_on(name, &url_of(pool), with_log);
    wait_for_the_list(running.address, &list_of_world_0(0));
    client(running.address);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    let files: Vec<_> = std::fs::read_dir(&logs).expect("the log folder").collect();
    assert_eq!(files.len(), 1, "one file a day");
    let path = files[0].as_ref().expect("a file").path();
    let text = std::fs::read_to_string(path).expect("the log file");
    text.lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object a line"))
        .collect()
}

fn find<'a>(events: &'a [serde_json::Value], message: &str) -> &'a serde_json::Value {
    events
        .iter()
        .find(|event| event["fields"]["message"] == message)
        .unwrap_or_else(|| panic!("no `{message}` in {events:#?}"))
}

#[sqlx::test]
async fn the_log_file_names_the_network_of_a_client_and_not_its_address(pool: PgPool) {
    let events = events_of_one_client("log-client", &pool, choose_world_0).await;
    let closed = find(&events, "connection closed");
    assert_eq!(closed["span"]["client"], "127.0.0.0/24");
    assert_eq!(closed["fields"]["reason"], "peer left");
}

#[sqlx::test]
async fn the_log_file_records_the_start_and_why_it_stopped(pool: PgPool) {
    let events = events_of_one_client("log-lifecycle", &pool, choose_world_0).await;
    find(&events, "listening");
    assert_eq!(find(&events, "stopping")["fields"]["reason"], "quit");
    find(&events, "stopped");
}

#[sqlx::test]
async fn the_log_file_records_the_world_a_client_chose(pool: PgPool) {
    let events = events_of_one_client("log-world", &pool, choose_world_0).await;
    let chosen = find(&events, "gave the address of the world");
    assert_eq!(chosen["fields"]["world"], 0);
    assert_eq!(chosen["span"]["client"], "127.0.0.0/24");
}

#[sqlx::test]
async fn the_log_file_says_what_was_wrong_with_a_bad_packet(pool: PgPool) {
    let events = events_of_one_client("log-bad-packet", &pool, send_garbage).await;
    let bad = find(&events, "bad packet");
    assert_eq!(bad["fields"]["error"], "unknown packet header 0x47");
    assert_eq!(bad["span"]["client"], "127.0.0.0/24");
}

/// World 1 at a time no clock reaches, as only SQL written by hand can leave it.
async fn add_world_1_seen_at_infinity(pool: &PgPool) {
    let limits = PoolLimits {
        connections: 1,
        acquire: Duration::from_secs(5),
    };
    let database = Database::connect_lazy(&url_of(pool), limits).expect("a valid address");
    database.migrate().await.expect("migrate");
    sqlx::query!(
        "INSERT INTO worlds (id, name, address, port, max_players, last_seen_at)
         VALUES (1, 'Second', '192.0.2.10', 55902, 100, 'infinity')"
    )
    .execute(pool)
    .await
    .expect("world 1");
}

#[sqlx::test]
async fn the_log_file_names_a_world_row_it_cannot_read_and_the_others_stay_listed(pool: PgPool) {
    add_world_1_seen_at_infinity(&pool).await;

    let events = events_of_one_client("log-unreadable", &pool, |_| {}).await;

    let unreadable = find(&events, "a world row cannot be read; the list leaves it out");
    assert_eq!(unreadable["fields"]["world"], 1);
    assert_eq!(unreadable["fields"]["problem"], "last_seen_at is not a finite time");
}

#[sqlx::test]
async fn the_log_file_says_what_was_missing_from_a_request(pool: PgPool) {
    let events = events_of_one_client("log-short-request", &pool, choose_with_a_byte_missing).await;
    let bad = find(&events, "bad packet");
    let error = bad["fields"]["error"].as_str().expect("the error as text");
    assert!(error.contains("SelectWorld needs 6 bytes but has 5"), "{error}");
}

#[sqlx::test]
async fn list_requests_in_the_log_can_be_followed_per_connection(pool: PgPool) {
    let events = events_of_one_client("log-refresh", &pool, |address| {
        let mut stream = greeted(address);
        let expected = list_of_world_0(0);
        for _ in 0..2 {
            assert_eq!(ask_on(&mut stream, expected.len()), expected);
        }
        stream.write_all(&crate::support::SELECT_WORLD_1).unwrap();
        stream.write_all(&SELECT_WORLD_0).unwrap();
        let mut reply = [0; ADDRESS_LENGTH];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(reply, WORLD_0_ADDRESS);
        assert_eq!(ask_for_the_list(address, expected.len()), expected);
    })
    .await;
    let selected = &find(&events, "gave the address of the world")["fields"];
    assert!(selected["connection_id"].is_u64());
    let unavailable = &find(&events, "the world cannot be chosen")["fields"];
    assert_eq!(unavailable["connection_id"], selected["connection_id"]);
    assert_eq!(unavailable["world"], 1);
    assert!(!events.iter().any(|event| event.to_string().contains("192.0.2.10")));
    let lists: Vec<_> = events
        .iter()
        .map(|event| &event["fields"])
        .filter(|fields| fields["message"] == "world list requested")
        .collect();
    let same: Vec<_> = lists
        .iter()
        .filter(|fields| fields["connection_id"] == selected["connection_id"])
        .collect();
    assert_eq!(same.len(), 2);
    assert_eq!(same[0]["request"], 1);
    assert_eq!(same[1]["request"], 2);
    assert_eq!(same[1]["loads"], "0=0");
    assert!(same[1]["age_ms"].is_u64());
    let next = lists.last().unwrap();
    assert!(next["connection_id"].is_u64());
    assert_ne!(next["connection_id"], selected["connection_id"]);
    assert_eq!(next["request"], 1);
}

#[sqlx::test]
async fn periodic_reads_still_find_changes_without_a_notification(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let mut running = start_on("without-notice", &url_of(&pool), config_text);
    wait_for_the_list(running.address, &list_of_world_0(1));
    sqlx::query("UPDATE worlds SET player_count = 42 WHERE id = 0")
        .execute(&pool)
        .await
        .unwrap();
    wait_for_the_list(running.address, &list_of_world_0(42));
    sqlx::query("UPDATE worlds SET player_count = 43 WHERE id = 0")
        .execute(&pool)
        .await
        .unwrap();
    wait_for_the_list(running.address, &list_of_world_0(43));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

fn start_together(name: &str, pool: &PgPool, target: u16, seconds: u32) -> (Running, Scratch) {
    let scratch = Scratch::new(&format!("{name}-local"));
    let file = scratch.path.join("mu-world.toml");
    std::fs::write(
        &file,
        format!("[world]\nid = {target}\nname = 'Local'\n[client]\nport = 55901\n"),
    )
    .unwrap();
    let running = start_with_env(
        name,
        &[
            (DATABASE_VARIABLE, &url_of(pool)),
            ("MU_LOGIN_WAIT_FOR_WORLD", file.to_str().unwrap()),
        ],
        |address| {
            format!(
                "{}startup_wait_seconds = {seconds}\n[log]\nlevel = 'debug'\n",
                config_text(address).replace("refresh_seconds = 1", "refresh_seconds = 60")
            )
        },
    );
    (running, scratch)
}

#[sqlx::test]
async fn joint_start_greets_at_once_but_waits_for_the_local_world_before_answering(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    renew_world_0(&database, run, false).await;
    let (mut running, _local) = start_together("joint-start", &pool, 0, 60);
    let mut stream = greeted(running.address);
    stream.write_all(&LIST_REQUEST).unwrap();
    expect_no_reply_yet(&mut stream);
    renew_world_0(&database, run, true).await;
    let expected = list_of_world_0(1);
    let mut answer = vec![0; expected.len()];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(answer, expected);
    renew_world_0(&database, run, false).await;
    wait_for_the_list(running.address, &list_of_world_0(128));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

fn expect_no_reply_yet(stream: &mut TcpStream) {
    stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let error = stream.peek(&mut [0]).expect_err("premature list");
    assert!(matches!(
        error.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ));
    stream.set_read_timeout(Some(WAIT)).unwrap();
}

#[sqlx::test]
async fn joint_start_has_one_deadline_even_when_another_world_is_open(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let (mut running, _local) = start_together("joint-other", &pool, 7, 2);
    let mut stream = greeted(running.address);
    stream.write_all(&LIST_REQUEST).unwrap();
    expect_no_reply_yet(&mut stream);
    let expected = list_of_world_0(1);
    let mut answer = vec![0; expected.len()];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(answer, expected);
    let mut second = greeted(running.address);
    second.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    assert_eq!(ask_on(&mut second, expected.len()), expected);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn joint_start_stops_while_the_first_list_is_pending(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let (mut running, _local) = start_together("joint-quit", &pool, 7, 60);
    let mut stream = greeted(running.address);
    stream.write_all(&LIST_REQUEST).unwrap();
    expect_no_reply_yet(&mut stream);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn disconnect_during_joint_start_releases_the_connection_before_the_deadline(pool: PgPool) {
    announce_world_0(&pool, 1).await;
    let (mut running, _local) = start_together("joint-disconnect", &pool, 7, 60);
    let mut stream = greeted(running.address);
    stream.write_all(&LIST_REQUEST).unwrap();
    expect_no_reply_yet(&mut stream);
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    hang_up(stream);
    let _retry = greeted(running.address);
    type_into(&mut running, "quit\n");
    let mut log = String::new();
    running.child.stderr.take().unwrap().read_to_string(&mut log).unwrap();
    assert!(wait_for_exit(&mut running).success());
    assert!(log.contains("world list pending"), "{log}");
    assert!(!log.contains("world list requested"), "{log}");
}

#[test]
fn a_stalled_debug_log_pipe_does_not_block_the_list() {
    let mut running = start_with_env("stalled-log", &[("TOKIO_WORKER_THREADS", "1")], |address| {
        config_text(address).replace("obfuscation = true", "obfuscation = false")
            + "\n[limits]\nrequests_per_second = 5000\n[log]\nlevel = \"debug\"\nwaiting_lines = 8\n"
    });
    let mut stream = greeted(running.address);
    for _ in 0..2048 {
        assert_eq!(ask_on(&mut stream, 7), [0xC2, 0, 7, 0xF4, 6, 0, 0]);
    }
    type_into(&mut running, "status\nquit\n");
    let mut log = String::new();
    running.child.stderr.take().unwrap().read_to_string(&mut log).unwrap();
    assert!(wait_for_exit(&mut running).success());
    assert!(log.contains("world list requested"));
}

#[sqlx::test]
async fn joint_start_never_offers_the_previous_runs_address(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    let local = Scratch::new("joint-crash-local");
    let file = local.path.join("world.toml");
    let marker = local.path.join("owner");
    std::fs::write(&marker, "another run").unwrap();
    std::fs::write(&file, "[world]\nid = 0\n").unwrap();
    let mut running = start_with_env(
        "joint-crash",
        &[
            (DATABASE_VARIABLE, &url_of(&pool)),
            ("MU_LOGIN_WAIT_FOR_WORLD", file.to_str().unwrap()),
            ("MU_JOINT_RUN_FILE", marker.to_str().unwrap()),
        ],
        |address| config_text(address) + "startup_wait_seconds = 1\n",
    );
    let mut stream = greeted(running.address);
    stream.write_all(&LIST_REQUEST).unwrap();
    expect_no_reply_yet(&mut stream);
    let closed = list_of_world_0(128);
    let mut answer = vec![0; closed.len()];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(answer, closed);
    stream.write_all(&SELECT_WORLD_0).unwrap();
    assert_eq!(ask_on(&mut stream, closed.len()), closed);
    database.retire_world(WorldId::new(0), run).await.unwrap();
    let (database, next) = announce_world_0(&pool, 2).await;
    renew_world_0(&database, next, false).await;
    let owner: String = sqlx::query_scalar("SELECT run_id::text FROM worlds WHERE id=0")
        .fetch_one(&pool)
        .await
        .unwrap();
    std::fs::write(marker, owner).unwrap();
    renew_world_0(&database, next, true).await;
    wait_for_the_list(running.address, &list_of_world_0(1));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[sqlx::test]
async fn joint_start_reports_the_bad_key_and_path_without_world_file_contents(pool: PgPool) {
    let local = Scratch::new("bad-joint-config");
    let file = local.path.join("misconfigured-world.toml");
    std::fs::write(&file, "[world]\nid = 'sensitive-example'\n").unwrap();
    let mut running = start_with_env(
        "bad-joint",
        &[
            (DATABASE_VARIABLE, &url_of(&pool)),
            ("MU_LOGIN_WAIT_FOR_WORLD", file.to_str().unwrap()),
        ],
        config_text,
    );
    let _client = greeted(running.address);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    let mut errors = String::new();
    running
        .child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut errors)
        .unwrap();
    assert!(
        errors.contains("misconfigured-world.toml") && errors.contains("world.id"),
        "{errors}"
    );
    assert!(!errors.contains("sensitive-example"));
}
