mod repair;

use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{
    CharacterId, Database, InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant,
    InventoryReconciliation, InventoryRecovery, InventoryRejection, InventoryResult, ItemAttributes, ItemId,
    ItemModification, ItemMove, ItemPosition, ItemSlot, NewItem, StorageError, StoredItemOption, ZenChange,
};

const HAND: ItemSlot = ItemSlot::Equipment(0);
const BAG: ItemSlot = ItemSlot::Inventory(0);

async fn playing(database: &Database) -> InventoryParticipant {
    let owner = account(database, "tester").await;
    let (world, run) = super::start_world(database, 0).await;
    let token = super::open(database, owner, world).await;
    let character = create(database, owner, "Anna", 5).await.id;
    super::select_character(database, token, Some(character)).await;
    let player = InventoryParticipant { character, run, token };
    let seed = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: [HAND, BAG]
            .into_iter()
            .map(|slot| InventoryChange::Create {
                character,
                item: kris(slot),
            })
            .collect(),
    };
    let InventoryResult::Resolved(InventoryOutcome::Applied { created }) =
        database.apply_inventory_operation(&seed, &[player]).await.unwrap()
    else {
        panic!("could not create the initial items");
    };
    assert_eq!(created.len(), 2);
    assert!(
        created
            .iter()
            .all(|id| uuid::Uuid::from_u128(id.as_u128()).get_version_num() == 7)
    );
    player
}

fn kris(slot: ItemSlot) -> NewItem {
    NewItem {
        slot,
        definition: "kris".to_owned(),
        level: 0,
        durability: 20,
        options: vec![StoredItemOption {
            definition: "luck".to_owned(),
            rank: 1,
        }],
    }
}

async fn swap(database: &Database, character: CharacterId) -> InventoryOperation {
    let inventory = database.load_inventory(character).await.unwrap().unwrap();
    let changes = inventory
        .items
        .into_iter()
        .map(|item| {
            let destination = if item.slot == HAND { BAG } else { HAND };
            InventoryChange::Move(ItemMove {
                id: item.id,
                from: ItemPosition {
                    character,
                    slot: item.slot,
                },
                to: ItemPosition {
                    character,
                    slot: destination,
                },
            })
        })
        .collect();
    InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes,
    }
}

#[sqlx::test]
async fn simultaneous_retries_swap_the_original_item_rows_once(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let operation = swap(&database, player.character).await;
    let participants = [player];

    let (first, retry) = tokio::join!(
        database.apply_inventory_operation(&operation, &participants),
        database.apply_inventory_operation(&operation, &participants),
    );

    let confirmed = InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] });
    assert_eq!(first.unwrap(), confirmed);
    assert_eq!(retry.unwrap(), confirmed);
    let after = database.load_inventory(player.character).await.unwrap().unwrap();
    assert_eq!(after.items.len(), 2);
    for old in before.items {
        let new = after.items.iter().find(|item| item.id == old.id).unwrap();
        assert_ne!(new.slot, old.slot);
        assert_eq!(new.options, old.options);
    }
    let history = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM item_history_entries WHERE operation_id = $1")
        .bind(operation.id.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(history, 2);
}

#[sqlx::test]
async fn replay_requires_each_owner_exactly_once(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let other_account = account(&database, "other").await;
    let other = InventoryParticipant {
        character: create(&database, other_account, "Betty", 5).await.id,
        ..player
    };
    let operation = swap(&database, player.character).await;
    let original = database.apply_inventory_operation(&operation, &[player]).await.unwrap();

    for participants in [&[][..], &[other][..], &[player, player][..]] {
        assert_eq!(
            database
                .apply_inventory_operation(&operation, participants)
                .await
                .unwrap(),
            InventoryResult::NotPlaying
        );
    }
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        original
    );
}

#[sqlx::test]
async fn item_creation_rejects_slots_beyond_either_container(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    for slot in [ItemSlot::Equipment(12), ItemSlot::Inventory(64)] {
        let operation = InventoryOperation {
            id: database.new_operation_id().await.unwrap(),
            changes: vec![InventoryChange::Create {
                character: player.character,
                item: kris(slot),
            }],
        };
        assert_invalid_slot_rejection(&database, player, &operation).await;
    }
    assert_eq!(
        database.load_inventory(player.character).await.unwrap().unwrap(),
        before
    );
}

