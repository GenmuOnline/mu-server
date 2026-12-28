use crate::error::classify;
use crate::operations::{Replay, participants};
use crate::sessions::lock_session_account_for_run;
use crate::{
    CharacterId, Database, InventoryChange, InventoryOperation, InventoryParticipant, InventoryResult, ItemId,
    OperationId, RunId, SessionToken, StorageError, VaultPosition, VaultZenChange, ZenChange,
};

#[cfg(test)]
mod tests;

/// The carried balance before and after a death. It can never add Zen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZenLoss {
    expected: u64,
    balance: u64,
}

impl ZenLoss {
    /// Goes from the `expected` balance to `balance`. `None` when that would credit Zen.
    pub fn new(expected: u64, balance: u64) -> Option<Self> {
        (balance <= expected).then_some(Self { expected, balance })
    }

    pub(crate) fn expected(self) -> u64 {
        self.expected
    }

    pub(crate) fn balance(self) -> u64 {
        self.balance
    }
}

/// The vaults of the account that one death was decided over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeathVaultLosses {
    /// The selection the losses were decided with.
    pub selected: VaultPosition,
    /// Every vault consulted, including the ones that lose nothing.
    pub losses: Vec<(VaultPosition, ZenLoss)>,
}

/// What a death is decided over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeathVaults {
    /// The account's persisted selection.
    pub selected: VaultPosition,
    /// The Zen of each requested position, in the order asked. A vault never opened holds 0.
    pub balances: Vec<(VaultPosition, u64)>,
}

/// What a death owes the floor, tied to the run that must leave it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeathItem {
    pub id: ItemId,
    pub run: RunId,
}

/// What one death takes. Keep the value, ID included, until its outcome is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeathPenalty {
    /// Identifies this attempt: while its receipt is retained, sending it again never charges twice.
    pub id: OperationId,
    /// The character who died.
    pub character: CharacterId,
    /// Loss of the carried balance, which may be zero.
    pub carried: ZenLoss,
    /// Absent when the death takes nothing from any vault and none was read.
    pub vaults: Option<DeathVaultLosses>,
    /// An item that must be lost even if the world stops before its drop.
    pub item: Option<DeathItem>,
}

impl DeathPenalty {
    /// The inventory command that charges it, used to recover or reconcile.
    pub fn operation(&self) -> InventoryOperation {
        // A zero loss is still sent, so a balance that changed since planning is noticed.
        let carried = InventoryChange::SetZen(ZenChange {
            character: self.character,
            expected: self.carried.expected,
            balance: self.carried.balance,
        });
        let vaults = self.vaults.clone().map(|vaults| {
            InventoryChange::SetVaultZen(VaultZenChange {
                character: self.character,
                vaults,
            })
        });
        let item = self.item.map(|item| InventoryChange::OweDeathItem {
            character: self.character,
            item,
        });
        InventoryOperation {
            id: self.id,
            changes: std::iter::once(carried).chain(vaults).chain(item).collect(),
        }
    }
}

impl Database {
    /// Reads the requested vaults of the session's account without creating any. `None` when the session is gone.
    pub async fn death_vaults(
        &self,
        run: RunId,
        token: SessionToken,
        positions: &[VaultPosition],
    ) -> Result<Option<DeathVaults>, StorageError> {
        let wanted = positions.iter().map(|position| i16::try_from(position.number()));
        let wanted: Vec<i16> = wanted
            .collect::<Result<_, _>>()
            .map_err(|_| StorageError::Failed("death_vaults: position is out of range".into()))?;
        let mut transaction = self.lock_transaction("death_vaults").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, token, "death_vaults").await? else {
            return Ok(None);
        };
        // The outer join keeps one row for the selection when no position is asked for.
        let rows = sqlx::query!(
            r#"SELECT accounts.selected_vault_position AS "selected!", wanted.position AS "position?",
                      COALESCE(vaults.zen, 0) AS "zen!"
               FROM accounts
               LEFT JOIN unnest($2::smallint[]) WITH ORDINALITY AS wanted(position, ordinal) ON true
               LEFT JOIN vaults ON vaults.account_id = accounts.id AND vaults.position = wanted.position
               WHERE accounts.id = $1
               ORDER BY wanted.ordinal"#,
            account.0,
            &wanted,
        )
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| classify("death_vaults", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("death_vaults", &error))?;
        let Some(selected) = rows.first().map(|row| row.selected) else {
            return Err(StorageError::Failed(
                "death_vaults: the session account is missing".into(),
            ));
        };
        let balances = rows.into_iter().filter_map(|row| Some((row.position?, row.zen)));
        Ok(Some(DeathVaults {
            selected: stored_position(selected)?,
            balances: balances
                .map(|(position, zen)| Ok((stored_position(position)?, stored_zen(zen)?)))
                .collect::<Result<_, StorageError>>()?,
        }))
    }

    /// Charges or answers only the session playing the character; a purged receipt reads as a charge never made.
    pub async fn apply_death_penalty(
        &self,
        penalty: &DeathPenalty,
        participant: InventoryParticipant,
    ) -> Result<InventoryResult, StorageError> {
        if penalty.item.is_some_and(|item| item.run != participant.run) {
            return Ok(InventoryResult::NotPlaying);
        }
        let operation = penalty.operation();
        self.apply_inventory_command(&operation, &[participant], Replay::CurrentSession, |_| true)
            .await
    }

    /// Releases only a known item loss whose transfer was given up on in this run.
    pub async fn release_death_item(&self, character: CharacterId, item: DeathItem) -> Result<(), StorageError> {
        sqlx::query!(
            "UPDATE items SET death_owed_run = NULL WHERE id = $1 AND character_id = $2 AND death_owed_run = $3",
            item.id.0,
            character.0,
            item.run.0,
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("release_death_item", &error))?;
        Ok(())
    }

    /// Finishes a paid death on fresh entry, when there is no live inventory worker left to make the drop.
    pub async fn recover_death_items(&self, owner: InventoryParticipant) -> Result<bool, StorageError> {
        let Some(selection) = participants::Selections::for_owners(&[owner], &[owner.character.0]) else {
            return Ok(false);
        };
        let mut transaction = self.lock_transaction("recover_death_items").await?;
        if !participants::lock(&mut transaction, selection).await? {
            return Ok(false);
        }
        sqlx::query!(
            r#"WITH removed AS (
                   DELETE FROM items WHERE character_id = $1 AND death_owed_run IS NOT NULL RETURNING *
               ), operation AS (
                   INSERT INTO applied_operations (kind, character_ids, command, outcome)
                   SELECT 'ground_cleanup', '{}'::bigint[], $2, 'applied'
                   WHERE EXISTS (SELECT 1 FROM removed) RETURNING id
               )
               INSERT INTO item_history_entries
                   (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot)
               SELECT operation.id, removed.id, 'destroyed', removed.definition,
                      removed.character_id, removed.location, removed.slot
               FROM removed CROSS JOIN operation"#,
            owner.character.0,
            b"recover_death_items".as_slice(),
        )
        .execute(&mut *transaction)
        .await
        .map_err(|error| classify("recover_death_items", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("recover_death_items", &error))?;
        Ok(true)
    }
}

fn stored_position(position: i16) -> Result<VaultPosition, StorageError> {
    u16::try_from(position)
        .map(VaultPosition::new)
        .map_err(|_| StorageError::Failed("death_vaults: persisted vault position is negative".into()))
}

fn stored_zen(zen: i64) -> Result<u64, StorageError> {
    u64::try_from(zen).map_err(|_| StorageError::Failed("death_vaults: persisted vault Zen is negative".into()))
}
