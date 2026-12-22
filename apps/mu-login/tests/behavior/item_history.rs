use std::time::Duration;

use sqlx::PgPool;
use storage::{Database, PoolLimits};
use tokio::time::{sleep, timeout};

use crate::program::{config_text, start_on, type_into, url_of, wait_for_exit};

async fn migrated(pool: &PgPool) {
    let database = Database::connect_lazy(
        &url_of(pool),
        PoolLimits {
            connections: 2,
            acquire: Duration::from_secs(5),
        },
    )
    .expect("a valid address");
    database.migrate().await.expect("migrate");
}

/// A destroyed item with one record in its history, `days_ago` days old.
async fn destroyed_item(pool: &PgPool, days_ago: i32) -> String {
    let item: String = sqlx::query_scalar("SELECT uuidv7()::text")
        .fetch_one(pool)
        .await
        .unwrap();
    let operation: String = sqlx::query_scalar(
        "INSERT INTO applied_operations (kind, character_ids, command, outcome, applied_at)
         VALUES ('inventory', ARRAY[1]::bigint[], '', 'applied', now() - make_interval(days => $1)) RETURNING id::text",
    )
    .bind(days_ago)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO item_history_entries
             (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot, created_at)
         VALUES ($1::uuid, $2::uuid, 'destroyed', 'kris', 1, 'inventory', 0, now() - make_interval(days => $3))",
    )
    .bind(operation)
    .bind(&item)
    .bind(days_ago)
    .execute(pool)
    .await
    .unwrap();
    item
}

async fn has_history(pool: &PgPool, item: &str) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM item_history_entries WHERE item_id = $1::uuid)")
        .bind(item)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn wait_until_cleaned(pool: &PgPool, item: &str) -> bool {
    timeout(Duration::from_secs(5), async {
        while has_history(pool, item).await {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .is_ok()
}

#[sqlx::test]
async fn history_older_than_30_days_is_deleted_and_recent_history_stays(pool: PgPool) {
    migrated(&pool).await;
    let old = destroyed_item(&pool, 31).await;
    let recent = destroyed_item(&pool, 29).await;

    let mut running = start_on("item-history-defaults", &url_of(&pool), config_text);
    let cleaned = wait_until_cleaned(&pool, &old).await;
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    assert!(cleaned, "the old history was not deleted");
    assert!(has_history(&pool, &recent).await);
}

#[sqlx::test]
async fn zero_retention_days_never_deletes_the_history(pool: PgPool) {
    migrated(&pool).await;
    let old = destroyed_item(&pool, 400).await;
    let second_old = destroyed_item(&pool, 400).await;

    let mut running = start_on("item-history-forever", &url_of(&pool), |address| {
        config_text(address) + "\n[item_history]\nretention_days = 0\npurge_interval_seconds = 1\n"
    });
    sleep(Duration::from_millis(2500)).await;
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    assert!(has_history(&pool, &old).await);
    assert!(has_history(&pool, &second_old).await);
}

#[sqlx::test]
async fn the_cleaning_repeats_at_the_configured_interval(pool: PgPool) {
    migrated(&pool).await;
    let first = destroyed_item(&pool, 40).await;

    let mut running = start_on("item-history-repeats", &url_of(&pool), |address| {
        config_text(address) + "\n[item_history]\npurge_interval_seconds = 1\nretention_days = 2\n"
    });
    let first_clean = wait_until_cleaned(&pool, &first).await;
    let later = destroyed_item(&pool, 3).await;
    let next_clean = first_clean && wait_until_cleaned(&pool, &later).await;
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    assert!(first_clean, "the first run did not delete the history");
    assert!(next_clean, "the next run did not delete the history");
}
