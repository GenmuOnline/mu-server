use runtime::Watchdog;
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn the_watchdog_fires_when_no_turn_is_given_in_its_limit() {
    let (send, recv) = mpsc::channel();
    let start = std::time::Instant::now();
    let _guard = Watchdog::watch(
        move || start,
        Duration::from_millis(50),
        move || {
            let _ = send.send(());
        },
    )
    .expect("start the watchdog");
    assert!(recv.recv_timeout(Duration::from_secs(2)).is_ok());
}

#[test]
fn the_watchdog_stays_quiet_while_turns_are_given() {
    let (send, recv) = mpsc::channel();
    let clock = std::time::Instant::now();
    let guard = Watchdog::watch(
        move || clock + Duration::from_secs(clock.elapsed().as_secs()),
        Duration::from_secs(2),
        move || {
            let _ = send.send(());
        },
    )
    .expect("start the watchdog");
    assert_eq!(
        recv.recv_timeout(Duration::from_millis(2100)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    drop(guard);
    assert_eq!(
        recv.recv_timeout(Duration::from_millis(200)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_turn_that_is_already_overdue_is_reported_without_a_second_timeout() {
    let (send, recv) = mpsc::channel();
    let before = std::time::Instant::now() - Duration::from_secs(61);
    let _guard = Watchdog::watch(
        move || before,
        Duration::from_secs(60),
        move || {
            let _ = send.send(());
        },
    )
    .expect("start the watchdog");
    recv.recv_timeout(Duration::from_secs(2)).unwrap();
}
