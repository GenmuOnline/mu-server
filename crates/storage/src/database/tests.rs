use std::fmt::Write;
use std::time::Duration;

use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{Database, SchemaState};

// SQLx refuses to start an existing installation if a released migration changes.
const RELEASED: [(i64, &str); 14] = [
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
    (
        7,
        "5af4a25b250a1d6ab0a68a068d124a529382423d3a381ab1cdc70ccd76b1e3a8424ed6211dc72887799f754e68cd7544",
    ),
    (
        8,
        "ac106da81c503a348e2c92d0e24558c3edc2c65ab702685816df2f1f576539367118db846e0504e787e0da6dac2d1a80",
    ),
    (
        9,
        "0e9beea29688509c86d1e54f8f0c17c915ab1d066f77badcf84ef0dbd71e42d8a1498f4cb9439d892de8ed727eda1aa0",
    ),
    (
        10,
        "473e7b5b1ec072d498490ac8fbf94f4f2eaa0a49b370bd93e23f1740c8b348eb0575fc535e51128159a5f4335304db44",
    ),
    (
        11,
        "1a383c75728c025d42b888caaa51dd2a4af6125f3538d0f56486220490deaa5dfa670f290709a44a534ca5555fd179db",
    ),
    (
        12,
        "ddf797529d179a369d060b9820891130f31e9288ce37c8f3c6b4893c8a8eeccba1f88c8bc52765c59a30513fb378be44",
    ),
    (
        13,
        "59cf998305c05817386a5f882e7c44329ecc31261f5f0261f579e7ccf915253d6928054cfc31cb757bd735830c445d5c",
    ),
    (
        14,
        "cdb781a5c733b2341191e3456a6d075a456d6e435418d1bebbeef89ea5807aa2461695024a087cc8202076bc103640f7",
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

#[sqlx::test]
async fn an_unknown_character_staff_role_is_rejected(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await;

    let error = sqlx::query("UPDATE characters SET staff_role = 'operator' WHERE id = $1")
        .bind(character.id.0)
        .execute(&database.pool)
        .await
        .unwrap_err();
    assert_eq!(error.as_database_error().unwrap().code().as_deref(), Some("23514"));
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

#[sqlx::test(migrations = false)]
async fn vault_migration_preserves_existing_account_selection(pool: PgPool) {
    sqlx::migrate!("./migrations").run_to(7, &pool).await.unwrap();
    let database = Database { pool: pool.clone() };
    let owner = account(&database, "vaultold").await;
    let character = create(&database, owner, "Vaultold", 5).await;
    sqlx::query("UPDATE accounts SET selected_vault_position = 2 WHERE id = $1")
        .bind(owner.0)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO worlds (id, name, address, port, max_players, run_id) VALUES (0, 'Upgrade world', 'x', 1, 1, gen_random_uuid())")
        .execute(&pool)
        .await
        .unwrap();
    let item = sqlx::query_scalar::<_, uuid::Uuid>(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         VALUES ($1, 'inventory', 0, 'kris', 0, 15) RETURNING id",
    )
    .bind(character.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE items SET character_id = NULL, location = 'ground', slot = NULL, ground_world_id = 0, ground_run_id = (SELECT run_id FROM worlds WHERE id = 0), ground_map = 12, ground_x = 130, ground_y = 130 WHERE id = $1")
        .bind(item)
        .execute(&pool)
        .await
        .unwrap();
    let operation = database.new_operation_id().await.unwrap();
    sqlx::query("INSERT INTO applied_operations (id, kind, character_ids, command, outcome) VALUES ($1, 'ground', ARRAY[$2]::bigint[], $3, 'applied')")
        .bind(operation.0)
        .bind(character.id.0)
        .bind(vec![1_u8])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot, to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) SELECT $1, $2, 'moved', 'kris', $3, 'inventory', 0, 0, run_id, 12, 130, 130 FROM worlds WHERE id = 0")
        .bind(operation.0)
        .bind(item)
        .bind(character.id.0)
        .execute(&pool)
        .await
        .unwrap();
    let table_was_absent: bool = sqlx::query_scalar("SELECT to_regclass('vaults') IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(table_was_absent);

    database.migrate().await.unwrap();

    let selected: i16 = sqlx::query_scalar("SELECT selected_vault_position FROM accounts WHERE id = $1")
        .bind(owner.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    let vault_count: i64 = sqlx::query_scalar("SELECT count(*) FROM vaults WHERE account_id = $1")
        .bind(owner.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(selected, 2);
    assert_eq!(vault_count, 0);
    let vault_id: i64 = sqlx::query_scalar("INSERT INTO vaults (account_id, position) VALUES ($1, 2) RETURNING id")
        .bind(owner.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    let first_vault_item: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO items (location, slot, vault_id, definition, level, durability)
         VALUES ('vault', 0, $1, 'kris', 0, 15) RETURNING id",
    )
    .bind(vault_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let second_vault_item: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO items (location, slot, vault_id, definition, level, durability)
         VALUES ('vault', 1, $1, 'kris', 0, 15) RETURNING id",
    )
    .bind(vault_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let vault_operation = database.new_operation_id().await.unwrap();
    sqlx::query("INSERT INTO applied_operations (id, kind, character_ids, command, outcome) VALUES ($1, 'vault', ARRAY[$2]::bigint[], $3, 'applied')")
        .bind(vault_operation.0)
        .bind(character.id.0)
        .bind(vec![2_u8])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_location, from_slot, from_vault_id, to_character_id, to_location, to_slot) VALUES ($1, $2, 'moved', 'kris', 'vault', 0, $3, $4, 'inventory', 2)")
        .bind(vault_operation.0)
        .bind(first_vault_item)
        .bind(vault_id)
        .bind(character.id.0)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot, to_location, to_slot, to_vault_id) VALUES ($1, $2, 'moved', 'kris', $3, 'inventory', 2, 'vault', 0, $4)")
        .bind(vault_operation.0)
        .bind(second_vault_item)
        .bind(character.id.0)
        .bind(vault_id)
        .execute(&pool)
        .await
        .unwrap();
    let vault_history_count: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE operation_id = $1 AND (from_vault_id = $2 OR to_vault_id = $2)")
        .bind(vault_operation.0)
        .bind(vault_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(vault_history_count, 2);
    let mut swap = pool.begin().await.unwrap();
    sqlx::query("SET CONSTRAINTS items_vault_slot_key DEFERRED")
        .execute(&mut *swap)
        .await
        .unwrap();
    sqlx::query("UPDATE items SET slot = 1 WHERE id = $1")
        .bind(first_vault_item)
        .execute(&mut *swap)
        .await
        .unwrap();
    sqlx::query("UPDATE items SET slot = 0 WHERE id = $1")
        .bind(second_vault_item)
        .execute(&mut *swap)
        .await
        .unwrap();
    sqlx::query("SET CONSTRAINTS items_vault_slot_key IMMEDIATE")
        .execute(&mut *swap)
        .await
        .unwrap();
    swap.commit().await.unwrap();
    let constraint: (String, bool, bool, bool) = sqlx::query_as(
        "SELECT constraints.conname, constraints.condeferrable, constraints.condeferred, indexes.indimmediate
         FROM pg_constraint constraints
         JOIN pg_index indexes ON indexes.indexrelid = constraints.conindid
         WHERE constraints.conrelid = 'items'::regclass AND constraints.conname = 'items_vault_slot_key'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(constraint, ("items_vault_slot_key".to_owned(), true, false, false));
    let persisted: (String, Option<i16>, Option<i16>) =
        sqlx::query_as("SELECT location, ground_map, ground_x FROM items WHERE id = $1")
            .bind(item)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(persisted, ("ground".to_owned(), Some(12), Some(130)));
    let history_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE operation_id = $1 AND to_ground_map = 12")
            .bind(operation.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(history_count, 1);
    assert!(
        sqlx::query("UPDATE items SET ground_map = 256 WHERE id = $1")
            .bind(item)
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(sqlx::query("UPDATE items SET character_id = NULL, location = 'vault', slot = 0, vault_id = 999, ground_world_id = NULL, ground_run_id = NULL, ground_map = NULL, ground_x = NULL, ground_y = NULL WHERE id = $1")
        .bind(item)
        .execute(&pool)
        .await
        .is_err());
    assert!(
        sqlx::query("UPDATE item_history_entries SET to_vault_id = 1 WHERE operation_id = $1")
            .bind(operation.0)
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE item_history_entries SET from_location = 'vault' WHERE operation_id = $1")
            .bind(operation.0)
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(sqlx::query("UPDATE item_history_entries SET from_character_id = NULL, from_location = NULL, from_slot = 0, from_vault_id = 999, from_ground_world_id = NULL, from_ground_run_id = NULL, from_ground_map = NULL, from_ground_x = NULL, from_ground_y = NULL WHERE operation_id = $1")
        .bind(operation.0)
        .execute(&pool)
        .await
        .is_err());
    assert!(sqlx::query("UPDATE item_history_entries SET to_character_id = NULL, to_location = NULL, to_slot = 0, to_vault_id = 999, to_ground_world_id = NULL, to_ground_run_id = NULL, to_ground_map = NULL, to_ground_x = NULL, to_ground_y = NULL WHERE operation_id = $1")
        .bind(operation.0)
        .execute(&pool)
        .await
        .is_err());
}

#[sqlx::test]
async fn a_ground_item_has_a_world_run_and_cell_instead_of_a_character(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "floorowner").await;
    let character = create(&database, owner, "Floorowner", 5).await;
    sqlx::query("INSERT INTO worlds (id, name, address, port, max_players, run_id) VALUES (0, 'A', 'x', 1, 1, gen_random_uuid())")
        .execute(&database.pool).await.unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) VALUES ($1, 'inventory', 0, 'kris', 0, 1)")
        .bind(character.id.0).execute(&database.pool).await.unwrap();
    sqlx::query("UPDATE items SET character_id = NULL, location = 'ground', slot = NULL, ground_world_id = 0, ground_run_id = (SELECT run_id FROM worlds WHERE id = 0), ground_map = 0, ground_x = 130, ground_y = 130")
        .execute(&database.pool).await.unwrap();
    assert!(
        sqlx::query("UPDATE items SET character_id = $1")
            .bind(character.id.0)
            .execute(&database.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE items SET ground_run_id = NULL")
            .execute(&database.pool)
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = false)]
async fn a_new_database_is_empty_and_checking_it_creates_nothing(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    assert_eq!(database.schema_state().await.unwrap(), SchemaState::Empty);
    let created: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!created, "a check must not write");
}

#[sqlx::test(migrations = false)]
async fn a_database_behind_lists_each_pending_migration_in_order(pool: PgPool) {
    sqlx::migrate!("./migrations").run_to(2, &pool).await.unwrap();
    let database = Database { pool };
    let SchemaState::Behind(pending) = database.schema_state().await.unwrap() else {
        panic!("migrations 3 onwards are pending");
    };
    let versions: Vec<i64> = pending.iter().map(|migration| migration.version).collect();
    assert_eq!(versions.first(), Some(&3));
    assert!(versions.is_sorted() && pending.iter().all(|migration| !migration.description.is_empty()));
    database.migrate().await.unwrap();
    assert_eq!(database.schema_state().await.unwrap(), SchemaState::UpToDate);
}

#[sqlx::test(migrations = false)]
async fn a_database_newer_than_the_program_says_to_update_the_program(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    database.migrate().await.unwrap();
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
         VALUES (9999999, 'from the future', true, '\\x00', 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = database.schema_state().await.unwrap_err().to_string();
    assert!(
        error.contains("9999999") && error.contains("update the program"),
        "{error}"
    );
}
