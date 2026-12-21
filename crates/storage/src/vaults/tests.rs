use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use super::*;
use crate::characters::tests::{account, create};
use crate::{
    Announcement, InventoryCatalogLayout, InventoryChange, InventoryOperation, InventoryParticipant, ItemId, ItemSlot,
    NewItem, Opening, Selection, StoredItemOption, VaultBalanceChange, VaultChange, VaultContentsLoad,
    VaultItemExpectation, VaultItemLocation, VaultItemMove, VaultOperation, VaultOperationOutcome,
    VaultOperationRecovery, VaultOperationResult, VaultPinChange, VaultPinChangeResult, VaultPinCheck,
    VaultPinCheckResult, VaultPinRequest, WorldAnnouncement, WorldId,
};

async fn start_world(database: &Database) -> (WorldId, RunId) {
    let world = WorldId::new(0);
    let Announcement::Started(run) = database
        .announce_world(
            &WorldAnnouncement {
                id: world,
                name: "Vault world".to_owned(),
                address: "192.0.2.10".to_owned(),
                port: 55901,
                max_players: 20,
                is_listed: true,
            },
            Duration::from_secs(30),
        )
        .await
        .unwrap()
    else {
        panic!("world should be free")
    };
    (world, run)
}

async fn open_session(database: &Database, account: crate::AccountId, world: WorldId, run: RunId) -> SessionToken {
    let Opening::Opened(token) = database.open_session_for_run(account, world, run).await.unwrap() else {
        panic!("session should open")
    };
    token
}

#[sqlx::test]
async fn opening_a_numbered_vault_creates_it_and_persists_its_selection(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vaultowner").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;

    assert_eq!(
        database
            .select_vault(run, token, VaultPosition::new(2), 2)
            .await
            .unwrap(),
        VaultSelection::Selected
    );
    assert_eq!(
        database.open_selected_vault(run, token, 2).await.unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition::new(2),
            zen: 0,
            has_pin: false,
        })
    );
    assert!(matches!(
        database.load_selected_vault(run, token, 2).await.unwrap(),
        VaultLoad::Loaded(VaultSummary {
            position: VaultPosition(2),
            zen: 0,
            has_pin: false
        })
    ));
}

#[sqlx::test]
async fn a_missing_selected_row_is_distinct_from_a_failed_vault_read(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vreader").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;

    assert_eq!(
        database.load_selected_vault(run, token, 3).await.unwrap(),
        VaultLoad::Missing
    );
    database.open_selected_vault(run, token, 3).await.unwrap();
    sqlx::query("DROP TABLE vaults CASCADE")
        .execute(&database.pool)
        .await
        .unwrap();
    assert!(database.load_selected_vault(run, token, 3).await.is_err());
}

#[sqlx::test]
async fn selected_vault_position_survives_a_reconnected_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vreturn").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;
    assert_eq!(
        database.open_vault(run, token, VaultPosition::new(1), 3).await.unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition::new(1),
            zen: 0,
            has_pin: false,
        })
    );
    database.close_session(token).await.unwrap();

    let reconnected = open_session(&database, owner, world, run).await;
    assert!(matches!(
        database.open_selected_vault(run, reconnected, 3).await.unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition(1),
            ..
        })
    ));
}

#[sqlx::test]
async fn out_of_range_positions_and_stale_sessions_cannot_open_vaults(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vlimits").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;
    assert_eq!(
        database.open_vault(run, token, VaultPosition::new(4), 3).await.unwrap(),
        VaultOpen::PositionUnavailable
    );
    assert_eq!(
        database
            .open_vault(RunId(uuid::Uuid::max()), token, VaultPosition::new(0), 3)
            .await
            .unwrap(),
        VaultOpen::SessionGone
    );
}

