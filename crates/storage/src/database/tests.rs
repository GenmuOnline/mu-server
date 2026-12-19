use std::fmt::Write;
use std::time::Duration;

use sqlx::PgPool;

use crate::Database;
use crate::characters::tests::{account, create};

// SQLx refuses to start an existing installation if a released migration changes.
const RELEASED: [(i64, &str); 6] = [
    (
        1,
        "2c3cfb59c96bfcd2b79a1a489f61fbf912521cc5afa14689a276e1468223275f6d65338eb3e36ae50bd9cc36c6c62173",
    ),
    (
        2,
        "23609635072c0d3f938c90e1ac0cb4576bd7a7b521f74f19f6c68f8c73d42f481abe156edc75995026009f327768d79a",
    ),
    (
        3,
        "858849eb4344d801e833402d5efbe346c0342fd13c497307c1e2bcb53d938066d069eea779631ddc40cfe5a34ac832c0",
    ),
    (
        4,
        "4887a5ff7cbfa28237e9fdf46d7d516a3b86ebd9e9534d8fd0feb8d4e4bc974864cff30ddf442c8f265fd511abe7c00e",
    ),
    (
        5,
        "61db6740639786df619ec20f18bfba2eec50627b196b6f6deef31d354748ebb004ce02c94ce6bdbac00dd8a9ae97e8ef",
    ),
    (
        6,
        "fc4b90d2e888aa53002922ed55d2a91f3751d6c85e23439003ca50bec4242e8aecb7116c9ad6510c94a1ac8d23692a69",
    ),
];

#[test]
fn released_migrations_are_never_edited() {
    let embedded = sqlx::migrate!("./migrations");
    assert_eq!(
        embedded.iter().len(),
        RELEASED.len(),
        "each migration needs a pinned checksum"
    );
    for (migration, (version, checksum)) in embedded.iter().zip(RELEASED) {
        assert_eq!(migration.version, version);
        let mut actual = String::new();
        for byte in migration.checksum.iter() {
            write!(actual, "{byte:02x}").unwrap();
        }
        assert_eq!(actual, checksum, "migration {version} changed after release");
    }
}

#[test]
fn an_unsupported_server_names_both_postgresql_versions_before_migrations() {
    let error = super::require_supported_version(Some(170_009)).unwrap_err().to_string();
    assert!(error.contains("PostgreSQL 18") && error.contains("17.9"), "{error}");
    assert!(super::require_supported_version(Some(180_000)).is_ok());
    assert!(super::require_supported_version(Some(190_001)).is_ok());
    assert!(super::require_supported_version(None).is_err());
}

#[sqlx::test(migrations = false)]
async fn an_upgrade_preserves_out_of_range_items_and_can_retry_after_correction(pool: PgPool) {
    sqlx::migrate!("./migrations").run_to(4, &pool).await.unwrap();
    let options = pool.connect_options();
    let database = Database {
        pool: PgPool::connect_with(options.as_ref().clone()).await.unwrap(),
    };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         VALUES ($1, 'inventory', 64, 'kris', 0, 15)",
    )
    .bind(character.id.0)
    .execute(&database.pool)
    .await
    .unwrap();

    let error = database.migrate().await.unwrap_err().to_string();
    assert!(error.contains("items_location_slot_check"), "{error}");

    let pool = PgPool::connect_with(options.as_ref().clone()).await.unwrap();
    let slots = sqlx::query_scalar::<_, i16>("SELECT slot FROM items")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(slots, [64]);
    let registered: bool = sqlx::query_scalar("SELECT to_regclass('inventory_catalog_layouts') IS NOT NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!registered);

    sqlx::query("UPDATE items SET slot = 63").execute(&pool).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), Database { pool }.migrate())
        .await
        .expect("migration retry while the original pool is still open")
        .unwrap();
}
