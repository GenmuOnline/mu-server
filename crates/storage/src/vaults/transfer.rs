use std::collections::BTreeSet;

use sqlx::{Acquire, PgConnection};
use uuid::Uuid;

use super::{VaultPosition, checked_position};
use crate::error::classify;
use crate::operations::lock_operation;
use crate::sessions::lock_session_account_for_run;
use crate::{
    AccountId, CharacterId, Database, ItemId, ItemSlot, OperationId, RunId, SessionToken, StorageError,
    StoredItemOption,
};

/// The fee source supplied by the gameplay layer after applying its fee policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultFeeSource {
    /// Charge the carried balance.
    Carried,
    /// Charge the vault balance.
    Vault,
}

/// A character backpack or numbered vault item location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultItemLocation {
    /// A local character slot. Vault transfers accept backpack slots only.
    Character(ItemSlot),
    /// A local slot in the selected vault.
    Vault(u8),
}

impl VaultItemLocation {
    fn is_vault(self) -> bool {
        matches!(self, Self::Vault(_))
    }
}

/// A move of one existing item identity between the character and vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultItemMove {
    /// The stable item UUID retained by the move.
    pub id: ItemId,
    /// The expected source location.
    pub from: VaultItemLocation,
    /// The proposed destination location.
    pub to: VaultItemLocation,
    /// Exact attributes the planner observed at the source.
    pub expected: VaultItemExpectation,
}

/// Exact source item content expected by a vault move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultItemExpectation {
    /// Registered item definition.
    pub definition: String,
    /// Upgrade level.
    pub level: u8,
    /// Current durability.
    pub durability: u16,
    /// Persisted item options.
    pub options: Vec<crate::StoredItemOption>,
    /// Registered shared footprint.
    pub size: [u8; 2],
}

/// Expected and proposed balances committed with a vault command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultBalanceChange {
    /// Expected character carried Zen.
    pub expected_carried: u32,
    /// Resulting character carried Zen.
    pub carried: u32,
    /// Expected selected-vault Zen.
    pub expected_vault: u32,
    /// Resulting selected-vault Zen.
    pub vault: u32,
}

/// The requested transfer and fee source selected by gameplay rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultChange {
    /// Moves an item and optionally charges an item-withdrawal fee.
    MoveItem {
        /// Item identity and source/destination slots.
        movement: VaultItemMove,
        /// Fee selected by gameplay; storage never computes it.
        fee: u32,
        /// The balance selected by gameplay to pay the fee.
        fee_source: Option<VaultFeeSource>,
    },
    /// Deposits carried Zen into the vault without a fee.
    DepositZen {
        /// Exact Zen amount to transfer.
        amount: u32,
    },
    /// Withdraws vault Zen and charges the supplied fee.
    WithdrawZen {
        /// Exact Zen amount to transfer.
        amount: u32,
        /// Fee selected by gameplay; storage never computes it.
        fee: u32,
        /// The balance selected by gameplay to pay the fee.
        fee_source: VaultFeeSource,
    },
}

/// An idempotent vault write planned against one selected character and vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultOperation {
    /// Stable request identity reused while its result is uncertain.
    pub id: OperationId,
    /// Character whose backpack and carried balance participate.
    pub character: CharacterId,
    /// Selected account vault position.
    pub vault_position: VaultPosition,
    /// Expected and resulting balances.
    pub balances: VaultBalanceChange,
    /// One item or Zen transfer.
    pub change: VaultChange,
}

/// One item in the full locked character-plus-vault snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultItemState {
    /// Stable item identity.
    pub id: ItemId,
    /// Container and local slot.
    pub location: VaultItemLocation,
    /// Registered shared definition.
    pub definition: String,
    /// Upgrade level.
    pub level: u8,
    /// Current durability.
    pub durability: u16,
    /// Persisted item options.
    pub options: Vec<crate::StoredItemOption>,
    /// Registered width and height in cells.
    pub size: [u8; 2],
    /// Registered client item group.
    pub client_group: u8,
    /// Registered client item number.
    pub client_number: u8,
    /// Optional registered fixed level used by the client representation.
    pub client_level: Option<u8>,
}

impl VaultItemState {
    /// Returns the registered catalog contract used by both storage and world planning.
    pub fn catalog_layout(&self) -> crate::InventoryCatalogLayout<'_> {
        crate::InventoryCatalogLayout {
            definition: &self.definition,
            size: self.size,
            client_group: self.client_group,
            client_number: self.client_number,
            client_level: self.client_level,
        }
    }
}

/// Complete positions, dimensions, lock state and balances for planning one move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultOperationSnapshot {
    /// The active character.
    pub character: CharacterId,
    /// The selected account vault.
    pub vault_position: VaultPosition,
    /// The current character carried Zen.
    pub carried_zen: u32,
    /// The current vault Zen.
    pub vault_zen: u32,
    /// Whether this selected vault currently has a PIN configured.
    pub has_pin: bool,
    /// Whether account or character item edits are locked.
    pub items_locked: bool,
    /// Every owned character item and every item in this vault, with catalog dimensions.
    pub items: Vec<VaultItemState>,
}

/// A rejected vault item or Zen operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultOperationRejection {
    /// A destination slot or rectangle is occupied.
    SlotOccupied,
    /// The expected state or footprint plan is no longer current.
    StateChanged,
    /// Item movement is disabled for this account or character.
    ItemsLocked,
    /// The requested locations, amount, fee source or balances are invalid.
    InvalidChange,
}

/// Persisted result of an accepted or rejected vault write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultOperationOutcome {
    /// The item or balances were committed.
    Applied,
    /// The command was rejected without changing items or balances.
    Rejected(VaultOperationRejection),
}

/// Read-only resolution of a vault operation by its original account and exact command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultOperationRecovery {
    /// No durable receipt exists for this operation ID and command.
    NoReceipt,
    /// The operation ID has a receipt for a different owner or command.
    IdConflict,
    /// The exact durable outcome recorded by the original transaction.
    Resolved(VaultOperationOutcome),
}

/// Result of applying a vault operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultOperationResult {
    /// This exact request ID and command have a durable outcome.
    Resolved(VaultOperationOutcome),
    /// The request ID was already used for another owner or command.
    IdConflict,
    /// The token, run or selected character is not current.
    NotPlaying,
    /// The account did not select this position or its vault row is missing.
    VaultNotSelected,
}

/// Result of loading the selected vault and all item layouts under account and item locks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultContentsLoad {
    /// The complete character-plus-selected-vault snapshot was read successfully.
    Loaded(VaultOperationSnapshot),
    /// The token or world run is no longer current.
    SessionGone,
    /// The session has no active character.
    NotPlaying,
    /// The selected vault position is invalid or its row is missing.
    VaultNotSelected,
}