#[sqlx::test]
async fn another_account_cannot_read_a_vault_by_reusing_its_position(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vfirst").await;
    let other = account(&database, "vsecond").await;
    let (world, run) = start_world(&database).await;
    let owner_token = open_session(&database, owner, world, run).await;
    assert_eq!(
        database
            .open_vault(run, owner_token, VaultPosition::new(1), 2)
            .await
            .unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition::new(1),
            zen: 0,
            has_pin: false,
        })
    );
    database.close_session(owner_token).await.unwrap();
    let other_token = open_session(&database, other, world, run).await;
    assert_eq!(
        database.load_selected_vault(run, other_token, 2).await.unwrap(),
        VaultLoad::Missing
    );
}

#[sqlx::test]
async fn pin_updates_require_personal_code_authorization_and_are_not_operation_receipts(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vpinauth").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    assert_eq!(
        database
            .check_vault_pin(
                run,
                token,
                VaultPinCheck {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    pin: 1234
                }
            )
            .await
            .unwrap(),
        VaultPinCheckResult::NoPin
    );
    assert_eq!(
        database
            .update_vault_pin(
                run,
                token,
                VaultPinRequest {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    change: VaultPinChange::Set(1234),
                    personal_code_verified: false,
                    vault_unlocked: false,
                }
            )
            .await
            .unwrap(),
        VaultPinChangeResult::Unauthorized
    );
    assert_eq!(
        database
            .update_vault_pin(
                run,
                token,
                VaultPinRequest {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    change: VaultPinChange::Set(1234),
                    personal_code_verified: true,
                    vault_unlocked: false,
                }
            )
            .await
            .unwrap(),
        VaultPinChangeResult::Changed
    );
    assert!(matches!(
        database.load_selected_vault(run, token, 0).await.unwrap(),
        VaultLoad::Loaded(VaultSummary { has_pin: true, .. })
    ));
    let VaultContentsLoad::Loaded(contents) = database.load_selected_vault_contents(run, token, 0).await.unwrap()
    else {
        panic!("selected vault contents should load")
    };
    assert!(contents.has_pin);
    assert_eq!(
        database
            .check_vault_pin(
                run,
                token,
                VaultPinCheck {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    pin: 1235
                }
            )
            .await
            .unwrap(),
        VaultPinCheckResult::WrongPin
    );
    assert_eq!(
        database
            .check_vault_pin(
                run,
                token,
                VaultPinCheck {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    pin: 1234
                }
            )
            .await
            .unwrap(),
        VaultPinCheckResult::Unlocked
    );
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE character_ids @> ARRAY[$1]::bigint[]")
            .bind(character.0)
            .fetch_one(&database.pool)
            .await
            .unwrap();
    assert_eq!(receipts, 0);
    assert_eq!(
        database
            .update_vault_pin(
                run,
                token,
                VaultPinRequest {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    change: VaultPinChange::Remove,
                    personal_code_verified: true,
                    vault_unlocked: false,
                }
            )
            .await
            .unwrap(),
        VaultPinChangeResult::Locked
    );
    assert_eq!(
        database
            .update_vault_pin(
                run,
                token,
                VaultPinRequest {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    change: VaultPinChange::Remove,
                    personal_code_verified: true,
                    vault_unlocked: true,
                }
            )
            .await
            .unwrap(),
        VaultPinChangeResult::Changed
    );
    assert!(matches!(
        database.load_selected_vault(run, token, 0).await.unwrap(),
        VaultLoad::Loaded(VaultSummary { has_pin: false, .. })
    ));
}

