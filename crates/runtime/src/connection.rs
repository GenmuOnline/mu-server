use std::future::Future;
use std::sync::Arc;

use bytes::{BufMut, BytesMut};
use protocol::cipher::{Inbound, Outbound};
use protocol::{ClientLayer, Packet, split};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::{Duration, Instant, sleep_until, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::limits::Limits;
use crate::outbox::{OutboxDrain, Ready};
use crate::serve::{Flow, ObserveOutput, Session, Transport};
use crate::stats::CloseReason;

const RATE_WINDOW: Duration = Duration::from_secs(1);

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
        self.count = self.count.saturating_add(1);
        self.count <= per_second
    }
}

pub(crate) struct Connection<S> {
    stream: OwnedReadHalf,
    output: Output<OwnedWriteHalf>,
    session: S,
    inbox: Inbox,
    outbox: OutboxDrain,
}

impl<S: Session> Connection<S> {
    pub(crate) fn new(
        stream: TcpStream,
        session: S,
        transport: Transport,
        limits: Limits,
        outbox: OutboxDrain,
    ) -> Self {
        let (stream, output) = stream.into_split();
        let inbox = Inbox::new(&transport, limits);
        let mut output = Output::new(output, transport, limits.write);
        output.observer = session.output_observer();
        Self {
            stream,
            output,
            session,
            inbox,
            outbox,
        }
    }

    pub(crate) async fn run(mut self, shutdown: &CancellationToken) -> CloseReason {
        let overflow = self.outbox.overflow();
        let reason = tokio::select! {
            biased;
            () = overflow.cancelled() => CloseReason::OutboxFull,
            () = shutdown.cancelled() => CloseReason::Shutdown,
            Err(reason) = self.talk() => reason,
        };
        // A session can overflow its own outbox and finish in the same poll.
        let reason = if self.outbox.overflowed() {
            CloseReason::OutboxFull
        } else {
            reason
        };
        self.session.disconnected(reason);
        reason
    }

    async fn talk(&mut self) -> Result<std::convert::Infallible, CloseReason> {
        self.output.send(self.session.greeting(), &self.outbox).await?;
        loop {
            self.flush_pending().await?;
            let deadline = self.session.next_deadline();
            if deadline.is_some_and(|deadline| deadline <= Instant::now()) {
                self.deadline_elapsed().await?;
                continue;
            }
            if let Some(packet) = self.inbox.next_packet()? {
                self.answer(packet).await?;
                continue;
            }
            self.wait_for_work(deadline).await?;
        }
    }

    async fn flush_pending(&mut self) -> Result<(), CloseReason> {
        if self.outbox.overflowed() {
            return Err(CloseReason::OutboxFull);
        }
        if self.outbox.has_queued_packets() {
            self.flush_next().await?;
        }
        while self.outbox.closing() {
            self.flush_next().await?;
        }
        Ok(())
    }

    async fn flush_next(&mut self) -> Result<(), CloseReason> {
        let ready = self.outbox.next().await;
        self.output.deliver(ready, &self.outbox).await
    }

    async fn wait_for_work(&mut self, deadline: Option<Instant>) -> Result<(), CloseReason> {
        let pause_idle = deadline.is_some() && self.session.pause_idle_timeout();
        tokio::select! {
            read = self.inbox.read(&mut self.stream, pause_idle) => self.after_read(read).await,
            ready = self.outbox.next() => self.output.deliver(ready, &self.outbox).await,
            () = async {
                if let Some(deadline) = deadline {
                    sleep_until(deadline).await;
                }
            }, if deadline.is_some() => Ok(()),
        }
    }

    async fn after_read(&mut self, read: Result<(), CloseReason>) -> Result<(), CloseReason> {
        if self.outbox.closing() {
            self.flush_pending().await?;
        }
        read
    }

    async fn answer(&mut self, packet: Packet) -> Result<(), CloseReason> {
        let cancel_on_disconnect = self.session.cancel_on_disconnect();
        let handle = self.session.handle(packet);
        let response = async {
            tokio::select! {
                biased;
                () = self.inbox.wait_for_disconnect(&mut self.stream), if cancel_on_disconnect => {
                    Flow::Close(CloseReason::PeerLeft)
                }
                flow = handle => flow,
            }
        };
        let response = self.output.await_reply(response, &mut self.outbox).await?;
        if matches!(response, Flow::Reply(_)) {
            self.inbox.answered();
        }
        self.apply_flow(response).await
    }

