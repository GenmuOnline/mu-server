use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::num::NonZeroUsize;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime};

use storage::Database;
use tokio::time::{self, Instant};

use super::fixture::GENERATION;

const STARTUP: Duration = Duration::from_secs(15);
const HARNESS_SHUTDOWN_DEADLINE: Duration = Duration::from_secs(20);
const SERVER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(60);
const DATABASE_VARIABLE: &str = "MU_WORLD_LOAD_DATABASE_URL";

pub(super) struct Running {
    child: Child,
    scratch: Scratch,
    pub(super) address: SocketAddr,
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("mu-world-load-{}-{timestamp}", std::process::id()));
        fs::create_dir(&path).expect("create temporary world directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Running {
    pub(super) fn start(url: &str, clients: usize, turn_budget: Option<NonZeroUsize>) -> Self {
        Self::start_with(url, |address| {
            config_text(address, clients, turn_budget, false, "level = \"debug\"")
        })
    }

    pub(super) fn start_combat(url: &str, clients: usize, pvp: bool) -> Self {
        let log = r#"level = "info"

[log.targets]
"mu_world::load_metrics" = "trace"
"runtime::serve" = "debug""#;
        Self::start_with(url, |address| config_text(address, clients.max(1), None, pvp, log))
    }

    fn start_with(url: &str, configure: impl FnOnce(SocketAddr) -> String) -> Self {
        let scratch = Scratch::new();
        let address = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap();
        let config = scratch.0.join("world.toml");
        fs::write(&config, configure(address)).expect("write load world settings");
        let stderr = File::create(scratch.0.join("events.log")).expect("open temporary event log");
        let child = Command::new(env!("CARGO_BIN_EXE_mu-world"))
            .current_dir(&scratch.0)
            .arg("--config")
            .arg(config)
            .env(DATABASE_VARIABLE, url)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .expect("start the local mu-world process");
        Self {
            child,
            scratch,
            address,
        }
    }

    pub(super) async fn wait_until_open(&mut self, database: &Database) {
        let started = Instant::now();
        loop {
            assert!(
                started.elapsed() < STARTUP,
                "the world never opened its loopback listener"
            );
            assert!(
                self.child.try_wait().expect("check child status").is_none(),
                "mu-world exited during startup"
            );
            let listing = database.list_worlds().await.expect("read the world registration");
            if listing
                .worlds
                .iter()
                .any(|world| world.is_accepting_players && world.port == self.address.port())
            {
                return;
            }
            time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub(super) fn proc(&self) -> Proc {
        Proc::for_pid(self.child.id())
    }

    pub(super) fn closed_by_reason(&self) -> BTreeMap<String, usize> {
        let file = File::open(self.scratch.0.join("events.log")).expect("open world events");
        let mut counts = BTreeMap::new();
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Some((reason, _)) = close_fields(&line) {
                *counts.entry(reason.to_owned()).or_default() += 1;
            }
        }
        counts
    }

    pub(super) fn events(&self) -> String {
        fs::read_to_string(self.scratch.0.join("events.log")).expect("read world events")
    }

    pub(super) fn periodic_lags_ms(&self) -> Vec<f64> {
        let file = File::open(self.scratch.0.join("events.log")).expect("open world events");
        BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| {
                let field = line
                    .split_whitespace()
                    .find(|field| field.starts_with("periodic_due_lag_ms="))?;
                field.strip_prefix("periodic_due_lag_ms=")?.parse().ok()
            })
            .collect()
    }

    fn recent_events(&self) -> String {
        let file = File::open(self.scratch.0.join("events.log")).expect("open world events");
        let mut recent = VecDeque::with_capacity(40);
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if recent.len() == 40 {
                recent.pop_front();
            }
            recent.push_back(line);
        }
        if recent.is_empty() {
            return "no stderr events recorded".to_owned();
        }
        recent.into_iter().collect::<Vec<_>>().join("\n")
    }

    pub(super) async fn stop(&mut self) {
        self.child
            .stdin
            .as_mut()
            .expect("world console input")
            .write_all(b"quit\n")
            .expect("ask the world to quit");
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for mu-world") {
                assert!(status.success(), "mu-world stopped with {status}");
                return;
            }
            if started.elapsed() >= HARNESS_SHUTDOWN_DEADLINE {
                panic!(
                    "mu-world did not finish cleanup within the harness deadline {HARNESS_SHUTDOWN_DEADLINE:?}; configured shutdown.timeout_seconds is {} seconds. Recent stderr events:\n{}",
                    SERVER_SHUTDOWN_TIMEOUT.as_secs(),
                    self.recent_events()
                );
            }
            time::sleep(Duration::from_millis(20)).await;
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn config_text(address: SocketAddr, clients: usize, turn_budget: Option<NonZeroUsize>, pvp: bool, log: &str) -> String {
    let override_limit = turn_budget
        .map(|limit| format!("messages_per_player_per_turn = {limit}"))
        .unwrap_or_default();
    format!(
        r#"[world]
id = 0
name = "Load fixture"
host = "127.0.0.1"
max_players = {clients}
listed = true
pvp = {pvp}
generation = "{GENERATION}"
staff_role_check_seconds = 10
game_profile = "repack-1.02i"

[client]
listen = "{address}"
obfuscation = true
version = "10209"
serial = "MULORDSVERSAO102"
text_encoding = "windows-1252"

[limits]
connections = {clients}
connections_per_address = {clients}
{override_limit}

[database]
url_env = "{DATABASE_VARIABLE}"

[shutdown]
timeout_seconds = {shutdown_timeout}

[log]
{log}

[console]
interactive = false
"#,
        shutdown_timeout = SERVER_SHUTDOWN_TIMEOUT.as_secs()
    )
}