/// Secret-free action for changing the selected vault PIN.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VaultPinChange {
    /// Set a four-digit numeric PIN.
    Set(u16),
    /// Remove the existing PIN.
    Remove,
}

/// Result of updating a vault PIN independently of item receipts and history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultPinChangeResult {
    /// The PIN change committed.
    Changed,
    /// The session token or world run is no longer current.
    SessionGone,
    /// The current session has no selected character.
    NotPlaying,
    /// The position exceeds the configured main-plus-extras range.
    PositionUnavailable,
    /// The account did not select this position or its vault row is missing.
    VaultNotSelected,
    /// A configured PIN is still locked.
    Locked,
    /// The personal code was not verified by its existing verifier.
    Unauthorized,
    /// The requested PIN is outside the stored four-digit range.
    InvalidPin,
    /// The exact vault interaction expired before the locked write.
    InteractionExpired,
}

/// PIN update input paired with the current verifier and unlock state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VaultPinRequest {
    /// Selected vault position.
    pub position: VaultPosition,
    /// Configured count of positions beyond the main vault.
    pub extra_count: u16,
    /// Set or remove action.
    pub change: VaultPinChange,
    /// Result produced by the existing personal-code verifier.
    pub personal_code_verified: bool,
    /// Whether this live interaction has unlocked the vault.
    pub vault_unlocked: bool,
}

/// PIN mutation tied to the character that opened the interaction window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GuardedVaultPinRequest {
    /// Character captured by the active vault window.
    pub character: CharacterId,
    /// Existing secret-free PIN update action and verifier result.
    pub request: VaultPinRequest,
}

/// PIN attempt paired with the selected account vault position.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VaultPinCheck {
    /// Selected vault position.
    pub position: VaultPosition,
    /// Configured count of positions beyond the main vault.
    pub extra_count: u16,
    /// Four digit candidate, never returned or stored in command history.
    pub pin: u16,
}

/// PIN attempt tied to the character that opened the interaction window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GuardedVaultPinCheck {
    /// Character captured by the active vault window.
    pub character: CharacterId,
    /// Selected vault position and candidate PIN.
    pub check: VaultPinCheck,
}

/// Result of checking a candidate PIN without exposing the stored value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultPinCheckResult {
    /// The selected vault has no configured PIN.
    NoPin,
    /// The selected vault PIN matched.
    Unlocked,
    /// The selected vault has a different PIN.
    WrongPin,
    /// The session token or world run is no longer current.
    SessionGone,
    /// The current session has no selected character.
    NotPlaying,
    /// The selected position is outside its configured range.
    PositionUnavailable,
    /// The candidate is outside the four-digit numeric PIN range.
    InvalidPin,
    /// The exact vault interaction expired before the PIN result was released.
    InteractionExpired,
    /// The account did not select this position or its vault row is missing.
    VaultNotSelected,
}

struct VaultWriteContext {
    account: AccountId,
    vault_id: i64,
}

enum VaultWriteAccess {
    NotPlaying,
    VaultNotSelected,
    Ready(VaultWriteContext),
}

impl Database {
    /// Resolves a prior command without requiring its session or selected vault to remain active.
    pub async fn recover_vault_operation(
        &self,
        account: AccountId,
        operation: &VaultOperation,
    ) -> Result<VaultOperationRecovery, StorageError> {
        let mut transaction = self.lock_transaction("recover_vault_operation").await?;
        lock_operation(&mut transaction, operation.id).await?;
        let command = encode_command(operation, account)?;
        let recovery = match read_receipt(&mut transaction, operation, &command).await? {
            None => VaultOperationRecovery::NoReceipt,
            Some(VaultOperationResult::IdConflict) => VaultOperationRecovery::IdConflict,
            Some(VaultOperationResult::Resolved(outcome)) => VaultOperationRecovery::Resolved(outcome),
            Some(_) => {
                return Err(StorageError::Failed(
                    "recover_vault_operation: invalid receipt result".into(),
                ));
            }
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify("recover_vault_operation", &error))?;
        Ok(recovery)
    }

    /// Checks a PIN against the live selected vault without returning or recording the credential.
    pub async fn check_vault_pin(
        &self,
        run: RunId,
        token: SessionToken,
        check: VaultPinCheck,
    ) -> Result<VaultPinCheckResult, StorageError> {
        if !(1..=9_999).contains(&check.pin) {
            return Ok(VaultPinCheckResult::InvalidPin);
        }
        let mut transaction = self.lock_transaction("check_vault_pin").await?;
        let vault = match lock_pin_context(
            &mut transaction,
            run,
            token,
            VaultPinRequest {
                position: check.position,
                extra_count: check.extra_count,
                change: VaultPinChange::Remove,
                personal_code_verified: false,
                vault_unlocked: false,
            },
            None,
        )
        .await?
        {
            VaultPinAccess::MissingSession => return Ok(VaultPinCheckResult::SessionGone),
            VaultPinAccess::InvalidPosition => return Ok(VaultPinCheckResult::PositionUnavailable),
            VaultPinAccess::NotPlaying => return Ok(VaultPinCheckResult::NotPlaying),
            VaultPinAccess::VaultMissing => return Ok(VaultPinCheckResult::VaultNotSelected),
            VaultPinAccess::Ready(vault_id) => vault_id,
        };
        read_pin_attempt(&mut transaction, vault, check.pin).await
    }

    /// Checks a PIN and releases its result only while the captured interaction remains live.
    pub async fn check_vault_pin_guarded(
        &self,
        run: RunId,
        token: SessionToken,
        authorization: GuardedVaultPinCheck,
        still_current: impl FnOnce() -> bool,
    ) -> Result<VaultPinCheckResult, StorageError> {
        let check = authorization.check;
        if !(1..=9_999).contains(&check.pin) {
            return Ok(VaultPinCheckResult::InvalidPin);
        }
        let mut transaction = self.lock_transaction("check_vault_pin_guarded").await?;
        let vault = match lock_pin_context(
            &mut transaction,
            run,
            token,
            VaultPinRequest {
                position: check.position,
                extra_count: check.extra_count,
                change: VaultPinChange::Remove,
                personal_code_verified: false,
                vault_unlocked: false,
            },
            Some(authorization.character),
        )
        .await?
        {
            VaultPinAccess::MissingSession => return Ok(VaultPinCheckResult::SessionGone),
            VaultPinAccess::InvalidPosition => return Ok(VaultPinCheckResult::PositionUnavailable),
            VaultPinAccess::NotPlaying => return Ok(VaultPinCheckResult::NotPlaying),
            VaultPinAccess::VaultMissing => return Ok(VaultPinCheckResult::VaultNotSelected),
            VaultPinAccess::Ready(vault_id) => vault_id,
        };
        let attempt = read_pin_attempt(&mut transaction, vault, check.pin).await?;
        if !still_current() {
            return Ok(VaultPinCheckResult::InteractionExpired);
        }
        Ok(attempt)
    }

