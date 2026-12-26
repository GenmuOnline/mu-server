//! Open connections for the members, as the server holds them for players who are online.

use std::sync::Arc;

use protocol::{Packet, Plain};
use runtime::{Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::world_thread::Connection;

struct IdleSession;

impl Session for IdleSession {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}

/// A listener whose connections stay open for as long as this lives; nothing reads from them.
pub(super) struct Line {
    outboxes: UnboundedReceiver<Outbox>,
    listener: std::net::SocketAddr,
    sockets: Vec<TcpStream>,
    _shutdown: tokio_util::sync::DropGuard,
    // Dropped last, with the connections it serves.
    runtime: Runtime,
}

impl Line {
    pub(super) fn open() -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let bound = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("bind");
        let listener = bound.local_addr().expect("address");
        let (send, outboxes) = unbounded_channel();
        let shutdown = CancellationToken::new();
        let connected = move |_, outbox: Outbox| {
            assert!(send.send(outbox).is_ok());
            IdleSession
        };
        runtime.spawn(runtime::serve(bound, service(), connected, shutdown.clone()));
        Self {
            outboxes,
            listener,
            sockets: Vec::new(),
            _shutdown: shutdown.drop_guard(),
            runtime,
        }
    }

    pub(super) fn connect(&mut self, arena: &mut Arena, player: PlayerId) {
        let socket = self.runtime.block_on(TcpStream::connect(self.listener));
        self.sockets.push(socket.expect("connect"));
        let outbox = self.runtime.block_on(self.outboxes.recv()).expect("outbox");
        assert!(!outbox.is_closed(), "a closed connection");
        let client = arena.sim.clients.get_mut(&player).expect("a client");
        let index = client.index.number();
        client.attachment = Attachment::Online(Connection::new(index, outbox));
    }
}

fn service() -> Service {
    let wait = Duration::from_secs(30);
    Service {
        transport: Transport {
            layer: Arc::new(Plain),
            encrypted: false,
        },
        limits: Limits {
            connections: 8,
            connections_per_address: 8,
            request_bytes: 8192,
            requests_per_second: 50,
            first_request: wait,
            idle: wait,
            write: wait,
            outbox_bytes: 1 << 20,
        },
        stats: Stats::default(),
    }
}
