use sqlx::PgConnection;

use crate::error::classify;
use crate::sessions::lock_session_account_for_run;
use crate::{Database, RunId, SessionToken, StorageError};

mod transfer;
pub use transfer::{
    GuardedVaultPinCheck, GuardedVaultPinRequest, VaultBalanceChange, VaultChange, VaultContentsLoad, VaultFeeSource,
    VaultItemExpectation, VaultItemLocation, VaultItemMove, VaultItemState, VaultOperation, VaultOperationOutcome,
    VaultOperationRecovery, VaultOperationRejection, VaultOperationResult, VaultOperationSnapshot, VaultPinChange,
    VaultPinChangeResult, VaultPinCheck, VaultPinCheckResult, VaultPinRequest,
};

/// A persisted account vault position; position zero is the main vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultPosition(u16);

impl VaultPosition {
    /// Creates a position value. Range validation uses the configured extra count.
    pub const fn new(position: u16) -> Self {
        Self(position)
    }

    /// Returns the persisted position number.
    pub const fn number(self) -> u16 {
        self.0
    }
}

/// Public vault data that excludes its PIN credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultSummary {
    /// The numbered position within this account.
    pub position: VaultPosition,
    /// The vault's independent Zen balance.
    pub zen: u64,
    /// Whether a PIN is configured without exposing it.
    pub has_pin: bool,
}

/// Result of persisting a selected vault position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSelection {
    /// The selection was persisted for the current account session.
    Selected,
    /// The session token or world run is no longer current.
    SessionGone,
    /// The position exceeds the configured main-plus-extras range.
    PositionUnavailable,
}

/// Result of opening a selected or explicit vault position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultOpen {
    /// The row exists and was read in the same transaction as selection.
    Opened(VaultSummary),
    /// The session token or world run is no longer current.
    SessionGone,
    /// The position exceeds the configured main-plus-extras range.
    PositionUnavailable,
}

/// Result of reading the account's selected vault without creating it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultLoad {
    /// The selected vault exists and belongs to the session account.
    Loaded(VaultSummary),
    /// No row exists for the selected position.
    Missing,
    /// The session token or world run is no longer current.
    SessionGone,
    /// The persisted selected position exceeds the configured range.
    PositionUnavailable,
}

impl Database {
    /// Persists a vault selection while the token's world run still owns its world.
    pub async fn select_vault(
        &self,
        run: RunId,
        token: SessionToken,
        position: VaultPosition,
        extra_count: u16,
    ) -> Result<VaultSelection, StorageError> {
        let mut transaction = self.lock_transaction("select_vault").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, token, "select_vault").await? else {
            return Ok(VaultSelection::SessionGone);
        };
        let Some(position) = checked_position(position, extra_count) else {
            return Ok(VaultSelection::PositionUnavailable);
        };
        sqlx::query!(
            "UPDATE accounts SET selected_vault_position = $2 WHERE id = $1",
            account.0,
            position
        )
        .execute(&mut *transaction)
        .await
        .map_err(|error| classify("select_vault", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("select_vault", &error))?;
        Ok(VaultSelection::Selected)
    }

    /// Creates a missing account vault and persists its selection atomically.
    pub async fn open_vault(
        &self,
        run: RunId,
        token: SessionToken,
        position: VaultPosition,
        extra_count: u16,
    ) -> Result<VaultOpen, StorageError> {
        let mut transaction = self.lock_transaction("open_vault").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, token, "open_vault").await? else {
            return Ok(VaultOpen::SessionGone);
        };
        let Some(position) = checked_position(position, extra_count) else {
            return Ok(VaultOpen::PositionUnavailable);
        };
        create_if_missing(&mut transaction, account.0, position).await?;
        let Some(vault) = read_vault(&mut transaction, account.0, position, "open_vault").await? else {
            return Err(StorageError::Failed(
                "open_vault: inserted vault row could not be read".into(),
            ));
        };
        sqlx::query!(
            "UPDATE accounts SET selected_vault_position = $2 WHERE id = $1",
            account.0,
            position
        )
        .execute(&mut *transaction)
        .await
        .map_err(|error| classify("open_vault", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("open_vault", &error))?;
        Ok(VaultOpen::Opened(vault))
    }