#[sqlx::test]
async fn a_waiting_pin_update_requires_its_original_character_and_live_window(pool: PgPool) {
    let database = Database { pool };
    let (owner, character, run, token) = playing(&database, "vpinlease").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    let set_pin = VaultPinRequest {
        position: VaultPosition::new(0),
        extra_count: 0,
        change: VaultPinChange::Set(1234),
        personal_code_verified: true,
        vault_unlocked: false,
    };
    assert_eq!(
        database.update_vault_pin(run, token, set_pin).await.unwrap(),
        VaultPinChangeResult::Changed
    );

    let mut blocking_transaction = database.pool.begin().await.unwrap();
    sqlx::query_scalar::<_, i64>("SELECT id FROM vaults WHERE account_id = $1 AND position = 0 FOR UPDATE")
        .bind(owner.0)
        .fetch_one(&mut *blocking_transaction)
        .await
        .unwrap();
    let live_window = Arc::new(AtomicBool::new(true));
    let updater_window = Arc::clone(&live_window);
    let updater = Database {
        pool: database.pool.clone(),
    };
    let pending = tokio::spawn(async move {
        updater
            .update_vault_pin_guarded(
                run,
                token,
                crate::GuardedVaultPinRequest {
                    character,
                    request: VaultPinRequest {
                        change: VaultPinChange::Set(4321),
                        ..set_pin
                    },
                },
                move || updater_window.load(Ordering::SeqCst),
            )
            .await
    });
    tokio::task::yield_now().await;
    assert!(!pending.is_finished());
    live_window.store(false, Ordering::SeqCst);
    blocking_transaction.commit().await.unwrap();
    assert_eq!(
        pending.await.unwrap().unwrap(),
        VaultPinChangeResult::InteractionExpired
    );

    let second_character = create(&database, owner, "Vpinother", 5).await.id;
    assert_eq!(
        database
            .update_vault_pin_guarded(
                run,
                token,
                crate::GuardedVaultPinRequest {
                    character: second_character,
                    request: VaultPinRequest {
                        change: VaultPinChange::Set(4321),
                        ..set_pin
                    }
                },
                || true,
            )
            .await
            .unwrap(),
        VaultPinChangeResult::NotPlaying
    );
    assert_eq!(
        database
            .check_vault_pin_guarded(
                run,
                token,
                crate::GuardedVaultPinCheck {
                    character,
                    check: VaultPinCheck {
                        position: VaultPosition::new(0),
                        extra_count: 0,
                        pin: 1234
                    },
                },
                || false,
            )
            .await
            .unwrap(),
        VaultPinCheckResult::InteractionExpired
    );
    assert_eq!(
        database
            .check_vault_pin(
                run,
                token,
                VaultPinCheck {
                    position: VaultPosition::new(0),
                    extra_count: 0,
                    pin: 1234
                }
            )
            .await
            .unwrap(),
        VaultPinCheckResult::Unlocked
    );
}

async fn playing(database: &Database, name: &str) -> (crate::AccountId, crate::CharacterId, RunId, SessionToken) {
    let owner = account(database, name).await;
    let character = create(database, owner, "Vaultchar", 5).await.id;
    let (world, run) = start_world(database).await;
    let token = open_session(database, owner, world, run).await;
    assert_eq!(
        database.play_character(token, Some(character)).await.unwrap(),
        Selection::Selected
    );
    (owner, character, run, token)
}

async fn register_kris(database: &Database) {
    database
        .register_inventory_catalog(&[InventoryCatalogLayout {
            definition: "kris",
            size: [1, 2],
            client_group: 0,
            client_number: 0,
            client_level: None,
        }])
        .await
        .unwrap();
}

async fn create_kris(database: &Database, character: crate::CharacterId, run: RunId, token: SessionToken) -> ItemId {
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![InventoryChange::Create {
            character,
            item: NewItem {
                slot: ItemSlot::Inventory(0),
                definition: "kris".to_owned(),
                level: 0,
                durability: 20,
                options: Vec::<StoredItemOption>::new(),
            },
        }],
    };
    let participants = [InventoryParticipant { character, run, token }];
    let crate::InventoryResult::Resolved(crate::InventoryOutcome::Applied { created }) = database
        .apply_inventory_operation(&operation, &participants)
        .await
        .unwrap()
    else {
        panic!("item should be created")
    };
    created[0]
}