    /// Loads every owned character item and selected vault item with shared catalog dimensions.
    pub async fn load_selected_vault_contents(
        &self,
        run: RunId,
        token: SessionToken,
        extra_count: u16,
    ) -> Result<VaultContentsLoad, StorageError> {
        let mut transaction = self.lock_transaction("load_selected_vault_contents").await?;
        let Some(account) =
            lock_session_account_for_run(&mut transaction, run, token, "load_selected_vault_contents").await?
        else {
            return Ok(VaultContentsLoad::SessionGone);
        };
        let Some(character) = current_character(&mut transaction, account).await? else {
            return Ok(VaultContentsLoad::NotPlaying);
        };
        if !lock_character(&mut transaction, account, token, character).await? {
            return Ok(VaultContentsLoad::NotPlaying);
        }
        let position = selected_vault_position(&mut transaction, account, extra_count).await?;
        let Some((position, vault_id)) = position else {
            return Ok(VaultContentsLoad::VaultNotSelected);
        };
        lock_item_rows(&mut transaction, character, vault_id).await?;
        let snapshot = read_snapshot(&mut transaction, character, VaultPosition::new(position), vault_id).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("load_selected_vault_contents", &error))?;
        Ok(VaultContentsLoad::Loaded(snapshot))
    }

    /// Applies one account-owned item or Zen transfer under session and container locks.
    pub async fn apply_vault_operation(
        &self,
        run: RunId,
        token: SessionToken,
        operation: &VaultOperation,
        still_current: impl FnOnce(&VaultOperationSnapshot) -> bool,
    ) -> Result<VaultOperationResult, StorageError> {
        let mut transaction = self.lock_transaction("apply_vault_operation").await?;
        lock_operation(&mut transaction, operation.id).await?;
        let context = match lock_operation_context(&mut transaction, run, token, operation).await? {
            VaultWriteAccess::NotPlaying => return Ok(VaultOperationResult::NotPlaying),
            VaultWriteAccess::VaultNotSelected => return Ok(VaultOperationResult::VaultNotSelected),
            VaultWriteAccess::Ready(context) => context,
        };
        let command = encode_command(operation, context.account)?;
        if let Some(receipt) = read_receipt(&mut transaction, operation, &command).await? {
            transaction
                .commit()
                .await
                .map_err(|error| classify("apply_vault_operation", &error))?;
            return Ok(receipt);
        }
        let outcome = plan_and_apply(&mut transaction, operation, context.vault_id, still_current).await?;
        record_receipt(&mut transaction, operation, &command, outcome).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("apply_vault_operation", &error))?;
        Ok(VaultOperationResult::Resolved(outcome))
    }

    /// Changes the selected vault PIN after the existing personal-code verifier authorizes it.
    pub async fn update_vault_pin(
        &self,
        run: RunId,
        token: SessionToken,
        request: VaultPinRequest,
    ) -> Result<VaultPinChangeResult, StorageError> {
        let mut transaction = self.lock_transaction("update_vault_pin").await?;
        let result = update_pin(&mut transaction, run, token, request).await?;
        if result != VaultPinChangeResult::Changed {
            return Ok(result);
        }
        transaction
            .commit()
            .await
            .map_err(|error| classify("update_vault_pin", &error))?;
        Ok(result)
    }

    /// Updates a vault PIN only while its captured character and interaction remain current.
    pub async fn update_vault_pin_guarded(
        &self,
        run: RunId,
        token: SessionToken,
        authorization: GuardedVaultPinRequest,
        still_current: impl FnOnce() -> bool,
    ) -> Result<VaultPinChangeResult, StorageError> {
        let mut transaction = self.lock_transaction("update_vault_pin_guarded").await?;
        let request = authorization.request;
        let vault_id =
            match lock_pin_context(&mut transaction, run, token, request, Some(authorization.character)).await? {
                VaultPinAccess::MissingSession => return Ok(VaultPinChangeResult::SessionGone),
                VaultPinAccess::InvalidPosition => return Ok(VaultPinChangeResult::PositionUnavailable),
                VaultPinAccess::NotPlaying => return Ok(VaultPinChangeResult::NotPlaying),
                VaultPinAccess::VaultMissing => return Ok(VaultPinChangeResult::VaultNotSelected),
                VaultPinAccess::Ready(vault_id) => vault_id,
            };
        if !still_current() {
            return Ok(VaultPinChangeResult::InteractionExpired);
        }
        let result = persist_pin(&mut transaction, vault_id, request).await?;
        if result != VaultPinChangeResult::Changed {
            return Ok(result);
        }
        transaction
            .commit()
            .await
            .map_err(|error| classify("update_vault_pin_guarded", &error))?;
        Ok(result)
    }
}

async fn current_character(
    connection: &mut PgConnection,
    account: AccountId,
) -> Result<Option<CharacterId>, StorageError> {
    sqlx::query_scalar!(
        "SELECT character_id FROM account_sessions WHERE account_id = $1 AND character_id IS NOT NULL",
        account.0,
    )
    .fetch_optional(connection)
    .await
    .map(|id| id.flatten().map(CharacterId))
    .map_err(|error| classify("read_vault_character", &error))
}

async fn selected_vault_position(
    connection: &mut PgConnection,
    account: AccountId,
    extra_count: u16,
) -> Result<Option<(u16, i64)>, StorageError> {
    let position = sqlx::query_scalar!("SELECT selected_vault_position FROM accounts WHERE id = $1", account.0,)
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| classify("read_selected_vault_position", &error))?;
    let position = u16::try_from(position)
        .ok()
        .map(VaultPosition::new)
        .filter(|position| checked_position(*position, extra_count).is_some());
    let Some(position) = position else { return Ok(None) };
    let Some(vault_id) = lock_selected_vault(connection, account, position).await? else {
        return Ok(None);
    };
    Ok(Some((position.number(), vault_id)))
}