#[sqlx::test]
async fn item_movement_rejects_destinations_beyond_either_container(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let mut operation = swap(&database, player.character).await;
    operation.changes.truncate(1);
    for slot in [ItemSlot::Equipment(12), ItemSlot::Inventory(64)] {
        operation.id = database.new_operation_id().await.unwrap();
        let InventoryChange::Move(movement) = &mut operation.changes[0] else {
            panic!("expected an item move");
        };
        movement.to.slot = slot;
        assert_invalid_slot_rejection(&database, player, &operation).await;
    }
    assert_eq!(
        database.load_inventory(player.character).await.unwrap().unwrap(),
        before
    );
}

async fn assert_invalid_slot_rejection(
    database: &Database,
    player: InventoryParticipant,
    operation: &InventoryOperation,
) {
    let rejected = InventoryOutcome::Rejected(InventoryRejection::InvalidChange);
    assert_eq!(
        database.apply_inventory_operation(operation, &[player]).await.unwrap(),
        InventoryResult::Resolved(rejected.clone()),
    );
    assert_eq!(
        database.recover_inventory_operation(operation).await.unwrap(),
        InventoryRecovery::Resolved(rejected),
    );
}

#[sqlx::test]
async fn an_occupied_destination_rolls_back_the_balance_and_keeps_its_rejection(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let mut operation = swap(&database, player.character).await;
    operation.changes.truncate(1);
    operation.changes.insert(
        0,
        InventoryChange::SetZen(ZenChange {
            character: player.character,
            expected: 0,
            balance: 300,
        }),
    );

    let rejected = InventoryOutcome::Rejected(InventoryRejection::SlotOccupied);
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        InventoryResult::Resolved(rejected.clone()),
    );
    assert_eq!(
        database.recover_inventory_operation(&operation).await.unwrap(),
        InventoryRecovery::Resolved(rejected),
    );
    assert_eq!(
        database.load_inventory(player.character).await.unwrap().unwrap(),
        before
    );
}

#[sqlx::test]
async fn a_lost_confirmation_can_be_resolved_after_the_world_and_session_change(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let committed = swap(&database, player.character).await;
    database.apply_inventory_operation(&committed, &[player]).await.unwrap();
    database.close_session(player.token).await.unwrap();
    database.retire_world(crate::WorldId::new(0), player.run).await.unwrap();
    super::start_world(&database, 0).await;

    assert_eq!(
        database.recover_inventory_operation(&committed).await.unwrap(),
        InventoryRecovery::Resolved(InventoryOutcome::Applied { created: vec![] }),
    );
    let late = swap(&database, player.character).await;
    assert_eq!(
        database.apply_inventory_operation(&late, &[player]).await.unwrap(),
        InventoryResult::NotPlaying,
    );
    assert_eq!(
        database.recover_inventory_operation(&late).await.unwrap(),
        InventoryRecovery::NotCommitted,
    );
}

#[sqlx::test]
async fn a_reused_operation_id_cannot_change_the_original_command(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let committed = swap(&database, player.character).await;
    database.apply_inventory_operation(&committed, &[player]).await.unwrap();
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let different = InventoryOperation {
        id: committed.id,
        changes: vec![InventoryChange::SetZen(ZenChange {
            character: player.character,
            expected: 0,
            balance: 300,
        })],
    };

    assert_eq!(
        database.apply_inventory_operation(&different, &[player]).await.unwrap(),
        InventoryResult::IdConflict,
    );
    assert_eq!(
        database.recover_inventory_operation(&different).await.unwrap(),
        InventoryRecovery::IdConflict,
    );
    assert_eq!(
        database.load_inventory(player.character).await.unwrap().unwrap(),
        before
    );
}

