//! PostgreSQL connections, migrations and queries for the server.

mod accounts;
mod catalog;
mod characters;
mod database;
mod error;
mod ground;
mod item_history;
mod items;
mod operations;
mod population;
mod roles;
mod sessions;
mod vaults;
mod vip;
mod world_changes;
mod worlds;

pub use accounts::{AccountForLogin, AccountId, AccountSummary, Ban, NewAccount};
pub use catalog::{InventoryCatalogError, InventoryCatalogLayout};
pub use characters::{
    CharacterCreationReceipt, CharacterCreationRecovery, CharacterId, CharacterSummary, Creation, DeathPenalty,
    DeathSave, DeathVaultLosses, DeathVaults, DeathWrite, Deletion, NewCharacter, NewCharacterWithItems,
    ReputationSave, Restoration, SaveVersion, StoredCharacter, StoredReputation, StoredSkill, ZenLoss,
};
pub use database::{Database, PendingMigration, PoolLimits, SchemaState};
pub use error::StorageError;
pub use ground::{GroundExpiry, GroundItem, GroundLocation, GroundOperation, GroundReconciliation, GroundTransfer};
pub use item_history::{ItemHistoryCursor, ItemHistoryStep};
pub use items::{
    DurabilityWrite, InvalidRepair, ItemId, ItemSlot, NewItem, RepairCommand, RepairOwner, RepairReconciliation,
    RepairedItem, StoredInventory, StoredItem, StoredItemOption, WearRecovery, WearResult, WearSave,
};
pub use operations::{
    InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, InventoryReconciliation,
    InventoryRecovery, InventoryRejection, InventoryResult, ItemAttributes, ItemExpectation, ItemModification,
    ItemMove, ItemPosition, OperationId, VaultZenChange, ZenChange,
};
pub use population::Population;
pub use roles::{CharacterRole, LockedSessionRole};
pub use sessions::{
    AfterSave, CharacterCondition, CharacterPosition, CharacterSave, Opening, PaidTravel, PositionSave, Recovery,
    SaveResult, Selection, SessionObservation, SessionToken, StatPoints, Takeover, TravelRecovery, TravelResult,
};
pub use vaults::{
    GuardedVaultPinCheck, GuardedVaultPinRequest, VaultBalanceChange, VaultChange, VaultContentsLoad, VaultFeeSource,
    VaultItemExpectation, VaultItemLocation, VaultItemMove, VaultItemState, VaultLoad, VaultOpen, VaultOperation,
    VaultOperationOutcome, VaultOperationRecovery, VaultOperationRejection, VaultOperationResult,
    VaultOperationSnapshot, VaultPinChange, VaultPinChangeResult, VaultPinCheck, VaultPinCheckResult, VaultPinRequest,
    VaultPosition, VaultSelection, VaultSummary,
};
pub use vip::{VipGrant, VipSchedule, VipTerms, VipWindow};
pub use world_changes::WorldChanges;
pub use worlds::{
    Announcement, ListedWorld, Presence, Renewal, RowProblem, RunId, UnreadableWorld, WorldAnnouncement, WorldId,
    WorldList,
};
