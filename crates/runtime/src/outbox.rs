use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::Packet;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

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
}

/// What the program sends to a connection without a request. Clones share one queue.
#[derive(Clone)]
pub struct Outbox {
    sender: UnboundedSender<Packet>,
    pending: Arc<Pending>,
    limit: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the connection's outbox is full or closed")]
pub struct OutboxFull;

impl Outbox {
    /// Queues a packet without waiting and closes the connection immediately if the limit is exceeded.
    pub fn push(&self, packet: Packet) -> Result<(), OutboxFull> {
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
            Ok(queued) if queued + bytes <= self.limit => self.sender.send(packet).map_err(|_| OutboxFull),
            Ok(_) => {
                self.pending.overflow.cancel();
                Err(OutboxFull)
            }
            Err(_) => Err(OutboxFull),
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
        self.pending.state.fetch_sub(bytes, Ordering::AcqRel);
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & BYTES != 0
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
