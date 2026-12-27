mod changes;
mod command;
pub(crate) mod participants;
mod vault_zen;

use sqlx::{Acquire, PgConnection};
use uuid::Uuid;

use crate::characters::skills;
use crate::error::classify;
use crate::items::read_inventories;
use crate::{
    AccountId, CharacterId, CharacterPosition, Database, DeathVaultLosses, ItemId, ItemSlot, NewItem, RunId,
    SaveVersion, SessionToken, StorageError, StoredInventory, StoredItemOption, StoredSkill,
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

/// New balances for vaults of the character's account, guarded by the vault selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultZenChange {
    pub character: CharacterId,
    pub vaults: DeathVaultLosses,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryChange {
    /// Requires the current selected character version as part of this operation's receipt.
    CheckVersion {
        character: CharacterId,
        account: AccountId,
        expected: SaveVersion,
    },
    /// Like `CheckVersion`, but also advances it so a delayed save of the old state is stale.
    AdvanceVersion {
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
    /// Destroys the item that teaches a skill and saves the skill for the item's owner.
    LearnSkill {
        id: ItemId,
        at: ItemPosition,
        skill: StoredSkill,
    },
    SetZen(ZenChange),
    SetVaultZen(VaultZenChange),
    MarkFallen {
        character: CharacterId,
        position: CharacterPosition,
    },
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
        self.apply_inventory_command(operation, participants, Replay::AnyCaller, still_current)
            .await
    }

    pub(crate) async fn apply_inventory_command(
        &self,
        operation: &InventoryOperation,
        participants: &[InventoryParticipant],
        replay: Replay,
        still_current: impl FnOnce(&[StoredInventory]) -> bool,
    ) -> Result<InventoryResult, StorageError> {
        let command = command::encode(operation)?;
        let owners = command::owners(operation);
        let Some(selections) = participants::Selections::for_owners(participants, &owners) else {
            return Ok(InventoryResult::NotPlaying);
        };
        let mut transaction = self.lock_transaction("apply_inventory_operation").await?;
        let recorded = resolve(&mut transaction, operation.id, &command).await?;
        if let Some(answer) = answer_without_applying(&mut transaction, recorded, selections, replay).await? {
            return Ok(answer);
        }
        let inventories = read_inventories(&mut transaction, &owners).await?;
        let outcome = apply_if_current(&mut transaction, operation, &inventories, still_current).await?;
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

/// Who may be told an outcome that is already recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Replay {
    AnyCaller,
    CurrentSession,
}

// `None` leaves the participants locked and the command still to apply.
async fn answer_without_applying(
    connection: &mut PgConnection,
    recorded: InventoryRecovery,
    selections: participants::Selections,
    replay: Replay,
) -> Result<Option<InventoryResult>, StorageError> {
    let answer = match recorded {
        InventoryRecovery::Resolved(outcome) => Some(InventoryResult::Resolved(outcome)),
        InventoryRecovery::IdConflict => Some(InventoryResult::IdConflict),
        InventoryRecovery::NotCommitted => None,
    };
    if replay == Replay::AnyCaller && answer.is_some() {
        return Ok(answer);
    }
    if !participants::lock(connection, selections).await? {
        return Ok(Some(InventoryResult::NotPlaying));
    }
    Ok(answer)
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

pub(crate) async fn resolve_command(
    connection: &mut PgConnection,
    operation: &InventoryOperation,
) -> Result<InventoryRecovery, StorageError> {
    let command = command::encode(operation)?;
    resolve(connection, operation.id, &command).await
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

async fn apply_if_current(
    connection: &mut PgConnection,
    operation: &InventoryOperation,
    inventories: &[StoredInventory],
    still_current: impl FnOnce(&[StoredInventory]) -> bool,
) -> Result<InventoryOutcome, StorageError> {
    if let Err(reason) = changes::validate(&operation.changes, inventories) {
        return Ok(InventoryOutcome::Rejected(reason));
    }
    if !changes::versions_current(connection, &operation.changes).await?
        || !vault_zen::current(connection, &operation.changes).await?
        || !skills::places_free(connection, &operation.changes).await?
        || !still_current(inventories)
    {
        return Ok(InventoryOutcome::Rejected(InventoryRejection::StateChanged));
    }
    apply_changes(connection, operation).await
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
