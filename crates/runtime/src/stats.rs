use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    PeerLeft,
    BadPacket,
    TooManyRequests,
    NeverAsked,
    Idle,
    WriteTimeout,
    CannotSend,
    TooManyConnections,
    Refused,
    Shutdown,
    BadCipher,
    OutboxFull,
    InboxFull,
    Ended,
}

impl CloseReason {
    pub const ALL: [CloseReason; 14] = [
        Self::PeerLeft,
        Self::BadPacket,
        Self::TooManyRequests,
        Self::NeverAsked,
        Self::Idle,
        Self::WriteTimeout,
        Self::CannotSend,
        Self::TooManyConnections,
        Self::Refused,
        Self::Shutdown,
        Self::BadCipher,
        Self::OutboxFull,
        Self::InboxFull,
        Self::Ended,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::PeerLeft => "peer left",
            Self::BadPacket => "bad packet",
            Self::TooManyRequests => "too many requests",
            Self::NeverAsked => "never asked",
            Self::Idle => "idle",
            Self::WriteTimeout => "write timeout",
            Self::CannotSend => "cannot send",
            Self::TooManyConnections => "too many connections",
            Self::Refused => "refused",
            Self::Shutdown => "shutdown",
            Self::BadCipher => "bad cipher",
            Self::OutboxFull => "outbox full",
            Self::InboxFull => "inbox full",
            Self::Ended => "ended",
        }
    }
}

#[derive(Default)]
struct ClosedByReason {
    peer_left: AtomicU64,
    bad_packet: AtomicU64,
    too_many_requests: AtomicU64,
    never_asked: AtomicU64,
    idle: AtomicU64,
    write_timeout: AtomicU64,
    cannot_send: AtomicU64,
    too_many_connections: AtomicU64,
    refused: AtomicU64,
    shutdown: AtomicU64,
    bad_cipher: AtomicU64,
    outbox_full: AtomicU64,
    inbox_full: AtomicU64,
    ended: AtomicU64,
}

impl ClosedByReason {
    fn counter(&self, reason: CloseReason) -> &AtomicU64 {
        match reason {
            CloseReason::PeerLeft => &self.peer_left,
            CloseReason::BadPacket => &self.bad_packet,
            CloseReason::TooManyRequests => &self.too_many_requests,
            CloseReason::NeverAsked => &self.never_asked,
            CloseReason::Idle => &self.idle,
            CloseReason::WriteTimeout => &self.write_timeout,
            CloseReason::CannotSend => &self.cannot_send,
            CloseReason::TooManyConnections => &self.too_many_connections,
            CloseReason::Refused => &self.refused,
            CloseReason::Shutdown => &self.shutdown,
            CloseReason::BadCipher => &self.bad_cipher,
            CloseReason::OutboxFull => &self.outbox_full,
            CloseReason::InboxFull => &self.inbox_full,
            CloseReason::Ended => &self.ended,
        }
    }
}

#[derive(Default)]
struct Counters {
    open: AtomicUsize,
    closed: ClosedByReason,
}

/// How many connections there are and how many were closed for each reason. Clones share the counts.
#[derive(Clone, Default)]
pub struct Stats {
    counters: Arc<Counters>,
}

impl Stats {
    pub fn connections(&self) -> usize {
        self.counters.open.load(Ordering::Relaxed)
    }

    pub fn closed(&self, reason: CloseReason) -> u64 {
        self.counters.closed.counter(reason).load(Ordering::Relaxed)
    }

    pub(crate) fn record_close(&self, reason: CloseReason) {
        self.counters.closed.counter(reason).fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn connection_opened(&self) {
        self.counters.open.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn connection_closed(&self) {
        self.counters.open.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{CloseReason, Stats};

    // No wildcard arm: a new reason stops compiling here until it is given a place, in ALL too.
    fn place(reason: CloseReason) -> usize {
        match reason {
            CloseReason::PeerLeft => 0,
            CloseReason::BadPacket => 1,
            CloseReason::TooManyRequests => 2,
            CloseReason::NeverAsked => 3,
            CloseReason::Idle => 4,
            CloseReason::WriteTimeout => 5,
            CloseReason::CannotSend => 6,
            CloseReason::TooManyConnections => 7,
            CloseReason::Refused => 8,
            CloseReason::Shutdown => 9,
            CloseReason::BadCipher => 10,
            CloseReason::OutboxFull => 11,
            CloseReason::InboxFull => 12,
            CloseReason::Ended => 13,
        }
    }

    #[test]
    fn every_reason_has_its_own_counter_and_its_own_line_in_the_status() {
        for (listed, reason) in CloseReason::ALL.into_iter().enumerate() {
            assert_eq!(place(reason), listed, "{} is out of place in ALL", reason.name());
            let stats = Stats::default();
            stats.record_close(reason);
            let counted = CloseReason::ALL.map(|other| stats.closed(other));
            let only_its_own = CloseReason::ALL.map(|other| u64::from(other == reason));
            assert_eq!(
                counted,
                only_its_own,
                "{} counts in another reason's place",
                reason.name()
            );
        }
    }
}