#[sqlx::test]
async fn a_history_failure_rolls_back_the_whole_operation_and_allows_retry(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let (operation, destroyed) = consume_and_modify(&database, player, &before.items).await;
    sqlx::query("ALTER TABLE item_history_entries ADD CONSTRAINT test_modify_failure CHECK (kind <> 'modified')")
        .execute(&database.pool)
        .await
        .unwrap();

    let failed = database
        .apply_inventory_operation(&operation, &[player])
        .await
        .unwrap_err();
    assert!(matches!(failed, StorageError::Failed(message) if message.contains("test_modify_failure")));
    assert_eq!(
        database.load_inventory(player.character).await.unwrap().unwrap(),
        before
    );
    assert_eq!(
        database.recover_inventory_operation(&operation).await.unwrap(),
        InventoryRecovery::NotCommitted
    );

    sqlx::query("ALTER TABLE item_history_entries DROP CONSTRAINT test_modify_failure")
        .execute(&database.pool)
        .await
        .unwrap();
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] }),
    );
    let recovered = database.load_inventory(player.character).await.unwrap().unwrap();
    assert_eq!(recovered.zen, 20);
    assert_eq!(recovered.items.len(), 1);
    assert_eq!(recovered.items[0].durability, 6);
    assert!(recovered.items[0].options.is_empty());
    let original_owner: i64 = sqlx::query_scalar(
        "SELECT from_character_id FROM item_history_entries WHERE item_id = $1 AND kind = 'destroyed'",
    )
    .bind(destroyed.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(original_owner, player.character.0);
}

async fn consume_and_modify(
    database: &Database,
    player: InventoryParticipant,
    items: &[crate::StoredItem],
) -> (InventoryOperation, ItemId) {
    let hand = items.iter().find(|item| item.slot == HAND).unwrap();
    let bag = items.iter().find(|item| item.slot == BAG).unwrap();
    let (character, destroyed) = (player.character, bag.id);
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::SetZen(ZenChange {
                character,
                expected: 0,
                balance: 20,
            }),
            InventoryChange::Destroy {
                id: destroyed,
                at: ItemPosition { character, slot: BAG },
            },
            InventoryChange::Modify(ItemModification {
                id: hand.id,
                at: ItemPosition { character, slot: HAND },
                expected: ItemAttributes {
                    level: 0,
                    durability: 20,
                    options: hand.options.clone(),
                },
                attributes: ItemAttributes {
                    level: 0,
                    durability: 6,
                    options: vec![],
                },
            }),
        ],
    };
    (operation, destroyed)
}

#[sqlx::test]
async fn a_trade_checks_all_owners_and_loads_the_same_item_in_the_new_world(pool: PgPool) {
    let database = Database { pool };
    let sender = playing(&database).await;
    let recipient = account(&database, "other").await;
    let character = create(&database, recipient, "Betty", 5).await.id;
    let (world, run) = super::start_world(&database, 1).await;
    let token = super::open(&database, recipient, world).await;
    let receiver = InventoryParticipant { character, run, token };
    super::select_character(&database, receiver.token, Some(receiver.character)).await;
    let previous = database.load_inventory(sender.character).await.unwrap().unwrap();
    let item = previous.items.iter().find(|item| item.slot == BAG).unwrap();
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::Move(ItemMove {
                id: item.id,
                from: ItemPosition {
                    character: sender.character,
                    slot: BAG,
                },
                to: ItemPosition {
                    character: receiver.character,
                    slot: BAG,
                },
            }),
            InventoryChange::SetZen(ZenChange {
                character: receiver.character,
                expected: 0,
                balance: 20,
            }),
        ],
    };
    assert_eq!(
        database.apply_inventory_operation(&operation, &[sender]).await.unwrap(),
        InventoryResult::NotPlaying
    );
    assert_eq!(
        database
            .apply_inventory_operation(&operation, &[receiver, sender])
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] }),
    );
    database.close_session(sender.token).await.unwrap();
    let reconciliation = database.reconcile_inventory_operation(&operation).await.unwrap();
    let InventoryReconciliation::Resolved { outcome, inventories } = reconciliation else {
        panic!("the trade must be known after the session closes");
    };
    assert_eq!(outcome, InventoryOutcome::Applied { created: vec![] });
    assert_eq!(inventories[0].items.len(), 1);
    assert_eq!(inventories[0].zen, 0);
    assert_eq!(inventories[1].items.as_slice(), std::slice::from_ref(item));
    assert_eq!(inventories[1].zen, 20);
    let mut different_owner = operation;
    let InventoryChange::Move(movement) = &mut different_owner.changes[0] else {
        panic!("expected an item move")
    };
    movement.to.character = sender.character;
    assert_eq!(
        database.recover_inventory_operation(&different_owner).await.unwrap(),
        InventoryRecovery::IdConflict
    );
}