#[sqlx::test]
async fn a_vault_item_move_keeps_the_uuid_and_commits_its_history(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vmove").await;
    register_kris(&database).await;
    let item = create_kris(&database, character, run, token).await;
    database.open_vault(run, token, VaultPosition::new(1), 2).await.unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(1),
        balances: VaultBalanceChange {
            expected_carried: 0,
            carried: 0,
            expected_vault: 0,
            vault: 0,
        },
        change: VaultChange::MoveItem {
            movement: VaultItemMove {
                id: item,
                from: VaultItemLocation::Character(ItemSlot::Inventory(0)),
                to: VaultItemLocation::Vault(6),
                expected: VaultItemExpectation {
                    definition: "kris".to_owned(),
                    level: 0,
                    durability: 20,
                    options: Vec::new(),
                    size: [1, 2],
                },
            },
            fee: 0,
            fee_source: None,
        },
    };
    let result = database
        .apply_vault_operation(run, token, &operation, |snapshot| {
            snapshot.items.len() == 1
                && snapshot.items[0].size == [1, 2]
                && snapshot.items[0].catalog_layout().client_group == 0
        })
        .await
        .unwrap();
    assert_eq!(result, VaultOperationResult::Resolved(VaultOperationOutcome::Applied));
    let row = sqlx::query!(
        "SELECT id, character_id, location, slot, vault_id FROM items WHERE id = $1",
        item.0
    )
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(row.id, item.0);
    assert_eq!(row.character_id, None);
    assert_eq!(row.location, "vault");
    assert_eq!(row.slot, Some(6));
    assert!(row.vault_id.is_some());
    let VaultContentsLoad::Loaded(contents) = database.load_selected_vault_contents(run, token, 2).await.unwrap()
    else {
        panic!("selected vault contents should load")
    };
    assert_eq!(contents.character, character);
    assert_eq!(contents.vault_position, VaultPosition::new(1));
    assert!(!contents.has_pin);
    assert_eq!(contents.items.len(), 1);
    assert_eq!(contents.items[0].id, item);
    assert_eq!(contents.items[0].location, VaultItemLocation::Vault(6));
    assert_eq!(contents.items[0].size, [1, 2]);
    assert!(
        sqlx::query("UPDATE items SET character_id = $2 WHERE id = $1")
            .bind(item.0)
            .bind(character.0)
            .execute(&database.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE items SET ground_world_id = 0 WHERE id = $1")
            .bind(item.0)
            .execute(&database.pool)
            .await
            .is_err()
    );
    let history = sqlx::query!(
        "SELECT item_id, from_character_id, to_vault_id, to_slot FROM item_history_entries WHERE operation_id = $1",
        operation.id.0
    )
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(history.item_id, item.0);
    assert_eq!(history.from_character_id, Some(character.0));
    assert_eq!(history.to_vault_id, row.vault_id);
    assert_eq!(history.to_slot, Some(6));
}