pub(super) struct Proc {
    process: PathBuf,
    world: PathBuf,
}

impl Proc {
    fn for_pid(pid: u32) -> Self {
        let process = PathBuf::from(format!("/proc/{pid}"));
        let threads = threads_named(&process, "mu-simulation");
        let [thread] = threads.as_slice() else {
            panic!("expected one simulation thread, found {threads:?}");
        };
        Self {
            process,
            world: thread.join("schedstat"),
        }
    }

    pub(super) fn sample(&self) -> Sample {
        let status = fs::read_to_string(self.process.join("status")).expect("read process RSS");
        let rss = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .expect("VmRSS in process status");
        let time = fs::read_to_string(&self.world).expect("read simulation thread CPU time");
        Sample {
            at: Instant::now(),
            cpu: Duration::from_nanos(first_integer(&time)),
            rss_kib: first_integer(rss),
        }
    }
}

fn threads_named(process: &Path, name: &str) -> Vec<PathBuf> {
    fs::read_dir(process.join("task"))
        .expect("list process threads")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (fs::read_to_string(path.join("comm")).ok()?.trim() == name).then_some(path)
        })
        .collect()
}

fn first_integer(field: &str) -> u64 {
    field
        .split_whitespace()
        .next()
        .expect("Linux proc field")
        .parse()
        .expect("Linux proc integer")
}

pub(super) struct Sample {
    pub(super) at: Instant,
    pub(super) cpu: Duration,
    pub(super) rss_kib: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ClosePhases {
    pub(super) before: BTreeMap<String, usize>,
    pub(super) during: BTreeMap<String, usize>,
    pub(super) after: BTreeMap<String, usize>,
}

impl ClosePhases {
    pub(super) fn read(events: &str, window: Range<u128>, admitted: usize) -> Result<Self, usize> {
        let mut phases = Self::default();
        let mut recorded = 0;
        for (reason, timestamp) in events.lines().filter_map(close_fields) {
            recorded += 1;
            let closed = timestamp.parse::<u128>().expect("world close timestamp");
            let reasons = if closed < window.start {
                &mut phases.before
            } else if closed < window.end {
                &mut phases.during
            } else {
                &mut phases.after
            };
            *reasons.entry(reason.to_owned()).or_default() += 1;
        }
        (recorded == admitted).then_some(phases).ok_or(recorded)
    }
}

fn close_fields(line: &str) -> Option<(&str, &str)> {
    let (_, fields) = line.split_once("connection closed reason=")?;
    let (reason, timestamp) = fields.split_once(" closed_unix_us=")?;
    Some((reason.trim_matches('"'), timestamp))
}

#[test]
fn close_reasons_use_the_event_time_on_both_window_edges() {
    let events = r#"DEBUG runtime::serve: connection closed reason="idle" closed_unix_us=20
DEBUG runtime::serve: connection closed reason="peer left" closed_unix_us=9
DEBUG runtime::serve: connection closed reason="idle" closed_unix_us=19
DEBUG runtime::serve: connection closed reason="idle" closed_unix_us=10
DEBUG runtime::serve: connection closed reason="shutdown" closed_unix_us=25"#;
    assert_eq!(
        ClosePhases::read(events, 10..20, 5),
        Ok(ClosePhases {
            before: BTreeMap::from([("peer left".to_owned(), 1)]),
            during: BTreeMap::from([("idle".to_owned(), 2)]),
            after: BTreeMap::from([("idle".to_owned(), 1), ("shutdown".to_owned(), 1)]),
        })
    );
}

#[test]
fn an_incomplete_close_log_cannot_validate_the_measurement() {
    let events = r#"DEBUG runtime::serve: connection closed reason="ended" closed_unix_us=25"#;
    assert_eq!(ClosePhases::read(events, 10..20, 2), Err(1));
    assert_eq!(ClosePhases::read("", 10..20, 2), Err(0));
    assert_eq!(ClosePhases::read(events, 10..20, 0), Err(1));
}
