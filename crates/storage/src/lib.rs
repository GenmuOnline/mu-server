//! The PostgreSQL database: connection, migrations and the queries about accounts, worlds, characters and sessions.

mod accounts;
mod characters;
mod database;
mod error;
mod items;
mod operations;
mod sessions;
mod world_changes;
mod worlds;

pub use accounts::{AccountForLogin, AccountId, AccountSummary, Ban, NewAccount};
pub use characters::{
    CharacterCreationReceipt, CharacterCreationRecovery, CharacterId, CharacterSummary, Creation, Deletion,
    NewCharacter, NewCharacterWithItems, Restoration, SaveVersion, StoredCharacter,
};
pub use database::{Database, PoolLimits};
pub use error::StorageError;
pub use items::{ItemId, ItemSlot, NewItem, StoredInventory, StoredItem, StoredItemOption};
pub use operations::{
    InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, InventoryReconciliation,
    InventoryRecovery, InventoryRejection, InventoryResult, ItemAttributes, ItemModification, ItemMove, ItemPosition,
    OperationId, ZenChange,
};
pub use sessions::{
    AfterSave, CharacterPosition, Opening, PositionSave, Recovery, SaveResult, Selection, SessionObservation,
    SessionToken, Takeover,
};
pub use world_changes::WorldChanges;
pub use worlds::{
    Announcement, ListedWorld, Presence, Renewal, RowProblem, RunId, UnreadableWorld, WorldAnnouncement, WorldId,
    WorldList,
};