#[sqlx::test]
async fn a_committed_vault_receipt_replays_only_the_same_command(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vreplay").await;
    register_kris(&database).await;
    let item = create_kris(&database, character, run, token).await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 0,
            carried: 0,
            expected_vault: 0,
            vault: 0,
        },
        change: VaultChange::MoveItem {
            movement: VaultItemMove {
                id: item,
                from: VaultItemLocation::Character(ItemSlot::Inventory(0)),
                to: VaultItemLocation::Vault(0),
                expected: VaultItemExpectation {
                    definition: "kris".to_owned(),
                    level: 0,
                    durability: 20,
                    options: Vec::new(),
                    size: [1, 2],
                },
            },
            fee: 0,
            fee_source: None,
        },
    };
    let first = database
        .apply_vault_operation(run, token, &operation, |_| true)
        .await
        .unwrap();
    let replay = database
        .apply_vault_operation(run, token, &operation, |_| {
            panic!("receipt replay must skip replanning")
        })
        .await
        .unwrap();
    assert_eq!(first, VaultOperationResult::Resolved(VaultOperationOutcome::Applied));
    assert_eq!(replay, first);

    let mut changed = operation.clone();
    changed.balances.carried = 1;
    assert_eq!(
        database
            .apply_vault_operation(run, token, &changed, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::IdConflict
    );

    let other = account(&database, "votherid").await;
    let other_character = create(&database, other, "Otherchar", 5).await.id;
    let Opening::Opened(other_token) = database
        .open_session_for_run(other, WorldId::new(0), run)
        .await
        .unwrap()
    else {
        panic!("second account session should open")
    };
    database
        .play_character(other_token, Some(other_character))
        .await
        .unwrap();
    assert_eq!(
        database
            .apply_vault_operation(run, other_token, &operation, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::NotPlaying
    );
}

#[sqlx::test]
async fn vault_receipt_recovery_survives_session_and_selection_changes_without_mutating(pool: PgPool) {
    let database = Database { pool };
    let (owner, character, run, token) = playing(&database, "vrecovery").await;
    database.open_vault(run, token, VaultPosition::new(0), 1).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 50 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 50,
            carried: 40,
            expected_vault: 0,
            vault: 10,
        },
        change: VaultChange::DepositZen { amount: 10 },
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &operation, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    assert_eq!(
        database
            .select_vault(run, token, VaultPosition::new(1), 1)
            .await
            .unwrap(),
        VaultSelection::Selected
    );
    database.close_session(token).await.unwrap();
    assert_eq!(
        database.recover_vault_operation(owner, &operation).await.unwrap(),
        VaultOperationRecovery::Resolved(VaultOperationOutcome::Applied)
    );
    let other = account(&database, "vrecother").await;
    assert_eq!(
        database.recover_vault_operation(other, &operation).await.unwrap(),
        VaultOperationRecovery::IdConflict
    );
    let absent = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        ..operation.clone()
    };
    assert_eq!(
        database.recover_vault_operation(owner, &absent).await.unwrap(),
        VaultOperationRecovery::NoReceipt
    );
    let balances: (i64, i64) = sqlx::query_as(
        "SELECT characters.zen, vaults.zen FROM characters
         JOIN vaults ON vaults.account_id = characters.account_id AND vaults.position = 0
         WHERE characters.id = $1",
    )
    .bind(character.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(balances, (40, 10));
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE id = $1")
        .bind(operation.id.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(receipts, 1);
}

#[sqlx::test]
async fn vault_recovery_waits_for_an_apply_blocked_on_its_session(pool: PgPool) {
    let database = Database { pool };
    let (owner, character, run, token) = playing(&database, "vrecwait").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 50 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 50,
            carried: 40,
            expected_vault: 0,
            vault: 10,
        },
        change: VaultChange::DepositZen { amount: 10 },
    };
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query_scalar::<_, i64>("SELECT account_id FROM account_sessions WHERE token = $1 FOR UPDATE")
        .bind(token.0)
        .fetch_one(&mut *blocker)
        .await
        .unwrap();

    let observer = Database {
        pool: PgPoolOptions::new()
            .max_connections(1)
            .connect_with((*database.pool.connect_options()).clone())
            .await
            .unwrap(),
    };
    let applying = Database {
        pool: database.pool.clone(),
    };
    let apply_operation = operation.clone();
    let apply = tokio::spawn(async move {
        applying
            .apply_vault_operation(run, token, &apply_operation, |_| true)
            .await
    });
    wait_for_lock_wait(&observer).await;

    let recovering = Database {
        pool: database.pool.clone(),
    };
    let recovery_operation = operation.clone();
    let recovery = tokio::spawn(async move { recovering.recover_vault_operation(owner, &recovery_operation).await });
    wait_for_advisory_lock_wait(&observer).await;
    assert!(!recovery.is_finished());

    blocker.commit().await.unwrap();
    assert_eq!(
        apply.await.unwrap().unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    assert_eq!(
        recovery.await.unwrap().unwrap(),
        VaultOperationRecovery::Resolved(VaultOperationOutcome::Applied)
    );
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE id = $1")
        .bind(operation.id.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(receipts, 1);
    let balances: (i64, i64) = sqlx::query_as(
        "SELECT characters.zen, vaults.zen FROM characters
         JOIN vaults ON vaults.account_id = characters.account_id AND vaults.position = 0
         WHERE characters.id = $1",
    )
    .bind(character.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(balances, (40, 10));
}

async fn wait_for_advisory_lock_wait(database: &Database) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let waiting = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                     SELECT 1 FROM pg_stat_activity
                     WHERE datname = current_database() AND state = 'active'
                       AND wait_event_type = 'Lock'
                       AND query ILIKE '%pg_advisory_xact_lock%'
                 )",
            )
            .fetch_one(&database.pool)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("vault recovery should wait on the apply operation lock");
}

