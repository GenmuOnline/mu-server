use std::sync::atomic::{AtomicU64, Ordering};

use runtime::CloseReason;
use tracing::info;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Cut {
    Transport {
        reason: CloseReason,
        last_message: Option<u8>,
    },
    Explicit {
        last_message: Option<u8>,
    },
    Replaced {
        last_message: Option<u8>,
    },
}

impl Cut {
    pub(crate) fn log(self, player_index: u16) {
        let (closed_by, reason, last_message) = match self {
            Self::Transport { reason, last_message } => {
                let source = if reason == CloseReason::PeerLeft {
                    "client"
                } else {
                    "server"
                };
                (source, reason.name(), last_message)
            }
            Self::Explicit { last_message } => ("client", "explicit exit", last_message),
            Self::Replaced { last_message } => ("server", "replaced", last_message),
        };
        info!(player_index, closed_by, reason, ?last_message, "connection cut");
    }

    pub(super) fn retains_player(self) -> bool {
        match self {
            Self::Transport { reason, .. } => reason != CloseReason::Shutdown,
            Self::Explicit { .. } | Self::Replaced { .. } => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CutCounts {
    pub(crate) left: u64,
    pub(crate) reconnected: u64,
    pub(crate) expired: u64,
    pub(crate) replaced: u64,
}

#[derive(Default)]
pub(super) struct Cuts {
    pub(super) left: AtomicU64,
    pub(super) reconnected: AtomicU64,
    pub(super) expired: AtomicU64,
    pub(super) replaced: AtomicU64,
}

impl Cuts {
    pub(super) fn counts(&self) -> CutCounts {
        CutCounts {
            left: self.left.load(Ordering::Relaxed),
            reconnected: self.reconnected.load(Ordering::Relaxed),
            expired: self.expired.load(Ordering::Relaxed),
            replaced: self.replaced.load(Ordering::Relaxed),
        }
    }
}
