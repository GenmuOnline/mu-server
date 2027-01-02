use std::future::{Future, poll_fn};
use std::io;
use std::ops::ControlFlow;
use std::task::Poll;
use std::time::Duration;

use tokio::time::{self, Instant};

pub(super) const CADENCE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
pub(super) struct Schedule {
    pub(super) first: Instant,
    pub(super) end: Instant,
}

impl Schedule {
    pub(super) async fn dispatch(self, due: Instant, attack: impl Future<Output = Attempt>) -> Option<Attempt> {
        if !self.contains(due) || Instant::now() >= self.end {
            return None;
        }
        Some(attack.await)
    }

    fn contains(self, due: Instant) -> bool {
        (self.first..self.end).contains(&due)
    }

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
    pub(super) sent_after_window: usize,
}

impl AttackCounts {
    pub(super) fn accounted(&self) -> usize {
        self.missed_dispatch
            + self.no_target
            + self.send_failed
            + self.send_expired
            + self.after_disconnect
            + self.sent
            + self.sent_after_window
    }

    pub(super) fn record(&mut self, schedule: Schedule, due: Instant, attempt: Attempt) {
        assert!(schedule.contains(due), "an attack slot must belong to the window");
        self.missed_dispatch += schedule
            .slots_before(due)
            .checked_sub(self.accounted())
            .expect("attack slots are recorded in order");
        match attempt {
            Attempt::Late => self.missed_dispatch += 1,
            Attempt::NoTarget => self.no_target += 1,
            Attempt::Sent => self.sent += 1,
            Attempt::SentAfterWindow => self.sent_after_window += 1,
            Attempt::SendFailed(_) => self.send_failed += 1,
            Attempt::WriteExpired(_) | Attempt::SendExpired => self.send_expired += 1,
        }
    }