async fn wait_for_lock_wait(database: &Database) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let waiting = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                     SELECT 1 FROM pg_stat_activity
                     WHERE datname = current_database() AND state = 'active'
                       AND wait_event_type = 'Lock'
                 )",
            )
            .fetch_one(&database.pool)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the expected vault lock wait should become visible");
}

#[sqlx::test]
async fn zen_withdrawal_uses_exact_balances_after_the_game_selected_fee(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vwithdraw").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 80 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE vaults SET zen = 40 WHERE position = 0")
        .execute(&database.pool)
        .await
        .unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 80,
            carried: 85,
            expected_vault: 40,
            vault: 30,
        },
        change: VaultChange::WithdrawZen {
            amount: 10,
            fee: 5,
            fee_source: crate::VaultFeeSource::Carried,
        },
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &operation, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    let balances: (i64, i64) = sqlx::query_as(
        "SELECT characters.zen, vaults.zen FROM characters JOIN vaults ON vaults.account_id = characters.account_id WHERE characters.id = $1 AND vaults.position = 0",
    )
    .bind(character.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(balances, (85, 30));
}

#[sqlx::test]
async fn a_free_zen_withdrawal_credits_the_full_amount(pool: PgPool) {
    let database = Database { pool };
    let (run, token, operation) = free_zen_withdrawal(&database, crate::VaultFeeSource::Carried).await;

    assert_eq!(
        database
            .apply_vault_operation(run, token, &operation, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    let balances: (i64, i64) = sqlx::query_as(
        "SELECT characters.zen, vaults.zen FROM characters JOIN vaults ON vaults.account_id = characters.account_id WHERE characters.id = $1 AND vaults.position = 0",
    )
    .bind(operation.character.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(balances, (10, 30));
}

#[sqlx::test]
async fn a_free_zen_withdrawal_cannot_name_the_vault_as_its_fee_source(pool: PgPool) {
    let database = Database { pool };
    let (run, token, operation) = free_zen_withdrawal(&database, crate::VaultFeeSource::Vault).await;

    assert_eq!(
        database
            .apply_vault_operation(run, token, &operation, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Rejected(
            crate::VaultOperationRejection::InvalidChange
        ))
    );
}

async fn free_zen_withdrawal(
    database: &Database,
    fee_source: crate::VaultFeeSource,
) -> (RunId, SessionToken, VaultOperation) {
    let (_, character, run, token) = playing(database, "vfreezen").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    sqlx::query("UPDATE vaults SET zen = 40 WHERE position = 0")
        .execute(&database.pool)
        .await
        .unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 0,
            carried: 10,
            expected_vault: 40,
            vault: 30,
        },
        change: VaultChange::WithdrawZen {
            amount: 10,
            fee: 0,
            fee_source,
        },
    };
    (run, token, operation)
}

#[sqlx::test]
async fn zen_withdrawals_enforce_the_carried_cap_before_subtracting_the_fee(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vrawcap").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 1999999900 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE vaults SET zen = 1000 WHERE account_id = (SELECT account_id FROM characters WHERE id = $1)")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let at_cap = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 1_999_999_900,
            carried: 1_999_999_990,
            expected_vault: 1_000,
            vault: 900,
        },
        change: VaultChange::WithdrawZen {
            amount: 100,
            fee: 10,
            fee_source: crate::VaultFeeSource::Carried,
        },
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &at_cap, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    sqlx::query("UPDATE characters SET zen = 1999999901 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE vaults SET zen = 1000 WHERE account_id = (SELECT account_id FROM characters WHERE id = $1)")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let above_cap = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        balances: VaultBalanceChange {
            expected_carried: 1_999_999_901,
            carried: 1_999_999_991,
            expected_vault: 1_000,
            vault: 900,
        },
        ..at_cap
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &above_cap, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Rejected(
            crate::VaultOperationRejection::InvalidChange
        ))
    );
    let balances: (i64, i64) = sqlx::query_as(
        "SELECT characters.zen, vaults.zen FROM characters
         JOIN vaults ON vaults.account_id = characters.account_id AND vaults.position = 0
         WHERE characters.id = $1",
    )
    .bind(character.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(balances, (1_999_999_901, 1_000));
}

