use std::sync::Arc;
use std::time::Duration;

use protocol::{Kind, Packet, Plain};
use runtime::{CloseReason, Flow, Limits, Outbox, PushRefused, Service, Session, Stats, Transport};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;

const WAIT: Duration = Duration::from_secs(3);
// Reference cipher output for the captured keepalive at serials zero and one.
const KEEPALIVE_ZERO: [u8; 24] = [
    0xc3, 0x18, 0xdd, 0xf4, 0x3b, 0x96, 0x94, 0x25, 0xb2, 0x72, 0x9c, 0x81, 0xb4, 0x00, 0xe0, 0x64, 0x7d, 0xac, 0x6a,
    0x21, 0x16, 0x6d, 0x10, 0x2e,
];
const KEEPALIVE_ONE: [u8; 24] = [
    0xc3, 0x18, 0x17, 0x80, 0x23, 0x49, 0x63, 0xc7, 0xa2, 0x23, 0xa0, 0x80, 0xb5, 0x00, 0xe0, 0x64, 0x7d, 0xac, 0x6a,
    0x21, 0x16, 0x6d, 0x10, 0x2e,
];

fn short(code: u8) -> Packet {
    Packet::short(code, &[]).unwrap_or_else(|error| panic!("packet with no body: {error}"))
}

struct Keepalive;

impl Session for Keepalive {
    fn greeting(&mut self) -> Vec<Packet> {
        vec![short(0x00)]
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        assert_eq!(packet.kind(), Kind::C3);
        assert_eq!(packet.code(), 0x0e);
        assert_eq!(packet.body(), [0x00, 0x6a, 0xcc, 0x00, 0x01, 0x28, 0x03, 0x68, 0x02]);
        Flow::Reply(vec![short(0x71)])
    }
}

struct Echo;

impl Session for Echo {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        Flow::Reply(vec![packet])
    }
}

struct HoldsReply {
    outbox: Outbox,
    cancel_on_disconnect: bool,
}

impl Session for HoldsReply {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    fn cancel_on_disconnect(&self) -> bool {
        self.cancel_on_disconnect
    }

    async fn handle(&mut self, _: Packet) -> Flow {
        assert_eq!(self.outbox.push(short(0x71)), Ok(()));
        std::future::pending().await
    }
}

struct Server {
    listener: std::net::SocketAddr,
    outboxes: UnboundedReceiver<Outbox>,
    shutdown: CancellationToken,
    finished: JoinHandle<()>,
    stats: Stats,
}

impl Server {
    async fn start<S: Session>(
        session: impl Fn(Outbox) -> S + Send + Sync + 'static,
        encrypted: bool,
        outbox_bytes: usize,
    ) -> Self {
        Self::start_with_idle(session, encrypted, outbox_bytes, WAIT).await
    }

    async fn start_with_idle<S: Session>(
        session: impl Fn(Outbox) -> S + Send + Sync + 'static,
        encrypted: bool,
        outbox_bytes: usize,
        idle: Duration,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|error| panic!("bind on loopback: {error}"));
        let address = listener
            .local_addr()
            .unwrap_or_else(|error| panic!("get listener address: {error}"));
        let (send, outboxes) = unbounded_channel();
        let stats = Stats::default();
        let service = Service {
            transport: Transport {
                layer: Arc::new(Plain),
                encrypted,
            },
            limits: Limits {
                connections: 8,
                connections_per_address: 8,
                request_bytes: 8192,
                requests_per_second: 50,
                first_request: WAIT,
                idle,
                write: WAIT,
                outbox_bytes,
            },
            stats: stats.clone(),
        };
        let shutdown = CancellationToken::new();
        let finished = tokio::spawn(runtime::serve(
            listener,
            service,
            move |_, outbox| {
                assert!(send.send(outbox.clone()).is_ok());
                session(outbox)
            },
            shutdown.clone(),
        ));
        Self {
            listener: address,
            outboxes,
            shutdown,
            finished,
            stats,
        }
    }

    async fn connect(&mut self) -> (TcpStream, Outbox) {
        let client = TcpStream::connect(self.listener)
            .await
            .unwrap_or_else(|error| panic!("connect to runtime: {error}"));
        let Ok(Some(outbox)) = timeout(WAIT, self.outboxes.recv()).await else {
            panic!("runtime did not open the session");
        };
        (client, outbox)
    }

    async fn stop(self) -> Stats {
        self.shutdown.cancel();
        assert!(
            matches!(timeout(WAIT, self.finished).await, Ok(Ok(()))),
            "runtime did not stop cleanly"
        );
        self.stats
    }
}

