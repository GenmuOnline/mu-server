use std::sync::Arc;
use std::time::Duration;

use protocol::profiles::Secret;
use protocol::profiles::custom_1_02_09::game::Login;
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
fn only_printable_ascii_passwords_without_spaces_are_credentials() {
    for password in ["é", "two words", "", "abc\t"] {
        let login = LoginRequest::read(&request(password), TextEncoding::Windows1252).unwrap();
        assert!(login.password.is_none());
    }
}

#[test]
fn only_ascii_letters_and_digits_form_an_account_name() {
    let mut body = request("secret").body().to_vec();
    for first_byte in [b'_', 0xe9] {
        body[1] = first_byte ^ 0xfc;
        let packet = Packet::encrypted_short(0xf1, &body).unwrap();
        let login = LoginRequest::read(&packet, TextEncoding::Windows1252).unwrap();
        assert!(login.account_name().is_none());
        assert_eq!(login.version, "10209");
    }
}

#[tokio::test]
async fn concurrent_attempts_wait_when_an_account_or_address_has_one_failure_left() {
    let failures = Failures::new(Duration::from_secs(900), 1, 1);
    let address = "192.0.2.10".parse().unwrap();
    let other_address = "192.0.2.11".parse().unwrap();
    let first = failures.reserve("alice", address).await.unwrap();
    let by_account = failures.reserve("ALICE", other_address);
    let by_address = failures.reserve("bob", address);
    tokio::pin!(by_account, by_address);
    assert!(tokio::time::timeout(Duration::ZERO, &mut by_account).await.is_err());
    assert!(tokio::time::timeout(Duration::ZERO, &mut by_address).await.is_err());
    first.fail();
    assert!(matches!(by_account.await, Err(LoginRefusal::TooManyAttempts)));
    assert!(matches!(by_address.await, Err(LoginRefusal::TooManyAttempts)));
}

#[tokio::test]
async fn cancelling_before_verifying_does_not_count_as_a_failure() {
    let failures = Failures::new(Duration::from_secs(900), 1, 1);
    let address = "192.0.2.10".parse().unwrap();
    let pending = failures.reserve("alice", address).await.unwrap();
    drop(pending);
    assert!(failures.reserve("alice", address).await.is_ok());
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
    let failures = Failures::new(Duration::from_secs(900), 2, 3);
    let old_address = "192.0.2.10".parse().unwrap();
    let new_address = "192.0.2.11".parse().unwrap();
    failures.reserve("Alice", old_address).await.unwrap().fail();
    failures.reserve("ALICE", new_address).await.unwrap().fail();
    assert!(failures.reserve("alice", new_address).await.is_err());
    assert!(failures.reserve("bob", new_address).await.is_ok());
    tokio::time::advance(Duration::from_secs(900)).await;
    assert!(failures.reserve("alice", new_address).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn expiring_an_old_failure_preserves_newer_ones() {
    let failures = Failures::new(Duration::from_secs(900), 2, 3);
    let address = "192.0.2.10".parse().unwrap();
    failures.reserve("Alice", address).await.unwrap().fail();
    tokio::time::advance(Duration::from_secs(600)).await;
    failures.reserve("Alice", address).await.unwrap().fail();
    tokio::time::advance(Duration::from_secs(301)).await;
    failures.reserve("Alice", address).await.unwrap().fail();
    assert!(matches!(
        failures.reserve("Alice", address).await,
        Err(LoginRefusal::TooManyAttempts)
    ));
}

#[tokio::test]
async fn an_address_can_reach_its_limit_across_account_names() {
    let failures = Failures::new(Duration::from_secs(900), 5, 2);
    let address = "192.0.2.10".parse().unwrap();
    failures.reserve("alice", address).await.unwrap().fail();
    failures.reserve("bob", address).await.unwrap().fail();
    assert!(failures.reserve("charlie", address).await.is_err());
}

#[tokio::test]
async fn aborting_a_login_keeps_its_worker_slot_until_the_check_finishes() {
    let checks = Arc::new(PasswordChecks::new(1));
    let failures = Failures::new(Duration::from_secs(900), 1, 1);
    let address = "192.0.2.10".parse().unwrap();
    let attempt = failures.reserve("alice", address).await.unwrap();
    let (entered, checking) = tokio::sync::oneshot::channel();
    let (finish, finish_check) = tokio::sync::oneshot::channel();
    let hold_check = move || {
        entered.send(()).unwrap();
        finish_check.blocking_recv().unwrap();
        attempt.fail();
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
    assert!(matches!(
        failures.reserve("alice", address).await,
        Err(LoginRefusal::TooManyAttempts)
    ));
}
