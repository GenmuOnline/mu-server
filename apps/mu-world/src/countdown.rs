//! The time left before a requested shutdown.

use std::time::Duration;

use tokio::time::{Instant, sleep_until};

#[derive(Debug, Default)]
pub struct Countdown {
    deadline: Option<Instant>,
}

impl Countdown {
    /// A new request replaces the one that was running.
    pub fn start(&mut self, after: Duration) {
        self.deadline = Some(Instant::now() + after);
    }

    pub fn remaining(&self) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
    }

    /// Never returns while no shutdown is waiting.
    pub async fn finished(&self) {
        match self.deadline {
            Some(deadline) => sleep_until(deadline).await,
            None => std::future::pending().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn finishes_when_the_time_is_up() {
        let mut countdown = Countdown::default();
        countdown.start(Duration::from_secs(30));

        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(countdown.remaining(), Some(Duration::from_secs(20)));
        tokio::time::advance(Duration::from_secs(20)).await;

        countdown.finished().await;
        assert_eq!(countdown.remaining(), Some(Duration::ZERO));
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_request_replaces_the_old_one() {
        let mut countdown = Countdown::default();
        countdown.start(Duration::from_secs(30));
        countdown.start(Duration::from_secs(5));

        assert_eq!(countdown.remaining(), Some(Duration::from_secs(5)));
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_request_it_never_finishes() {
        let countdown = Countdown::default();

        let waited = tokio::time::timeout(Duration::from_secs(3600), countdown.finished()).await;

        assert!(waited.is_err());
        assert_eq!(countdown.remaining(), None);
    }
}