async fn reads(client: &mut TcpStream, expected: &[u8]) {
    let mut received = vec![0; expected.len()];
    assert!(
        matches!(timeout(WAIT, client.read_exact(&mut received)).await, Ok(Ok(_))),
        "expected bytes {expected:02x?} did not arrive"
    );
    assert_eq!(received, expected);
}

async fn reaches_end(client: &mut TcpStream) {
    let mut next = [0];
    assert!(
        matches!(timeout(WAIT, client.read(&mut next)).await, Ok(Ok(0))),
        "connection sent bytes or did not close cleanly"
    );
}

struct TimedSession {
    outbox: Outbox,
    deadline: Option<Instant>,
    delay: Duration,
    close: bool,
    pause_idle: bool,
}

impl Session for TimedSession {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        if packet.code() == 0x01 {
            self.deadline = Some(Instant::now() + self.delay);
        }
        Flow::Reply(vec![packet])
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn pause_idle_timeout(&self) -> bool {
        self.pause_idle && self.deadline.is_some()
    }

    async fn on_deadline(&mut self) -> Flow {
        self.deadline = None;
        if self.close {
            assert_eq!(self.outbox.push(short(0x71)), Ok(()));
            self.outbox.close();
            return Flow::Close(CloseReason::Ended);
        }
        Flow::Reply(vec![short(0x71)])
    }
}

#[tokio::test]
async fn a_session_deadline_sends_a_reply_while_the_client_is_idle() {
    let mut server = Server::start(
        |outbox| TimedSession {
            outbox,
            deadline: None,
            delay: Duration::from_millis(20),
            close: false,
            pause_idle: false,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x01, 0xc1, 3, 0x71]).await;
    server.stop().await;
}

#[tokio::test]
async fn a_due_session_deadline_runs_before_the_next_request() {
    let mut server = Server::start(
        |outbox| TimedSession {
            outbox,
            deadline: None,
            delay: Duration::ZERO,
            close: false,
            pause_idle: false,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01, 0xc1, 3, 0x02]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x01, 0xc1, 3, 0x71, 0xc1, 3, 0x02]).await;
    server.stop().await;
}

#[tokio::test]
async fn a_session_deadline_drains_its_final_push_before_closing() {
    let mut server = Server::start(
        |outbox| TimedSession {
            outbox,
            deadline: None,
            delay: Duration::ZERO,
            close: true,
            pause_idle: false,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01, 0xc1, 3, 0x02]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x01, 0xc1, 3, 0x71]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Ended), 1);
}

#[tokio::test]
async fn an_explicit_deadline_can_pause_idle_until_its_reply() {
    let idle = Duration::from_millis(200);
    let mut server = Server::start_with_idle(
        move |outbox| TimedSession {
            outbox,
            deadline: None,
            delay: idle * 2,
            close: false,
            pause_idle: true,
        },
        false,
        64,
        idle,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x01, 0xc1, 3, 0x71]).await;
    client.write_all(&[0xc1, 3, 0x02]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x02]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Idle), 1);
}

