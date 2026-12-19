use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{
    Database, GroundLocation, GroundOperation, GroundTransfer, InventoryChange, InventoryOperation, InventoryOutcome,
    InventoryParticipant, InventoryResult, ItemPosition, ItemSlot, NewItem,
};

async fn player(database: &Database, name: &str, world: crate::WorldId, run: crate::RunId) -> InventoryParticipant {
    let owner = account(database, name).await;
    let token = super::open(database, owner, world).await;
    let character = create(database, owner, name, 5).await.id;
    super::select_character(database, token, Some(character)).await;
    InventoryParticipant { character, run, token }
}

async fn give_item(database: &Database, participant: InventoryParticipant) -> crate::ItemId {
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![InventoryChange::Create {
            character: participant.character,
            item: NewItem {
                slot: ItemSlot::Inventory(0),
                definition: "kris".into(),
                level: 0,
                durability: 20,
                options: vec![],
            },
        }],
    };
    let InventoryResult::Resolved(InventoryOutcome::Applied { created }) = database
        .apply_inventory_operation(&operation, &[participant])
        .await
        .unwrap()
    else {
        panic!("item creation failed")
    };
    created[0]
}

#[sqlx::test]
async fn two_players_cannot_pick_up_the_same_item(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let first = player(&database, "Anna", world, run).await;
    let second = player(&database, "Beto", world, run).await;
    let id = give_item(&database, first).await;
    let ground = GroundLocation {
        world,
        run,
        map: 0,
        x: 130,
        y: 130,
    };
    let drop = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item: id,
        ground,
        transfer: GroundTransfer::Drop(ItemPosition {
            character: first.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    assert_eq!(
        database
            .apply_ground_operation(&drop, first, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] })
    );
    let pickup = |operation, participant: InventoryParticipant| GroundOperation {
        id: operation,
        item: id,
        ground,
        transfer: GroundTransfer::PickUp(ItemPosition {
            character: participant.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    let a = pickup(database.new_operation_id().await.unwrap(), first);
    let b = pickup(database.new_operation_id().await.unwrap(), second);
    let (a_result, b_result) = tokio::join!(
        database.apply_ground_operation(&a, first, |_, item| item
            .is_some_and(|item| item.id == id && item.definition == "kris")),
        database.apply_ground_operation(&b, second, |_, item| item
            .is_some_and(|item| item.id == id && item.definition == "kris"))
    );
    let applied = InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] });
    assert_eq!(
        usize::from(a_result.unwrap() == applied) + usize::from(b_result.unwrap() == applied),
        1
    );
    let inventories = database
        .load_inventories(&[first.character, second.character])
        .await
        .unwrap();
    assert_eq!(
        inventories
            .iter()
            .flat_map(|inventory| &inventory.items)
            .filter(|item| item.id == id)
            .count(),
        1
    );
}

