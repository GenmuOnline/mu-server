//! Plans the receiving backpack cells before a trade is submitted.

use std::collections::HashSet;
use std::hash::Hash;

use crate::{Grid, Inventory, Size};

/// One offered item and its destination backpack offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement<I> {
    /// The original item identity.
    pub id: I,
    /// Zero-based backpack offset.
    pub slot: u8,
}

/// A trade cannot be packed into the two current backpacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackingError {
    /// An offer refers to an item more than once.
    Duplicate,
    /// An offered item is absent from its owner's backpack.
    Missing,
    /// The recipient cannot fit the incoming items after both offers are removed.
    NoRoom {
        /// Index of the recipient in the input pair.
        recipient: usize,
    },
}

/// Places incoming items in row-major order after removing both offers from copies.
pub fn pack<I: Copy + Eq + Hash>(
    inventories: [&Inventory<I>; 2],
    offers: [&[I]; 2],
) -> Result<[Vec<Placement<I>>; 2], PackingError> {
    let mut remaining = [inventories[0].clone(), inventories[1].clone()];
    let mut seen = HashSet::new();
    let mut outgoing: [Vec<(I, Size)>; 2] = [Vec::new(), Vec::new()];
    for side in 0..2 {
        for &id in offers[side] {
            if !seen.insert(id) {
                return Err(PackingError::Duplicate);
            }
            let (_, size) = remaining[side].remove(id).map_err(|_| PackingError::Missing)?;
            outgoing[side].push((id, size));
        }
    }
    let mut result = [Vec::new(), Vec::new()];
    for recipient in 0..2 {
        for &(id, size) in &outgoing[1 - recipient] {
            let slot = place_first(&mut remaining[recipient], id, size).ok_or(PackingError::NoRoom { recipient })?;
            result[recipient].push(Placement { id, slot });
        }
    }
    Ok(result)
}

fn place_first<I: Copy + Eq + Hash>(inventory: &mut Inventory<I>, id: I, size: Size) -> Option<u8> {
    (0..64).find(|&slot| {
        Grid::backpack()
            .position(slot)
            .is_ok_and(|position| inventory.place(id, position, size).is_ok())
    })
}