#[sqlx::test]
async fn a_trade_waits_for_a_pending_lock_on_the_recipients_account(pool: PgPool) {
    let database = Database { pool };
    let sender = playing(&database).await;
    let recipient = account(&database, "other").await;
    let character = create(&database, recipient, "Betty", 5).await.id;
    let (world, run) = super::start_world(&database, 1).await;
    let token = super::open(&database, recipient, world).await;
    let receiver = InventoryParticipant { character, run, token };
    super::select_character(&database, receiver.token, Some(receiver.character)).await;
    let operation = trade_to_bag(&database, sender, receiver).await;

    let mut pending_lock = database.pool.begin().await.unwrap();
    let backend =
        sqlx::query_scalar("UPDATE accounts SET has_items_locked = true WHERE id = $1 RETURNING pg_backend_pid()")
            .bind(recipient.0)
            .fetch_one(&mut *pending_lock)
            .await
            .unwrap();
    let participants = [sender, receiver];
    let pending = database.apply_inventory_operation(&operation, &participants);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("the trade ran before the account lock committed: {result:?}"),
        () = super::wait_for_blocked_query(&mut pending_lock, backend) => {}
    }
    pending_lock.commit().await.unwrap();

    assert_eq!(
        pending.await.unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::ItemsLocked))
    );
    let inventory = database.load_inventory(character).await.unwrap().unwrap();
    assert!(inventory.has_items_locked);
    assert!(inventory.items.is_empty());
    assert!(
        database
            .load_character(recipient, "Betty")
            .await
            .unwrap()
            .unwrap()
            .has_items_locked
    );
}

async fn trade_to_bag(database: &Database, from: InventoryParticipant, to: InventoryParticipant) -> InventoryOperation {
    let inventory = database.load_inventory(from.character).await.unwrap().unwrap();
    let item = inventory.items.iter().find(|item| item.slot == BAG).unwrap();
    InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![InventoryChange::Move(ItemMove {
            id: item.id,
            from: ItemPosition {
                character: from.character,
                slot: BAG,
            },
            to: ItemPosition {
                character: to.character,
                slot: BAG,
            },
        })],
    }
}

#[sqlx::test]
async fn starter_items_cannot_be_granted_after_a_world_takeover_wins(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = super::start_world(&database, 0).await;
    let token = super::open(&database, owner, world).await;
    let mut announce = database.pool.begin().await.unwrap();
    let backend =
        sqlx::query_scalar("UPDATE worlds SET run_id = gen_random_uuid() WHERE id = 0 RETURNING pg_backend_pid()")
            .fetch_one(&mut *announce)
            .await
            .unwrap();

    let pending = grant_starter_item(&database, owner, run, token);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("creation ran before the world takeover committed: {result:?}"),
        () = super::wait_for_blocked_query(&mut announce, backend) => {}
    }
    announce.commit().await.unwrap();

    assert_eq!(pending.await.unwrap(), crate::Creation::SessionGone);
    assert!(database.list_characters(owner).await.unwrap().is_empty());
}

#[sqlx::test]
async fn invalid_starter_slot_rolls_back_character_creation(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = super::start_world(&database, 0).await;
    let token = super::open(&database, owner, world).await;
    let receipt = database.new_character_creation_receipt().await.unwrap();
    let creation = database
        .create_character_with_items_in_session(
            run,
            token,
            owner,
            crate::NewCharacterWithItems {
                receipt,
                character: &crate::characters::tests::starter("Anna"),
                slots: 5,
                items: &[kris(ItemSlot::Equipment(11)), kris(ItemSlot::Inventory(64))],
                skills: &[],
            },
        )
        .await;

    assert!(matches!(creation, Err(StorageError::Failed(_))));
    assert!(database.list_characters(owner).await.unwrap().is_empty());
    assert_eq!(
        database.recover_character_creation(receipt, owner).await.unwrap(),
        crate::CharacterCreationRecovery::NotCommitted,
    );
}

