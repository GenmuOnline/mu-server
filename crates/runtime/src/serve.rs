use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use protocol::{ClientLayer, Packet};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Duration, sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, debug, debug_span, warn};

use crate::client_network::ClientNetwork;
use crate::connection::Connection;
use crate::limits::{Limits, Place, Places};
use crate::stats::{CloseReason, Stats};

const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// What one client is told and what it asks, one packet at a time.
pub trait Session: Send + 'static {
    fn greeting(&mut self) -> Vec<Packet>;
    fn handle(&mut self, packet: Packet) -> impl Future<Output = Flow> + Send;
}

pub enum Flow {
    /// Sends the packets and gives the client more time before the idle limit.
    Reply(Vec<Packet>),
    Ignore,
    Close(CloseReason),
}

/// What `serve` needs besides the listener and the way to open a session.
pub struct Service {
    pub layer: Arc<dyn ClientLayer>,
    pub limits: Limits,
    pub stats: Stats,
}

/// Accepts until `shutdown` is cancelled, then waits for the connections to end.
pub async fn serve<S: Session>(
    listener: TcpListener,
    service: Service,
    open: impl Fn(SocketAddr) -> S + Send + Sync + 'static,
    shutdown: CancellationToken,
) {
    let acceptor = Acceptor {
        tracker: TaskTracker::new(),
        places: Arc::new(Places::default()),
        service,
        shutdown,
        open,
    };
    loop {
        tokio::select! {
            () = acceptor.shutdown.cancelled() => break,
            accepted = listener.accept() => acceptor.accepted(accepted).await,
        }
    }
    acceptor.tracker.close();
    // Whatever is still open after the grace period is dropped with the runtime.
    let _ = timeout(SHUTDOWN_GRACE, acceptor.tracker.wait()).await;
}

struct Acceptor<F> {
    tracker: TaskTracker,
    places: Arc<Places>,
    service: Service,
    shutdown: CancellationToken,
    open: F,
}

impl<S: Session, F: Fn(SocketAddr) -> S> Acceptor<F> {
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

    fn admit(&self, stream: TcpStream, address: SocketAddr) {
        let client = ClientNetwork::of(address.ip());
        let Some(place) = self.take_place(address, &client) else {
            return;
        };
        if let Err(error) = stream.set_nodelay(true) {
            self.service.stats.record_close(CloseReason::PeerLeft);
            debug!(%client, %error, "connection closed before the greeting");
            return;
        }
        let session = (self.open)(address);
        let layer = Arc::clone(&self.service.layer);
        let connection = Connection::new(stream, session, layer, self.service.limits);
        let (stats, shutdown) = (self.service.stats.clone(), self.shutdown.clone());
        let served = async move {
            let reason = connection.run(&shutdown).await;
            stats.record_close(reason);
            debug!(reason = reason.name(), "connection closed");
            drop(place);
        };
        self.tracker
            .spawn(served.instrument(debug_span!("connection", %client)));
    }
}
