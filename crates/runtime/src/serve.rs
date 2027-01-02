use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use protocol::{ClientLayer, Packet};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Duration, Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, debug, debug_span, warn};

use crate::client_network::ClientNetwork;
use crate::connection::Connection;
use crate::limits::{Limits, Place, Places};
use crate::outbox::{Outbox, OutboxDrain};
use crate::stats::{CloseReason, Stats};

const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// The outcome of an attempted batch. A cancelled write has no completed outcome.
pub type WriteReport = Box<dyn FnOnce(Result<(), CloseReason>) + Send>;

/// Optional diagnostics for complete logical packets at the transport boundary.
pub trait ObserveOutput: Send + Sync {
    fn writing(&self, packets: &[Packet]) -> Option<WriteReport>;
}

/// What one client is told and what it asks, one packet at a time.
pub trait Session: Send + 'static {
    fn greeting(&mut self) -> Vec<Packet>;
    fn output_observer(&self) -> Option<Arc<dyn ObserveOutput>> {
        None
    }
    fn disconnected(&mut self, _reason: CloseReason) {}
    /// Whether to drop the next handler future when the peer's end of input is detected.
    fn cancel_on_disconnect(&self) -> bool {
        false
    }
    /// The future may be dropped on shutdown, outbox closure or overflow, or a disconnect if enabled.
    fn handle(&mut self, packet: Packet) -> impl Future<Output = Flow> + Send;
    /// The next time this session needs to act between requests.
    fn next_deadline(&self) -> Option<Instant> {
        None
    }
    /// Pause the idle timeout while a session deadline is pending.
    fn pause_idle_timeout(&self) -> bool {
        false
    }
    /// Act on the deadline and clear it or schedule a new one.
    fn on_deadline(&mut self) -> impl Future<Output = Flow> + Send {
        std::future::ready(Flow::Ignore)
    }
}

pub enum Flow {
    /// Sends packets and refreshes the idle limit after a client request or when a deadline ends an idle pause.
    Reply(Vec<Packet>),
    Ignore,
    /// Refused drains pending pushes before closing. Other reasons close immediately unless the outbox is already draining.
    Close(CloseReason),
}

/// Which wire transformations each connection uses.
#[derive(Clone)]
pub struct Transport {
    pub layer: Arc<dyn ClientLayer>,
    pub encrypted: bool,
}

/// What `serve` needs besides the listener and the way to open a session.
pub struct Service {
    pub transport: Transport,
    pub limits: Limits,
    pub stats: Stats,
}

/// Accepts until `shutdown` is cancelled, then waits for the connections to end.
pub async fn serve<S: Session>(
    listener: TcpListener,
    service: Service,
    open: impl Fn(SocketAddr, Outbox) -> S + Send + Sync + 'static,
    shutdown: CancellationToken,
) {
    let connections = accept_until(listener, service, open, shutdown.clone(), shutdown).await;
    let _ = timeout(SHUTDOWN_GRACE, connections.wait()).await;
}

/// Sessions still running after the listener has closed.
pub struct Connections(TaskTracker);

impl Connections {
    pub async fn wait(self) {
        self.0.wait().await;
    }
}

/// Stop listening at the start of a countdown while existing clients can still receive notices.
pub async fn accept_until<S: Session>(
    listener: TcpListener,
    service: Service,
    open: impl Fn(SocketAddr, Outbox) -> S + Send + Sync + 'static,
    stop_accepting: CancellationToken,
    shutdown: CancellationToken,
) -> Connections {
    let acceptor = Acceptor {
        tracker: TaskTracker::new(),
        places: Arc::new(Places::default()),
        service,
        shutdown,
        open,
    };
    loop {
        tokio::select! {
            biased;
            () = stop_accepting.cancelled() => break,
            () = acceptor.shutdown.cancelled() => break,
            accepted = listener.accept() => acceptor.accepted(accepted).await,
        }
    }
    acceptor.tracker.close();
    Connections(acceptor.tracker)
}

struct Acceptor<F> {
    tracker: TaskTracker,
    places: Arc<Places>,
    service: Service,
    shutdown: CancellationToken,
    open: F,
}

impl<S: Session, F: Fn(SocketAddr, Outbox) -> S> Acceptor<F> {
    async fn accepted(&self, accepted: std::io::Result<(TcpStream, SocketAddr)>) {
        match accepted {
            Ok((stream, address)) => self.admit(stream, address),
            Err(error) => {
                warn!(%error, "cannot accept a connection");
                sleep(ACCEPT_ERROR_PAUSE).await;
            }
        }
    }

    fn take_place(&self, address: SocketAddr, client: &ClientNetwork) -> Option<Place> {
        let place = self
            .places
            .take(address.ip(), &self.service.limits, &self.service.stats);
        if place.is_none() {
            self.service.stats.record_close(CloseReason::TooManyConnections);
            debug!(%client, "connection refused: too many connections");
        }
        place
    }

    // Register the outbox before the listener can hand its connections to shutdown.
    fn open_session(&self, address: SocketAddr, outbox: Outbox) -> Option<S> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.open)(address, outbox)))
            .inspect_err(|_| warn!(client = %ClientNetwork::of(address.ip()), "connection setup panicked"))
            .ok()
    }

    fn admit(&self, stream: TcpStream, address: SocketAddr) {
        let client = ClientNetwork::of(address.ip());
        let Some(place) = self.take_place(address, &client) else {
            return;
        };
        if let Err(error) = stream.set_nodelay(true) {
            place.close(CloseReason::PeerLeft);
            debug!(%client, %error, "connection closed before the greeting");
            return;
        }
        let limits = self.service.limits;
        let (outbox, drain) = OutboxDrain::channel(limits.outbox_bytes);
        let Some(session) = self.open_session(address, outbox) else {
            return;
        };
        let connection = Connection::new(stream, session, self.service.transport.clone(), limits, drain);
        let shutdown = self.shutdown.clone();
        let served = async move {
            let reason = connection.run(&shutdown).await;
            place.close(reason);
            debug!(
                reason = reason.name(),
                closed_unix_us = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_micros(),
                "connection closed"
            );
        };
        self.tracker
            .spawn(served.instrument(debug_span!("connection", %client)));
    }
}
