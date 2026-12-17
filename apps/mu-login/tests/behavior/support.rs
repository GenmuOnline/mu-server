use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use mu_login::config::{LauncherVersion, LimitsConfig};
use mu_login::directory::{Directory, World, WorldState};
use mu_login::session::LoginSession;
use protocol::{ClientLayer, WorldCode};
use runtime::{Limits, Service, Stats};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

pub const HELLO: [u8; 4] = [0xC1, 0x04, 0x00, 0x01];
pub const LIST_REQUEST: [u8; 4] = [0xC1, 0x04, 0xF4, 0x02];
pub const SELECT_WORLD_0: [u8; 6] = [0xC1, 0x06, 0xF4, 0x03, 0x00, 0x00];
pub const SELECT_WORLD_1: [u8; 6] = [0xC1, 0x06, 0xF4, 0x03, 0x01, 0x00];
pub const UNKNOWN_REQUEST: [u8; 4] = [0xC1, 0x04, 0x99, 0x00];
pub const PLAIN_LIST_OF_WORLD_0: [u8; 11] = [0xC2, 0x00, 0x0B, 0xF4, 0x06, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00];
pub const WORLD_0_ADDRESS: [u8; 22] = [
    0xC1, 0x16, 0xF4, 0x03, b'1', b'9', b'2', b'.', b'0', b'.', b'2', b'.', b'1', b'0', 0, 0, 0, 0, 0, 0, 0x5D, 0xDA,
];
const CLIENT_WAIT: Duration = Duration::from_secs(5);

pub fn launcher() -> LauncherVersion {
    LauncherVersion {
        major: 0,
        minor: 97,
        patch: 2,
    }
}

pub fn limits() -> Limits {
    Limits::from(&LimitsConfig::default())
}

pub fn world(code: u16, state: WorldState) -> World {
    World {
        code: WorldCode::new(code),
        name: format!("World {code}"),
        host: "192.0.2.10".into(),
        port: 55901 + code,
        state,
        visible: true,
    }
}

pub fn open_world_0() -> Vec<World> {
    vec![world(0, WorldState::Open { load: 0 })]
}

pub struct TestServer {
    pub address: SocketAddr,
    pub stats: Stats,
    shutdown: CancellationToken,
    finished: JoinHandle<()>,
}

impl TestServer {
    pub async fn start(layer: Arc<dyn ClientLayer>, limits: Limits, worlds: Vec<World>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind a free port");
        let address = listener.local_addr().expect("local address");
        let (directory, receiver) = watch::channel(Arc::new(Directory::new(worlds)));
        let (stats, shutdown) = (Stats::default(), CancellationToken::new());
        let service = Service {
            transport: runtime::Transport {
                layer,
                encrypted: false,
            },
            limits,
            stats: stats.clone(),
        };
        let open = move |_, _| {
            let _keep_sender_alive = &directory;
            LoginSession::new(receiver.clone(), launcher())
        };
        let finished = tokio::spawn(runtime::serve(listener, service, open, shutdown.clone()));
        Self {
            address,
            stats,
            shutdown,
            finished,
        }
    }

    pub async fn stop(self) {
        self.shutdown.cancel();
        timeout(Duration::from_secs(5), self.finished)
            .await
            .expect("serve returns in under 5 seconds")
            .expect("serve does not panic");
    }
}

pub struct Client {
    stream: TcpStream,
}

impl Client {
    pub async fn connect(address: SocketAddr) -> Self {
        Self {
            stream: TcpStream::connect(address).await.expect("connect"),
        }
    }

    pub async fn greeted(address: SocketAddr) -> Self {
        let mut client = Self::connect(address).await;
        client.expect(&HELLO).await;
        client
    }

    pub async fn send(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).await.expect("send");
    }

    pub async fn expect(&mut self, expected: &[u8]) {
        let mut received = vec![0; expected.len()];
        timeout(CLIENT_WAIT, self.stream.read_exact(&mut received))
            .await
            .expect("the server answers in time")
            .expect("the connection stays open");
        assert_eq!(received, expected);
    }

    pub async fn expect_silence(&mut self) {
        let mut received = [0; 64];
        let read = timeout(Duration::from_secs(1), self.stream.read(&mut received)).await;
        assert!(read.is_err(), "the server said something or closed: {read:?}");
    }

    pub async fn expect_closed(&mut self) {
        let mut received = [0; 64];
        let read = timeout(CLIENT_WAIT, self.stream.read(&mut received)).await;
        assert!(
            matches!(read, Ok(Ok(0) | Err(_))),
            "the connection is still open: {read:?}"
        );
    }
}

pub async fn wait_until(condition: impl Fn() -> bool) {
    for _ in 0..1000 {
        if condition() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("the condition never became true");
}

#[cfg(feature = "obfuscation")]
pub fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ascii"), 16).expect("hex"))
        .collect()
}
