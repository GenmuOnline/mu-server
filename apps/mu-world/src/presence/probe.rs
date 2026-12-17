use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(super) struct Probe(Mutex<Option<oneshot::Sender<()>>>);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Alive,
    Silent,
    Cancelled,
}

impl Probe {
    pub(super) fn reply(&self) {
        if let Some(waiting) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = waiting.send(());
        }
    }

    pub(super) async fn ask(
        &self,
        wait: Duration,
        cancelled: &CancellationToken,
        disconnected: &CancellationToken,
        send: impl Fn() -> bool,
    ) -> Answer {
        let (reply, mut heard) = oneshot::channel();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(reply);
        let answer = Self::wait(wait, cancelled, disconnected, send, &mut heard).await;
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        answer
    }

    async fn wait(
        wait: Duration,
        cancelled: &CancellationToken,
        disconnected: &CancellationToken,
        send: impl Fn() -> bool,
        heard: &mut oneshot::Receiver<()>,
    ) -> Answer {
        for _ in 0..2 {
            if cancelled.is_cancelled() {
                return Answer::Cancelled;
            }
            if disconnected.is_cancelled() || !send() {
                break;
            }
            tokio::select! {
                biased;
                () = cancelled.cancelled() => return Answer::Cancelled,
                () = disconnected.cancelled() => break,
                Ok(()) = &mut *heard => return Answer::Alive,
                () = sleep(wait) => {}
            }
        }
        Answer::Silent
    }
}
