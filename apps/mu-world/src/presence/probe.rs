use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{oneshot, watch};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(super) struct Probe {
    reply: Mutex<Option<oneshot::Sender<()>>>,
    busy: watch::Sender<bool>,
}

pub(super) struct ActiveRequest<'a>(&'a watch::Sender<bool>);

impl Drop for ActiveRequest<'_> {
    fn drop(&mut self) {
        self.0.send_replace(false);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Alive,
    Silent,
    Cancelled,
}

impl Probe {
    #[cfg(all(test, feature = "obfuscation"))]
    pub(super) fn is_busy(&self) -> bool {
        *self.busy.borrow()
    }

    pub(super) fn handling_request(&self) -> ActiveRequest<'_> {
        self.busy.send_replace(true);
        ActiveRequest(&self.busy)
    }

    pub(super) fn reply(&self) {
        if let Some(waiting) = self.reply.lock().unwrap_or_else(PoisonError::into_inner).take() {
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
        *self.reply.lock().unwrap_or_else(PoisonError::into_inner) = Some(reply);
        let answer = Self::wait(wait, cancelled, disconnected, send, (&mut heard, self.busy.subscribe())).await;
        self.reply.lock().unwrap_or_else(PoisonError::into_inner).take();
        answer
    }

    async fn wait(
        wait: Duration,
        cancelled: &CancellationToken,
        disconnected: &CancellationToken,
        send: impl Fn() -> bool,
        (heard, mut busy): (&mut oneshot::Receiver<()>, watch::Receiver<bool>),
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
                () = reply_window(wait, &mut busy) => {}
            }
        }
        Answer::Silent
    }
}

async fn reply_window(wait: Duration, busy: &mut watch::Receiver<bool>) {
    sleep(wait).await;
    if *busy.borrow() {
        // The same connection task dispatches the buffered reply after the request ends.
        let _ = busy.wait_for(|busy| !busy).await;
        sleep(wait).await;
    }
}