#[sqlx::test]
async fn item_withdrawal_fee_is_atomic_with_the_same_item_uuid(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vitemfee").await;
    let movement = deposit_kris_for_withdrawal(&database, character, run, token).await;
    let item = movement.id;
    let withdrawal = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 10,
            carried: 8,
            expected_vault: 0,
            vault: 0,
        },
        change: VaultChange::MoveItem {
            movement,
            fee: 2,
            fee_source: Some(crate::VaultFeeSource::Carried),
        },
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &withdrawal, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    let stored = sqlx::query!("SELECT id, location, slot, vault_id FROM items WHERE id = $1", item.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(stored.id, item.0);
    assert_eq!(stored.location, "inventory");
    assert_eq!(stored.slot, Some(4));
    assert_eq!(stored.vault_id, None);
    let carried: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE id = $1")
        .bind(character.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(carried, 8);
}

#[sqlx::test]
async fn a_free_item_withdrawal_moves_the_item_without_changing_balances(pool: PgPool) {
    let database = Database { pool };
    let (run, token, withdrawal) = free_kris_withdrawal(&database, None, 10).await;

    assert_eq!(
        database
            .apply_vault_operation(run, token, &withdrawal, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    let VaultContentsLoad::Loaded(contents) = database.load_selected_vault_contents(run, token, 0).await.unwrap()
    else {
        panic!("selected vault contents should load")
    };
    assert_eq!((contents.carried_zen, contents.vault_zen), (10, 0));
    assert_eq!(contents.items.len(), 1);
    assert_eq!(
        contents.items[0].location,
        VaultItemLocation::Character(ItemSlot::Inventory(4))
    );
}

#[sqlx::test]
async fn a_free_item_withdrawal_cannot_name_a_fee_source(pool: PgPool) {
    let database = Database { pool };
    let (run, token, withdrawal) = free_kris_withdrawal(&database, Some(crate::VaultFeeSource::Carried), 10).await;
    assert_eq!(
        database
            .apply_vault_operation(run, token, &withdrawal, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Rejected(
            crate::VaultOperationRejection::InvalidChange
        ))
    );
}

#[sqlx::test]
async fn a_free_item_withdrawal_cannot_change_the_balances(pool: PgPool) {
    let database = Database { pool };
    let (run, token, withdrawal) = free_kris_withdrawal(&database, None, 9).await;
    assert_eq!(
        database
            .apply_vault_operation(run, token, &withdrawal, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Rejected(
            crate::VaultOperationRejection::InvalidChange
        ))
    );
}

#[sqlx::test]
async fn a_free_item_withdrawal_cannot_change_the_vault_balance(pool: PgPool) {
    let database = Database { pool };
    let (run, token, mut withdrawal) = free_kris_withdrawal(&database, None, 10).await;
    withdrawal.balances.vault = 1;
    assert_eq!(
        database
            .apply_vault_operation(run, token, &withdrawal, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Rejected(
            crate::VaultOperationRejection::InvalidChange
        ))
    );
}

async fn free_kris_withdrawal(
    database: &Database,
    fee_source: Option<crate::VaultFeeSource>,
    carried: u32,
) -> (RunId, SessionToken, VaultOperation) {
    let (_, character, run, token) = playing(database, "vfreeitem").await;
    let movement = deposit_kris_for_withdrawal(database, character, run, token).await;
    let withdrawal = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 10,
            carried,
            expected_vault: 0,
            vault: 0,
        },
        change: VaultChange::MoveItem {
            movement,
            fee: 0,
            fee_source,
        },
    };
    (run, token, withdrawal)
}

async fn deposit_kris_for_withdrawal(
    database: &Database,
    character: crate::CharacterId,
    run: RunId,
    token: SessionToken,
) -> VaultItemMove {
    register_kris(database).await;
    let item = create_kris(database, character, run, token).await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 10 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let expected = VaultItemExpectation {
        definition: "kris".to_owned(),
        level: 0,
        durability: 20,
        options: Vec::new(),
        size: [1, 2],
    };
    let deposit = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 10,
            carried: 10,
            expected_vault: 0,
            vault: 0,
        },
        change: VaultChange::MoveItem {
            movement: VaultItemMove {
                id: item,
                from: VaultItemLocation::Character(ItemSlot::Inventory(0)),
                to: VaultItemLocation::Vault(0),
                expected: expected.clone(),
            },
            fee: 0,
            fee_source: None,
        },
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &deposit, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::Resolved(VaultOperationOutcome::Applied)
    );
    VaultItemMove {
        id: item,
        from: VaultItemLocation::Vault(0),
        to: VaultItemLocation::Character(ItemSlot::Inventory(4)),
        expected,
    }
}