#[sqlx::test]
async fn world_takeover_waits_when_starter_item_creation_locks_the_world_first(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = super::start_world(&database, 0).await;
    let token = super::open(&database, owner, world).await;
    sqlx::query("UPDATE worlds SET last_seen_at = now() - interval '60 seconds' WHERE id = 0")
        .execute(&database.pool)
        .await
        .unwrap();
    let mut hold_account = database.pool.begin().await.unwrap();
    let account_backend = sqlx::query_scalar("SELECT pg_backend_pid() FROM accounts WHERE id = $1 FOR NO KEY UPDATE")
        .bind(owner.0)
        .fetch_one(&mut *hold_account)
        .await
        .unwrap();

    let pending = grant_starter_item(&database, owner, run, token);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("creation ran while the account was locked: {result:?}"),
        () = super::wait_for_blocked_query(&mut hold_account, account_backend) => {}
    }
    let creator_backend =
        sqlx::query_scalar("SELECT pid FROM pg_locks WHERE NOT granted AND $1 = ANY(pg_blocking_pids(pid)) LIMIT 1")
            .bind(account_backend)
            .fetch_one(&mut *hold_account)
            .await
            .unwrap();
    let takeover = super::start_world(&database, 0);
    tokio::pin!(takeover);
    tokio::select! {
        _ = &mut takeover => panic!("the world changed before the creation committed"),
        () = super::wait_for_blocked_query(&mut hold_account, creator_backend) => {}
    }
    hold_account.commit().await.unwrap();

    let crate::Creation::Created(character) = pending.await.unwrap() else {
        panic!("creation already owned the world lock");
    };
    takeover.await;
    let inventory = database.load_inventory(character.id).await.unwrap().unwrap();
    assert_eq!(inventory.items.len(), 1);
}

async fn grant_starter_item(
    database: &Database,
    owner: crate::AccountId,
    run: crate::RunId,
    token: crate::SessionToken,
) -> Result<crate::Creation, StorageError> {
    database
        .create_character_with_items_in_session(
            run,
            token,
            owner,
            crate::NewCharacterWithItems {
                receipt: database.new_character_creation_receipt().await?,
                character: &crate::characters::tests::starter("Anna"),
                slots: 5,
                items: &[kris(HAND)],
                skills: &[],
            },
        )
        .await
}

#[sqlx::test]
async fn two_player_trade_replays_exact_items_and_balances_and_fences_old_sessions(pool: PgPool) {
    let database = Database { pool };
    let first = playing(&database).await;
    let owner = account(&database, "other").await;
    let character = create(&database, owner, "Betty", 5).await.id;
    let (world, run) = super::start_world(&database, 1).await;
    let token = super::open(&database, owner, world).await;
    let second = InventoryParticipant { character, run, token };
    super::select_character(&database, token, Some(character)).await;
    let seed = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::Create {
                character,
                item: kris(BAG),
            },
            InventoryChange::SetZen(ZenChange {
                character,
                expected: 0,
                balance: 50,
            }),
        ],
    };
    database.apply_inventory_operation(&seed, &[second]).await.unwrap();
    let funds = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![InventoryChange::SetZen(ZenChange {
            character: first.character,
            expected: 0,
            balance: 100,
        })],
    };
    database.apply_inventory_operation(&funds, &[first]).await.unwrap();
    let before_first = database.load_inventory(first.character).await.unwrap().unwrap();
    let before_second = database.load_inventory(second.character).await.unwrap().unwrap();
    let first_item = before_first.items.iter().find(|item| item.slot == BAG).unwrap();
    let second_item = before_second.items.iter().find(|item| item.slot == BAG).unwrap();
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::Move(ItemMove {
                id: first_item.id,
                from: ItemPosition {
                    character: first.character,
                    slot: BAG,
                },
                to: ItemPosition { character, slot: BAG },
            }),
            InventoryChange::Move(ItemMove {
                id: second_item.id,
                from: ItemPosition { character, slot: BAG },
                to: ItemPosition {
                    character: first.character,
                    slot: BAG,
                },
            }),
            InventoryChange::SetZen(ZenChange {
                character: first.character,
                expected: 100,
                balance: 90,
            }),
            InventoryChange::SetZen(ZenChange {
                character,
                expected: 50,
                balance: 60,
            }),
        ],
    };
    let participants = [second, first];
    let mut rejected = operation.clone();
    rejected.id = database.new_operation_id().await.unwrap();
    if let InventoryChange::SetZen(change) = &mut rejected.changes[3] {
        change.expected = 51;
    }
    assert_eq!(
        database
            .apply_inventory_operation(&rejected, &participants)
            .await
            .unwrap(),
        InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::StateChanged))
    );
    assert_eq!(
        database.load_inventory(first.character).await.unwrap().unwrap(),
        before_first
    );
    assert_eq!(
        database.load_inventory(character).await.unwrap().unwrap(),
        before_second
    );

    let applied = InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] });
    assert_eq!(
        database
            .apply_inventory_operation(&operation, &participants)
            .await
            .unwrap(),
        applied
    );
    assert_eq!(
        database
            .apply_inventory_operation(&operation, &participants)
            .await
            .unwrap(),
        applied
    );
    let after_first = database.load_inventory(first.character).await.unwrap().unwrap();
    let after_second = database.load_inventory(character).await.unwrap().unwrap();
    assert!(after_first.items.contains(second_item));
    assert!(after_second.items.contains(first_item));
    assert_eq!((after_first.zen, after_second.zen), (90, 60));
    let mut stale = operation.clone();
    stale.id = database.new_operation_id().await.unwrap();
    database.close_session(token).await.unwrap();
    let replacement = super::open(&database, owner, world).await;
    super::select_character(&database, replacement, Some(character)).await;
    assert_eq!(
        database.apply_inventory_operation(&stale, &participants).await.unwrap(),
        InventoryResult::NotPlaying
    );
    assert_eq!(
        database.load_inventory(first.character).await.unwrap().unwrap(),
        after_first
    );
    assert_eq!(database.load_inventory(character).await.unwrap().unwrap(), after_second);
}

