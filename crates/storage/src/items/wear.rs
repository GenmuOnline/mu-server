use std::collections::BTreeSet;

use sqlx::PgConnection;

use crate::error::classify;
use crate::operations::lock_operation;
use crate::sessions::lock_selection;
use crate::{CharacterId, Database, ItemId, OperationId, RunId, SaveVersion, SessionToken, StorageError};

// Inventory commands start with 1, so no operation can be mistaken for a wear save.
const WEAR_FORMAT: u8 = 2;

/// Wear of one item since it was last stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DurabilityWrite {
    pub item: ItemId,
    pub stored: u16,
    pub worn: u16,
}

/// The wear of a character's items against one revision. Keep it until its outcome is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WearSave {
    /// A new one for every save; a retry reuses it.
    pub id: OperationId,
    pub character: CharacterId,
    pub expected: SaveVersion,
    pub items: Vec<DurabilityWrite>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WearResult {
    /// Also returned when an earlier attempt of this same save had committed.
    Saved(SaveVersion),
    /// The revision moved on: another writer changed the character.
    Stale,
    /// An item left the character or its stored durability differs; nothing was written.
    ItemsChanged,
    NotPlaying,
    IdConflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WearRecovery {
    /// The revision this save left; later writers may have moved past it.
    Committed(SaveVersion),
    /// A retry of the same save can still apply.
    NotCommitted,
    IdConflict,
}

impl WearSave {
    // Wear never restores an item, so a late or malformed save cannot undo a paid repair.
    fn check(&self) -> Result<(), StorageError> {
        let mut seen = BTreeSet::new();
        let valid = !self.items.is_empty()
            && self
                .items
                .iter()
                .all(|write| write.worn < write.stored && seen.insert(write.item));
        if valid && self.id.0.get_version_num() == 7 {
            Ok(())
        } else {
            Err(StorageError::Failed(
                "save_wear: needs an ID and distinct items that only lose durability".to_owned(),
            ))
        }
    }

    // Item order does not change what is written, so it does not change the command.
    fn command(&self) -> Vec<u8> {
        let mut items = self.items.clone();
        items.sort_by_key(|write| write.item);
        let mut command = vec![WEAR_FORMAT];
        command.extend(self.character.0.to_be_bytes());
        command.extend(self.expected.0.to_be_bytes());
        for write in items {
            command.extend(write.item.0.as_bytes());
            command.extend(write.stored.to_be_bytes());
            command.extend(write.worn.to_be_bytes());
        }
        command
    }

    fn committed_version(&self) -> Result<SaveVersion, StorageError> {
        self.expected
            .next()
            .ok_or_else(|| StorageError::Failed("save_wear: revision overflows".to_owned()))
    }
}

impl Database {
    /// Stores worn durability at exactly the expected revision and records the save's receipt.
    pub async fn save_wear(
        &self,
        run: RunId,
        token: SessionToken,
        save: &WearSave,
    ) -> Result<WearResult, StorageError> {
        save.check()?;
        let mut transaction = self.lock_transaction("save_wear").await?;
        match receipt(&mut transaction, save).await? {
            WearRecovery::Committed(version) => return Ok(WearResult::Saved(version)),
            WearRecovery::IdConflict => return Ok(WearResult::IdConflict),
            WearRecovery::NotCommitted => {}
        }
        let Some(owner) = lock_selection(&mut transaction, run, token, save.character, "save_wear").await? else {
            return Ok(WearResult::NotPlaying);
        };
        // A separate statement sees the commit that released the selection lock.
        let stored = sqlx::query_scalar!(
            "SELECT save_version FROM characters
             WHERE id = $1 AND account_id = $2 AND deleted_at IS NULL FOR NO KEY UPDATE",
            save.character.0,
            owner.0,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("save_wear", &error))?;
        let Some(version) = stored.map(SaveVersion) else {
            return Ok(WearResult::NotPlaying);
        };
        if version != save.expected {
            return Ok(WearResult::Stale);
        }
        if !write(&mut transaction, save).await? {
            return Ok(WearResult::ItemsChanged);
        }
        record(&mut transaction, save).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("save_wear", &error))?;
        save.committed_version().map(WearResult::Saved)
    }

    /// Waits for an in-progress attempt, then reads this save's own receipt.
    pub async fn recover_wear(&self, save: &WearSave) -> Result<WearRecovery, StorageError> {
        save.check()?;
        let mut transaction = self.lock_transaction("recover_wear").await?;
        receipt(&mut transaction, save).await
    }
}

async fn receipt(connection: &mut PgConnection, save: &WearSave) -> Result<WearRecovery, StorageError> {
    lock_operation(connection, save.id).await?;
    let stored = sqlx::query!("SELECT kind, command FROM applied_operations WHERE id = $1", save.id.0)
        .fetch_optional(connection)
        .await
        .map_err(|error| classify("recover_wear", &error))?;
    let Some(stored) = stored else {
        return Ok(WearRecovery::NotCommitted);
    };
    if stored.kind != "inventory" || stored.command != save.command() {
        return Ok(WearRecovery::IdConflict);
    }
    save.committed_version().map(WearRecovery::Committed)
}

// Returns false without committing when any item is not as the caller last saw it.
async fn write(connection: &mut PgConnection, save: &WearSave) -> Result<bool, StorageError> {
    let (ids, stored, worn) = columns(save);
    let written = sqlx::query!(
        "UPDATE items SET durability = wanted.worn
         FROM unnest($2::uuid[], $3::integer[], $4::integer[]) AS wanted(id, stored, worn)
         WHERE items.id = wanted.id AND items.character_id = $1 AND items.durability = wanted.stored",
        save.character.0,
        &ids,
        &stored,
        &worn,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("save_wear", &error))?;
    Ok(usize::try_from(written.rows_affected()).is_ok_and(|count| count == save.items.len()))
}

async fn record(connection: &mut PgConnection, save: &WearSave) -> Result<(), StorageError> {
    let command = save.command();
    sqlx::query!(
        "WITH advanced AS (
             UPDATE characters SET save_version = save_version + 1 WHERE id = $2 RETURNING id
         )
         INSERT INTO applied_operations (id, kind, character_ids, command, outcome)
         SELECT $1, 'inventory', ARRAY[id], $3, 'applied' FROM advanced",
        save.id.0,
        save.character.0,
        &command,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("record_wear", &error))?;
    Ok(())
}

fn columns(save: &WearSave) -> (Vec<uuid::Uuid>, Vec<i32>, Vec<i32>) {
    save.items
        .iter()
        .map(|write| (write.item.0, i32::from(write.stored), i32::from(write.worn)))
        .collect()
}