    pub(super) fn finish(&mut self, schedule: Schedule, at: Instant) {
        // An attempted slot can already be counted when the write fails exactly at its deadline.
        self.missed_dispatch += schedule.slots_before(at).saturating_sub(self.accounted());
        self.after_disconnect = schedule
            .slots_before(schedule.end)
            .checked_sub(self.accounted())
            .expect("accounted attack slots fit the schedule");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attempt {
    Late,
    NoTarget,
    Sent,
    SentAfterWindow,
    SendFailed(Instant),
    WriteExpired(Instant),
    SendExpired,
}

impl Attempt {
    pub(super) fn end_dispatch(self, end: Instant, accounted_at: Instant) -> ControlFlow<Option<Instant>> {
        match self {
            Self::SendFailed(at) | Self::WriteExpired(at) => ControlFlow::Break(Some(at)),
            Self::SendExpired => ControlFlow::Break(None),
            _ if accounted_at >= end => ControlFlow::Break(None),
            _ => ControlFlow::Continue(()),
        }
    }
}

pub(super) async fn send_by(deadline: Instant, send: impl Future<Output = io::Result<()>>) -> Attempt {
    let mut send = std::pin::pin!(send);
    let guarded = poll_fn(|cx| {
        // Tokio's timeout may poll the inner future before checking the timer.
        if Instant::now() >= deadline {
            return Poll::Ready(Attempt::SendExpired);
        }
        send.as_mut()
            .poll(cx)
            .map(|result| send_result(result, Instant::now(), deadline))
    });
    time::timeout_at(deadline, guarded)
        .await
        .unwrap_or(Attempt::SendExpired)
}

fn send_result(result: io::Result<()>, at: Instant, deadline: Instant) -> Attempt {
    match result {
        Ok(()) if at < deadline => Attempt::Sent,
        Ok(()) => Attempt::SentAfterWindow,
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Attempt::WriteExpired(at),
        Err(_) => Attempt::SendFailed(at),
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
async fn a_write_failure_accounted_after_the_window_keeps_its_observed_disconnect() {
    let first = Instant::now();
    let end = first + 4 * CADENCE;
    let schedule = Schedule { first, end };
    let mut counts = AttackCounts::default();
    counts.record(schedule, first, Attempt::Sent);
    let due = first + CADENCE;
    let failed_at = due + Duration::from_millis(250);
    time::sleep_until(due).await;
    let failed = send_by(end, async {
        time::sleep_until(failed_at).await;
        Err(io::ErrorKind::BrokenPipe.into())
    })
    .await;

    time::sleep_until(end).await;
    counts.record(schedule, due, failed);
    let ControlFlow::Break(Some(disconnected_at)) = failed.end_dispatch(end, Instant::now()) else {
        panic!("the failure observed during the window must close the reader");
    };
    assert_eq!(disconnected_at, failed_at);
    counts.finish(schedule, disconnected_at);
    assert_eq!(
        counts,
        AttackCounts {
            sent: 1,
            send_failed: 1,
            after_disconnect: 2,
            ..AttackCounts::default()
        }
    );
    assert_eq!(counts.accounted(), 4);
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
    assert_eq!(expired.end_dispatch(end, Instant::now()), ControlFlow::Break(None));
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

#[cfg(test)]
mod edges {
    use std::cell::Cell;
    use std::task::{Context, Waker};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_tick_at_the_end_does_not_dispatch() {
        let first = Instant::now();
        let schedule = Schedule {
            first,
            end: first + 2 * CADENCE,
        };
        let dispatched = Cell::new(false);
        let attempt = schedule
            .dispatch(schedule.end, async {
                dispatched.set(true);
                Attempt::NoTarget
            })
            .await;
        assert_eq!(attempt, None);
        assert!(!dispatched.get());
    }

    #[tokio::test(start_paused = true)]
    async fn an_earlier_tick_cannot_dispatch_once_the_window_ends() {
        let first = Instant::now();
        let schedule = Schedule {
            first,
            end: first + CADENCE,
        };
        time::advance(CADENCE).await;
        let dispatched = Cell::new(false);
        let attempt = schedule
            .dispatch(first, async {
                dispatched.set(true);
                Attempt::NoTarget
            })
            .await;
        assert_eq!(attempt, None);
        assert!(!dispatched.get());
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_ready_at_expiry_is_not_polled_again() {
        let end = Instant::now() + CADENCE;
        let polls = Cell::new(0);
        let mut attempt = std::pin::pin!(send_by(
            end,
            poll_fn(|_| {
                polls.set(polls.get() + 1);
                if Instant::now() >= end {
                    Poll::Ready(Ok(()))
                } else {
                    Poll::Pending
                }
            })
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(attempt.as_mut().poll(&mut cx).is_pending());
        time::advance(CADENCE).await;

        assert_eq!(attempt.await, Attempt::SendExpired);
        assert_eq!(polls.get(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_pending_write_is_not_polled_again_at_expiry() {
        let end = Instant::now() + CADENCE;
        let polls = Cell::new(0);
        let mut attempt = std::pin::pin!(send_by(
            end,
            poll_fn(|_| {
                polls.set(polls.get() + 1);
                Poll::Pending
            })
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(attempt.as_mut().poll(&mut cx).is_pending());
        time::advance(CADENCE).await;

        assert_eq!(attempt.await, Attempt::SendExpired);
        assert_eq!(polls.get(), 1);
    }

    #[test]
    fn an_observed_success_at_the_end_survives_outside_in_window_sends() {
        let first = Instant::now();
        let end = first + 3 * CADENCE;
        let schedule = Schedule { first, end };
        let mut counts = AttackCounts::default();
        counts.record(schedule, first, send_result(Ok(()), end, end));
        counts.finish(schedule, end);
        assert_eq!(
            counts,
            AttackCounts {
                missed_dispatch: 2,
                sent_after_window: 1,
                ..AttackCounts::default()
            }
        );
        assert_eq!(counts.accounted(), 3);
    }
}

#[tokio::test(start_paused = true)]
async fn a_write_expiry_between_ticks_leaves_later_slots_without_a_reader() {
    let first = Instant::now();
    let end = first + 4 * CADENCE;
    let schedule = Schedule { first, end };
    let mut counts = AttackCounts::default();
    counts.record(schedule, first, Attempt::Sent);

    time::advance(CADENCE).await;
    let due = Instant::now();
    let attempt = send_by(end, async {
        time::sleep(Duration::from_millis(250)).await;
        Err(io::ErrorKind::TimedOut.into())
    })
    .await;
    counts.record(schedule, due, attempt);
    let ControlFlow::Break(Some(disconnected_at)) = attempt.end_dispatch(end, Instant::now()) else {
        panic!("the write budget expired before the window ended");
    };
    counts.finish(schedule, disconnected_at);

    assert_eq!(
        counts,
        AttackCounts {
            sent: 1,
            send_expired: 1,
            after_disconnect: 2,
            ..AttackCounts::default()
        }
    );
    assert_eq!(counts.accounted(), 4);
}
