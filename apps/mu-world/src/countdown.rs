//! The time left before a requested shutdown.

use std::time::Duration;

use tokio::time::{Instant, sleep_until};

#[derive(Debug)]
pub struct Countdown {
    longest: Duration,
    deadline: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a shutdown waits {} s at most", longest.as_secs())]
pub struct TooLong {
    pub longest: Duration,
}

impl Countdown {
    pub fn new(longest: Duration) -> Self {
        Self {
            longest,
            deadline: None,
        }
    }

    /// A new request replaces the one that was running; a refused one leaves it as it was.
    pub fn start(&mut self, after: Duration) -> Result<(), TooLong> {
        let too_long = TooLong { longest: self.longest };
        if after > self.longest {
            return Err(too_long);
        }
        self.deadline = Some(Instant::now().checked_add(after).ok_or(too_long)?);
        Ok(())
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

    const LONGEST: Duration = Duration::from_secs(3600);

    #[tokio::test(start_paused = true)]
    async fn finishes_when_the_time_is_up() {
        let mut countdown = Countdown::new(LONGEST);
        countdown.start(Duration::from_secs(30)).expect("within the longest");

        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(countdown.remaining(), Some(Duration::from_secs(20)));
        tokio::time::advance(Duration::from_secs(20)).await;

        countdown.finished().await;
        assert_eq!(countdown.remaining(), Some(Duration::ZERO));
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_request_replaces_the_old_one() {
        let mut countdown = Countdown::new(LONGEST);
        countdown.start(Duration::from_secs(30)).expect("within the longest");
        countdown.start(Duration::from_secs(5)).expect("within the longest");

        assert_eq!(countdown.remaining(), Some(Duration::from_secs(5)));
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_request_it_never_finishes() {
        let countdown = Countdown::new(LONGEST);

        let waited = tokio::time::timeout(Duration::from_secs(3600), countdown.finished()).await;

        assert!(waited.is_err());
        assert_eq!(countdown.remaining(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_wait_longer_than_the_longest_and_keeps_the_running_one() {
        let mut countdown = Countdown::new(LONGEST);
        countdown.start(Duration::from_secs(30)).expect("within the longest");

        let refused = countdown.start(LONGEST + Duration::from_secs(1));

        assert_eq!(refused, Err(TooLong { longest: LONGEST }));
        assert_eq!(countdown.remaining(), Some(Duration::from_secs(30)));
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_wait_the_clock_cannot_count_to() {
        let mut countdown = Countdown::new(Duration::MAX);

        let refused = countdown.start(Duration::from_secs(u64::MAX));

        assert_eq!(refused, Err(TooLong { longest: Duration::MAX }));
        assert_eq!(countdown.remaining(), None);
    }
}
