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
    LauncherVersion,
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
        Self::LauncherVersion,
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
            Self::LauncherVersion => "launcher version",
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