async fn lock_item_rows(
    connection: &mut PgConnection,
    character: CharacterId,
    vault_id: i64,
) -> Result<(), StorageError> {
    sqlx::query!(
        "SELECT id FROM items WHERE character_id = $1 OR vault_id = $2 ORDER BY id FOR UPDATE",
        character.0,
        vault_id,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_vault_contents", &error))?;
    Ok(())
}

async fn lock_playing_character(
    connection: &mut PgConnection,
    account: AccountId,
    token: SessionToken,
) -> Result<bool, StorageError> {
    let character = sqlx::query_scalar!(
        "SELECT characters.id FROM account_sessions
         JOIN characters ON characters.id = account_sessions.character_id
         WHERE account_sessions.account_id = $1 AND account_sessions.token = $2
           AND characters.deleted_at IS NULL
         FOR NO KEY UPDATE OF characters",
        account.0,
        token.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("lock_vault_pin_character", &error))?;
    Ok(character.is_some())
}

async fn lock_operation_context(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    operation: &VaultOperation,
) -> Result<VaultWriteAccess, StorageError> {
    let Some(account) = lock_session_account_for_run(connection, run, token, "apply_vault_operation").await? else {
        return Ok(VaultWriteAccess::NotPlaying);
    };
    if !lock_character(connection, account, token, operation.character).await? {
        return Ok(VaultWriteAccess::NotPlaying);
    }
    let Some(vault_id) = lock_selected_vault(connection, account, operation.vault_position).await? else {
        return Ok(VaultWriteAccess::VaultNotSelected);
    };
    Ok(VaultWriteAccess::Ready(VaultWriteContext { account, vault_id }))
}

async fn plan_and_apply(
    connection: &mut PgConnection,
    operation: &VaultOperation,
    vault_id: i64,
    still_current: impl FnOnce(&VaultOperationSnapshot) -> bool,
) -> Result<VaultOperationOutcome, StorageError> {
    lock_container_items(connection, operation, vault_id).await?;
    let snapshot = read_snapshot(connection, operation.character, operation.vault_position, vault_id).await?;
    if let Err(rejection) = validate_snapshot(operation, &snapshot, still_current) {
        return Ok(VaultOperationOutcome::Rejected(rejection));
    }
    match apply_change(connection, operation, vault_id).await? {
        WriteResult::Applied => Ok(VaultOperationOutcome::Applied),
        WriteResult::SlotOccupied => Ok(VaultOperationOutcome::Rejected(VaultOperationRejection::SlotOccupied)),
    }
}

fn validate_snapshot(
    operation: &VaultOperation,
    snapshot: &VaultOperationSnapshot,
    still_current: impl FnOnce(&VaultOperationSnapshot) -> bool,
) -> Result<(), VaultOperationRejection> {
    if !balances_match(&operation.balances, snapshot) {
        return Err(VaultOperationRejection::StateChanged);
    }
    if snapshot.items_locked {
        return Err(VaultOperationRejection::ItemsLocked);
    }
    if !still_current(snapshot) {
        return Err(VaultOperationRejection::StateChanged);
    }
    validate_change(operation, snapshot)
}

async fn update_pin(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    request: VaultPinRequest,
) -> Result<VaultPinChangeResult, StorageError> {
    match lock_pin_context(connection, run, token, request, None).await? {
        VaultPinAccess::MissingSession => Ok(VaultPinChangeResult::SessionGone),
        VaultPinAccess::InvalidPosition => Ok(VaultPinChangeResult::PositionUnavailable),
        VaultPinAccess::NotPlaying => Ok(VaultPinChangeResult::NotPlaying),
        VaultPinAccess::VaultMissing => Ok(VaultPinChangeResult::VaultNotSelected),
        VaultPinAccess::Ready(vault_id) => persist_pin(connection, vault_id, request).await,
    }
}

enum VaultPinAccess {
    MissingSession,
    InvalidPosition,
    NotPlaying,
    VaultMissing,
    Ready(i64),
}

async fn lock_pin_context(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    request: VaultPinRequest,
    expected_character: Option<CharacterId>,
) -> Result<VaultPinAccess, StorageError> {
    let Some(account) = lock_session_account_for_run(connection, run, token, "update_vault_pin").await? else {
        return Ok(VaultPinAccess::MissingSession);
    };
    if checked_position(request.position, request.extra_count).is_none() {
        return Ok(VaultPinAccess::InvalidPosition);
    }
    let playing = match expected_character {
        Some(character) => lock_character(connection, account, token, character).await?,
        None => lock_playing_character(connection, account, token).await?,
    };
    if !playing {
        return Ok(VaultPinAccess::NotPlaying);
    }
    Ok(lock_selected_vault(connection, account, request.position)
        .await?
        .map_or(VaultPinAccess::VaultMissing, VaultPinAccess::Ready))
}

async fn read_pin_attempt(
    connection: &mut PgConnection,
    vault_id: i64,
    pin: u16,
) -> Result<VaultPinCheckResult, StorageError> {
    let row = sqlx::query!(
        "SELECT pin IS NULL AS \"no_pin!\", pin = $2 AS \"matches_pin?\" FROM vaults WHERE id = $1",
        vault_id,
        i16::try_from(pin).map_err(|_| StorageError::Failed("check_vault_pin: PIN value is out of range".into()))?,
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("check_vault_pin", &error))?;
    if row.no_pin {
        Ok(VaultPinCheckResult::NoPin)
    } else if row.matches_pin == Some(true) {
        Ok(VaultPinCheckResult::Unlocked)
    } else {
        Ok(VaultPinCheckResult::WrongPin)
    }
}

async fn persist_pin(
    connection: &mut PgConnection,
    vault_id: i64,
    request: VaultPinRequest,
) -> Result<VaultPinChangeResult, StorageError> {
    let has_pin = sqlx::query_scalar!(
        "SELECT pin IS NOT NULL AS \"has_pin!\" FROM vaults WHERE id = $1",
        vault_id
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| classify("read_vault_pin_state", &error))?;
    if has_pin && !request.vault_unlocked {
        return Ok(VaultPinChangeResult::Locked);
    }
    if !request.personal_code_verified {
        return Ok(VaultPinChangeResult::Unauthorized);
    }
    match request.change {
        VaultPinChange::Set(pin) if !(1..=9_999).contains(&pin) => Ok(VaultPinChangeResult::InvalidPin),
        VaultPinChange::Set(pin) => {
            let pin = i16::try_from(pin)
                .map_err(|_| StorageError::Failed("update_vault_pin: PIN value is out of range".into()))?;
            sqlx::query!("UPDATE vaults SET pin = $2 WHERE id = $1", vault_id, pin)
                .execute(&mut *connection)
                .await
                .map_err(|error| classify("update_vault_pin", &error))?;
            Ok(VaultPinChangeResult::Changed)
        }
        VaultPinChange::Remove => {
            sqlx::query!("UPDATE vaults SET pin = NULL WHERE id = $1", vault_id)
                .execute(&mut *connection)
                .await
                .map_err(|error| classify("update_vault_pin", &error))?;
            Ok(VaultPinChangeResult::Changed)
        }
    }
}

const MAX_CARRIED_ZEN: u32 = 2_000_000_000;
const MAX_VAULT_ZEN: u32 = 100_000_000;

async fn lock_character(
    connection: &mut PgConnection,
    account: AccountId,
    token: SessionToken,
    character: CharacterId,
) -> Result<bool, StorageError> {
    let selected = sqlx::query_scalar!(
        "SELECT characters.id FROM characters
         WHERE characters.id = $1 AND characters.account_id = $2 AND characters.deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM account_sessions
                       WHERE account_id = $2 AND token = $3 AND character_id = $1)
         FOR NO KEY UPDATE",
        character.0,
        account.0,
        token.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("lock_vault_character", &error))?;
    Ok(selected.is_some())
}