    async fn deadline_elapsed(&mut self) -> Result<(), CloseReason> {
        tokio::task::consume_budget().await;
        let paused_idle = self.session.pause_idle_timeout();
        let response = self
            .output
            .await_reply(self.session.on_deadline(), &mut self.outbox)
            .await?;
        let resume_idle = matches!(response, Flow::Reply(_)) && paused_idle && !self.session.pause_idle_timeout();
        self.apply_flow(response).await?;
        if resume_idle {
            self.inbox.answered();
        }
        Ok(())
    }

    async fn apply_flow(&mut self, response: Flow) -> Result<(), CloseReason> {
        if self.outbox.overflowed() {
            return Err(CloseReason::OutboxFull);
        }
        match response {
            Flow::Reply(packets) => {
                let queued = self.outbox.queued().await;
                self.output.send_with_queued(queued, packets, &self.outbox).await
            }
            Flow::Ignore => Ok(()),
            Flow::Close(CloseReason::Refused) => self.refuse().await,
            Flow::Close(_) if self.outbox.closing() => Ok(()),
            Flow::Close(reason) => Err(reason),
        }
    }

    async fn refuse(&mut self) -> Result<(), CloseReason> {
        self.outbox.close();
        match self.flush_pending().await {
            Err(reason) if reason != CloseReason::Ended => Err(reason),
            _ => Err(CloseReason::Refused),
        }
    }
}

struct Inbox {
    cipher: Option<Inbound>,
    layer: Arc<dyn ClientLayer>,
    limits: Limits,
    buffer: BytesMut,
    deadline: Instant,
    on_deadline: CloseReason,
    rate: RateWindow,
}

impl Inbox {
    fn new(transport: &Transport, limits: Limits) -> Self {
        let now = Instant::now();
        Self {
            cipher: transport.encrypted.then(Inbound::new),
            layer: Arc::clone(&transport.layer),
            limits,
            buffer: BytesMut::with_capacity(limits.request_bytes),
            deadline: now + limits.first_request,
            on_deadline: CloseReason::NeverAsked,
            rate: RateWindow { started: now, count: 0 },
        }
    }

    async fn read(&mut self, stream: &mut OwnedReadHalf, pause_idle: bool) -> Result<(), CloseReason> {
        let read = stream.read_buf(&mut self.buffer);
        let result = if pause_idle && self.on_deadline == CloseReason::Idle {
            read.await
        } else {
            timeout_at(self.deadline, read).await.map_err(|_| self.on_deadline)?
        };
        Self::received(result).then_some(()).ok_or(CloseReason::PeerLeft)
    }

    async fn wait_for_disconnect(&mut self, stream: &mut OwnedReadHalf) {
        while self.buffer.len() < self.limits.request_bytes {
            let remaining = self.limits.request_bytes - self.buffer.len();
            let mut buffer = (&mut self.buffer).limit(remaining);
            if !Self::received(stream.read_buf(&mut buffer).await) {
                return;
            }
        }
        // Keep backpressure without interpreting a full buffer as EOF.
        if Self::received(stream.peek(&mut [0]).await) {
            std::future::pending().await
        }
    }

    fn received(result: std::io::Result<usize>) -> bool {
        match result {
            Ok(count) => count > 0,
            Err(error) => {
                debug!(%error, "cannot read");
                false
            }
        }
    }

    fn next_packet(&mut self) -> Result<Option<Packet>, CloseReason> {
        let packet = split(&mut self.buffer, self.limits.request_bytes).map_err(|error| {
            debug!(%error, "bad packet");
            CloseReason::BadPacket
        })?;
        packet.map(|packet| self.open(packet)).transpose()
    }

