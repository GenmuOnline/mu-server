use sqlx::PgPool;

use super::playing;
use crate::{
    AccountId, Database, DurabilityWrite, InvalidRepair, InventoryChange, InventoryOperation, InventoryOutcome,
    InventoryParticipant, InventoryRejection, InventoryResult, ItemId, ItemPosition, ItemSlot, OperationId,
    RepairCommand, RepairOwner, RepairReconciliation, RepairedItem, SaveVersion, StoredInventory, WearRecovery,
    WearResult, WearSave, ZenChange,
};

const FUNDS: u64 = 300;

async fn funded(pool: PgPool) -> (Database, InventoryParticipant) {
    let database = Database { pool };
    let player = playing(&database).await;
    let zen = ZenChange {
        character: player.character,
        expected: 0,
        balance: FUNDS,
    };
    apply(&database, player, InventoryChange::SetZen(zen)).await;
    (database, player)
}

async fn apply(database: &Database, player: InventoryParticipant, change: InventoryChange) {
    let operation = InventoryOperation {
        id: database.new_operation_id().await.unwrap(),
        changes: vec![change],
    };
    let result = database.apply_inventory_operation(&operation, &[player]).await.unwrap();
    assert_eq!(result, applied());
}

fn applied() -> InventoryResult {
    InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] })
}

async fn version(database: &Database, player: InventoryParticipant) -> SaveVersion {
    sqlx::query_scalar::<_, i64>("SELECT save_version FROM characters WHERE id = $1")
        .bind(player.character.0)
        .fetch_one(&database.pool)
        .await
        .map(SaveVersion)
        .unwrap()
}

async fn inventory(database: &Database, player: InventoryParticipant) -> StoredInventory {
    database.load_inventory(player.character).await.unwrap().unwrap()
}

async fn durabilities(database: &Database, player: InventoryParticipant) -> Vec<u16> {
    let items = inventory(database, player).await.items;
    items.iter().map(|item| item.durability).collect()
}

async fn wear(database: &Database, player: InventoryParticipant, worn: u16) -> WearSave {
    let items = inventory(database, player).await.items;
    WearSave {
        id: database.new_operation_id().await.unwrap(),
        character: player.character,
        expected: version(database, player).await,
        items: items
            .iter()
            .map(|item| DurabilityWrite {
                item: item.id,
                stored: item.durability,
                worn,
            })
            .collect(),
    }
}

async fn save(database: &Database, player: InventoryParticipant, wear: &WearSave) -> WearResult {
    database.save_wear(player.run, player.token, wear).await.unwrap()
}

async fn repair(database: &Database, player: InventoryParticipant) -> RepairCommand {
    let account = sqlx::query_scalar::<_, i64>("SELECT account_id FROM characters WHERE id = $1")
        .bind(player.character.0)
        .fetch_one(&database.pool)
        .await
        .map(AccountId)
        .unwrap();
    let owner = RepairOwner {
        character: player.character,
        account,
        version: version(database, player).await,
    };
    let current = inventory(database, player).await;
    let items = current
        .items
        .into_iter()
        .map(|item| RepairedItem {
            id: item.id,
            slot: item.slot,
            level: item.level,
            options: item.options,
            stored: item.durability,
            repaired: 20,
            cost: 50,
        })
        .collect();
    let id = database.new_operation_id().await.unwrap();
    RepairCommand::new(id, owner, current.zen, items).unwrap()
}

#[sqlx::test]
async fn probe_repair_retry_charges_once_and_blocks_the_old_wear(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let first = wear(&database, player, 19).await;
    let saved = WearResult::Saved(first.expected.next().unwrap());
    assert_eq!(save(&database, player, &first).await, saved);
    assert_eq!(save(&database, player, &first).await, saved);
    let late = wear(&database, player, 18).await;
    let command = repair(&database, player).await;

    let (one, two) = tokio::join!(
        database.repair_item(&command, player, || true),
        database.repair_item(&command, player, || true),
    );

    assert_eq!((one.unwrap(), two.unwrap()), (applied(), applied()));
    assert_eq!(durabilities(&database, player).await, [20, 20]);
    assert_eq!(inventory(&database, player).await.zen, command.zen_after());
    assert_eq!(command.zen_after(), 200);
    assert_eq!(save(&database, player, &late).await, WearResult::Stale);
    let history: i64 =
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM item_history_entries WHERE operation_id = $1")
            .bind(command.operation().id.0)
            .fetch_one(&database.pool)
            .await
            .unwrap();
    assert_eq!(history, 2);
}

#[sqlx::test]
async fn probe_repair_wear_conflict_rolls_back_every_item(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let mut conflicting = wear(&database, player, 19).await;
    conflicting.items[1].stored = 25;
    let before = version(&database, player).await;

    assert_eq!(save(&database, player, &conflicting).await, WearResult::ItemsChanged);

    assert_eq!(durabilities(&database, player).await, [20, 20]);
    assert_eq!(version(&database, player).await, before);
    let recovery = database.recover_wear(&conflicting).await.unwrap();
    assert_eq!(recovery, WearRecovery::NotCommitted);
}