#[tokio::test]
async fn a_c3_with_the_wrong_serial_closes_only_that_connection() {
    let mut server = Server::start(|_| Keepalive, true, 64).await;
    let (mut bad, _) = server.connect().await;
    let (mut good, _) = server.connect().await;
    reads(&mut bad, &[0xc1, 3, 0]).await;
    reads(&mut good, &[0xc1, 3, 0]).await;
    bad.write_all(&KEEPALIVE_ONE).await.unwrap();
    reaches_end(&mut bad).await;

    good.write_all(&KEEPALIVE_ZERO).await.unwrap();
    reads(&mut good, &[0xc1, 3, 0x71]).await;
    good.write_all(&KEEPALIVE_ONE).await.unwrap();
    reads(&mut good, &[0xc1, 3, 0x71]).await;
    assert_eq!(server.stop().await.closed(CloseReason::BadCipher), 1);
}

#[tokio::test]
async fn what_is_pushed_arrives_in_order_between_the_replies() {
    let mut server = Server::start(|_| Echo, false, 64).await;
    let (mut client, outbox) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x71]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x71]).await;
    outbox.push(short(0x0d)).unwrap();
    outbox.push(short(0x14)).unwrap();
    client.write_all(&[0xc1, 3, 0x72]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x0d, 0xc1, 3, 0x14, 0xc1, 3, 0x72]).await;
    server.stop().await;
}

struct AsksTheWorld(UnboundedSender<oneshot::Sender<Packet>>);

impl Session for AsksTheWorld {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _: Packet) -> Flow {
        let (answer, answered) = oneshot::channel();
        assert!(self.0.send(answer).is_ok());
        let packet = answered
            .await
            .unwrap_or_else(|error| panic!("world reply canceled: {error}"));
        Flow::Reply(vec![packet])
    }
}

#[tokio::test]
async fn a_cross_thread_push_leaves_before_the_reply_it_preceded() {
    let (requests, mut world) = unbounded_channel();
    let mut server = Server::start(move |_| AsksTheWorld(requests.clone()), false, 3).await;
    let (mut client, outbox) = server.connect().await;
    for _ in 0..2 {
        client.write_all(&[0xc1, 3, 0x71]).await.unwrap();
        let answer = timeout(WAIT, world.recv()).await.unwrap().unwrap();

        let outbox = outbox.clone();
        let world = std::thread::spawn(move || {
            assert_eq!(outbox.push(short(0x0d)), Ok(()));
            assert!(answer.send(short(0x72)).is_ok());
        });
        assert!(world.join().is_ok());
        reads(&mut client, &[0xc1, 3, 0x0d, 0xc1, 3, 0x72]).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn a_client_that_does_not_read_is_closed_when_its_outbox_fills() {
    let mut server = Server::start(|_| Echo, false, 6).await;
    let (mut client, outbox) = server.connect().await;
    let (mut other, _) = server.connect().await;
    assert_eq!(outbox.push(short(0x01)), Ok(()));
    assert_eq!(outbox.push(short(0x02)), Ok(()));
    assert_eq!(outbox.push(short(0x03)), Err(PushRefused::Full));
    reaches_end(&mut client).await;
    other.write_all(&[0xc1, 3, 0x71]).await.unwrap();
    reads(&mut other, &[0xc1, 3, 0x71]).await;
    assert_eq!(server.stop().await.closed(CloseReason::OutboxFull), 1);
}

#[tokio::test]
async fn a_closed_outbox_ends_the_connection_after_sending_what_was_pending() {
    let mut server = Server::start(|_| Echo, false, 64).await;
    let (mut client, outbox) = server.connect().await;
    outbox.push(short(0x0d)).unwrap();
    outbox.push(short(0x14)).unwrap();
    outbox.close();
    assert_eq!(outbox.push(short(0x15)), Err(PushRefused::Closed));
    reads(&mut client, &[0xc1, 3, 0x0d, 0xc1, 3, 0x14]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Ended), 1);
}

#[tokio::test]
async fn an_unpublished_batch_does_not_pause_incoming_requests() {
    let mut server = Server::start(|_| Echo, false, 64).await;
    let (mut client, outbox) = server.connect().await;
    {
        let mut batch = outbox.batch();
        batch.push(short(0x0d)).unwrap();
        client.write_all(&[0xc1, 3, 0x71]).await.unwrap();
        reads(&mut client, &[0xc1, 3, 0x71]).await;
    }
    reads(&mut client, &[0xc1, 3, 0x0d]).await;
    server.stop().await;
}

struct HoldsBatch(Outbox);

impl Session for HoldsBatch {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _: Packet) -> Flow {
        let mut batch = self.0.batch();
        assert_eq!(batch.push(short(0x0d)), Ok(()));
        assert_eq!(self.0.push(short(0x71)), Ok(()));
        std::future::pending().await
    }
}