async fn lock_selected_vault(
    connection: &mut PgConnection,
    account: AccountId,
    position: VaultPosition,
) -> Result<Option<i64>, StorageError> {
    let Some(position) = checked_position(position, 32_767) else {
        return Ok(None);
    };
    let id = sqlx::query_scalar!(
        "SELECT vaults.id FROM vaults JOIN accounts ON accounts.id = vaults.account_id
         WHERE vaults.account_id = $1 AND vaults.position = $2
           AND accounts.selected_vault_position = $2
         FOR UPDATE OF vaults",
        account.0,
        position,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("lock_vault", &error))?;
    Ok(id)
}

async fn lock_container_items(
    connection: &mut PgConnection,
    operation: &VaultOperation,
    vault_id: i64,
) -> Result<(), StorageError> {
    let requested = match &operation.change {
        VaultChange::MoveItem { movement, .. } => Some(movement.id.0),
        VaultChange::DepositZen { .. } | VaultChange::WithdrawZen { .. } => None,
    };
    sqlx::query!(
        "SELECT id FROM items WHERE character_id = $1 OR vault_id = $2 OR id = $3 ORDER BY id FOR UPDATE",
        operation.character.0,
        vault_id,
        requested,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_vault_items", &error))?;
    Ok(())
}

async fn read_snapshot(
    connection: &mut PgConnection,
    character: CharacterId,
    vault_position: VaultPosition,
    vault_id: i64,
) -> Result<VaultOperationSnapshot, StorageError> {
    let rows = sqlx::query_as!(
        VaultSnapshotRow,
        r#"SELECT characters.zen AS carried_zen,
                  (characters.has_items_locked OR accounts.has_items_locked) AS "items_locked!",
                  vaults.zen AS vault_zen,
                  (vaults.pin IS NOT NULL) AS "has_pin!",
                  items.id AS "item_id?", items.location AS "location?", items.slot AS "slot?",
                  items.definition AS "definition?", items.level AS "level?", items.durability AS "durability?",
                  layouts.width AS "width?", layouts.height AS "height?",
                  layouts.client_group AS "client_group?", layouts.client_number AS "client_number?",
                  layouts.client_level AS "client_level?",
                  item_options.definition AS "option_definition?", item_options.rank AS "option_rank?"
           FROM characters
           JOIN accounts ON accounts.id = characters.account_id
           JOIN vaults ON vaults.account_id = accounts.id
           LEFT JOIN items ON items.character_id = characters.id OR items.vault_id = vaults.id
           LEFT JOIN inventory_catalog_layouts layouts ON layouts.definition = items.definition
           LEFT JOIN item_options ON item_options.item_id = items.id
           WHERE characters.id = $1 AND vaults.id = $2
           ORDER BY items.id, item_options.definition"#,
        character.0,
        vault_id,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("read_vault_snapshot", &error))?;
    let first = rows
        .first()
        .ok_or_else(|| StorageError::Failed("read_vault_snapshot: locked owner disappeared".into()))?;
    let carried_zen = read_balance("characters.zen", first.carried_zen)?;
    let vault_zen = read_balance("vaults.zen", first.vault_zen)?;
    let has_pin = first.has_pin;
    let items_locked = first.items_locked;
    let items = read_item_states(rows)?;
    Ok(VaultOperationSnapshot {
        character,
        vault_position,
        carried_zen,
        vault_zen,
        has_pin,
        items_locked,
        items,
    })
}

struct VaultSnapshotRow {
    carried_zen: i64,
    items_locked: bool,
    vault_zen: i64,
    has_pin: bool,
    item_id: Option<Uuid>,
    location: Option<String>,
    slot: Option<i16>,
    definition: Option<String>,
    level: Option<i16>,
    durability: Option<i32>,
    width: Option<i16>,
    height: Option<i16>,
    client_group: Option<i16>,
    client_number: Option<i16>,
    client_level: Option<i16>,
    option_definition: Option<String>,
    option_rank: Option<i16>,
}

fn read_item_states(rows: Vec<VaultSnapshotRow>) -> Result<Vec<VaultItemState>, StorageError> {
    let mut items = Vec::new();
    for row in rows {
        add_snapshot_item(&mut items, row)?;
    }
    Ok(items)
}

fn add_snapshot_item(items: &mut Vec<VaultItemState>, row: VaultSnapshotRow) -> Result<(), StorageError> {
    let Some(id) = row.item_id else { return Ok(()) };
    if items.last().is_none_or(|item| item.id != ItemId(id)) {
        items.push(new_snapshot_item(id, &row)?);
    }
    if let Some(definition) = row.option_definition {
        let rank = read_attribute("item_options.rank", row.option_rank)?;
        items
            .last_mut()
            .ok_or_else(|| StorageError::Failed("read_vault_snapshot: option row has no item".into()))?
            .options
            .push(StoredItemOption { definition, rank });
    }
    Ok(())
}

fn new_snapshot_item(id: Uuid, row: &VaultSnapshotRow) -> Result<VaultItemState, StorageError> {
    let location = read_item_location(
        required(&row.location, "items.location")?,
        *required(&row.slot, "items.slot")?,
    )?;
    let size = [
        read_dimension(*required(&row.width, "catalog width")?)?,
        read_dimension(*required(&row.height, "catalog height")?)?,
    ];
    Ok(VaultItemState {
        id: ItemId(id),
        location,
        definition: required(&row.definition, "items.definition")?.clone(),
        level: read_attribute("items.level", row.level)?,
        durability: read_durability(row.durability)?,
        options: Vec::new(),
        size,
        client_group: read_attribute("inventory_catalog_layouts.client_group", row.client_group)?,
        client_number: read_attribute("inventory_catalog_layouts.client_number", row.client_number)?,
        client_level: row
            .client_level
            .map(|level| read_attribute("inventory_catalog_layouts.client_level", Some(level)))
            .transpose()?,
    })
}

fn required<'a, T>(value: &'a Option<T>, field: &str) -> Result<&'a T, StorageError> {
    value
        .as_ref()
        .ok_or_else(|| StorageError::Failed(format!("read_vault_snapshot: missing {field}")))
}

fn read_balance(column: &str, balance: i64) -> Result<u32, StorageError> {
    u32::try_from(balance).map_err(|_| StorageError::Failed(format!("read_vault_snapshot: {column} is out of range")))
}

