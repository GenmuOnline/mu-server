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
}

impl CloseReason {
    pub const ALL: [CloseReason; 10] = [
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
        }
    }
}

#[derive(Default)]
struct Counters {
    open: AtomicUsize,
    closed: [AtomicU64; CloseReason::ALL.len()],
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
        self.counters.closed[reason as usize].load(Ordering::Relaxed)
    }

    pub(crate) fn record_close(&self, reason: CloseReason) {
        self.counters.closed[reason as usize].fetch_add(1, Ordering::Relaxed);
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
    use super::CloseReason;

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
        }
    }

    #[test]
    fn every_reason_has_its_own_counter_and_its_own_line_in_the_status() {
        for (listed, reason) in CloseReason::ALL.into_iter().enumerate() {
            assert_eq!(place(reason), listed, "{} is out of place in ALL", reason.name());
            assert_eq!(
                reason as usize,
                listed,
                "{} counts in another reason's place",
                reason.name()
            );
        }
    }
}