#[tokio::test]
async fn closing_drains_a_batch_held_by_a_pending_handler() {
    let mut server = Server::start(HoldsBatch, false, 6).await;
    let (mut client, outbox) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x71]).await;
    outbox.close_for_full_inbox();
    reads(&mut client, &[0xc1, 3, 0x0d]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::InboxFull), 1);
}

#[tokio::test]
async fn a_full_inbox_drains_pending_pushes_and_keeps_its_reason() {
    let mut server = Server::start(|_| Echo, false, 64).await;
    let (mut client, outbox) = server.connect().await;
    outbox.push(short(0x0d)).unwrap();
    outbox.close_for_full_inbox();
    outbox.close();
    assert_eq!(outbox.push(short(0x14)), Err(PushRefused::Closed));
    reads(&mut client, &[0xc1, 3, 0x0d]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::InboxFull), 1);
}

#[tokio::test]
async fn a_full_inbox_does_not_replace_an_earlier_normal_close() {
    let mut server = Server::start(|_| Echo, false, 64).await;
    let (mut client, outbox) = server.connect().await;
    outbox.close();
    outbox.close_for_full_inbox();
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Ended), 1);
}

#[tokio::test]
async fn an_outbox_overflow_takes_priority_over_a_full_inbox() {
    let mut server = Server::start(|_| Echo, false, 3).await;
    let (mut client, outbox) = server.connect().await;
    outbox.push(short(0x0d)).unwrap();
    assert_eq!(outbox.push(short(0x14)), Err(PushRefused::Full));
    outbox.close_for_full_inbox();
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::OutboxFull), 1);
}

#[tokio::test]
async fn a_push_leaves_while_the_session_is_waiting_to_reply() {
    let mut server = Server::start(
        |outbox| HoldsReply {
            outbox,
            cancel_on_disconnect: false,
        },
        false,
        64,
    )
    .await;
    let (mut client, outbox) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x71]).await;
    outbox.close();
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Ended), 1);
}

#[tokio::test]
async fn peer_eof_cancels_a_pending_handler_when_the_session_opts_in() {
    let mut server = Server::start(
        |outbox| HoldsReply {
            outbox,
            cancel_on_disconnect: true,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x71]).await;
    client.write_all(&[0xc1, 3, 0x02]).await.unwrap();
    client.shutdown().await.unwrap();
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::PeerLeft), 1);
}

struct FillsItsOutbox {
    outbox: Outbox,
    action: Flow,
    during_greeting: bool,
    fill_first: bool,
}

impl FillsItsOutbox {
    fn overflow(&self) {
        if self.fill_first {
            assert_eq!(self.outbox.push(short(0x14)), Ok(()));
        }
        assert_eq!(self.outbox.push(short(0x15)), Err(PushRefused::Full));
    }
}

impl Session for FillsItsOutbox {
    fn greeting(&mut self) -> Vec<Packet> {
        if self.during_greeting {
            self.overflow();
            return vec![short(0x00)];
        }
        Vec::new()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        assert_eq!(packet.code(), 0x01, "handled a later request after overflow");
        self.overflow();
        std::mem::replace(&mut self.action, Flow::Ignore)
    }
}