fn read_dimension(dimension: i16) -> Result<u8, StorageError> {
    u8::try_from(dimension)
        .ok()
        .filter(|dimension| *dimension > 0)
        .ok_or_else(|| StorageError::Failed("read_vault_snapshot: shared item dimensions are invalid".into()))
}

fn read_attribute(column: &str, value: Option<i16>) -> Result<u8, StorageError> {
    value
        .and_then(|number| u8::try_from(number).ok())
        .ok_or_else(|| StorageError::Failed(format!("read_vault_snapshot: {column} is out of range")))
}

fn read_durability(value: Option<i32>) -> Result<u16, StorageError> {
    value
        .and_then(|number| u16::try_from(number).ok())
        .ok_or_else(|| StorageError::Failed("read_vault_snapshot: items.durability is out of range".into()))
}

fn read_item_location(location: &str, slot: i16) -> Result<VaultItemLocation, StorageError> {
    match location {
        "equipment" => Ok(VaultItemLocation::Character(ItemSlot::Equipment(read_slot(slot)?))),
        "inventory" => Ok(VaultItemLocation::Character(ItemSlot::Inventory(read_slot(slot)?))),
        "vault" => Ok(VaultItemLocation::Vault(read_slot(slot)?)),
        other => Err(StorageError::Failed(format!(
            "read_vault_snapshot: unsupported item location {other}"
        ))),
    }
}

fn read_slot(slot: i16) -> Result<u8, StorageError> {
    u8::try_from(slot).map_err(|_| StorageError::Failed("read_vault_snapshot: item slot is out of range".into()))
}

fn balances_match(change: &VaultBalanceChange, snapshot: &VaultOperationSnapshot) -> bool {
    change.expected_carried == snapshot.carried_zen
        && change.expected_vault == snapshot.vault_zen
        && change.expected_carried <= MAX_CARRIED_ZEN
        && change.expected_vault <= MAX_VAULT_ZEN
        && change.carried <= MAX_CARRIED_ZEN
        && change.vault <= MAX_VAULT_ZEN
}

fn validate_change(
    operation: &VaultOperation,
    snapshot: &VaultOperationSnapshot,
) -> Result<(), VaultOperationRejection> {
    match &operation.change {
        VaultChange::MoveItem {
            movement,
            fee,
            fee_source,
        } => validate_item_move(movement, *fee, *fee_source, &operation.balances, snapshot),
        VaultChange::DepositZen { amount } => validate_zen_deposit(*amount, &operation.balances),
        VaultChange::WithdrawZen {
            amount,
            fee,
            fee_source,
        } => validate_zen_withdrawal(*amount, *fee, *fee_source, &operation.balances),
    }
}

fn validate_item_move(
    movement: &VaultItemMove,
    fee: u32,
    fee_source: Option<VaultFeeSource>,
    balances: &VaultBalanceChange,
    snapshot: &VaultOperationSnapshot,
) -> Result<(), VaultOperationRejection> {
    if !valid_item_endpoints(movement.from, movement.to) {
        return Err(VaultOperationRejection::InvalidChange);
    }
    let Some(source) = snapshot
        .items
        .iter()
        .find(|item| item.id == movement.id && item.location == movement.from)
    else {
        return Err(VaultOperationRejection::StateChanged);
    };
    if !matches_expected_item(source, &movement.expected) {
        return Err(VaultOperationRejection::StateChanged);
    }
    if snapshot
        .items
        .iter()
        .any(|item| item.id != movement.id && item.location == movement.to)
    {
        return Err(VaultOperationRejection::SlotOccupied);
    }
    if movement.from.is_vault() {
        validate_item_withdrawal_fee(fee, fee_source, balances)
    } else if fee == 0 && fee_source.is_none() && balances_unchanged(balances) {
        Ok(())
    } else {
        Err(VaultOperationRejection::InvalidChange)
    }
}

fn matches_expected_item(item: &VaultItemState, expected: &VaultItemExpectation) -> bool {
    item.definition == expected.definition
        && item.level == expected.level
        && item.durability == expected.durability
        && item.size == expected.size
        && same_options(&item.options, &expected.options)
}

fn same_options(left: &[StoredItemOption], right: &[StoredItemOption]) -> bool {
    left.len() == right.len() && left.iter().all(|option| right.iter().any(|other| other == option))
}

fn valid_item_endpoints(from: VaultItemLocation, to: VaultItemLocation) -> bool {
    match (from, to) {
        (VaultItemLocation::Character(ItemSlot::Inventory(source)), VaultItemLocation::Vault(destination)) => {
            source < 64 && destination < 120
        }
        (VaultItemLocation::Vault(source), VaultItemLocation::Character(ItemSlot::Inventory(destination))) => {
            source < 120 && destination < 64
        }
        _ => false,
    }
}

fn validate_item_withdrawal_fee(
    fee: u32,
    fee_source: Option<VaultFeeSource>,
    balances: &VaultBalanceChange,
) -> Result<(), VaultOperationRejection> {
    if fee == 0 {
        return if fee_source.is_none() && balances_unchanged(balances) {
            Ok(())
        } else {
            Err(VaultOperationRejection::InvalidChange)
        };
    }
    let source = choose_fee_source(balances.expected_carried, balances.expected_vault, fee);
    let Some(source) = source else {
        return Err(VaultOperationRejection::InvalidChange);
    };
    if fee_source != Some(source) {
        return Err(VaultOperationRejection::InvalidChange);
    }
    validate_fee_result(balances, fee, source)
}

fn validate_zen_deposit(amount: u32, balances: &VaultBalanceChange) -> Result<(), VaultOperationRejection> {
    let carried = balances.expected_carried.checked_sub(amount);
    let vault = balances.expected_vault.checked_add(amount);
    if amount == 0 || carried != Some(balances.carried) || vault != Some(balances.vault) {
        return Err(VaultOperationRejection::InvalidChange);
    }
    Ok(())
}

fn validate_zen_withdrawal(
    amount: u32,
    fee: u32,
    fee_source: VaultFeeSource,
    balances: &VaultBalanceChange,
) -> Result<(), VaultOperationRejection> {
    if amount == 0 {
        return Err(VaultOperationRejection::InvalidChange);
    }
    let carried = balances.expected_carried.checked_add(amount);
    let vault = balances.expected_vault.checked_sub(amount);
    let (Some(carried), Some(vault)) = (carried, vault) else {
        return Err(VaultOperationRejection::InvalidChange);
    };
    if carried > MAX_CARRIED_ZEN {
        return Err(VaultOperationRejection::InvalidChange);
    }
    let preferred = choose_fee_source(carried, vault, fee);
    if preferred != Some(fee_source) {
        return Err(VaultOperationRejection::InvalidChange);
    }
    let after_transfer = VaultBalanceChange {
        expected_carried: carried,
        carried: balances.carried,
        expected_vault: vault,
        vault: balances.vault,
    };
    validate_fee_result(&after_transfer, fee, fee_source)
}