#[sqlx::test]
async fn checked_inventory_operation_fences_the_selected_character_version_in_its_receipt(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let account = crate::AccountId(
        sqlx::query_scalar::<_, i64>("SELECT account_id FROM characters WHERE id = $1")
            .bind(player.character.0)
            .fetch_one(&database.pool)
            .await
            .unwrap(),
    );
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::CheckVersion {
                character: player.character,
                account,
                expected: crate::SaveVersion(0),
            },
            InventoryChange::SetZen(ZenChange {
                character: player.character,
                expected: before.zen,
                balance: before.zen + 1,
            }),
        ],
    };
    sqlx::query("UPDATE characters SET save_version = save_version + 1 WHERE id = $1")
        .bind(player.character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let rejected = InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::StateChanged));
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        rejected
    );
    let after = database.load_inventory(player.character).await.unwrap().unwrap();
    assert_eq!(after.zen, before.zen);
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        rejected
    );
    let mut changed = operation;
    changed.changes[0] = InventoryChange::CheckVersion {
        character: player.character,
        account,
        expected: crate::SaveVersion(1),
    };
    assert_eq!(
        database.apply_inventory_operation(&changed, &[player]).await.unwrap(),
        InventoryResult::IdConflict
    );
}

#[sqlx::test]
async fn a_stale_recipient_version_rejects_both_sides_of_an_exchange(pool: PgPool) {
    let database = Database { pool };
    let first = playing(&database).await;
    let second_account = account(&database, "other").await;
    let second_character = create(&database, second_account, "Betty", 5).await.id;
    let (world, run) = super::start_world(&database, 1).await;
    let token = super::open(&database, second_account, world).await;
    super::select_character(&database, token, Some(second_character)).await;
    let second = InventoryParticipant {
        character: second_character,
        run,
        token,
    };
    let first_account = crate::AccountId(
        sqlx::query_scalar::<_, i64>("SELECT account_id FROM characters WHERE id = $1")
            .bind(first.character.0)
            .fetch_one(&database.pool)
            .await
            .unwrap(),
    );
    let first_before = database.load_inventory(first.character).await.unwrap().unwrap();
    let second_before = database.load_inventory(second.character).await.unwrap().unwrap();
    let mut operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::CheckVersion {
                character: first.character,
                account: first_account,
                expected: crate::SaveVersion(0),
            },
            InventoryChange::CheckVersion {
                character: second.character,
                account: second_account,
                expected: crate::SaveVersion(0),
            },
            InventoryChange::SetZen(ZenChange {
                character: first.character,
                expected: first_before.zen,
                balance: 1,
            }),
            InventoryChange::SetZen(ZenChange {
                character: second.character,
                expected: second_before.zen,
                balance: 1,
            }),
        ],
    };
    sqlx::query("UPDATE characters SET save_version = save_version + 1 WHERE id = $1")
        .bind(second.character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let rejected = InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::StateChanged));
    assert_eq!(
        database
            .apply_inventory_operation(&operation, &[second, first])
            .await
            .unwrap(),
        rejected
    );
    assert_eq!(
        database.load_inventory(first.character).await.unwrap().unwrap(),
        first_before
    );
    assert_eq!(
        database.load_inventory(second.character).await.unwrap().unwrap(),
        second_before
    );
    operation.id = database.new_operation_id().await.unwrap();
    operation.changes[1] = InventoryChange::CheckVersion {
        character: second.character,
        account: second_account,
        expected: crate::SaveVersion(1),
    };
    let applied = InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] });
    assert_eq!(
        database
            .apply_inventory_operation(&operation, &[first, second])
            .await
            .unwrap(),
        applied
    );
    assert_eq!(
        database
            .apply_inventory_operation(&operation, &[second, first])
            .await
            .unwrap(),
        applied
    );
    assert_eq!(database.load_inventory(first.character).await.unwrap().unwrap().zen, 1);
    assert_eq!(database.load_inventory(second.character).await.unwrap().unwrap().zen, 1);
}