#[tokio::test]
async fn an_outbox_overflow_in_the_handler_counts_as_overflow_even_if_it_refuses_the_client() {
    let mut server = Server::start(
        |outbox| FillsItsOutbox {
            outbox,
            action: Flow::Close(CloseReason::Refused),
            during_greeting: false,
            fill_first: true,
        },
        false,
        3,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reaches_end(&mut client).await;
    let stats = server.stop().await;
    assert_eq!(stats.closed(CloseReason::OutboxFull), 1);
    assert_eq!(stats.closed(CloseReason::Refused), 0);
}

#[tokio::test]
async fn an_outbox_overflow_in_the_handler_suppresses_its_reply() {
    let mut server = Server::start(
        |outbox| FillsItsOutbox {
            outbox,
            action: Flow::Reply(vec![short(0x71)]),
            during_greeting: false,
            fill_first: true,
        },
        false,
        3,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01]).await.unwrap();
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::OutboxFull), 1);
}

#[tokio::test]
async fn an_outbox_overflow_during_the_greeting_suppresses_it() {
    let mut server = Server::start(
        |outbox| FillsItsOutbox {
            outbox,
            action: Flow::Ignore,
            during_greeting: true,
            fill_first: true,
        },
        false,
        3,
    )
    .await;
    let (mut client, _) = server.connect().await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::OutboxFull), 1);
}

struct FinalNotice {
    outbox: Outbox,
    action: Flow,
    close_outbox: bool,
}

impl Session for FinalNotice {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        assert_eq!(packet.code(), 0x71, "handled the next request after closing");
        assert_eq!(self.outbox.push(short(0x0d)), Ok(()));
        if self.close_outbox {
            self.outbox.close();
        }
        std::mem::replace(&mut self.action, Flow::Ignore)
    }
}

#[tokio::test]
async fn a_closed_outbox_drains_before_the_next_buffered_request() {
    let mut server = Server::start(
        |outbox| FinalNotice {
            outbox,
            action: Flow::Ignore,
            close_outbox: true,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x71, 0xc1, 3, 0x73]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x0d]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Ended), 1);
}

#[tokio::test]
async fn a_push_made_before_the_reply_leaves_first_when_the_outbox_closes() {
    let mut server = Server::start(
        |outbox| FinalNotice {
            outbox,
            action: Flow::Reply(vec![short(0x72)]),
            close_outbox: true,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x71, 0xc1, 3, 0x73]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x0d, 0xc1, 3, 0x72]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Ended), 1);
}

#[tokio::test]
async fn a_refusal_sends_the_final_notice_before_closing() {
    let mut server = Server::start(
        |outbox| FinalNotice {
            outbox,
            action: Flow::Close(CloseReason::Refused),
            close_outbox: false,
        },
        false,
        64,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x71]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x0d]).await;
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::Refused), 1);
}

#[tokio::test]
async fn an_oversized_push_ends_the_connection_before_the_next_buffered_request() {
    let mut server = Server::start(
        |outbox| FillsItsOutbox {
            outbox,
            action: Flow::Ignore,
            during_greeting: false,
            fill_first: false,
        },
        false,
        2,
    )
    .await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x01, 0xc1, 3, 0x02]).await.unwrap();
    reaches_end(&mut client).await;
    assert_eq!(server.stop().await.closed(CloseReason::OutboxFull), 1);
}

struct UsesItsBudget(Outbox);

impl Session for UsesItsBudget {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        if packet.code() == 0x71 {
            assert_eq!(self.0.push(short(0x0d)), Ok(()));
            while tokio::task::coop::has_budget_remaining() {
                tokio::task::coop::consume_budget().await;
            }
            return Flow::Ignore;
        }
        Flow::Reply(vec![packet])
    }
}

