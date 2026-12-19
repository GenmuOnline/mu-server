mod changes;
mod command;
pub(crate) mod participants;

use sqlx::{Acquire, PgConnection};
use uuid::Uuid;

use crate::error::classify;
use crate::items::read_inventories;
use crate::{
    AccountId, CharacterId, Database, ItemId, ItemSlot, NewItem, RunId, SaveVersion, SessionToken, StorageError,
    StoredInventory, StoredItemOption,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OperationId(pub(crate) Uuid);

impl OperationId {
    pub const fn from_u128(value: u128) -> Self {
        Self(Uuid::from_u128(value))
    }

    pub const fn as_u128(self) -> u128 {
        self.0.as_u128()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryParticipant {
    pub character: CharacterId,
    pub run: RunId,
    pub token: SessionToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemPosition {
    pub character: CharacterId,
    pub slot: ItemSlot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemMove {
    pub id: ItemId,
    pub from: ItemPosition,
    pub to: ItemPosition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemAttributes {
    pub level: u8,
    pub durability: u16,
    pub options: Vec<StoredItemOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemExpectation {
    pub id: ItemId,
    pub at: ItemPosition,
    pub definition: String,
    pub attributes: ItemAttributes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemModification {
    pub id: ItemId,
    pub at: ItemPosition,
    pub expected: ItemAttributes,
    pub attributes: ItemAttributes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZenChange {
    pub character: CharacterId,
    pub expected: u64,
    pub balance: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryChange {
    /// Requires the current selected character version as part of this operation's receipt.
    CheckVersion {
        character: CharacterId,
        account: AccountId,
        expected: SaveVersion,
    },
    CheckItem(ItemExpectation),
    Move(ItemMove),
    Create {
        character: CharacterId,
        item: NewItem,
    },
    Destroy {
        id: ItemId,
        at: ItemPosition,
    },
    Modify(ItemModification),
    SetZen(ZenChange),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryOperation {
    pub id: OperationId,
    pub changes: Vec<InventoryChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryRejection {
    SlotOccupied,
    StateChanged,
    ItemsLocked,
    InvalidChange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryOutcome {
    Applied { created: Vec<ItemId> },
    Rejected(InventoryRejection),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryResult {
    Resolved(InventoryOutcome),
    IdConflict,
    NotPlaying,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryRecovery {
    Resolved(InventoryOutcome),
    IdConflict,
    /// No outcome exists under this ID. A retry of the same command can still apply.
    NotCommitted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryReconciliation {
    Resolved {
        outcome: InventoryOutcome,
        inventories: Vec<StoredInventory>,
    },
    IdConflict,
    NotCommitted,
}

impl Database {
    /// Creates an ID for one command. Keep the same ID until its outcome is known.
    pub async fn new_operation_id(&self) -> Result<OperationId, StorageError> {
        sqlx::query_scalar!(r#"SELECT uuidv7() AS "id!""#)
            .fetch_one(&self.pool)
            .await
            .map(OperationId)
            .map_err(|error| classify("new_operation_id", &error))
    }

    pub async fn apply_inventory_operation(
        &self,
        operation: &InventoryOperation,
        participants: &[InventoryParticipant],
    ) -> Result<InventoryResult, StorageError> {
        self.apply_checked_inventory_operation(operation, participants, |_| true)
            .await
    }

    /// Checks the snapshot used to plan a move while all its owners are locked.
    pub async fn apply_checked_inventory_operation(
        &self,
        operation: &InventoryOperation,
        participants: &[InventoryParticipant],
        still_current: impl FnOnce(&[StoredInventory]) -> bool,
    ) -> Result<InventoryResult, StorageError> {
        let command = command::encode(operation)?;
        let owners = command::owners(operation);
        let Some(selections) = participants::Selections::for_owners(participants, &owners) else {
            return Ok(InventoryResult::NotPlaying);
        };
        let mut transaction = self.lock_transaction("apply_inventory_operation").await?;
        let result = resolve(&mut transaction, operation.id, &command).await?;
        match result {
            InventoryRecovery::Resolved(outcome) => return Ok(InventoryResult::Resolved(outcome)),
            InventoryRecovery::IdConflict => return Ok(InventoryResult::IdConflict),
            InventoryRecovery::NotCommitted => {}
        }
        if !participants::lock(&mut transaction, selections).await? {
            return Ok(InventoryResult::NotPlaying);
        }
        let inventories = read_inventories(&mut transaction, &owners).await?;
        let outcome = match changes::validate(&operation.changes, &inventories) {
            Ok(())
                if changes::versions_current(&mut transaction, &operation.changes).await?
                    && still_current(&inventories) =>
            {
                apply_changes(&mut transaction, operation).await?
            }
            Ok(()) => InventoryOutcome::Rejected(InventoryRejection::StateChanged),
            Err(rejection) => InventoryOutcome::Rejected(rejection),
        };
        record(&mut transaction, operation.id, &owners, &command, &outcome).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("apply_inventory_operation", &error))?;
        Ok(InventoryResult::Resolved(outcome))
    }

    /// Waits for an in-progress command before reading its durable result.
    pub async fn recover_inventory_operation(
        &self,
        operation: &InventoryOperation,
    ) -> Result<InventoryRecovery, StorageError> {
        let command = command::encode(operation)?;
        let mut transaction = self.lock_transaction("recover_inventory_operation").await?;
        resolve(&mut transaction, operation.id, &command).await
    }

    /// Resolves the command before loading all active owners from the same inventory snapshot.
    pub async fn reconcile_inventory_operation(
        &self,
        operation: &InventoryOperation,
    ) -> Result<InventoryReconciliation, StorageError> {
        let command = command::encode(operation)?;
        let mut transaction = self.lock_transaction("reconcile_inventory_operation").await?;
        let result = match resolve(&mut transaction, operation.id, &command).await? {
            InventoryRecovery::Resolved(outcome) => {
                let inventories = read_inventories(&mut transaction, &command::owners(operation)).await?;
                InventoryReconciliation::Resolved { outcome, inventories }
            }
            InventoryRecovery::IdConflict => InventoryReconciliation::IdConflict,
            InventoryRecovery::NotCommitted => InventoryReconciliation::NotCommitted,
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify("reconcile_inventory_operation", &error))?;
        Ok(result)
    }
}

pub(crate) async fn lock_operation(connection: &mut PgConnection, id: OperationId) -> Result<(), StorageError> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::uuid::text, 0))",
        id.0
    )
    .execute(connection)
    .await
    .map_err(|error| classify("lock_item_operation", &error))?;
    Ok(())
}

async fn resolve(
    connection: &mut PgConnection,
    id: OperationId,
    command: &[u8],
) -> Result<InventoryRecovery, StorageError> {
    lock_operation(connection, id).await?;
    let stored = sqlx::query!(
        "SELECT kind, command, outcome, created_items FROM applied_operations WHERE id = $1",
        id.0
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("recover_inventory_operation", &error))?;
    let Some(stored) = stored else {
        return Ok(InventoryRecovery::NotCommitted);
    };
    if stored.kind != "inventory" || stored.command != command {
        return Ok(InventoryRecovery::IdConflict);
    }
    outcome(&stored.outcome, stored.created_items).map(InventoryRecovery::Resolved)
}

async fn apply_changes(
    connection: &mut PgConnection,
    operation: &InventoryOperation,
) -> Result<InventoryOutcome, StorageError> {
    let mut changes = connection
        .begin()
        .await
        .map_err(|error| classify("apply_inventory_operation", &error))?;
    sqlx::query!("SET CONSTRAINTS items_character_location_slot_key DEFERRED")
        .execute(&mut *changes)
        .await
        .map_err(|error| classify("defer_inventory_slots", &error))?;
    let created = changes::write(&mut changes, operation).await?;
    let checked = sqlx::query!("SET CONSTRAINTS items_character_location_slot_key IMMEDIATE")
        .execute(&mut *changes)
        .await;
    if let Err(error) = checked {
        if error
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::constraint)
            != Some("items_character_location_slot_key")
        {
            return Err(classify("check_inventory_slots", &error));
        }
        changes
            .rollback()
            .await
            .map_err(|error| classify("reject_inventory_operation", &error))?;
        return Ok(InventoryOutcome::Rejected(InventoryRejection::SlotOccupied));
    }
    changes
        .commit()
        .await
        .map_err(|error| classify("apply_inventory_operation", &error))?;
    Ok(InventoryOutcome::Applied { created })
}

async fn record(
    connection: &mut PgConnection,
    id: OperationId,
    owners: &[i64],
    command: &[u8],
    outcome: &InventoryOutcome,
) -> Result<(), StorageError> {
    let (outcome, created) = match outcome {
        InventoryOutcome::Applied { created } => ("applied", created.iter().map(|item| item.0).collect::<Vec<_>>()),
        InventoryOutcome::Rejected(rejection) => (rejection_name(*rejection), Vec::new()),
    };
    sqlx::query!(
        "INSERT INTO applied_operations (id, kind, character_ids, command, outcome, created_items)
         VALUES ($1, 'inventory', $2, $3, $4, $5)",
        id.0,
        owners,
        command,
        outcome,
        &created,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("record_inventory_operation", &error))?;
    Ok(())
}

pub(crate) fn outcome(name: &str, created: Vec<Uuid>) -> Result<InventoryOutcome, StorageError> {
    let rejection = match name {
        "applied" => {
            return Ok(InventoryOutcome::Applied {
                created: created.into_iter().map(ItemId).collect(),
            });
        }
        "slot_occupied" => InventoryRejection::SlotOccupied,
        "state_changed" => InventoryRejection::StateChanged,
        "items_locked" => InventoryRejection::ItemsLocked,
        "invalid_change" => InventoryRejection::InvalidChange,
        _ => {
            return Err(StorageError::Failed(format!(
                "recover_inventory_operation: unknown outcome {name}"
            )));
        }
    };
    Ok(InventoryOutcome::Rejected(rejection))
}

pub(crate) fn rejection_name(rejection: InventoryRejection) -> &'static str {
    match rejection {
        InventoryRejection::SlotOccupied => "slot_occupied",
        InventoryRejection::StateChanged => "state_changed",
        InventoryRejection::ItemsLocked => "items_locked",
        InventoryRejection::InvalidChange => "invalid_change",
    }
}