fn choose_fee_source(carried: u32, vault: u32, fee: u32) -> Option<VaultFeeSource> {
    if carried > fee {
        Some(VaultFeeSource::Carried)
    } else if vault > fee {
        Some(VaultFeeSource::Vault)
    } else {
        None
    }
}

fn validate_fee_result(
    balances: &VaultBalanceChange,
    fee: u32,
    source: VaultFeeSource,
) -> Result<(), VaultOperationRejection> {
    let expected = match source {
        VaultFeeSource::Carried => (
            balances.expected_carried.checked_sub(fee),
            Some(balances.expected_vault),
        ),
        VaultFeeSource::Vault => (
            Some(balances.expected_carried),
            balances.expected_vault.checked_sub(fee),
        ),
    };
    if expected == (Some(balances.carried), Some(balances.vault)) {
        Ok(())
    } else {
        Err(VaultOperationRejection::InvalidChange)
    }
}

fn balances_unchanged(balances: &VaultBalanceChange) -> bool {
    balances.expected_carried == balances.carried && balances.expected_vault == balances.vault
}

fn encode_command(operation: &VaultOperation, account: AccountId) -> Result<Vec<u8>, StorageError> {
    if operation.id.0.get_version_num() != 7 {
        return Err(StorageError::Failed(
            "vault_operation: requires an operation UUIDv7".into(),
        ));
    }
    let mut command = vec![1];
    command.extend(account.0.to_be_bytes());
    command.extend(operation.character.0.to_be_bytes());
    command.extend(operation.vault_position.number().to_be_bytes());
    for balance in [
        operation.balances.expected_carried,
        operation.balances.carried,
        operation.balances.expected_vault,
        operation.balances.vault,
    ] {
        command.extend(balance.to_be_bytes());
    }
    match &operation.change {
        VaultChange::MoveItem {
            movement,
            fee,
            fee_source,
        } => {
            command.push(0);
            command.extend(movement.id.0.as_bytes());
            encode_location(&mut command, movement.from);
            encode_location(&mut command, movement.to);
            encode_item_expectation(&mut command, &movement.expected)?;
            command.extend(fee.to_be_bytes());
            encode_fee_source(&mut command, *fee_source);
        }
        VaultChange::DepositZen { amount } => {
            command.push(1);
            command.extend(amount.to_be_bytes());
        }
        VaultChange::WithdrawZen {
            amount,
            fee,
            fee_source,
        } => {
            command.push(2);
            command.extend(amount.to_be_bytes());
            command.extend(fee.to_be_bytes());
            encode_fee_source(&mut command, Some(*fee_source));
        }
    }
    Ok(command)
}

fn encode_item_expectation(command: &mut Vec<u8>, item: &VaultItemExpectation) -> Result<(), StorageError> {
    if !valid_item_name(&item.definition) || !valid_options(&item.options) || item.size.contains(&0) {
        return Err(StorageError::Failed(
            "vault_operation: item expectation is invalid".into(),
        ));
    }
    encode_text(command, &item.definition)?;
    command.extend([item.level]);
    command.extend(item.durability.to_be_bytes());
    command.extend(item.size);
    let mut options: Vec<_> = item.options.iter().collect();
    options.sort_unstable_by_key(|option| (&option.definition, option.rank));
    command.extend(
        u32::try_from(options.len())
            .map_err(|_| StorageError::Failed("vault_operation: too many item options".into()))?
            .to_be_bytes(),
    );
    for option in options {
        encode_text(command, &option.definition)?;
        command.push(option.rank);
    }
    Ok(())
}

fn encode_text(command: &mut Vec<u8>, value: &str) -> Result<(), StorageError> {
    let length = u32::try_from(value.len())
        .map_err(|_| StorageError::Failed("vault_operation: command text is too large".into()))?;
    command.extend(length.to_be_bytes());
    command.extend(value.as_bytes());
    Ok(())
}

fn valid_options(options: &[StoredItemOption]) -> bool {
    let mut unique = BTreeSet::new();
    options
        .iter()
        .all(|option| option.rank > 0 && valid_item_name(&option.definition) && unique.insert(&option.definition))
}

fn valid_item_name(value: &str) -> bool {
    value.as_bytes().split_first().is_some_and(|(first, rest)| {
        first.is_ascii_lowercase()
            && rest
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
    })
}

fn encode_location(command: &mut Vec<u8>, location: VaultItemLocation) {
    match location {
        VaultItemLocation::Character(ItemSlot::Equipment(slot)) => command.extend([0, slot]),
        VaultItemLocation::Character(ItemSlot::Inventory(slot)) => command.extend([1, slot]),
        VaultItemLocation::Vault(slot) => command.extend([2, slot]),
    }
}

fn encode_fee_source(command: &mut Vec<u8>, source: Option<VaultFeeSource>) {
    command.push(match source {
        None => 0,
        Some(VaultFeeSource::Carried) => 1,
        Some(VaultFeeSource::Vault) => 2,
    });
}

async fn read_receipt(
    connection: &mut PgConnection,
    operation: &VaultOperation,
    command: &[u8],
) -> Result<Option<VaultOperationResult>, StorageError> {
    let row = sqlx::query!(
        "SELECT kind, character_ids, command, outcome, created_items FROM applied_operations WHERE id = $1",
        operation.id.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("read_vault_receipt", &error))?;
    let Some(row) = row else { return Ok(None) };
    if row.kind != "vault" || row.character_ids != [operation.character.0] || row.command != command {
        return Ok(Some(VaultOperationResult::IdConflict));
    }
    if !row.created_items.is_empty() {
        return Err(StorageError::Failed(
            "read_vault_receipt: vault receipt has created item identities".into(),
        ));
    }
    let outcome = match row.outcome.as_str() {
        "applied" => VaultOperationOutcome::Applied,
        "slot_occupied" => VaultOperationOutcome::Rejected(VaultOperationRejection::SlotOccupied),
        "state_changed" => VaultOperationOutcome::Rejected(VaultOperationRejection::StateChanged),
        "items_locked" => VaultOperationOutcome::Rejected(VaultOperationRejection::ItemsLocked),
        "invalid_change" => VaultOperationOutcome::Rejected(VaultOperationRejection::InvalidChange),
        other => {
            return Err(StorageError::Failed(format!(
                "read_vault_receipt: unknown outcome {other}"
            )));
        }
    };
    Ok(Some(VaultOperationResult::Resolved(outcome)))
}