#[sqlx::test]
async fn item_snapshot_is_checked_and_bound_to_the_operation_receipt(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let item = before.items.iter().find(|item| item.slot == BAG).unwrap();
    let at = ItemPosition {
        character: player.character,
        slot: BAG,
    };
    let expected = ItemAttributes {
        level: item.level,
        durability: item.durability,
        options: item.options.clone(),
    };
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::CheckItem(crate::ItemExpectation {
                id: item.id,
                at,
                definition: item.definition.clone(),
                attributes: expected.clone(),
            }),
            InventoryChange::Move(ItemMove {
                id: item.id,
                from: at,
                to: ItemPosition {
                    character: player.character,
                    slot: ItemSlot::Inventory(1),
                },
            }),
        ],
    };
    sqlx::query("UPDATE items SET durability = durability - 1 WHERE id = $1")
        .bind(item.id.0)
        .execute(&database.pool)
        .await
        .unwrap();
    let rejected = InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::StateChanged));
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        rejected
    );
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        rejected
    );
    let mut changed = operation;
    if let InventoryChange::CheckItem(snapshot) = &mut changed.changes[0] {
        snapshot.attributes.durability -= 1;
    }
    assert_eq!(
        database.apply_inventory_operation(&changed, &[player]).await.unwrap(),
        InventoryResult::IdConflict
    );
    let after = database.load_inventory(player.character).await.unwrap().unwrap();
    let current = after.items.iter().find(|row| row.id == item.id).unwrap();
    assert_eq!(current.slot, BAG);
    assert_eq!(current.durability, item.durability - 1);
    changed.id = database.new_operation_id().await.unwrap();
    let applied = InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] });
    assert_eq!(
        database.apply_inventory_operation(&changed, &[player]).await.unwrap(),
        applied
    );
    assert_eq!(
        database.apply_inventory_operation(&changed, &[player]).await.unwrap(),
        applied
    );
    let final_inventory = database.load_inventory(player.character).await.unwrap().unwrap();
    let moved = final_inventory.items.iter().find(|row| row.id == item.id).unwrap();
    assert_eq!(moved.slot, ItemSlot::Inventory(1));
    assert_eq!(moved.durability, item.durability - 1);
}

