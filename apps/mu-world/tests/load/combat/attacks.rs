use std::future::Future;
use std::io;
use std::time::Duration;

use tokio::time::{self, Instant};

pub(super) const CADENCE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
pub(super) struct Schedule {
    pub(super) first: Instant,
    pub(super) end: Instant,
}

impl Schedule {
    fn slots_before(self, at: Instant) -> usize {
        let elapsed = at.min(self.end).saturating_duration_since(self.first);
        usize::try_from(elapsed.as_nanos().div_ceil(CADENCE.as_nanos())).unwrap()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct AttackCounts {
    pub(super) missed_dispatch: usize,
    pub(super) no_target: usize,
    pub(super) send_failed: usize,
    pub(super) send_expired: usize,
    pub(super) after_disconnect: usize,
    pub(super) sent: usize,
}

impl AttackCounts {
    pub(super) fn accounted(&self) -> usize {
        self.missed_dispatch + self.no_target + self.send_failed + self.send_expired + self.after_disconnect + self.sent
    }

    pub(super) fn record(&mut self, schedule: Schedule, due: Instant, attempt: Attempt) {
        self.missed_dispatch += schedule.slots_before(due) - self.accounted();
        match attempt {
            Attempt::Late => self.missed_dispatch += 1,
            Attempt::NoTarget => self.no_target += 1,
            Attempt::Sent => self.sent += 1,
            Attempt::SendFailed => self.send_failed += 1,
            Attempt::SendExpired => self.send_expired += 1,
        }
    }

    pub(super) fn finish(&mut self, schedule: Schedule, at: Instant) {
        // An attempted slot can already be counted when the write fails exactly at its deadline.
        self.missed_dispatch += schedule.slots_before(at).saturating_sub(self.accounted());
        self.after_disconnect = schedule.slots_before(schedule.end) - self.accounted();
    }
}

#[derive(Clone, Copy)]
pub(super) enum Attempt {
    Late,
    NoTarget,
    Sent,
    SendFailed,
    SendExpired,
}

pub(super) async fn send_by(deadline: Instant, send: impl Future<Output = io::Result<()>>) -> Attempt {
    match time::timeout_at(deadline, send).await {
        Ok(Ok(())) if Instant::now() < deadline => Attempt::Sent,
        Ok(Err(error)) if error.kind() != io::ErrorKind::TimedOut => Attempt::SendFailed,
        Ok(_) | Err(_) => Attempt::SendExpired,
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_write_leaves_future_slots_after_disconnect() {
    let first = Instant::now();
    let end = first + 5 * CADENCE;
    let schedule = Schedule { first, end };
    let mut counts = AttackCounts::default();
    counts.record(schedule, first, Attempt::Sent);
    time::advance(2 * CADENCE).await;
    let failed_at = Instant::now();
    let failed = send_by(end, async { Err(io::ErrorKind::BrokenPipe.into()) }).await;
    counts.record(schedule, failed_at, failed);
    counts.finish(schedule, failed_at);
    assert_eq!(
        counts,
        AttackCounts {
            missed_dispatch: 1,
            send_failed: 1,
            after_disconnect: 2,
            sent: 1,
            ..AttackCounts::default()
        }
    );
    assert_eq!(counts.accounted(), 5);
}

#[tokio::test(start_paused = true)]
async fn a_window_deadline_counts_one_expired_send() {
    let first = Instant::now();
    let end = first + 3 * CADENCE;
    let schedule = Schedule { first, end };
    let mut counts = AttackCounts::default();
    counts.record(schedule, first, Attempt::NoTarget);
    time::advance(2 * CADENCE).await;
    let last = Instant::now();
    let expired = send_by(end, std::future::pending()).await;
    counts.record(schedule, last, expired);
    counts.finish(schedule, Instant::now());
    assert_eq!(
        counts,
        AttackCounts {
            missed_dispatch: 1,
            no_target: 1,
            send_expired: 1,
            ..AttackCounts::default()
        }
    );
    assert_eq!(counts.accounted(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_read_close_separates_overdue_slots_from_future_slots() {
    let first = Instant::now();
    let schedule = Schedule {
        first,
        end: first + 4 * CADENCE,
    };
    let mut counts = AttackCounts::default();
    counts.record(schedule, first, Attempt::Sent);
    time::advance(CADENCE + Duration::from_millis(500)).await;
    counts.finish(schedule, Instant::now());
    assert_eq!(
        counts,
        AttackCounts {
            missed_dispatch: 1,
            after_disconnect: 2,
            sent: 1,
            ..AttackCounts::default()
        }
    );
    assert_eq!(counts.accounted(), 4);
}