    fn open(&mut self, mut packet: Packet) -> Result<Packet, CloseReason> {
        if !self.rate.allows(Instant::now(), self.limits.requests_per_second) {
            return Err(CloseReason::TooManyRequests);
        }
        if let Some(cipher) = &mut self.cipher {
            packet = cipher.open(packet).map_err(|error| {
                debug!(%error, "cannot open packet");
                CloseReason::BadCipher
            })?;
        }
        self.layer.inbound(packet).map_err(|error| {
            debug!(%error, "bad packet");
            CloseReason::BadPacket
        })
    }

    fn answered(&mut self) {
        self.deadline = Instant::now() + self.limits.idle;
        self.on_deadline = CloseReason::Idle;
    }
}

struct Output<W> {
    stream: W,
    cipher: Option<Outbound>,
    layer: Arc<dyn ClientLayer>,
    write_timeout: Duration,
    observer: Option<Arc<dyn ObserveOutput>>,
}

impl<W: AsyncWrite + Unpin> Output<W> {
    fn new(stream: W, transport: Transport, write_timeout: Duration) -> Self {
        Self {
            stream,
            cipher: transport.encrypted.then(Outbound::new),
            layer: transport.layer,
            write_timeout,
            observer: None,
        }
    }

    async fn await_reply(
        &mut self,
        response: impl Future<Output = Flow>,
        outbox: &mut OutboxDrain,
    ) -> Result<Flow, CloseReason> {
        tokio::pin!(response);
        loop {
            let ready = tokio::select! {
                biased;
                flow = &mut response => return Ok(flow),
                ready = outbox.next() => ready,
            };
            // The pending handler may own the last batch that must drain.
            if matches!(ready, Ready::Closing) {
                return Ok(Flow::Ignore);
            }
            self.deliver(ready, outbox).await?;
        }
    }

    async fn deliver(&mut self, ready: Ready, outbox: &OutboxDrain) -> Result<(), CloseReason> {
        match ready {
            Ready::Packets(packets) => self.send_with_queued(packets, Vec::new(), outbox).await,
            Ready::Closing => Ok(()),
            Ready::Ended(reason) => Err(reason),
        }
    }

    async fn send_with_queued(
        &mut self,
        mut queued: Vec<Packet>,
        replies: Vec<Packet>,
        outbox: &OutboxDrain,
    ) -> Result<(), CloseReason> {
        let pending = queued.iter().map(|packet| packet.as_bytes().len()).sum();
        queued.extend(replies);
        self.send(queued, outbox).await?;
        outbox.written(pending);
        Ok(())
    }

    async fn send(&mut self, packets: Vec<Packet>, outbox: &OutboxDrain) -> Result<(), CloseReason> {
        if outbox.overflowed() {
            return Err(CloseReason::OutboxFull);
        }
        if packets.is_empty() {
            return Ok(());
        }
        let report = self.observer.as_ref().and_then(|observer| observer.writing(&packets));
        let result = self.write_packets(packets, outbox).await;
        if let Some(report) = report {
            report(result);
        }
        result
    }

    async fn write_packets(&mut self, packets: Vec<Packet>, outbox: &OutboxDrain) -> Result<(), CloseReason> {
        let mut bytes = Vec::new();
        for packet in packets {
            let packet = self.seal(packet)?;
            let start = bytes.len();
            bytes.extend_from_slice(packet.as_bytes());
            self.layer.wire(&mut bytes[start..]);
        }
        if outbox.overflowed() {
            return Err(CloseReason::OutboxFull);
        }
        match timeout(self.write_timeout, self.stream.write_all(&bytes)).await {
            Err(_) => Err(CloseReason::WriteTimeout),
            Ok(Err(error)) => {
                debug!(%error, "cannot write");
                Err(CloseReason::PeerLeft)
            }
            Ok(Ok(())) => Ok(()),
        }
    }

    fn seal(&mut self, packet: Packet) -> Result<Packet, CloseReason> {
        let packet = self.layer.outbound(packet).map_err(|error| {
            warn!(%error, "cannot send a reply");
            CloseReason::CannotSend
        })?;
        match &mut self.cipher {
            Some(cipher) => cipher.seal(packet).map_err(|error| {
                warn!(%error, "cannot seal a reply");
                CloseReason::CannotSend
            }),
            None => Ok(packet),
        }
    }
}

#[cfg(test)]
mod tests;
