//! The time left before a requested shutdown.

use std::time::Duration;

use tokio::time::{Instant, sleep_until};

#[derive(Debug)]
pub struct Countdown {
    longest: Duration,
    deadline: Option<Instant>,
    last_notice: u64,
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
            last_notice: 0,
        }
    }

    /// A new request replaces the one that was running; a refused one leaves it as it was.
    pub fn start(&mut self, after: Duration) -> Result<(), TooLong> {
        let too_long = TooLong { longest: self.longest };
        if after > self.longest {
            return Err(too_long);
        }
        self.deadline = Some(Instant::now().checked_add(after).ok_or(too_long)?);
        self.last_notice = after.as_secs();
        Ok(())
    }

    pub fn remaining(&self) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
    }

    /// Skip missed seconds when a delayed turn wakes up close to the deadline.
    pub async fn next_notice(&mut self, final_seconds: u64) -> Option<u64> {
        let deadline = match self.deadline {
            Some(deadline) => deadline,
            None => return std::future::pending().await,
        };
        let next = self.last_notice.saturating_sub(1).min(final_seconds);
        if next == 0 {
            self.finished().await;
            return None;
        }
        sleep_until(deadline - Duration::from_secs(next)).await;
        let left = deadline.saturating_duration_since(Instant::now());
        self.last_notice = left.as_secs() + u64::from(left.subsec_nanos() != 0);
        (self.last_notice != 0).then_some(self.last_notice)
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
    async fn the_final_notices_are_spaced_one_second_apart_and_follow_a_replacement() {
        let mut countdown = Countdown::new(LONGEST);
        countdown.start(Duration::from_secs(45)).unwrap();
        let start = Instant::now();
        assert_eq!(countdown.next_notice(10).await, Some(10));
        assert_eq!(start.elapsed(), Duration::from_secs(35));
        assert_eq!(countdown.next_notice(10).await, Some(9));
        countdown.start(Duration::from_secs(2)).unwrap();
        assert_eq!(countdown.next_notice(10).await, Some(1));
        assert_eq!(countdown.next_notice(10).await, None);
        assert_eq!(start.elapsed(), Duration::from_secs(38));
    }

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