#[sqlx::test]
async fn probe_repair_destroyed_item_rejects_the_whole_wear(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let pending = wear(&database, player, 19).await;
    let gone = InventoryChange::Destroy {
        id: pending.items[0].item,
        at: ItemPosition {
            character: player.character,
            slot: ItemSlot::Equipment(0),
        },
    };
    apply(&database, player, gone).await;

    assert_eq!(save(&database, player, &pending).await, WearResult::ItemsChanged);
    assert_eq!(durabilities(&database, player).await, [20]);
}

#[sqlx::test]
async fn probe_repair_identical_foreign_write_is_never_taken_as_own(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let foreign = wear(&database, player, 19).await;
    let own = WearSave {
        id: database.new_operation_id().await.unwrap(),
        ..foreign.clone()
    };
    assert!(matches!(save(&database, player, &foreign).await, WearResult::Saved(_)));

    assert_eq!(save(&database, player, &own).await, WearResult::Stale);
    assert_eq!(database.recover_wear(&own).await.unwrap(), WearRecovery::NotCommitted);
}

#[sqlx::test]
async fn probe_repair_wear_recovery_needs_its_own_receipt(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let pending = wear(&database, player, 19).await;
    let next = pending.expected.next().unwrap();
    assert_eq!(
        database.recover_wear(&pending).await.unwrap(),
        WearRecovery::NotCommitted
    );
    assert_eq!(save(&database, player, &pending).await, WearResult::Saved(next));
    assert_eq!(
        database.recover_wear(&pending).await.unwrap(),
        WearRecovery::Committed(next)
    );

    let mut changed = pending;
    changed.items[0].worn = 1;

    assert_eq!(database.recover_wear(&changed).await.unwrap(), WearRecovery::IdConflict);
    assert_eq!(save(&database, player, &changed).await, WearResult::IdConflict);
}

#[sqlx::test]
async fn probe_repair_revoked_authorization_changes_nothing(pool: PgPool) {
    let (database, player) = funded(pool).await;
    assert!(matches!(
        save(&database, player, &wear(&database, player, 19).await).await,
        WearResult::Saved(_)
    ));
    let command = repair(&database, player).await;
    let before = version(&database, player).await;

    let result = database.repair_item(&command, player, || false).await.unwrap();

    let rejected = InventoryOutcome::Rejected(InventoryRejection::StateChanged);
    assert_eq!(result, InventoryResult::Resolved(rejected));
    assert_eq!(durabilities(&database, player).await, [19, 19]);
    assert_eq!(inventory(&database, player).await.zen, FUNDS);
    assert_eq!(version(&database, player).await, before);
}

#[sqlx::test]
async fn probe_repair_reconciliation_returns_later_writes_with_their_version(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let command = repair(&database, player).await;
    let pending = database.reconcile_repair(&command).await.unwrap();
    assert_eq!(pending, RepairReconciliation::NotCommitted);
    assert_eq!(
        database.repair_item(&command, player, || true).await.unwrap(),
        applied()
    );
    let later = wear(&database, player, 7).await;
    assert!(matches!(save(&database, player, &later).await, WearResult::Saved(_)));

    let reconciled = database.reconcile_repair(&command).await.unwrap();

    let expected = RepairReconciliation::Resolved {
        outcome: InventoryOutcome::Applied { created: vec![] },
        inventory: inventory(&database, player).await,
        version: later.expected.next().unwrap(),
    };
    assert_eq!(reconciled, expected);
}

#[sqlx::test]
async fn probe_repair_of_a_row_already_full_still_charges_and_advances(pool: PgPool) {
    let (database, player) = funded(pool).await;
    let command = repair(&database, player).await;
    let before = version(&database, player).await;

    assert_eq!(
        database.repair_item(&command, player, || true).await.unwrap(),
        applied()
    );

    assert_eq!(inventory(&database, player).await.zen, 200);
    assert_eq!(version(&database, player).await, before.next().unwrap());
}

fn item(number: u128, repaired: u8, cost: u32) -> RepairedItem {
    RepairedItem {
        id: ItemId::from_u128(number),
        slot: ItemSlot::Inventory(u8::try_from(number).unwrap()),
        level: 0,
        options: Vec::new(),
        stored: 10,
        repaired,
        cost,
    }
}

#[test]
fn probe_repair_command_rejects_empty_free_worsening_and_unaffordable() {
    let balance_of = |zen, items| {
        let owner = RepairOwner {
            character: crate::CharacterId(1),
            account: AccountId(1),
            version: SaveVersion(0),
        };
        RepairCommand::new(OperationId::from_u128(1), owner, zen, items).map(|command| command.zen_after())
    };
    assert_eq!(balance_of(100, vec![]), Err(InvalidRepair::Empty));
    let twice = vec![item(1, 20, 1), item(1, 20, 1)];
    assert_eq!(balance_of(100, twice), Err(InvalidRepair::Duplicate));
    assert_eq!(balance_of(100, vec![item(1, 9, 1)]), Err(InvalidRepair::NotRepaired));
    assert_eq!(balance_of(100, vec![item(1, 20, 0)]), Err(InvalidRepair::Free));
    assert_eq!(balance_of(100, vec![item(1, 20, 100)]), Err(InvalidRepair::Balance));
    assert_eq!(balance_of(101, vec![item(1, 20, 100)]), Ok(1));
}
