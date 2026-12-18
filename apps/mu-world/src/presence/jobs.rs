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
    pub(super) closing: TaskTracker,
    pub(super) shutdown: CancellationToken,
    pub(super) failed: CancellationToken,
}

struct ReportPanic(CancellationToken);

impl Drop for ReportPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.cancel();
        }
    }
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
        let failed = self.failed.clone();
        Some(self.tracker.spawn(async move {
            let _report = ReportPanic(failed);
            work.await
        }))
    }

    // Close the gate immediately so final saves can start while earlier requests drain.
    pub(super) fn drain(&self) -> impl Future<Output = ()> {
        {
            let _gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
            self.tracker.close();
        }
        self.shutdown.cancel();
        self.tracker.wait()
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

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_panicking_database_task_alerts_the_supervisor_even_when_detached() {
        let jobs = Jobs::default();
        drop(jobs.spawn(async { panic!("simulated failure") }));
        tokio::time::timeout(Duration::from_secs(1), jobs.failed.cancelled())
            .await
            .unwrap();
        jobs.drain().await;
    }

    #[tokio::test]
    async fn what_was_asked_of_the_database_is_finished_before_ending() {
        let jobs = Jobs::default();
        let (release, pending) = tokio::sync::oneshot::channel();
        let request = jobs.spawn(pending).unwrap();
        let mut drain = std::pin::pin!(jobs.drain());
        tokio::select! {
            () = &mut drain => panic!("the pending write was abandoned"),
            () = jobs.shutdown.cancelled() => {}
        }
        release.send(42).unwrap();
        drain.await;
        assert_eq!(request.await.unwrap().unwrap(), 42);
        assert!(!jobs.failed.is_cancelled());
    }
}
