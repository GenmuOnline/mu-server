use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::support::{LIST_REQUEST, SELECT_WORLD_0};

const ADDRESS_LENGTH: usize = 22;
const WAIT: Duration = Duration::from_secs(10);

pub(super) struct Running {
    pub(super) child: Child,
    pub(super) address: SocketAddr,
    pub(super) config: PathBuf,
    _scratch: Scratch,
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

pub(super) fn config_text(address: SocketAddr, world_state: &str) -> String {
    let obfuscation = cfg!(feature = "obfuscation");
    format!(
        "[client]\nlisten = \"{address}\"\nobfuscation = {obfuscation}\nlauncher_version = \"0.97.02\"\n\n\
         [[world]]\ncode = 0\nname = \"Main\"\nhost = \"192.0.2.10\"\nport = 55901\nstate = \"{world_state}\"\n"
    )
}

/// The list of world 0 as the client of this build receives it.
pub(super) fn list_of_world_0(load: u8) -> Vec<u8> {
    if cfg!(feature = "obfuscation") {
        vec![0xC2, 0x00, 0x0A, 0xF4, 0x02, 0x01, 0x00, 0x00, load, 0xCC]
    } else {
        vec![0xC2, 0x00, 0x0B, 0xF4, 0x06, 0x00, 0x01, 0x00, 0x00, load, 0x00]
    }
}

pub(super) fn start(name: &str, config_for: impl Fn(SocketAddr) -> String) -> Running {
    start_with_env(name, &[], config_for)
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
        config,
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

fn greeted(address: SocketAddr) -> TcpStream {
    let mut stream = connect(address);
    let mut hello = [0; 4];
    stream.read_exact(&mut hello).expect("hello");
    stream
}

fn ask_on(stream: &mut TcpStream, answer_length: usize) -> Vec<u8> {
    stream.write_all(&LIST_REQUEST).expect("ask");
    let mut list = vec![0; answer_length];
    stream.read_exact(&mut list).expect("the list");
    list
}

pub(super) fn ask_for_the_list(address: SocketAddr, answer_length: usize) -> Vec<u8> {
    ask_on(&mut greeted(address), answer_length)
}

fn wait_for_the_list(address: SocketAddr, expected: &[u8]) {
    let started = Instant::now();
    while ask_for_the_list(address, expected.len()) != expected {
        assert!(started.elapsed() < WAIT, "the list never became {expected:02X?}");
        std::thread::sleep(Duration::from_millis(100));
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
        assert!(started.elapsed() < WAIT, "mu-login did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn serves_the_list_reloads_it_and_stops_on_quit() {
    let mut running = start("lifecycle", |address| config_text(address, "open"));
    let list = list_of_world_0(0);
    assert_eq!(ask_for_the_list(running.address, list.len()), list);
    std::fs::write(&running.config, config_text(running.address, "closed")).expect("edit the config");
    type_into(&mut running, "reload\n");
    wait_for_the_list(running.address, &list_of_world_0(128));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
}

#[test]
fn a_reload_reaches_a_client_that_was_already_connected() {
    let mut running = start("already-connected", |address| config_text(address, "open"));
    let mut stream = greeted(running.address);
    let (open, closed) = (list_of_world_0(0), list_of_world_0(128));
    assert_eq!(ask_on(&mut stream, open.len()), open);
    std::fs::write(&running.config, config_text(running.address, "closed")).expect("edit the config");
    type_into(&mut running, "reload\n");
    let started = Instant::now();
    while ask_on(&mut stream, closed.len()) != closed {
        assert!(started.elapsed() < WAIT, "the open connection never saw the new list");
        std::thread::sleep(Duration::from_millis(100));
    }
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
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
    let mut running = start("terminate", |address| config_text(address, "open"));
    let list = list_of_world_0(0);
    assert_eq!(ask_for_the_list(running.address, list.len()), list);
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
fn events_of_one_client(name: &str, client: impl Fn(SocketAddr)) -> Vec<serde_json::Value> {
    let logs = Scratch::path_of(name).join("logs");
    let with_log = |address| {
        let log = format!("\n[log]\nlevel = \"debug\"\ndirectory = \"{}\"\n", logs.display());
        config_text(address, "open") + &log
    };
    let mut running = start(name, with_log);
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

#[test]
fn the_log_file_names_the_network_of_a_client_and_not_its_address() {
    let events = events_of_one_client("log-client", choose_world_0);
    let closed = find(&events, "connection closed");
    assert_eq!(closed["span"]["client"], "127.0.0.0/24");
    assert_eq!(closed["fields"]["reason"], "peer left");
}

#[test]
fn the_log_file_records_the_start_and_why_it_stopped() {
    let events = events_of_one_client("log-lifecycle", choose_world_0);
    assert_eq!(find(&events, "listening")["fields"]["worlds"], 1);
    assert_eq!(find(&events, "stopping")["fields"]["reason"], "quit");
    find(&events, "stopped");
}

#[test]
fn the_log_file_records_the_world_a_client_chose() {
    let events = events_of_one_client("log-world", choose_world_0);
    let chosen = find(&events, "gave the address of the world");
    assert_eq!(chosen["fields"]["world"], 0);
    assert_eq!(chosen["span"]["client"], "127.0.0.0/24");
}

#[test]
fn the_log_file_says_what_was_wrong_with_a_bad_packet() {
    let events = events_of_one_client("log-bad-packet", send_garbage);
    let bad = find(&events, "bad packet");
    assert_eq!(bad["fields"]["error"], "unknown packet header 0x47");
    assert_eq!(bad["span"]["client"], "127.0.0.0/24");
}

#[test]
fn the_log_file_says_what_was_missing_from_a_request() {
    let events = events_of_one_client("log-short-request", choose_with_a_byte_missing);
    let bad = find(&events, "bad packet");
    let error = bad["fields"]["error"].as_str().expect("the error as text");
    assert!(error.contains("SelectWorld needs 6 bytes but has 5"), "{error}");
}
