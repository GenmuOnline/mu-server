use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::Packet;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

// The top bit marks closure, the next marks overflow, and the remaining bits count reserved bytes.
const CLOSED: usize = 1 << (usize::BITS - 1);
const FULL: usize = CLOSED >> 1;
const BYTES: usize = FULL - 1;

#[derive(Default)]
struct Pending {
    // Closing and reserving bytes must be ordered even when different threads do them.
    state: AtomicUsize,
    closed: Notify,
    overflow: CancellationToken,
}

impl Pending {
    fn close(&self) {
        self.state.fetch_or(CLOSED, Ordering::AcqRel);
        self.closed.notify_one();
    }

    fn release(&self, bytes: usize) {
        self.state.fetch_sub(bytes, Ordering::AcqRel);
    }
}

/// What the program sends to a connection without a request. Clones share one queue.
#[derive(Clone)]
pub struct Outbox {
    sender: UnboundedSender<Packet>,
    pending: Arc<Pending>,
    limit: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PushRefused {
    #[error("the connection's outbox is full")]
    Full,
    #[error("the connection's outbox is closed")]
    Closed,
}

impl Outbox {
    /// True once this connection has stopped accepting new packets.
    pub fn is_closed(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & (CLOSED | FULL) != 0
    }

    /// Queues a packet without waiting and closes the connection immediately if the limit is exceeded.
    pub fn push(&self, packet: Packet) -> Result<(), PushRefused> {
        let bytes = packet.as_bytes().len();
        let reserve = |state| {
            if state & (CLOSED | FULL) != 0 {
                return None;
            }
            let total = state + bytes;
            Some(if total > self.limit { state | FULL } else { total })
        };
        let before = self
            .pending
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, reserve);
        match before {
            Ok(queued) if queued + bytes <= self.limit => self.sender.send(packet).map_err(|_| {
                self.pending.release(bytes);
                PushRefused::Closed
            }),
            Ok(_) => {
                self.pending.overflow.cancel();
                Err(PushRefused::Full)
            }
            Err(state) if state & CLOSED != 0 => Err(PushRefused::Closed),
            Err(_) => Err(PushRefused::Full),
        }
    }

    /// Stops accepting packets and closes the connection after its pending packets have been written.
    pub fn close(&self) {
        self.pending.close();
    }
}

pub(crate) struct OutboxDrain {
    receiver: UnboundedReceiver<Packet>,
    pending: Arc<Pending>,
    // Dropping the last program handle leaves request handling active.
    _sender: UnboundedSender<Packet>,
}

pub(crate) enum Ready {
    Packets(Vec<Packet>),
    Ended,
}

impl OutboxDrain {
    pub(crate) fn channel(limit: usize) -> (Outbox, Self) {
        let (sender, receiver) = unbounded_channel();
        let pending = Arc::new(Pending::default());
        let outbox = Outbox {
            sender: sender.clone(),
            pending: Arc::clone(&pending),
            limit: limit.min(BYTES),
        };
        let drain = Self {
            receiver,
            pending,
            _sender: sender,
        };
        (outbox, drain)
    }

    pub(crate) fn overflow(&self) -> CancellationToken {
        self.pending.overflow.clone()
    }

    // Keeping the bytes reserved through the write also bounds each batch.
    pub(crate) fn written(&self, bytes: usize) {
        self.pending.release(bytes);
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & BYTES != 0
    }

    pub(crate) async fn queued(&mut self) -> Vec<Packet> {
        // Fix the queue boundary before waiting for its FIFO prefix.
        let count = self.receiver.len();
        let mut packets = Vec::with_capacity(count);
        while packets.len() < count {
            let remaining = count - packets.len();
            if self.receiver.recv_many(&mut packets, remaining).await == 0 {
                break;
            }
        }
        packets
    }

    pub(crate) async fn next(&mut self) -> Ready {
        let mut packets = Vec::new();
        loop {
            if self.ended() {
                return Ready::Ended;
            }
            tokio::select! {
                1.. = self.receiver.recv_many(&mut packets, usize::MAX) => return Ready::Packets(packets),
                () = self.pending.closed.notified() => {}
            }
        }
    }

    pub(crate) fn close(&self) {
        self.pending.close();
    }

    pub(crate) fn overflowed(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & FULL != 0
    }

    pub(crate) fn closing(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & CLOSED != 0
    }

    fn ended(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) == CLOSED
    }
}

impl Drop for OutboxDrain {
    fn drop(&mut self) {
        self.pending.state.fetch_or(CLOSED, Ordering::AcqRel);
    }
}