#[sqlx::test]
async fn backend_cut_before_receipt_rolls_back_consumption_creation_and_zen(pool: PgPool) {
    let database = Database { pool };
    let player = playing(&database).await;
    let before = database.load_inventory(player.character).await.unwrap().unwrap();
    let material = before.items.iter().find(|item| item.slot == BAG).unwrap();
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![
            InventoryChange::Destroy {
                id: material.id,
                at: ItemPosition {
                    character: player.character,
                    slot: BAG,
                },
            },
            InventoryChange::Create {
                character: player.character,
                item: kris(ItemSlot::Inventory(1)),
            },
            InventoryChange::SetZen(ZenChange {
                character: player.character,
                expected: 0,
                balance: 20,
            }),
        ],
    };
    let mut barrier = database.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN SHARE MODE")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let worker_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with((*database.pool.connect_options()).clone())
        .await
        .unwrap();
    let worker_db = Database { pool: worker_pool };
    let task_db = worker_db.clone();
    let worker_operation = operation.clone();
    let worker = tokio::spawn(async move { task_db.apply_inventory_operation(&worker_operation, &[player]).await });
    let pid: i32 = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let pid: Option<i32> = sqlx::query_scalar("SELECT a.pid FROM pg_stat_activity a WHERE a.datname = current_database() AND a.wait_event_type = 'Lock' AND a.query LIKE 'INSERT INTO applied_operations%' AND (SELECT count(DISTINCT l.relation) FROM pg_locks l WHERE l.pid = a.pid AND l.granted AND l.mode = 'RowExclusiveLock' AND l.relation IN ('items'::regclass, 'characters'::regclass, 'item_history_entries'::regclass)) = 3 LIMIT 1").fetch_optional(&database.pool).await.unwrap();
            if let Some(pid) = pid { break pid; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("inventory writes are waiting at receipt insertion");
    let killed: bool = sqlx::query_scalar("SELECT pg_terminate_backend($1)")
        .bind(pid)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert!(killed);
    assert!(worker.await.unwrap().is_err());
    barrier.commit().await.unwrap();
    assert_eq!(
        database.load_inventory(player.character).await.unwrap().unwrap(),
        before
    );
    assert_eq!(
        database.recover_inventory_operation(&operation).await.unwrap(),
        InventoryRecovery::NotCommitted
    );
    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE operation_id = $1")
        .bind(operation.id.0)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(history, 0);
    let applied = worker_db
        .apply_inventory_operation(&operation, &[player])
        .await
        .unwrap();
    let committed_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&worker_db.pool)
        .await
        .unwrap();
    let killed: bool = sqlx::query_scalar("SELECT pg_terminate_backend($1)")
        .bind(committed_pid)
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert!(killed);
    let InventoryResult::Resolved(InventoryOutcome::Applied { created }) = &applied else {
        panic!("operation must apply")
    };
    assert_eq!(created.len(), 1);
    let after = database.load_inventory(player.character).await.unwrap().unwrap();
    assert_eq!(after.zen, 20);
    assert_eq!(after.items.len(), 2);
    assert!(!after.items.iter().any(|item| item.id == material.id));
    let result = after.items.iter().find(|item| item.id == created[0]).unwrap();
    let expected = kris(ItemSlot::Inventory(1));
    assert_eq!(result.slot, expected.slot);
    assert_eq!(result.definition, expected.definition);
    assert_eq!(result.level, expected.level);
    assert_eq!(result.durability, expected.durability);
    assert_eq!(result.options, expected.options);
    assert_eq!(
        database.apply_inventory_operation(&operation, &[player]).await.unwrap(),
        applied
    );
    let counts: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM item_history_entries WHERE operation_id = $1), (SELECT count(*) FROM applied_operations WHERE id = $1)").bind(operation.id.0).fetch_one(&database.pool).await.unwrap();
    assert_eq!(counts, (2, 1));
    let entries: Vec<(String, uuid::Uuid)> =
        sqlx::query_as("SELECT kind, item_id FROM item_history_entries WHERE operation_id = $1 ORDER BY kind")
            .bind(operation.id.0)
            .fetch_all(&database.pool)
            .await
            .unwrap();
    assert_eq!(
        entries,
        vec![("created".into(), created[0].0), ("destroyed".into(), material.id.0)]
    );
    let receipt: (String, Vec<uuid::Uuid>) =
        sqlx::query_as("SELECT outcome, created_items FROM applied_operations WHERE id = $1")
            .bind(operation.id.0)
            .fetch_one(&database.pool)
            .await
            .unwrap();
    assert_eq!(receipt, ("applied".into(), vec![created[0].0]));
    assert_eq!(
        database.recover_inventory_operation(&operation).await.unwrap(),
        InventoryRecovery::Resolved(InventoryOutcome::Applied {
            created: created.clone()
        })
    );
    let unchanged = before.items.iter().find(|item| item.slot == HAND).unwrap();
    assert!(after.items.contains(unchanged));
}
