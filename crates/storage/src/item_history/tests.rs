use std::num::NonZeroU32;

use sqlx::PgPool;
use uuid::Uuid;

use crate::characters::tests::{account, create};
use crate::{Database, ItemHistoryCursor};

const RETENTION: NonZeroU32 = NonZeroU32::new(30).unwrap();

fn rows(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

async fn run_pass(database: &Database, batch: NonZeroU32) -> (u64, u32) {
    let (mut removed, mut batches) = (0, 0);
    let mut cursor = Some(ItemHistoryCursor::start());
    while let Some(current) = cursor {
        let step = database
            .purge_item_history_step(RETENTION, current, batch)
            .await
            .unwrap();
        removed += step.removed;
        batches += 1;
        assert!(batches < 100, "the pass does not finish");
        cursor = step.next;
    }
    (removed, batches)
}

async fn unknown_item(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("SELECT uuidv7()").fetch_one(pool).await.unwrap()
}

async fn item_of(pool: &PgPool, character: i64, slot: i16) -> Uuid {
    sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) VALUES ($1, 'inventory', $2, 'kris', 0, 15) RETURNING id")
        .bind(character)
        .bind(slot)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Records one operation with its entry, as it was `days_ago` days ago; returns the operation.
async fn record(pool: &PgPool, item: Uuid, kind: &str, days_ago: i32) -> Uuid {
    let there = (kind != "destroyed").then_some(("inventory", 0_i16));
    let before = (kind != "created").then_some(("inventory", 0_i16));
    let operation: Uuid = sqlx::query_scalar(
        "INSERT INTO applied_operations (kind, character_ids, command, outcome, applied_at)
         VALUES ('inventory', ARRAY[1]::bigint[], '', 'applied', now() - make_interval(days => $1)) RETURNING id",
    )
    .bind(days_ago)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO item_history_entries
             (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot,
              to_character_id, to_location, to_slot, created_at)
         VALUES ($1, $2, $3, 'kris', $5, $6, $7, $8, $9, $10, now() - make_interval(days => $4))",
    )
    .bind(operation)
    .bind(item)
    .bind(kind)
    .bind(days_ago)
    .bind(before.map(|_| 1_i64))
    .bind(before.map(|(location, _)| location))
    .bind(before.map(|(_, slot)| slot))
    .bind(there.map(|_| 1_i64))
    .bind(there.map(|(location, _)| location))
    .bind(there.map(|(_, slot)| slot + 1))
    .execute(pool)
    .await
    .unwrap();
    operation
}

async fn entries_of(pool: &PgPool, item: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM item_history_entries WHERE item_id = $1 ORDER BY id")
        .bind(item)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn receipt_exists(pool: &PgPool, operation: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM applied_operations WHERE id = $1)")
        .bind(operation)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn one_character(pool: &PgPool) -> (Database, i64) {
    let database = Database { pool: pool.clone() };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await;
    sqlx::query("DELETE FROM item_history_entries")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM applied_operations")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM items").execute(pool).await.unwrap();
    (database, character.id.0)
}

#[sqlx::test]
async fn history_of_an_item_that_no_longer_exists_goes_after_the_retention_period(pool: PgPool) {
    let (database, character) = one_character(&pool).await;
    let gone = unknown_item(&pool).await;
    record(&pool, gone, "created", 40).await;
    record(&pool, gone, "destroyed", 31).await;
    let recent = unknown_item(&pool).await;
    record(&pool, recent, "created", 29).await;
    record(&pool, recent, "destroyed", 1).await;
    let _ = character;

    let (removed, _) = run_pass(&database, rows(1000)).await;

    assert_eq!(removed, 4);
    assert!(entries_of(&pool, gone).await.is_empty());
    assert_eq!(entries_of(&pool, recent).await, ["created", "destroyed"]);
}

#[sqlx::test]
async fn a_living_item_keeps_the_entry_that_created_it_and_its_latest_one(pool: PgPool) {
    let (database, character) = one_character(&pool).await;
    let item = item_of(&pool, character, 0).await;
    record(&pool, item, "created", 90).await;
    record(&pool, item, "moved", 80).await;
    record(&pool, item, "moved", 70).await;
    record(&pool, item, "moved", 60).await;

    run_pass(&database, rows(1000)).await;

    assert_eq!(entries_of(&pool, item).await, ["created", "moved"]);
}

#[sqlx::test]
async fn a_receipt_goes_with_its_entries_and_stays_while_one_is_kept(pool: PgPool) {
    let (database, character) = one_character(&pool).await;
    let item = item_of(&pool, character, 0).await;
    let creation = record(&pool, item, "created", 90).await;
    let middle = record(&pool, item, "moved", 80).await;
    let latest = record(&pool, item, "moved", 60).await;
    let gone = unknown_item(&pool).await;
    let destroyed = record(&pool, gone, "destroyed", 45).await;
    let rejected: Uuid = sqlx::query_scalar(
        "INSERT INTO applied_operations (kind, character_ids, command, outcome, applied_at)
         VALUES ('inventory', ARRAY[1]::bigint[], '', 'slot_occupied', now() - interval '50 days') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    run_pass(&database, rows(1000)).await;

    assert!(receipt_exists(&pool, creation).await);
    assert!(receipt_exists(&pool, latest).await);
    assert!(!receipt_exists(&pool, middle).await);
    assert!(!receipt_exists(&pool, destroyed).await);
    assert!(!receipt_exists(&pool, rejected).await);
}

#[sqlx::test]
async fn a_pass_in_small_batches_reaches_the_old_rows_and_stops_at_the_recent_ones(pool: PgPool) {
    let (database, _) = one_character(&pool).await;
    for _ in 0..7 {
        let item = unknown_item(&pool).await;
        record(&pool, item, "destroyed", 40).await;
    }
    let recent = unknown_item(&pool).await;
    record(&pool, recent, "destroyed", 2).await;

    let (removed, batches) = run_pass(&database, rows(3)).await;

    assert_eq!(removed, 14);
    assert!(batches > 2, "the old rows did not need several batches: {batches}");
    assert_eq!(entries_of(&pool, recent).await, ["destroyed"]);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
}

#[sqlx::test]
async fn a_pass_does_not_read_past_the_first_recent_batch(pool: PgPool) {
    let (database, _) = one_character(&pool).await;
    let recent = unknown_item(&pool).await;
    record(&pool, recent, "destroyed", 2).await;
    let behind = unknown_item(&pool).await;
    record(&pool, behind, "destroyed", 40).await;

    run_pass(&database, rows(1)).await;

    assert_eq!(entries_of(&pool, behind).await, ["destroyed"]);
}

#[sqlx::test]
async fn a_recent_receipt_without_entries_is_kept(pool: PgPool) {
    let (database, _) = one_character(&pool).await;
    let deposit: Uuid = sqlx::query_scalar(
        "INSERT INTO applied_operations (kind, character_ids, command, outcome, applied_at)
         VALUES ('vault', ARRAY[1]::bigint[], '', 'applied', now() - interval '29 days') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    run_pass(&database, rows(1000)).await;

    assert!(receipt_exists(&pool, deposit).await);
}

#[sqlx::test]
async fn the_items_of_the_players_are_never_touched(pool: PgPool) {
    let (database, character) = one_character(&pool).await;
    let item = item_of(&pool, character, 0).await;
    record(&pool, item, "created", 400).await;
    record(&pool, item, "moved", 399).await;

    run_pass(&database, rows(1000)).await;

    let items: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(items, 1);
}
