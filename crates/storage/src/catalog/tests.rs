use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{CharacterId, Database, InventoryCatalogError, InventoryCatalogLayout};

const KRIS: InventoryCatalogLayout<'static> = InventoryCatalogLayout {
    definition: "kris",
    size: [1, 2],
    client_group: 0,
    client_number: 0,
    client_level: None,
};

const BOX: InventoryCatalogLayout<'static> = InventoryCatalogLayout {
    definition: "box_of_kundun_1",
    size: [1, 1],
    client_group: 14,
    client_number: 11,
    client_level: Some(8),
};

#[sqlx::test]
async fn a_world_refuses_changed_geometry_after_reconnecting(pool: PgPool) {
    let world = Database { pool };
    let options = world.pool.connect_options();
    world.register_inventory_catalog(&[KRIS]).await.unwrap();
    world.pool.close().await;
    let restarted = Database {
        pool: PgPool::connect_with(options.as_ref().clone()).await.unwrap(),
    };
    let wider = InventoryCatalogLayout { size: [2, 2], ..KRIS };
    assert_eq!(
        restarted.register_inventory_catalog(&[wider]).await.unwrap_err(),
        InventoryCatalogError::ChangedSize("kris".into())
    );
    restarted.register_inventory_catalog(&[KRIS]).await.unwrap();
}

#[sqlx::test]
async fn worlds_sharing_a_database_cannot_disagree_on_fixed_client_level(pool: PgPool) {
    let first = Database { pool };
    let second = first.clone();
    first.register_inventory_catalog(&[KRIS, BOX]).await.unwrap();
    let changed = InventoryCatalogLayout {
        client_level: None,
        ..BOX
    };
    assert_eq!(
        second.register_inventory_catalog(&[changed]).await.unwrap_err(),
        InventoryCatalogError::ChangedClientIdentity("box_of_kundun_1".into())
    );
    second.register_inventory_catalog(&[BOX]).await.unwrap();
}

#[sqlx::test]
async fn concurrent_worlds_cannot_register_different_layouts_for_one_key(pool: PgPool) {
    let first = Database { pool };
    let second = first.clone();
    let wider = InventoryCatalogLayout { size: [2, 2], ..KRIS };
    let original = [KRIS];
    let changed = [wider];
    let (original, changed) = tokio::join!(
        first.register_inventory_catalog(&original),
        second.register_inventory_catalog(&changed),
    );
    let conflict = Err(InventoryCatalogError::ChangedSize("kris".into()));
    if original.is_ok() {
        assert_eq!(changed, conflict);
    } else {
        assert_eq!(original, conflict);
        changed.unwrap();
    }
}

#[sqlx::test]
async fn a_world_missing_a_persisted_definition_leaves_item_and_layouts_untouched(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await;
    persist_kris(&database, character.id).await;
    let before = database.load_inventory(character.id).await.unwrap().unwrap();
    assert_eq!(
        database.register_inventory_catalog(&[BOX]).await.unwrap_err(),
        InventoryCatalogError::MissingDefinition("kris".into())
    );
    assert_eq!(database.load_inventory(character.id).await.unwrap().unwrap(), before);

    let alternate = InventoryCatalogLayout {
        client_level: Some(9),
        ..BOX
    };
    database.register_inventory_catalog(&[KRIS, alternate]).await.unwrap();
    assert_eq!(database.register_inventory_catalog(&[KRIS]).await, Ok(()));
}

#[sqlx::test]
async fn a_rejected_layout_change_does_not_register_other_definitions(pool: PgPool) {
    let database = Database { pool };
    database.register_inventory_catalog(&[KRIS]).await.unwrap();
    let wider = InventoryCatalogLayout { size: [2, 2], ..KRIS };
    assert_eq!(
        database.register_inventory_catalog(&[BOX, wider]).await.unwrap_err(),
        InventoryCatalogError::ChangedSize("kris".into())
    );
    let alternate = InventoryCatalogLayout {
        client_level: Some(9),
        ..BOX
    };
    database.register_inventory_catalog(&[KRIS, alternate]).await.unwrap();
}

#[sqlx::test]
async fn an_older_world_can_restart_until_an_added_definition_is_used(pool: PgPool) {
    let old = Database { pool };
    old.register_inventory_catalog(&[BOX]).await.unwrap();
    let expanded = old.clone();
    expanded.register_inventory_catalog(&[BOX, KRIS]).await.unwrap();
    old.register_inventory_catalog(&[BOX]).await.unwrap();

    let owner = account(&expanded, "tester").await;
    let character = create(&expanded, owner, "Anna", 5).await;
    persist_kris(&expanded, character.id).await;
    assert_eq!(
        old.register_inventory_catalog(&[BOX]).await.unwrap_err(),
        InventoryCatalogError::MissingDefinition("kris".into())
    );
    expanded.register_inventory_catalog(&[BOX, KRIS]).await.unwrap();
}

async fn persist_kris(database: &Database, character: CharacterId) {
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         VALUES ($1, 'inventory', 0, 'kris', 0, 15)",
    )
    .bind(character.0)
    .execute(&database.pool)
    .await
    .unwrap();
}