#[tokio::test]
async fn a_pending_push_precedes_the_next_reply_even_after_the_handler_uses_its_budget() {
    let mut server = Server::start(UsesItsBudget, false, 64).await;
    let (mut client, _) = server.connect().await;
    client.write_all(&[0xc1, 3, 0x71, 0xc1, 3, 0x72]).await.unwrap();
    reads(&mut client, &[0xc1, 3, 0x0d, 0xc1, 3, 0x72]).await;
    server.stop().await;
}

#[tokio::test]
async fn closing_the_listener_keeps_open_clients_until_their_last_notice() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, mut outboxes) = unbounded_channel();
    let accepting = CancellationToken::new();
    let shutdown = CancellationToken::new();
    let service = Service {
        transport: Transport {
            layer: Arc::new(Plain),
            encrypted: false,
        },
        limits: Limits {
            connections: 2,
            connections_per_address: 2,
            request_bytes: 8192,
            requests_per_second: 50,
            first_request: WAIT,
            idle: WAIT,
            write: WAIT,
            outbox_bytes: 64,
        },
        stats: Stats::default(),
    };
    let listening = tokio::spawn(runtime::accept_until(
        listener,
        service,
        move |_, outbox| {
            assert!(sender.send(outbox).is_ok());
            Echo
        },
        accepting.clone(),
        shutdown.clone(),
    ));
    let mut first = TcpStream::connect(address).await.unwrap();
    let outbox = timeout(WAIT, outboxes.recv()).await.unwrap().unwrap();
    accepting.cancel();
    let connections = timeout(WAIT, listening).await.unwrap().unwrap();
    assert!(TcpStream::connect(address).await.is_err());
    outbox.push(short(0x0d)).unwrap();
    outbox.close();
    reads(&mut first, &[0xc1, 3, 0x0d]).await;
    reaches_end(&mut first).await;
    timeout(WAIT, connections.wait()).await.unwrap();
}

#[tokio::test]
async fn the_world_can_tell_when_a_connections_outbox_has_gone_away() {
    let mut server = Server::start(|_| Echo, false, 64).await;
    let (client, outbox) = server.connect().await;
    assert!(!outbox.is_closed());
    drop(client);
    timeout(WAIT, async {
        while !outbox.is_closed() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    server.stop().await;
}

#[tokio::test]
async fn a_panic_in_one_connection_closes_only_that_one() {
    let first = std::sync::atomic::AtomicBool::new(true);
    let mut server = Server::start(
        move |_| {
            assert!(
                !first.swap(false, std::sync::atomic::Ordering::Relaxed),
                "connection setup panicked"
            );
            Echo
        },
        false,
        1024,
    )
    .await;
    let (mut failed, _) = server.connect().await;
    reaches_end(&mut failed).await;
    let (mut survivor, _) = server.connect().await;
    survivor.write_all(&[0xc1, 3, 1]).await.unwrap();
    reads(&mut survivor, &[0xc1, 3, 1]).await;
    let stats = server.stop().await;
    assert_eq!(stats.closed(CloseReason::Ended), 1);
    assert_eq!(stats.connections(), 0);
}

struct FailsOnRequest;

impl Session for FailsOnRequest {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        assert_ne!(packet.code(), 0x99, "request handling panicked");
        Flow::Reply(vec![packet])
    }
}

#[tokio::test]
async fn a_panic_during_a_request_counts_one_close_and_leaves_other_connections_alive() {
    let mut server = Server::start(|_| FailsOnRequest, false, 1024).await;
    let (mut survivor, _) = server.connect().await;
    let (mut failed, _) = server.connect().await;
    failed.write_all(&[0xc1, 3, 0x99]).await.unwrap();
    reaches_end(&mut failed).await;
    survivor.write_all(&[0xc1, 3, 1]).await.unwrap();
    reads(&mut survivor, &[0xc1, 3, 1]).await;
    let stats = server.stop().await;
    assert_eq!(stats.closed(CloseReason::Ended), 1);
    assert_eq!(stats.connections(), 0);
}