    /// Loads the account's persisted selection and creates its row if it is missing.
    pub async fn open_selected_vault(
        &self,
        run: RunId,
        token: SessionToken,
        extra_count: u16,
    ) -> Result<VaultOpen, StorageError> {
        let mut transaction = self.lock_transaction("open_selected_vault").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, token, "open_selected_vault").await?
        else {
            return Ok(VaultOpen::SessionGone);
        };
        let position = selected_position(&mut transaction, account.0, "open_selected_vault").await?;
        let Some(position) = checked_position(position, extra_count) else {
            return Ok(VaultOpen::PositionUnavailable);
        };
        create_if_missing(&mut transaction, account.0, position).await?;
        let Some(vault) = read_vault(&mut transaction, account.0, position, "open_selected_vault").await? else {
            return Err(StorageError::Failed(
                "open_selected_vault: inserted vault row could not be read".into(),
            ));
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify("open_selected_vault", &error))?;
        Ok(VaultOpen::Opened(vault))
    }

    /// Reads the selected vault without treating query failures as a missing row.
    pub async fn load_selected_vault(
        &self,
        run: RunId,
        token: SessionToken,
        extra_count: u16,
    ) -> Result<VaultLoad, StorageError> {
        let mut transaction = self.lock_transaction("load_selected_vault").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, token, "load_selected_vault").await?
        else {
            return Ok(VaultLoad::SessionGone);
        };
        let position = selected_position(&mut transaction, account.0, "load_selected_vault").await?;
        let Some(position) = checked_position(position, extra_count) else {
            return Ok(VaultLoad::PositionUnavailable);
        };
        let vault = read_vault(&mut transaction, account.0, position, "load_selected_vault").await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("load_selected_vault", &error))?;
        Ok(vault.map_or(VaultLoad::Missing, VaultLoad::Loaded))
    }
}

fn checked_position(position: VaultPosition, extra_count: u16) -> Option<i16> {
    (position.0 <= extra_count)
        .then(|| i16::try_from(position.0).ok())
        .flatten()
}

async fn selected_position(
    connection: &mut PgConnection,
    account: i64,
    operation: &str,
) -> Result<VaultPosition, StorageError> {
    let position = sqlx::query_scalar!("SELECT selected_vault_position FROM accounts WHERE id = $1", account)
        .fetch_one(connection)
        .await
        .map_err(|error| classify(operation, &error))?;
    Ok(VaultPosition(u16::try_from(position).map_err(|_| {
        StorageError::Failed(format!("{operation}: persisted selected vault position is negative"))
    })?))
}

async fn create_if_missing(connection: &mut PgConnection, account: i64, position: i16) -> Result<(), StorageError> {
    sqlx::query!(
        "INSERT INTO vaults (account_id, position) VALUES ($1, $2) ON CONFLICT (account_id, position) DO NOTHING",
        account,
        position
    )
    .execute(connection)
    .await
    .map_err(|error| classify("open_vault", &error))?;
    Ok(())
}

async fn read_vault(
    connection: &mut PgConnection,
    account: i64,
    position: i16,
    operation: &str,
) -> Result<Option<VaultSummary>, StorageError> {
    let row = sqlx::query!(
        "SELECT position, zen, pin IS NOT NULL AS \"has_pin!\" FROM vaults WHERE account_id = $1 AND position = $2",
        account,
        position,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify(operation, &error))?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(VaultSummary {
        position: VaultPosition(
            u16::try_from(row.position)
                .map_err(|_| StorageError::Failed(format!("{operation}: persisted vault position is negative")))?,
        ),
        zen: u64::try_from(row.zen)
            .map_err(|_| StorageError::Failed(format!("{operation}: persisted vault Zen is negative")))?,
        has_pin: row.has_pin,
    }))
}

#[cfg(test)]
mod tests;
