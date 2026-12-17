use std::sync::Arc;
use std::time::Duration;

use protocol::profiles::Secret;
use protocol::profiles::webzen_1_02i::game::Login;
use protocol::{Packet, TextEncoding};

use super::failures::Failures;
use super::password::PasswordChecks;
use super::{LoginAttempts, LoginRefusal, LoginRequest};

fn request(password: &str) -> Packet {
    Login {
        account: Secret::new("Alice"),
        password: Secret::new(password),
        tick: 0,
        version: "10209".to_owned(),
        serial: "MULORDSVERSAO102".to_owned(),
    }
    .write(TextEncoding::Windows1252)
    .unwrap()
}

#[test]
fn the_fourth_attempt_is_refused_even_if_the_packet_is_valid() {
    let mut attempts = LoginAttempts::default();
    for _ in 0..3 {
        assert_eq!(attempts.next(3), Ok(()));
    }
    assert_eq!(attempts.next(3), Err(LoginRefusal::TooManyAttempts));
}

#[test]
fn an_undecodable_password_still_yields_the_client_version() {
    let login = LoginRequest::read(&request("é"), TextEncoding::Utf8).unwrap();
    assert_eq!(login.version, "10209");
    assert!(login.password.is_none());
}

#[test]
fn a_clear_login_is_refused_before_looking_up_credentials() {
    let encrypted = request("secret");
    let clear = Packet::short(encrypted.code(), encrypted.body()).unwrap();
    assert!(matches!(
        LoginRequest::read(&clear, TextEncoding::Windows1252),
        Err(LoginRefusal::Unencrypted)
    ));
}

#[tokio::test(start_paused = true)]
async fn failures_follow_an_account_across_addresses_until_the_window_expires() {
    let mut failures = Failures::new(Duration::from_secs(900), 2, 3);
    let old_address = "192.0.2.10".parse().unwrap();
    let new_address = "192.0.2.11".parse().unwrap();
    failures.record("Alice", old_address);
    failures.record("ALICE", new_address);
    assert!(failures.reached("alice", new_address));
    assert!(!failures.reached("bob", new_address));
    tokio::time::advance(Duration::from_secs(900)).await;
    assert!(!failures.reached("alice", new_address));
}

#[tokio::test]
async fn an_address_can_reach_its_limit_across_account_names() {
    let mut failures = Failures::new(Duration::from_secs(900), 5, 2);
    let address = "192.0.2.10".parse().unwrap();
    failures.record("alice", address);
    failures.record("bob", address);
    assert!(failures.reached("charlie", address));
}

#[tokio::test]
async fn aborting_a_login_keeps_its_worker_slot_until_the_check_finishes() {
    let checks = Arc::new(PasswordChecks::new(1));
    let (entered, checking) = tokio::sync::oneshot::channel();
    let (finish, finish_check) = tokio::sync::oneshot::channel();
    let hold_check = move || {
        entered.send(()).unwrap();
        finish_check.blocking_recv().unwrap();
    };
    let held_checks = Arc::clone(&checks);
    let task = tokio::spawn(async move { held_checks.reserve().await.unwrap().run(hold_check).await });
    checking.await.unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let next = async { checks.reserve().await.unwrap().run(|| 1).await };
    tokio::pin!(next);
    let queued = tokio::select! {
        biased;
        _ = &mut next => false,
        () = tokio::task::yield_now() => true,
    };
    finish.send(()).unwrap();
    assert!(queued);
    assert_eq!(next.await.unwrap(), 1);
}
