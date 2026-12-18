use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use game::PlayerId;
use tokio::time::Instant;

pub(super) fn first_save(start: Instant, interval: Duration, player: PlayerId) -> Instant {
    first_deadline(start, interval, random_draw(player))
}

fn random_draw(player: PlayerId) -> u64 {
    // Fresh random keys give each entry a new draw, even for a reused player ID.
    RandomState::new().hash_one(player)
}

fn first_deadline(start: Instant, interval: Duration, draw: u64) -> Instant {
    let width = u64::try_from(interval.as_millis()).unwrap_or(u64::MAX);
    let offset = Duration::from_millis(draw % width.saturating_add(1));
    let delay = (interval / 2).saturating_add(offset);
    start.checked_add(delay).unwrap_or(start)
}

pub(super) fn next_save(due: Instant, interval: Duration, now: Instant) -> Instant {
    // Keep each player's phase even when the previous write missed a deadline.
    let elapsed = now.saturating_duration_since(due);
    let remainder = elapsed.as_nanos().checked_rem(interval.as_nanos()).unwrap_or_default();
    let wait = interval.saturating_sub(Duration::from_nanos_u128(remainder));
    now.max(due).checked_add(wait).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn the_first_save_can_fall_at_either_end_of_the_initial_window() {
        let start = Instant::now();
        for (draw, first_seconds, second_seconds) in [(0, 30, 90), (60_000, 90, 150)] {
            let first = first_deadline(start, MINUTE, draw);
            assert_eq!(first, start + Duration::from_secs(first_seconds));
            assert_eq!(
                next_save(first, MINUTE, first),
                start + Duration::from_secs(second_seconds)
            );
        }
    }

    #[test]
    fn an_odd_interval_keeps_both_half_seconds() {
        let start = Instant::now();
        let period = Duration::from_secs(7);
        assert_eq!(first_deadline(start, period, 0), start + Duration::from_millis(3500));
        assert_eq!(
            first_deadline(start, period, 7000),
            start + Duration::from_millis(10500)
        );
    }

    #[test]
    fn the_longest_configured_interval_can_reach_its_latest_first_deadline() {
        let start = Instant::now();
        let seconds = u64::from(u32::MAX);
        let interval = Duration::from_secs(seconds);
        let latest = first_deadline(start, interval, seconds * 1000);
        assert_eq!(latest - start, Duration::from_millis(seconds * 1500));
        assert_eq!(next_save(latest, interval, latest) - latest, interval);
    }

    #[test]
    fn a_delayed_save_keeps_the_original_schedule_and_skips_missed_writes() {
        let due = Instant::now();
        for (late, seconds) in [(340, 60), (59_999, 60), (60_000, 120), (185_123, 240)] {
            let now = due + Duration::from_millis(late);
            assert_eq!(next_save(due, MINUTE, now), due + Duration::from_secs(seconds));
        }
    }
}