#[sqlx::test]
async fn zen_transfer_rolls_back_both_balances_when_the_vault_write_fails(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vzen").await;
    database.open_vault(run, token, VaultPosition::new(0), 0).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 80 WHERE id = $1")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE vaults SET zen = 40 WHERE account_id = (SELECT account_id FROM characters WHERE id = $1)")
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query("CREATE FUNCTION reject_vault_update() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'vault write rejected'; END $$")
        .execute(&database.pool).await.unwrap();
    sqlx::query("CREATE TRIGGER reject_vault_update BEFORE UPDATE ON vaults FOR EACH ROW EXECUTE FUNCTION reject_vault_update()")
        .execute(&database.pool).await.unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 80,
            carried: 60,
            expected_vault: 40,
            vault: 60,
        },
        change: VaultChange::DepositZen { amount: 20 },
    };
    assert!(
        database
            .apply_vault_operation(run, token, &operation, |_| true)
            .await
            .is_err()
    );
    let carried: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE id = $1")
        .bind(character.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    let stored_vault: i64 = sqlx::query_scalar("SELECT zen FROM vaults WHERE position = 0")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!((carried, stored_vault), (80, 40));
}

#[sqlx::test]
async fn vault_operations_require_the_active_playing_character_and_selected_vault(pool: PgPool) {
    let database = Database { pool };
    let (_, character, run, token) = playing(&database, "vowner").await;
    let other = account(&database, "vother").await;
    let other_character = create(&database, other, "Otherchar", 5).await.id;
    database.open_vault(run, token, VaultPosition::new(0), 1).await.unwrap();
    let operation = VaultOperation {
        id: database.new_operation_id().await.unwrap(),
        character: other_character,
        vault_position: VaultPosition::new(0),
        balances: VaultBalanceChange {
            expected_carried: 0,
            carried: 0,
            expected_vault: 0,
            vault: 0,
        },
        change: VaultChange::DepositZen { amount: 1 },
    };
    assert_eq!(
        database
            .apply_vault_operation(run, token, &operation, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::NotPlaying
    );

    let mut wrong_vault = operation;
    wrong_vault.character = character;
    wrong_vault.vault_position = VaultPosition::new(1);
    assert_eq!(
        database
            .apply_vault_operation(run, token, &wrong_vault, |_| true)
            .await
            .unwrap(),
        VaultOperationResult::VaultNotSelected
    );
}
