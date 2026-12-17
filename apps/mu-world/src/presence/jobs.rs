use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use storage::StorageError;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::warn;

#[derive(Default)]
pub(super) struct Jobs {
    gate: Mutex<()>,
    tracker: TaskTracker,
    pub(super) shutdown: CancellationToken,
}

impl Jobs {
    pub(super) fn spawn<F>(&self, work: F) -> Option<JoinHandle<F::Output>>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let _gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        if self.tracker.is_closed() {
            return None;
        }
        Some(self.tracker.spawn(work))
    }

    pub(super) async fn drain(&self) {
        {
            let _gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
            self.tracker.close();
        }
        self.shutdown.cancel();
        self.tracker.wait().await;
    }
}

pub(super) async fn database_deadline<T>(
    wait: Duration,
    operation: &'static str,
    query: impl Future<Output = Result<T, StorageError>>,
) -> Result<T, StorageError> {
    timeout(wait, query)
        .await
        .map_err(|_| StorageError::Unavailable(format!("{operation}: timed out")))?
}

pub(super) async fn retry_close<F>(interval: Duration, shutdown: &CancellationToken, mut close: impl FnMut() -> F)
where
    F: Future<Output = Result<(), StorageError>>,
{
    while timeout(interval, shutdown.cancelled()).await.is_err() {
        match close().await {
            Ok(()) => break,
            Err(error) => warn!(%error, "cannot retry closing account session"),
        }
    }
}
