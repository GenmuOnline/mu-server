use std::cell::RefCell;
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::probe::{Answer, Probe};
use super::{PresenceLimits, stale_world};

#[tokio::test(start_paused = true)]
async fn a_silent_connection_has_two_chances_over_six_seconds() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let start = Instant::now();
    let sent = RefCell::new(Vec::new());
    let answer = probe
        .ask(Duration::from_secs(3), &cancelled, &disconnected, || {
            sent.borrow_mut().push(start.elapsed());
            true
        })
        .await;

    assert_eq!(answer, Answer::Silent);
    assert_eq!(sent.into_inner(), [Duration::ZERO, Duration::from_secs(3)]);
    assert_eq!(start.elapsed(), Duration::from_secs(6));
}

#[tokio::test(start_paused = true)]
async fn only_the_connection_that_was_asked_can_keep_its_session() {
    let probe = Probe::default();
    let other_connection = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let answer = probe.ask(Duration::from_secs(3), &cancelled, &disconnected, || {
        other_connection.reply();
        true
    });
    tokio::pin!(answer);
    assert!(
        std::future::poll_fn(|context| {
            std::task::Poll::Ready(std::future::Future::poll(answer.as_mut(), context).is_pending())
        })
        .await
    );
    probe.reply();
    assert_eq!(answer.await, Answer::Alive);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_login_does_not_take_over() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let answer = probe.ask(Duration::from_secs(3), &cancelled, &disconnected, || {
        cancelled.cancel();
        true
    });
    assert_eq!(answer.await, Answer::Cancelled);
}

#[test]
fn a_world_stops_blocking_logins_when_its_renewal_expires() {
    let stale_after = Duration::from_secs(120);
    assert!(!stale_world(Some(119), stale_after));
    assert!(stale_world(Some(121), stale_after));
    assert!(stale_world(None, stale_after));
}

#[test]
fn safe_zones_have_a_shorter_grace() {
    let limits = PresenceLimits {
        ping_wait: Duration::from_secs(3),
        world_stale_after: Duration::from_secs(120),
        reconnect_grace: Duration::from_secs(60),
        safe_zone_grace: Duration::from_secs(10),
    };
    assert_eq!(limits.grace(true), Duration::from_secs(10));
    assert_eq!(limits.grace(false), Duration::from_secs(60));
}

#[tokio::test(start_paused = true)]
async fn disconnecting_during_the_first_ping_frees_the_account_immediately() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let start = Instant::now();
    let answer = probe.ask(Duration::from_secs(3), &cancelled, &disconnected, || {
        disconnected.cancel();
        true
    });
    assert_eq!(answer.await, Answer::Silent);
    assert_eq!(Instant::now(), start);
}
