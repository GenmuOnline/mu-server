use std::time::Duration;

use sqlx::PgPool;

use super::*;
use crate::PoolLimits;

const HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA";

async fn created(database: &Database, name: &str) -> AccountId {
    match database.create_account(name, HASH, HASH).await {
        Ok(NewAccount::Created(id)) => id,
        other => panic!("expected {name} to be created, got {other:?}"),
    }
}

#[sqlx::test]
async fn finds_an_account_whatever_the_case(pool: PgPool) {
    let database = Database { pool };
    let id = created(&database, "Test").await;

    let found = database.find_account_for_login("test").await.unwrap().unwrap();

    assert_eq!(found.id, id);
    assert_eq!(found.password_hash, HASH);
}

#[sqlx::test]
async fn a_second_account_with_the_name_is_refused(pool: PgPool) {
    let database = Database { pool };
    created(&database, "Test").await;

    let again = database.create_account("Test", HASH, HASH).await;
    let another_case = database.create_account("tEST", HASH, HASH).await;

    assert_eq!(again, Ok(NewAccount::NameTaken));
    assert_eq!(another_case, Ok(NewAccount::NameTaken));
}

#[sqlx::test]
async fn the_database_refuses_a_plain_text_password(pool: PgPool) {
    let database = Database { pool };

    let refused = database.create_account("Test", "hunter2", HASH).await;

    let Err(StorageError::Failed(message)) = refused else {
        panic!("expected Failed, got {refused:?}");
    };
    assert!(
        !message.contains("hunter2"),
        "the error repeats the password: {message}"
    );
}

#[sqlx::test]
async fn a_ban_holds_until_its_day_and_not_after(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    let id = created(&database, "Test").await;

    database.ban_account(id, Some(3)).await.unwrap();
    let during = database.find_account_for_login("Test").await.unwrap().unwrap();
    sqlx::query!("UPDATE accounts SET banned_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let after = database.find_account_for_login("Test").await.unwrap().unwrap();

    assert!(during.is_banned);
    assert!(!after.is_banned);
}

#[sqlx::test]
async fn a_ban_without_days_lasts_until_it_is_lifted(pool: PgPool) {
    let database = Database { pool };
    let id = created(&database, "Test").await;

    database.ban_account(id, None).await.unwrap();
    let banned = database.find_account_for_login("Test").await.unwrap().unwrap();
    database.lift_ban(id).await.unwrap();
    let lifted = database.find_account_for_login("Test").await.unwrap().unwrap();

    assert!(banned.is_banned);
    assert!(!lifted.is_banned);
}

#[sqlx::test]
async fn a_changed_password_is_the_one_found(pool: PgPool) {
    let database = Database { pool };
    let id = created(&database, "Test").await;
    let new_hash = "$argon2id$v=19$m=19456,t=2,p=1$b3RoZXI$bmV3";

    database.change_password(id, new_hash).await.unwrap();

    let found = database.find_account_for_login("Test").await.unwrap().unwrap();
    assert_eq!(found.password_hash, new_hash);
}

#[sqlx::test]
async fn no_account_is_not_an_error(pool: PgPool) {
    let database = Database { pool };

    assert_eq!(database.find_account_for_login("nobody").await, Ok(None));
}

#[sqlx::test]
async fn migrating_again_changes_nothing(pool: PgPool) {
    let database = Database { pool };
    created(&database, "Test").await;

    database.migrate().await.unwrap();

    assert!(database.find_account_for_login("Test").await.unwrap().is_some());
}

#[tokio::test]
async fn a_database_that_does_not_answer_is_unavailable() {
    let limits = PoolLimits {
        connections: 1,
        acquire: Duration::from_secs(2),
    };

    let result = Database::connect("postgres://nobody@127.0.0.1:1/mu", limits).await;

    assert!(
        matches!(result, Err(StorageError::Unavailable(_))),
        "got {:?}",
        result.err()
    );
}

#[sqlx::test]
async fn an_account_is_shown_with_the_day_its_ban_ends(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    created(&database, "Test").await;
    sqlx::query!("UPDATE accounts SET banned_until = '2999-01-02 03:04:59+00'")
        .execute(&pool)
        .await
        .unwrap();

    let shown = database.find_account("tEST").await.unwrap().unwrap();

    assert_eq!(shown.login_name, "Test");
    assert_eq!(shown.ban, Ban::Until("2999-01-02 03:04 UTC".to_owned()));
}

#[sqlx::test]
async fn an_account_banned_without_days_is_shown_banned_for_ever(pool: PgPool) {
    let database = Database { pool };
    let id = created(&database, "Test").await;
    database.ban_account(id, None).await.unwrap();

    let shown = database.find_account("Test").await.unwrap().unwrap();

    assert_eq!(shown.ban, Ban::Forever);
}

#[sqlx::test]
async fn an_account_whose_ban_ended_is_shown_without_ban(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    created(&database, "Test").await;
    sqlx::query!("UPDATE accounts SET banned_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();

    let shown = database.find_account("Test").await.unwrap().unwrap();

    assert_eq!(shown.ban, Ban::None);
}

#[sqlx::test]
async fn showing_a_missing_account_is_not_an_error(pool: PgPool) {
    let database = Database { pool };

    assert_eq!(database.find_account("nobody").await, Ok(None));
}

#[tokio::test]
async fn a_lazy_connection_to_a_database_that_does_not_answer_fails_on_the_first_query() {
    let limits = PoolLimits {
        connections: 1,
        acquire: Duration::from_secs(2),
    };
    let database = Database::connect_lazy("postgres://nobody@127.0.0.1:1/mu", limits).unwrap();

    let result = database.find_account_for_login("Test").await;

    assert!(matches!(result, Err(StorageError::Unavailable(_))), "got {result:?}");
}