#[sqlx::test]
async fn cleanup_only_removes_prior_runs_of_the_owned_world(pool: PgPool) {
    let database = Database { pool };
    let (world, old) = super::start_world(&database, 0).await;
    let (other_world, other_run) = super::start_world(&database, 1).await;
    let first = player(&database, "Anna", world, old).await;
    let second = player(&database, "Beto", other_world, other_run).await;
    let first_item = give_item(&database, first).await;
    let second_item = give_item(&database, second).await;
    for (participant, item, location) in [
        (
            first,
            first_item,
            GroundLocation {
                world,
                run: old,
                map: 0,
                x: 1,
                y: 2,
            },
        ),
        (
            second,
            second_item,
            GroundLocation {
                world: other_world,
                run: other_run,
                map: 0,
                x: 1,
                y: 2,
            },
        ),
    ] {
        let operation = GroundOperation {
            id: database.new_operation_id().await.unwrap(),
            item,
            ground: location,
            transfer: GroundTransfer::Drop(ItemPosition {
                character: participant.character,
                slot: ItemSlot::Inventory(0),
            }),
        };
        assert!(matches!(
            database
                .apply_ground_operation(&operation, participant, |_, _| true)
                .await
                .unwrap(),
            InventoryResult::Resolved(InventoryOutcome::Applied { .. })
        ));
    }
    let foreign_pickup = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item: first_item,
        ground: GroundLocation {
            world,
            run: old,
            map: 0,
            x: 1,
            y: 2,
        },
        transfer: GroundTransfer::PickUp(ItemPosition {
            character: second.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    assert_eq!(
        database
            .apply_ground_operation(&foreign_pickup, second, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::NotPlaying
    );
    sqlx::query("UPDATE worlds SET last_seen_at = now() - interval '31 seconds' WHERE id = 0")
        .execute(&database.pool)
        .await
        .unwrap();
    let (_, current) = super::start_world(&database, 0).await;
    let current_player = player(&database, "Caro", world, current).await;
    let current_item = give_item(&database, current_player).await;
    let current_location = GroundLocation {
        world,
        run: current,
        map: 0,
        x: 1,
        y: 2,
    };
    let current_drop = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item: current_item,
        ground: current_location,
        transfer: GroundTransfer::Drop(ItemPosition {
            character: current_player.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    assert!(matches!(
        database
            .apply_ground_operation(&current_drop, current_player, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { .. })
    ));
    let stale_pickup = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item: current_item,
        ground: GroundLocation {
            run: old,
            ..current_location
        },
        transfer: GroundTransfer::PickUp(ItemPosition {
            character: first.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    assert_eq!(
        database
            .apply_ground_operation(&stale_pickup, first, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::NotPlaying
    );
    assert_eq!(
        database.clear_ground_of(world, old).await.unwrap(),
        crate::Renewal::Replaced
    );
    sqlx::query("ALTER TABLE item_history_entries ADD CONSTRAINT reject_cleanup CHECK (from_ground_world_id IS NULL)")
        .execute(&database.pool)
        .await
        .unwrap();
    assert!(database.clear_ground_of(world, current).await.is_err());
    let still_present: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM items WHERE id = $1)")
        .bind(uuid::Uuid::from_u128(first_item.as_u128()))
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert!(still_present);
    sqlx::query("ALTER TABLE item_history_entries DROP CONSTRAINT reject_cleanup")
        .execute(&database.pool)
        .await
        .unwrap();
    assert_eq!(
        database.clear_ground_of(world, current).await.unwrap(),
        crate::Renewal::Renewed
    );
    assert_eq!(
        database.clear_ground_of(world, old).await.unwrap(),
        crate::Renewal::Replaced
    );
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'ground_cleanup'")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(
        database.clear_ground_of(world, current).await.unwrap(),
        crate::Renewal::Renewed
    );
    let after_retry: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'ground_cleanup'")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(after_retry, receipts);
    let left: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM items WHERE location = 'ground'")
        .fetch_all(&database.pool)
        .await
        .unwrap();
    assert_eq!(left.len(), 2);
    assert!(left.contains(&uuid::Uuid::from_u128(second_item.as_u128())));
    assert!(left.contains(&uuid::Uuid::from_u128(current_item.as_u128())));
    let destroyed: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE item_id = $1 AND kind = 'destroyed' AND from_ground_world_id = 0 AND from_ground_run_id = $2").bind(uuid::Uuid::from_u128(first_item.as_u128())).bind(old.0).fetch_one(&database.pool).await.unwrap();
    assert_eq!(destroyed, 1);
}

#[sqlx::test]
async fn a_lost_drop_confirmation_reconciles_the_same_item_and_inventory(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let player = player(&database, "Anna", world, run).await;
    let other = self::player(&database, "Beto", world, run).await;
    let item = give_item(&database, player).await;
    let operation = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground: GroundLocation {
            world,
            run,
            map: 0,
            x: 130,
            y: 130,
        },
        transfer: GroundTransfer::Drop(ItemPosition {
            character: player.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    assert_eq!(
        database
            .apply_ground_operation(&operation, other, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::NotPlaying
    );
    let accepted = database
        .apply_ground_operation(&operation, player, |_, _| true)
        .await
        .unwrap();
    assert_eq!(
        accepted,
        InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] })
    );
    assert_eq!(
        database
            .apply_ground_operation(&operation, other, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::NotPlaying
    );
    sqlx::query("DELETE FROM account_sessions WHERE token = $1")
        .bind(player.token.0)
        .execute(&database.pool)
        .await
        .unwrap();
    assert_eq!(
        database
            .apply_ground_operation(&operation, player, |_, _| false)
            .await
            .unwrap(),
        accepted
    );
    let state = database.reconcile_ground_operation(&operation).await.unwrap();
    let crate::GroundReconciliation::Resolved {
        outcome,
        inventories,
        item: Some(ground),
    } = state
    else {
        panic!("missing confirmation and ground item")
    };
    assert_eq!(outcome, InventoryOutcome::Applied { created: vec![] });
    assert_eq!(ground.id, item);
    assert_eq!(ground.location, operation.ground);
    assert!(inventories[0].items.is_empty());
    let different = GroundOperation {
        ground: GroundLocation {
            x: 131,
            ..operation.ground
        },
        ..operation
    };
    assert_eq!(
        database.reconcile_ground_operation(&different).await.unwrap(),
        crate::GroundReconciliation::IdConflict
    );
}

#[sqlx::test]
async fn a_history_write_failure_leaves_the_item_with_its_owner(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let player = player(&database, "Anna", world, run).await;
    let item = give_item(&database, player).await;
    let operation = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground: GroundLocation {
            world,
            run,
            map: 0,
            x: 10,
            y: 10,
        },
        transfer: GroundTransfer::Drop(ItemPosition {
            character: player.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    sqlx::query("ALTER TABLE item_history_entries ADD CONSTRAINT reject_ground CHECK (to_ground_world_id IS NULL)")
        .execute(&database.pool)
        .await
        .unwrap();
    assert!(
        database
            .apply_ground_operation(&operation, player, |_, _| true)
            .await
            .is_err()
    );
    let inventory = database.load_inventory(player.character).await.unwrap().unwrap();
    assert_eq!(inventory.items[0].id, item);
    sqlx::query("ALTER TABLE item_history_entries DROP CONSTRAINT reject_ground")
        .execute(&database.pool)
        .await
        .unwrap();
    assert!(matches!(
        database
            .apply_ground_operation(&operation, player, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { .. })
    ));
}

#[sqlx::test]
async fn refusing_the_pickup_destination_keeps_the_item_on_the_ground(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let player = player(&database, "Anna", world, run).await;
    let item = give_item(&database, player).await;
    let ground = GroundLocation {
        world,
        run,
        map: 0,
        x: 10,
        y: 10,
    };
    let drop = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground,
        transfer: GroundTransfer::Drop(ItemPosition {
            character: player.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    database
        .apply_ground_operation(&drop, player, |_, _| true)
        .await
        .unwrap();
    let pickup = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground,
        transfer: GroundTransfer::PickUp(ItemPosition {
            character: player.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    assert!(matches!(
        database
            .apply_ground_operation(&pickup, player, |_, _| false)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Rejected(_))
    ));
    let state = database.reconcile_ground_operation(&pickup).await.unwrap();
    assert!(matches!(state, crate::GroundReconciliation::Resolved { item: Some(found), .. } if found.id == item));
}

#[sqlx::test]
async fn a_pickup_cannot_place_an_item_directly_in_equipment(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let player = player(&database, "Anna", world, run).await;
    let item = give_item(&database, player).await;
    let ground = GroundLocation {
        world,
        run,
        map: 0,
        x: 10,
        y: 10,
    };
    let drop = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground,
        transfer: GroundTransfer::Drop(ItemPosition {
            character: player.character,
            slot: ItemSlot::Inventory(0),
        }),
    };
    database
        .apply_ground_operation(&drop, player, |_, _| true)
        .await
        .unwrap();
    let pickup = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground,
        transfer: GroundTransfer::PickUp(ItemPosition {
            character: player.character,
            slot: ItemSlot::Equipment(0),
        }),
    };
    assert!(matches!(
        database
            .apply_ground_operation(&pickup, player, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Rejected(_))
    ));
    assert!(
        matches!(database.reconcile_ground_operation(&pickup).await.unwrap(), crate::GroundReconciliation::Resolved { item: Some(found), .. } if found.id == item)
    );
}

#[sqlx::test]
async fn cleanup_waiting_for_a_replacement_keeps_both_runs_items(pool: PgPool) {
    let database = Database { pool };
    let (world, old) = super::start_world(&database, 0).await;
    let old_item: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO items (location, ground_world_id, ground_run_id, ground_map, ground_x, ground_y, definition, level, durability) VALUES ('ground', $1, $2, 0, 1, 2, 'kris', 0, 1) RETURNING id",
    ).bind(world.number()).bind(old.0).fetch_one(&database.pool).await.unwrap();
    let mut replacement = database.pool.begin().await.unwrap();
    let (backend, new_run): (i32, uuid::Uuid) =
        sqlx::query_as("UPDATE worlds SET run_id = gen_random_uuid() WHERE id = $1 RETURNING pg_backend_pid(), run_id")
            .bind(world.number())
            .fetch_one(&mut *replacement)
            .await
            .unwrap();
    let new_item: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO items (location, ground_world_id, ground_run_id, ground_map, ground_x, ground_y, definition, level, durability) VALUES ('ground', $1, $2, 0, 3, 4, 'kris', 0, 1) RETURNING id",
    ).bind(world.number()).bind(new_run).fetch_one(&mut *replacement).await.unwrap();
    let pending = database.clear_ground_of(world, old);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("cleanup completed before replacement committed: {result:?}"),
        () = super::wait_for_blocked_query(&mut replacement, backend) => {}
    }
    replacement.commit().await.unwrap();
    assert_eq!(pending.await.unwrap(), crate::Renewal::Replaced);
    let retained: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM items WHERE id = ANY($1) ORDER BY id")
        .bind(&[old_item, new_item][..])
        .fetch_all(&database.pool)
        .await
        .unwrap();
    assert_eq!(retained.len(), 2);
    assert!(retained.contains(&old_item) && retained.contains(&new_item));
}

#[sqlx::test]
async fn expiry_only_removes_the_original_drop_once(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let player = player(&database, "Anna", world, run).await;
    let item = give_item(&database, player).await;
    let ground = GroundLocation {
        world,
        run,
        map: 0,
        x: 10,
        y: 10,
    };
    let position = ItemPosition {
        character: player.character,
        slot: ItemSlot::Inventory(0),
    };
    let drop = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        item,
        ground,
        transfer: GroundTransfer::Drop(position),
    };
    assert!(matches!(
        database
            .apply_ground_operation(&drop, player, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { .. })
    ));
    let pickup = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        transfer: GroundTransfer::PickUp(position),
        ..drop
    };
    assert!(matches!(
        database
            .apply_ground_operation(&pickup, player, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { .. })
    ));
    let redrop = GroundOperation {
        id: database.new_operation_id().await.unwrap(),
        ..drop
    };
    assert!(matches!(
        database
            .apply_ground_operation(&redrop, player, |_, _| true)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { .. })
    ));
    assert_eq!(
        database.expire_ground_item(item, ground, drop.id).await.unwrap(),
        crate::GroundExpiry::Gone
    );
    let stale_run: uuid::Uuid = sqlx::query_scalar("SELECT gen_random_uuid()")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    let stale_ground = GroundLocation {
        run: crate::RunId(stale_run),
        ..ground
    };
    assert_eq!(
        database
            .expire_ground_item(item, stale_ground, redrop.id)
            .await
            .unwrap(),
        crate::GroundExpiry::Replaced
    );
    let retained: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM items WHERE id = $1 AND location = 'ground' AND ground_world_id = $2 AND ground_run_id = $3 AND ground_map = 0 AND ground_x = 10 AND ground_y = 10)")
        .bind(item.0).bind(world.number()).bind(run.0).fetch_one(&database.pool).await.unwrap();
    assert!(retained);
    assert_eq!(
        database.expire_ground_item(item, ground, redrop.id).await.unwrap(),
        crate::GroundExpiry::Expired
    );
    assert_eq!(
        database.expire_ground_item(item, ground, redrop.id).await.unwrap(),
        crate::GroundExpiry::Gone
    );
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE item_id = $1 AND kind = 'destroyed' AND from_ground_world_id = $2 AND from_ground_run_id = $3 AND from_ground_map = 0 AND from_ground_x = 10 AND from_ground_y = 10")
        .bind(item.0).bind(world.number()).bind(run.0).fetch_one(&database.pool).await.unwrap();
    assert_eq!(entries, 1);
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'ground_cleanup'")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(receipts, 1);
}

#[sqlx::test]
async fn selected_player_check_rejects_a_different_or_closed_selection(pool: PgPool) {
    let database = Database { pool };
    let (world, run) = super::start_world(&database, 0).await;
    let first = player(&database, "Anna", world, run).await;
    let second = player(&database, "Beto", world, run).await;
    assert!(database.owns_selected_character(first, world).await.unwrap());
    let wrong_character = InventoryParticipant {
        character: second.character,
        ..first
    };
    assert!(!database.owns_selected_character(wrong_character, world).await.unwrap());
    super::select_character(&database, first.token, None).await;
    assert!(!database.owns_selected_character(first, world).await.unwrap());
}
