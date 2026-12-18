//! Prepares a move between a character's equipment and backpack.
use std::hash::Hash;

use thiserror::Error;

use super::equipment::{EquipmentError, EquipmentItem, Wearer, validate_hands, validate_piece};
use super::{CharacterSlot, Grid, Inventory, InventoryError, Position, Size};

/// Origin and destination of a move within one character's inventory.
#[derive(Clone, Copy, Debug)]
pub struct ItemMove {
    /// The item's current slot.
    pub from: CharacterSlot,
    /// The requested slot.
    pub to: CharacterSlot,
}

/// An item found in the current state at the start of a placement.
pub struct PositionedItem<'a, I> {
    /// Identity maintained by the server.
    pub id: I,
    /// The item definition and current instance.
    pub item: EquipmentItem<'a>,
}

/// The validated result to publish after the move commits.
#[derive(Debug)]
pub struct MovePlan<I> {
    /// The resulting backpack layout.
    pub backpack: Inventory<I>,
    /// The identity that moved from the requested origin to the destination.
    pub moved: I,
}

/// A rejected inventory move.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MoveError {
    /// The account currently prohibits changes to its items.
    #[error("account items are locked")]
    Locked,
    /// Either equipment slot is out of range.
    #[error("invalid equipment slot {0}")]
    InvalidEquipmentSlot(u8),
    /// The item is missing from the requested origin.
    #[error("no item starts in the origin slot")]
    MissingSource,
    /// The request leaves the item in the same place.
    #[error("item is already in the requested slot")]
    SameSlot,
    /// An item starts at the destination.
    #[error("an item already occupies the destination slot")]
    OccupiedDestination,
    /// The destination or item footprint does not fit the backpack.
    #[error(transparent)]
    Backpack(#[from] InventoryError),
    /// The destination is incompatible with the character or item.
    #[error(transparent)]
    Equipment(#[from] EquipmentError),
}

/// Prepares a move while leaving the supplied backpack unchanged.
///
/// The lookup uses the authoritative item at each slot. It must return items at their anchor cells only.
pub fn plan_item_move<'a, I: Copy + Eq + Hash>(
    backpack: &Inventory<I>,
    wearer: &Wearer<'_>,
    locked: bool,
    request: ItemMove,
    item_at: impl Fn(CharacterSlot) -> Option<PositionedItem<'a, I>>,
) -> Result<MovePlan<I>, MoveError> {
    if locked {
        return Err(MoveError::Locked);
    }
    if request.from == request.to {
        return Err(MoveError::SameSlot);
    }

    let origin = backpack_position(request.from)?;
    let destination = backpack_position(request.to)?;
    let source = item_at(request.from).ok_or(MoveError::MissingSource)?;
    if backpack.get(source.id).map(|(position, _)| position) != origin {
        return Err(MoveError::MissingSource);
    }
    if item_at(request.to).is_some() {
        return Err(MoveError::OccupiedDestination);
    }
    if let CharacterSlot::Equipment(slot) = request.to {
        validate_piece(slot, source.item, wearer)?;
        let other_hand = |other| {
            let slot = CharacterSlot::Equipment(other);
            if slot == request.from {
                return None;
            }
            item_at(slot).map(|held| held.item)
        };
        match slot {
            0 => validate_hands(Some(source.item), other_hand(1))?,
            1 => validate_hands(other_hand(0), Some(source.item))?,
            _ => {}
        }
    }
    let mut backpack = backpack.clone();
    move_in_backpack(&mut backpack, &source, origin, destination)?;

    Ok(MovePlan {
        backpack,
        moved: source.id,
    })
}

fn backpack_position(slot: CharacterSlot) -> Result<Option<Position>, MoveError> {
    match slot {
        CharacterSlot::Equipment(0..=11) => Ok(None),
        CharacterSlot::Equipment(slot) => Err(MoveError::InvalidEquipmentSlot(slot)),
        CharacterSlot::Backpack(index) => Ok(Some(Grid::backpack().position(index)?)),
    }
}

fn move_in_backpack<I: Copy + Eq + Hash>(
    backpack: &mut Inventory<I>,
    source: &PositionedItem<'_, I>,
    origin: Option<Position>,
    destination: Option<Position>,
) -> Result<(), InventoryError> {
    match (origin, destination) {
        (Some(_), Some(destination)) => backpack.move_to(source.id, destination),
        (None, Some(destination)) => {
            let [width, height] = source.item.definition.size;
            backpack.place(source.id, destination, Size { width, height })
        }
        (Some(_), None) => backpack.remove(source.id).map(|_| ()),
        (None, None) => Ok(()),
    }
}
