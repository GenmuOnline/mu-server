use std::collections::BTreeSet;

use crate::error::classify;
use crate::items::read_inventories;
use crate::operations::resolve_command;
use crate::{
    AccountId, CharacterId, Database, InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant,
    InventoryRecovery, InventoryResult, ItemAttributes, ItemId, ItemModification, ItemPosition, ItemSlot, OperationId,
    SaveVersion, StorageError, StoredInventory, StoredItemOption, ZenChange,
};

/// One item restored by a repair, priced by the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairedItem {
    pub id: ItemId,
    pub slot: ItemSlot,
    pub level: u8,
    pub options: Vec<StoredItemOption>,
    /// Durability the database holds now, which may exceed the worn value in memory.
    pub stored: u16,
    /// Durability after the repair.
    pub repaired: u8,
    pub cost: u32,
}

/// Whose items are repaired, at which revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairOwner {
    pub character: CharacterId,
    pub account: AccountId,
    pub version: SaveVersion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidRepair {
    #[error("a repair needs at least one item")]
    Empty,
    #[error("a repair names an item or slot twice")]
    Duplicate,
    #[error("a repaired item would be broken or lose durability")]
    NotRepaired,
    #[error("a repaired item has no price")]
    Free,
    #[error("the Zen does not strictly cover the prices")]
    Balance,
}

/// A paid repair whose balance follows from its prices. Keep it until its outcome is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairCommand {
    id: OperationId,
    owner: RepairOwner,
    items: Vec<RepairedItem>,
    zen_before: u64,
    zen_after: u64,
}

impl RepairCommand {
    pub fn new(
        id: OperationId,
        owner: RepairOwner,
        zen_before: u64,
        items: Vec<RepairedItem>,
    ) -> Result<Self, InvalidRepair> {
        check_items(&items)?;
        let total: u128 = items.iter().map(|item| u128::from(item.cost)).sum();
        let zen_after = u64::try_from(total)
            .ok()
            .and_then(|total| zen_before.checked_sub(total))
            .filter(|&left| left > 0)
            .ok_or(InvalidRepair::Balance)?;
        Ok(Self {
            id,
            owner,
            items,
            zen_before,
            zen_after,
        })
    }

    pub fn zen_after(&self) -> u64 {
        self.zen_after
    }

    /// The same command for applying, recovering and reconciling.
    pub fn operation(&self) -> InventoryOperation {
        let mut changes = vec![InventoryChange::AdvanceVersion {
            character: self.owner.character,
            account: self.owner.account,
            expected: self.owner.version,
        }];
        changes.extend(self.items.iter().map(|item| self.modification(item)));
        changes.push(InventoryChange::SetZen(ZenChange {
            character: self.owner.character,
            expected: self.zen_before,
            balance: self.zen_after,
        }));
        InventoryOperation { id: self.id, changes }
    }

    fn modification(&self, item: &RepairedItem) -> InventoryChange {
        let attributes = |durability| ItemAttributes {
            level: item.level,
            durability,
            options: item.options.clone(),
        };
        InventoryChange::Modify(ItemModification {
            id: item.id,
            at: ItemPosition {
                character: self.owner.character,
                slot: item.slot,
            },
            expected: attributes(item.stored),
            attributes: attributes(u16::from(item.repaired)),
        })
    }
}

fn check_items(items: &[RepairedItem]) -> Result<(), InvalidRepair> {
    if items.is_empty() {
        return Err(InvalidRepair::Empty);
    }
    let (mut ids, mut slots) = (BTreeSet::new(), BTreeSet::new());
    for item in items {
        if !ids.insert(item.id) || !slots.insert(item.slot) {
            return Err(InvalidRepair::Duplicate);
        }
        if item.repaired == 0 || u16::from(item.repaired) < item.stored {
            return Err(InvalidRepair::NotRepaired);
        }
        if item.cost == 0 {
            return Err(InvalidRepair::Free);
        }
    }
    Ok(())
}

/// What a repair of unknown outcome left, read from one locked snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepairReconciliation {
    Resolved {
        outcome: InventoryOutcome,
        /// Current rows and Zen, which may include writes later than the repair.
        inventory: StoredInventory,
        version: SaveVersion,
    },
    IdConflict,
    NotCommitted,
    CharacterGone,
}

impl Database {
    /// Restores and charges once per ID; `still_authorized` is asked with the owner locked.
    pub async fn repair_item(
        &self,
        command: &RepairCommand,
        participant: InventoryParticipant,
        still_authorized: impl FnOnce() -> bool,
    ) -> Result<InventoryResult, StorageError> {
        self.apply_checked_inventory_operation(&command.operation(), &[participant], |_| still_authorized())
            .await
    }

    /// Returns outcome, rows, Zen and version together so none is installed without the others.
    pub async fn reconcile_repair(&self, command: &RepairCommand) -> Result<RepairReconciliation, StorageError> {
        let mut transaction = self.lock_transaction("reconcile_repair").await?;
        let outcome = match resolve_command(&mut transaction, &command.operation()).await? {
            InventoryRecovery::Resolved(outcome) => outcome,
            InventoryRecovery::IdConflict => return Ok(RepairReconciliation::IdConflict),
            InventoryRecovery::NotCommitted => return Ok(RepairReconciliation::NotCommitted),
        };
        let character = command.owner.character;
        // The share lock holds off every writer until both reads are done.
        let version = sqlx::query_scalar!(
            "SELECT save_version FROM characters WHERE id = $1 AND deleted_at IS NULL FOR SHARE",
            character.0
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("reconcile_repair", &error))?;
        let inventory = read_inventories(&mut transaction, &[character.0]).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("reconcile_repair", &error))?;
        let (Some(version), Some(inventory)) = (version, inventory.into_iter().next()) else {
            return Ok(RepairReconciliation::CharacterGone);
        };
        Ok(RepairReconciliation::Resolved {
            outcome,
            inventory,
            version: SaveVersion(version),
        })
    }
}
