use std::sync::Arc;

use bytes::BytesMut;
use protocol::{ClientLayer, Packet, split};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::error::Elapsed;
use tokio::time::{Duration, Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::limits::Limits;
use crate::serve::{Flow, Session};
use crate::stats::CloseReason;

const RATE_WINDOW: Duration = Duration::from_secs(1);

/// Counts the requests of the current second.
struct RateWindow {
    started: Instant,
    count: u32,
}

impl RateWindow {
    fn allows(&mut self, now: Instant, per_second: u32) -> bool {
        if now.duration_since(self.started) >= RATE_WINDOW {
            self.started = now;
            self.count = 0;
        }
        self.count += 1;
        self.count <= per_second
    }
}

pub(crate) struct Connection<S> {
    stream: TcpStream,
    session: S,
    layer: Arc<dyn ClientLayer>,
    limits: Limits,
    buffer: BytesMut,
    deadline: Instant,
    on_deadline: CloseReason,
    rate: RateWindow,
}

impl<S: Session> Connection<S> {
    pub(crate) fn new(stream: TcpStream, session: S, layer: Arc<dyn ClientLayer>, limits: Limits) -> Self {
        let now = Instant::now();
        Self {
            stream,
            session,
            layer,
            limits,
            buffer: BytesMut::with_capacity(limits.request_bytes),
            deadline: now + limits.first_request,
            on_deadline: CloseReason::NeverAsked,
            rate: RateWindow { started: now, count: 0 },
        }
    }

    /// Serves until something closes the connection, and says what.
    pub(crate) async fn run(mut self, shutdown: &CancellationToken) -> CloseReason {
        let reason = self.talk(shutdown).await;
        // The client may be gone already, and the reason is counted either way.
        let _ = timeout(self.limits.write, self.stream.shutdown()).await;
        reason
    }

    async fn talk(&mut self, shutdown: &CancellationToken) -> CloseReason {
        let greeting = self.session.greeting();
        if let Err(reason) = self.send(greeting).await {
            return reason;
        }
        loop {
            if let Err(reason) = self.read_more(shutdown).await {
                return reason;
            }
            if let Some(reason) = self.answer_buffered().await {
                return reason;
            }
        }
    }

    async fn read_more(&mut self, shutdown: &CancellationToken) -> Result<(), CloseReason> {
        let read = timeout_at(self.deadline, self.stream.read_buf(&mut self.buffer));
        tokio::select! {
            () = shutdown.cancelled() => Err(CloseReason::Shutdown),
            read = read => self.after_read(read),
        }
    }

    fn after_read(&self, read: Result<std::io::Result<usize>, Elapsed>) -> Result<(), CloseReason> {
        match read {
            Err(_) => Err(self.on_deadline),
            Ok(Ok(0)) => Err(CloseReason::PeerLeft),
            Ok(Err(error)) => {
                debug!(%error, "cannot read");
                Err(CloseReason::PeerLeft)
            }
            Ok(Ok(_)) => Ok(()),
        }
    }

    async fn answer_buffered(&mut self) -> Option<CloseReason> {
        loop {
            let packet = match split(&mut self.buffer, self.limits.request_bytes) {
                Ok(Some(packet)) => packet,
                Ok(None) => return None,
                Err(error) => {
                    debug!(%error, "bad packet");
                    return Some(CloseReason::BadPacket);
                }
            };
            if let Some(reason) = self.answer(packet).await {
                return Some(reason);
            }
        }
    }

    async fn answer(&mut self, packet: Packet) -> Option<CloseReason> {
        if !self.rate.allows(Instant::now(), self.limits.requests_per_second) {
            return Some(CloseReason::TooManyRequests);
        }
        let packet = match self.layer.inbound(packet) {
            Ok(packet) => packet,
            Err(error) => {
                debug!(%error, "bad packet");
                return Some(CloseReason::BadPacket);
            }
        };
        match self.session.handle(packet).await {
            Flow::Reply(packets) => {
                self.deadline = Instant::now() + self.limits.idle;
                self.on_deadline = CloseReason::Idle;
                self.send(packets).await.err()
            }
            Flow::Ignore => None,
            Flow::Close(reason) => Some(reason),
        }
    }

    async fn send(&mut self, packets: Vec<Packet>) -> Result<(), CloseReason> {
        for packet in packets {
            let packet = self.layer.outbound(packet).map_err(|error| {
                warn!(%error, "cannot send a reply");
                CloseReason::CannotSend
            })?;
            match timeout(self.limits.write, self.stream.write_all(packet.as_bytes())).await {
                Err(_) => return Err(CloseReason::WriteTimeout),
                Ok(Err(error)) => {
                    debug!(%error, "cannot write");
                    return Err(CloseReason::PeerLeft);
                }
                Ok(Ok(())) => {}
            }
        }
        Ok(())
    }
}
