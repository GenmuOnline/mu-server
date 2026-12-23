//! Terrain, movement, visibility and item placement without I/O.
#![deny(missing_docs)]

mod attributes;
mod cell;
mod dice;
mod ground;
pub mod inventory;
pub mod items;
mod monster;
mod npc;
pub mod shop;
mod terrain;
pub mod trade;
mod vault;
mod view;
mod walk;
mod world;

pub use attributes::{ClassCombat, CombatAttributes, CombatRules, CountedHands};
pub use cell::{Cell, Direction};
pub use dice::Dice;
pub use ground::GroundIndex;
pub use inventory::{CharacterSlot, Grid, Inventory, InventoryError, Position, Size};
pub use monster::{
    Attribute, Contribution, Emotion, LifecycleRules, MonsterKind, MonsterRules, Spawn, SpawnFacing,
    accepts_destination, path,
};
pub use npc::{Npc, NpcKind};
pub use terrain::Terrain;
pub use vault::{
    MAX_CARRIED_ZEN, MAX_VAULT_ZEN, VaultFee, VaultFeeSource, VaultPosition, VaultPositions, VaultTransfer,
    VaultTransferError,
};
pub use view::{Fact, GroundSighting, Sighting, VisibilityUpdate};
pub use walk::Path;
pub use world::{
    Arrival, ClassKey, EnterError, Finisher, GroundDropReservation, GroundPickupReservation, Kill, KillId, KillRates,
    Location, MapNumber, MapRules, MonsterId, MonsterSighting, MonsterTarget, OmittedBirth, PlayerId, RelocateError,
    ShareMode, SpawnError, Strike, StrikeOutcome, StrikeRefusal, World,
};
