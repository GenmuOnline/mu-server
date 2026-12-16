use std::io::Cursor;
use std::num::NonZeroU32;

use argon2::password_hash::PasswordVerifier;
use runtime::Console;
use sqlx::PgPool;
use storage::{Database, PoolLimits};

use super::*;
use crate::command::AccountCommand::{Ban, Create, Password, Show, Unban};

/// The test database of this `#[sqlx::test]`, reached with the credentials of `DATABASE_URL`.
fn store_of(pool: &PgPool) -> Store {
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL names the server of the tests");
    let (server, _) = base.rsplit_once('/').expect("an address with a database");
    let name = pool
        .connect_options()
        .get_database()
        .expect("a database name")
        .to_owned();
    let limits = PoolLimits {
        connections: 2,
        acquire: std::time::Duration::from_secs(5),
    };
    Store::new(Database::connect_lazy(&format!("{server}/{name}"), limits).expect("a valid address"))
}

/// What the operator types after the command, one secret a line.
fn typing(secrets: &str) -> Lines {
    Console::reader(Cursor::new(secrets.to_owned().into_bytes())).start()
}

async fn answer(store: &Store, command: AccountCommand, secrets: &str) -> String {
    run(Some(store), command, &mut typing(secrets)).await
}

fn create(account: &str) -> AccountCommand {
    Create {
        account: account.to_owned(),
    }
}

fn named(account: &str, command: fn(String) -> AccountCommand) -> AccountCommand {
    command(account.to_owned())
}

fn show(account: &str) -> AccountCommand {
    named(account, |account| Show { account })
}

#[sqlx::test]
async fn a_created_account_has_an_argon2id_hash(pool: PgPool) {
    let store = store_of(&pool);

    let said = answer(&store, create("Test"), "pass123\n1234567\n").await;

    let row = sqlx::query!("SELECT password_hash, personal_code_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    let code_hash = row.personal_code_hash.unwrap();
    assert_eq!(said, "account `Test` created");
    assert!(row.password_hash.starts_with("$argon2id$"), "{}", row.password_hash);
    assert!(code_hash.starts_with("$argon2id$"), "{code_hash}");
    assert!(
        Argon2::default()
            .verify_password(b"pass123", row.password_hash.as_str())
            .is_ok(),
        "the hash does not open with the password"
    );
}

#[sqlx::test]
async fn refuses_a_name_the_packet_cannot_carry(pool: PgPool) {
    let store = store_of(&pool);
    store.ready().await.unwrap();

    for name in ["Elevenchars", "a b", "Zoë", "x;y"] {
        let said = answer(&store, create(name), "pass123\n1234567\n").await;
        assert!(said.starts_with("an account name has 1 to 10"), "{name}: {said}");
    }

    let rows = sqlx::query_scalar!("SELECT count(*) FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, Some(0));
}

#[sqlx::test]
async fn refuses_a_password_longer_than_ten_bytes(pool: PgPool) {
    let store = store_of(&pool);
    store.ready().await.unwrap();

    let said = answer(&store, create("Test"), "12345678901\n1234567\n").await;

    assert!(said.starts_with("the password has 1 to 10 characters"), "{said}");
    let rows = sqlx::query_scalar!("SELECT count(*) FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, Some(0));
}

#[sqlx::test]
async fn refuses_a_password_with_a_space_or_a_control_character(pool: PgPool) {
    let store = store_of(&pool);

    for password in ["two words", "tab\there"] {
        let said = answer(&store, create("Test"), &format!("{password}\n1234567\n")).await;
        assert!(
            said.starts_with("the password has 1 to 10 characters"),
            "{password}: {said}"
        );
    }
}

#[sqlx::test]
async fn refuses_a_personal_code_that_is_not_seven_digits(pool: PgPool) {
    let store = store_of(&pool);
    store.ready().await.unwrap();

    for code in ["123456", "12345678", "12345a7", "código"] {
        let said = answer(&store, create("Test"), &format!("pass123\n{code}\n")).await;
        assert!(
            said.starts_with("the personal code is exactly 7 digits"),
            "{code}: {said}"
        );
    }

    let rows = sqlx::query_scalar!("SELECT count(*) FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, Some(0));
}

#[sqlx::test]
async fn says_the_secret_was_not_typed_when_the_console_closes(pool: PgPool) {
    let store = store_of(&pool);

    let said = answer(&store, create("Test"), "").await;

    assert_eq!(said, "the password was not typed");
}

#[sqlx::test]
async fn says_the_name_is_taken(pool: PgPool) {
    let store = store_of(&pool);
    answer(&store, create("Test"), "pass123\n1234567\n").await;

    let said = answer(&store, create("tEST"), "other\n7654321\n").await;

    assert_eq!(said, "the account `tEST` already exists");
}

#[sqlx::test]
async fn a_new_password_replaces_the_old_one(pool: PgPool) {
    let store = store_of(&pool);
    answer(&store, create("Test"), "pass123\n1234567\n").await;

    let said = answer(&store, named("test", |account| Password { account }), "newpass\n").await;

    let hash = sqlx::query_scalar!("SELECT password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(said, "password of `Test` changed");
    assert!(Argon2::default().verify_password(b"newpass", hash.as_str()).is_ok());
    assert!(Argon2::default().verify_password(b"pass123", hash.as_str()).is_err());
}

#[sqlx::test]
async fn a_banned_account_shows_until_when(pool: PgPool) {
    let store = store_of(&pool);
    answer(&store, create("Test"), "pass123\n1234567\n").await;
    let ban = Ban {
        account: "Test".to_owned(),
        days: NonZeroU32::new(3),
    };

    answer(&store, ban, "").await;
    sqlx::query!("UPDATE accounts SET banned_until = '2999-01-02 03:04:59+00'")
        .execute(&pool)
        .await
        .unwrap();
    let shown = answer(&store, show("Test"), "").await;

    assert!(shown.ends_with(", banned until 2999-01-02 03:04 UTC"), "{shown}");
}

#[sqlx::test]
async fn a_ban_without_days_lasts_until_it_is_lifted_and_unban_lifts_it(pool: PgPool) {
    let store = store_of(&pool);
    answer(&store, create("Test"), "pass123\n1234567\n").await;

    let banned = answer(
        &store,
        Ban {
            account: "Test".to_owned(),
            days: None,
        },
        "",
    )
    .await;
    let lifted = answer(&store, named("Test", |account| Unban { account }), "").await;

    assert_eq!(banned, "`Test`: banned until it is lifted");
    assert_eq!(lifted, "`Test` is not banned");
    assert!(answer(&store, show("Test"), "").await.ends_with(", not banned"));
}

#[sqlx::test]
async fn an_account_that_does_not_exist_is_named(pool: PgPool) {
    let store = store_of(&pool);

    assert_eq!(answer(&store, show("Nobody"), "").await, "there is no account `Nobody`");
}

#[tokio::test]
async fn says_so_when_there_is_no_database() {
    let said = run(None, show("Test"), &mut typing("")).await;

    assert!(said.starts_with("there is no database"), "{said}");
}
