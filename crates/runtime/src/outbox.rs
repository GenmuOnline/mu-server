use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::Packet;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

use crate::CloseReason;

// Keep admission, the first close reason and the byte count in one atomic update.
const CLOSED: usize = 1 << (usize::BITS - 1);
const FULL: usize = CLOSED >> 1;
// The two high bits encode open, output overflow, normal drain or input overflow.
const INBOX_FULL: usize = CLOSED | FULL;
const BYTES: usize = FULL - 1;

#[derive(Default)]
struct Pending {
    // Closing and reserving bytes must be ordered even when different threads do them.
    state: AtomicUsize,
    closed: Notify,
    overflow: CancellationToken,
}

impl Pending {
    fn close(&self, reason: usize) {
        let _ = self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
            (state & (CLOSED | FULL) == 0).then_some(state | reason)
        });
        self.closed.notify_one();
    }

    fn release(&self, bytes: usize) {
        self.state.fetch_sub(bytes, Ordering::AcqRel);
    }
}

/// What the program sends to a connection without a request. Clones share one queue.
#[derive(Clone)]
pub struct Outbox {
    sender: UnboundedSender<Delivery>,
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
    /// Whether both handles send to the same connection.
    pub fn same_connection(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pending, &other.pending)
    }

    /// True once this connection has stopped accepting new packets.
    pub fn is_closed(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & (CLOSED | FULL) != 0
    }

    /// Queues a packet without waiting and closes the connection immediately if the limit is exceeded.
    pub fn push(&self, packet: Packet) -> Result<(), PushRefused> {
        let bytes = packet.as_bytes().len();
        self.reserve(bytes)?;
        self.publish(Delivery::Single(packet), bytes)
    }

    /// Admits the whole group in order or queues none of it.
    pub fn push_all(&self, packets: Vec<Packet>) -> Result<(), PushRefused> {
        if packets.is_empty() {
            return Ok(());
        }
        let bytes = packets
            .iter()
            .fold(0usize, |bytes, packet| bytes.saturating_add(packet.as_bytes().len()));
        self.reserve(bytes)?;
        self.publish(Delivery::Batch(packets), bytes)
    }

    /// Reserves bytes on each push. Drop the batch before waiting for the connection to drain.
    pub fn batch(&self) -> OutboxBatch<'_> {
        OutboxBatch {
            outbox: self,
            packets: Vec::new(),
            bytes: 0,
        }
    }

    fn publish(&self, delivery: Delivery, bytes: usize) -> Result<(), PushRefused> {
        self.sender.send(delivery).map_err(|_| {
            self.pending.release(bytes);
            PushRefused::Closed
        })
    }

    fn reserve(&self, bytes: usize) -> Result<(), PushRefused> {
        let reserve = |state: usize| {
            if state & (CLOSED | FULL) != 0 {
                return None;
            }
            let total = state.saturating_add(bytes);
            Some(if total > self.limit { state | FULL } else { total })
        };
        let before = self
            .pending
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, reserve);
        match before {
            Ok(queued) if queued.saturating_add(bytes) <= self.limit => Ok(()),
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
        self.pending.close(CLOSED);
    }

    /// Drains prior sends and distinguishes exhausted input capacity from a normal close.
    pub fn close_for_full_inbox(&self) {
        self.pending.close(INBOX_FULL);
    }
}

/// Publishes on drop. Concurrent pushes and replies can precede an unfinished batch.
pub struct OutboxBatch<'a> {
    outbox: &'a Outbox,
    packets: Vec<Packet>,
    bytes: usize,
}

impl OutboxBatch<'_> {
    pub fn push(&mut self, packet: Packet) -> Result<(), PushRefused> {
        let bytes = packet.as_bytes().len();
        self.outbox.reserve(bytes)?;
        self.bytes = self.bytes.saturating_add(bytes);
        self.packets.push(packet);
        Ok(())
    }
}

impl Drop for OutboxBatch<'_> {
    fn drop(&mut self) {
        if !self.packets.is_empty() {
            let delivery = Delivery::Batch(std::mem::take(&mut self.packets));
            let _ = self.outbox.publish(delivery, self.bytes);
        }
    }
}

enum Delivery {
    Single(Packet),
    Batch(Vec<Packet>),
}

fn flatten(deliveries: Vec<Delivery>) -> Vec<Packet> {
    let mut packets = Vec::new();
    for delivery in deliveries {
        match delivery {
            Delivery::Single(packet) => packets.push(packet),
            Delivery::Batch(batch) if packets.is_empty() => packets = batch,
            Delivery::Batch(batch) => packets.extend(batch),
        }
    }
    packets
}

pub(crate) struct OutboxDrain {
    receiver: UnboundedReceiver<Delivery>,
    pending: Arc<Pending>,
    // Dropping the last program handle leaves request handling active.
    _sender: UnboundedSender<Delivery>,
}

pub(crate) enum Ready {
    Packets(Vec<Packet>),
    Closing,
    Ended(CloseReason),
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

    pub(crate) fn has_queued_packets(&self) -> bool {
        !self.receiver.is_empty()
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
        flatten(packets)
    }

    pub(crate) async fn next(&mut self) -> Ready {
        if let Some(reason) = self.end_reason() {
            return Ready::Ended(reason);
        }
        let mut packets = Vec::new();
        tokio::select! {
            biased;
            1.. = self.receiver.recv_many(&mut packets, usize::MAX) => Ready::Packets(flatten(packets)),
            () = self.pending.closed.notified() => Ready::Closing,
        }
    }

    pub(crate) fn close(&self) {
        self.pending.close(CLOSED);
    }

    pub(crate) fn overflowed(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & !BYTES == FULL
    }

    pub(crate) fn closing(&self) -> bool {
        self.pending.state.load(Ordering::Acquire) & CLOSED != 0
    }

    fn end_reason(&self) -> Option<CloseReason> {
        match self.pending.state.load(Ordering::Acquire) {
            CLOSED => Some(CloseReason::Ended),
            INBOX_FULL => Some(CloseReason::InboxFull),
            _ => None,
        }
    }
}

impl Drop for OutboxDrain {
    fn drop(&mut self) {
        self.pending.state.fetch_or(CLOSED, Ordering::AcqRel);
    }
}
