use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const LIST_REQUEST: [u8; 4] = [0xC1, 0x04, 0xF4, 0x02];
const WAIT: Duration = Duration::from_secs(10);

struct Running {
    child: Child,
    address: SocketAddr,
    config: PathBuf,
}

fn free_address() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a free port");
    listener.local_addr().expect("local address")
}

fn config_text(address: SocketAddr, world_state: &str) -> String {
    let obfuscation = cfg!(feature = "obfuscation");
    format!(
        "[client]\nlisten = \"{address}\"\nobfuscation = {obfuscation}\nlauncher_version = \"0.97.02\"\n\n\
         [[world]]\ncode = 0\nname = \"Main\"\nhost = \"192.0.2.10\"\nport = 55901\nstate = \"{world_state}\"\n"
    )
}

/// The list of world 0 as the client of this build receives it.
fn list_of_world_0(load: u8) -> Vec<u8> {
    if cfg!(feature = "obfuscation") {
        vec![0xC2, 0x00, 0x0A, 0xF4, 0x02, 0x01, 0x00, load, 0x00, 0xCC]
    } else {
        vec![0xC2, 0x00, 0x0B, 0xF4, 0x06, 0x00, 0x01, 0x00, 0x00, load, 0x00]
    }
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mu-login-program-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn start(name: &str, config_for: impl Fn(SocketAddr) -> String) -> Running {
    let address = free_address();
    let config = scratch_dir(name).join("mu-login.toml");
    std::fs::write(&config, config_for(address)).expect("write config");
    let child = Command::new(env!("CARGO_BIN_EXE_mu-login"))
        .arg("--config")
        .arg(&config)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start mu-login");
    Running { child, address, config }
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

fn ask_for_the_list(address: SocketAddr, answer_length: usize) -> Vec<u8> {
    let mut stream = connect(address);
    let mut hello = [0; 4];
    stream.read_exact(&mut hello).expect("hello");
    stream.write_all(&LIST_REQUEST).expect("ask");
    let mut list = vec![0; answer_length];
    stream.read_exact(&mut list).expect("the list");
    list
}

fn wait_for_the_list(address: SocketAddr, expected: &[u8]) {
    let started = Instant::now();
    while ask_for_the_list(address, expected.len()) != expected {
        assert!(started.elapsed() < WAIT, "the list never became {expected:02X?}");
        std::thread::sleep(Duration::from_millis(100));
    }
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