async fn record_receipt(
    connection: &mut PgConnection,
    operation: &VaultOperation,
    command: &[u8],
    outcome: VaultOperationOutcome,
) -> Result<(), StorageError> {
    let outcome = match outcome {
        VaultOperationOutcome::Applied => "applied",
        VaultOperationOutcome::Rejected(VaultOperationRejection::SlotOccupied) => "slot_occupied",
        VaultOperationOutcome::Rejected(VaultOperationRejection::StateChanged) => "state_changed",
        VaultOperationOutcome::Rejected(VaultOperationRejection::ItemsLocked) => "items_locked",
        VaultOperationOutcome::Rejected(VaultOperationRejection::InvalidChange) => "invalid_change",
    };
    sqlx::query!(
        "INSERT INTO applied_operations (id, kind, character_ids, command, outcome)
         VALUES ($1, 'vault', ARRAY[$2]::bigint[], $3, $4)",
        operation.id.0,
        operation.character.0,
        command,
        outcome,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("record_vault_operation", &error))?;
    Ok(())
}

enum WriteResult {
    Applied,
    SlotOccupied,
}

async fn apply_change(
    connection: &mut PgConnection,
    operation: &VaultOperation,
    vault_id: i64,
) -> Result<WriteResult, StorageError> {
    let mut write = connection
        .begin()
        .await
        .map_err(|error| classify("write_vault_operation", &error))?;
    sqlx::query!("SET CONSTRAINTS items_character_location_slot_key, items_vault_slot_key DEFERRED")
        .execute(&mut *write)
        .await
        .map_err(|error| classify("defer_vault_item_slots", &error))?;
    if let VaultChange::MoveItem { movement, .. } = &operation.change {
        move_item(&mut write, operation.id, operation.character, movement, vault_id).await?;
    }
    update_balances(&mut write, operation, vault_id).await?;
    if let Err(error) =
        sqlx::query!("SET CONSTRAINTS items_character_location_slot_key, items_vault_slot_key IMMEDIATE")
            .execute(&mut *write)
            .await
    {
        let constraint = error
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::constraint);
        if !matches!(
            constraint,
            Some("items_character_location_slot_key" | "items_vault_slot_key")
        ) {
            return Err(classify("check_vault_item_slots", &error));
        }
        write
            .rollback()
            .await
            .map_err(|error| classify("reject_vault_operation", &error))?;
        return Ok(WriteResult::SlotOccupied);
    }
    write
        .commit()
        .await
        .map_err(|error| classify("write_vault_operation", &error))?;
    Ok(WriteResult::Applied)
}

async fn move_item(
    connection: &mut PgConnection,
    operation: OperationId,
    character: CharacterId,
    movement: &VaultItemMove,
    vault_id: i64,
) -> Result<(), StorageError> {
    let source = endpoint_values(movement.from, vault_id, character);
    let destination = endpoint_values(movement.to, vault_id, character);
    let definition = update_item_location(connection, movement, source, destination).await?;
    let history = ItemMoveHistory {
        operation,
        item: movement.id,
        definition,
        source,
        destination,
    };
    record_item_move(connection, &history).await
}

async fn update_item_location(
    connection: &mut PgConnection,
    movement: &VaultItemMove,
    source: (Option<i64>, &'static str, Option<i16>, Option<i64>),
    destination: (Option<i64>, &'static str, Option<i16>, Option<i64>),
) -> Result<String, StorageError> {
    let definition = sqlx::query_scalar::<_, String>(
        "UPDATE items SET character_id = $2, location = $3, slot = $4, vault_id = $5
         WHERE id = $1 AND character_id IS NOT DISTINCT FROM $6 AND location = $7
           AND slot IS NOT DISTINCT FROM $8 AND vault_id IS NOT DISTINCT FROM $9
         RETURNING definition",
    )
    .bind(movement.id.0)
    .bind(destination.0)
    .bind(destination.1)
    .bind(destination.2)
    .bind(destination.3)
    .bind(source.0)
    .bind(source.1)
    .bind(source.2)
    .bind(source.3)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| classify("move_vault_item", &error))?;
    required_item_definition(definition)
}

fn required_item_definition(definition: Option<String>) -> Result<String, StorageError> {
    definition.ok_or_else(|| StorageError::Failed("move_vault_item: locked source disappeared".into()))
}

struct ItemMoveHistory {
    operation: OperationId,
    item: ItemId,
    definition: String,
    source: (Option<i64>, &'static str, Option<i16>, Option<i64>),
    destination: (Option<i64>, &'static str, Option<i16>, Option<i64>),
}

async fn record_item_move(connection: &mut PgConnection, history: &ItemMoveHistory) -> Result<(), StorageError> {
    sqlx::query("INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot, from_vault_id, to_character_id, to_location, to_slot, to_vault_id) VALUES ($1, $2, 'moved', $3, $4, $5, $6, $7, $8, $9, $10, $11)")
    .bind(history.operation.0)
    .bind(history.item.0)
    .bind(&history.definition)
    .bind(history.source.0)
    .bind(history.source.1)
    .bind(history.source.2)
    .bind(history.source.3)
    .bind(history.destination.0)
    .bind(history.destination.1)
    .bind(history.destination.2)
    .bind(history.destination.3)
    .execute(connection)
    .await
    .map_err(|error| classify("record_vault_item_move", &error))?;
    Ok(())
}

fn endpoint_values(
    location: VaultItemLocation,
    vault_id: i64,
    character: CharacterId,
) -> (Option<i64>, &'static str, Option<i16>, Option<i64>) {
    match location {
        VaultItemLocation::Character(ItemSlot::Inventory(slot)) => {
            (Some(character.0), "inventory", Some(i16::from(slot)), None)
        }
        VaultItemLocation::Character(ItemSlot::Equipment(slot)) => {
            (Some(character.0), "equipment", Some(i16::from(slot)), None)
        }
        VaultItemLocation::Vault(slot) => (None, "vault", Some(i16::from(slot)), Some(vault_id)),
    }
}

async fn update_balances(
    connection: &mut PgConnection,
    operation: &VaultOperation,
    vault_id: i64,
) -> Result<(), StorageError> {
    let balances = operation.balances;
    let changed = sqlx::query_scalar!(
        "UPDATE characters SET zen = $3 WHERE id = $1 AND zen = $2 RETURNING id",
        operation.character.0,
        i64::from(balances.expected_carried),
        i64::from(balances.carried),
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| classify("update_vault_carried_zen", &error))?;
    if changed.is_none() {
        return Err(StorageError::Failed(
            "update_vault_carried_zen: locked balance changed unexpectedly".into(),
        ));
    }
    let changed = sqlx::query_scalar!(
        "UPDATE vaults SET zen = $3 WHERE id = $1 AND zen = $2 RETURNING id",
        vault_id,
        i64::from(balances.expected_vault),
        i64::from(balances.vault),
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| classify("update_vault_zen", &error))?;
    if changed.is_none() {
        return Err(StorageError::Failed(
            "update_vault_zen: locked balance changed unexpectedly".into(),
        ));
    }
    Ok(())
}
