//! Only completed simulation turns count as progress, even if the clock keeps ticking.

use std::num::NonZeroU64;
use std::time::Duration;

use runtime::Watchdog;
use serde::Deserialize;
use tokio::sync::oneshot;

use crate::world_thread::WorldHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Supervision {
    pub watchdog_seconds: NonZeroU64,
    pub crash_drain_seconds: NonZeroU64,
}

impl Default for Supervision {
    fn default() -> Self {
        Self {
            watchdog_seconds: NonZeroU64::new(60).unwrap_or(NonZeroU64::MIN),
            crash_drain_seconds: NonZeroU64::new(15).unwrap_or(NonZeroU64::MIN),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("the world thread panicked")]
    WorldPanicked,
    #[error("the world stalled while handling {last_message}")]
    WorldStalled { last_message: &'static str },
    #[error("a database task panicked")]
    DatabaseTaskPanicked,
    #[error("another process took the world number")]
    Replaced,
}

pub async fn watch_world(world: WorldHandle, limit: Duration) -> Failure {
    let mut alive = world.subscribe_player_count();
    let (report, mut stalled) = oneshot::channel();
    let progress = world.clone();
    let _watchdog = Watchdog::watch(
        move || progress.last_turn(),
        limit,
        move || {
            let _ = report.send(world.last_message());
        },
    );
    loop {
        tokio::select! {
            last = &mut stalled => return Failure::WorldStalled { last_message: last.unwrap_or("unknown") },
            progress = alive.changed() => if progress.is_err() {
                return Failure::WorldPanicked;
            }
        }
    }
}
