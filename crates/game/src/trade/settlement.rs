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

/// An item's transfer between backpack offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer<I> {
    /// Original stable item identity.
    pub id: I,
    /// Participant index of the current owner.
    pub sender: usize,
    /// Participant index of the recipient.
    pub recipient: usize,
    /// Zero-based offset in the sender's backpack.
    pub from: u8,
    /// Zero-based offset in the recipient's backpack.
    pub to: u8,
}

/// A proposed exchange, before any durable change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchange<I> {
    /// Transfers in deterministic recipient and offer order.
    pub transfers: Vec<Transfer<I>>,
    /// Final balances in participant order.
    pub balances: [u64; 2],
}

/// The exchange cannot be planned against the supplied current state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettlementError {
    /// An offered amount exceeds the current balance.
    Insufficient {
        /// Index of the participant.
        side: usize,
    },
    /// A resulting balance exceeds the configured limit.
    BalanceLimit {
        /// Index of the participant.
        side: usize,
    },
    /// An offered source cell is outside an 8 by 8 backpack.
    SourceOutsideBackpack,
    /// An item's current footprint differs from the offered one.
    FootprintChanged,
    /// The item offers cannot be packed.
    Packing(PackingError),
}

/// Plans both balances and receiving slots; the caller must revalidate item state and ownership.
pub fn plan<I: Copy + Eq + Hash, S>(
    inventories: [&Inventory<I>; 2],
    offers: [&super::Offer<I, S>; 2],
    balances: [u64; 2],
    balance_limit: u64,
) -> Result<Exchange<I>, SettlementError> {
    let mut final_balances = [0; 2];
    for side in 0..2 {
        let remaining = balances[side]
            .checked_sub(u64::from(offers[side].zen))
            .ok_or(SettlementError::Insufficient { side })?;
        final_balances[side] = remaining
            .checked_add(u64::from(offers[1 - side].zen))
            .filter(|&balance| balance <= balance_limit)
            .ok_or(SettlementError::BalanceLimit { side })?;
        for item in &offers[side].items {
            let (position, current_size) = inventories[side]
                .get(item.id)
                .ok_or(SettlementError::Packing(PackingError::Missing))?;
            if position.x.checked_add(current_size.width).is_none_or(|end| end > 8)
                || position.y.checked_add(current_size.height).is_none_or(|end| end > 8)
            {
                return Err(SettlementError::SourceOutsideBackpack);
            }
            if current_size != item.size {
                return Err(SettlementError::FootprintChanged);
            }
        }
    }
    let offered = [
        offers[0].items.iter().map(|item| item.id).collect::<Vec<_>>(),
        offers[1].items.iter().map(|item| item.id).collect::<Vec<_>>(),
    ];
    let placements = pack(inventories, [&offered[0], &offered[1]]).map_err(SettlementError::Packing)?;
    let mut transfers = Vec::new();
    for (recipient, incoming) in placements.into_iter().enumerate() {
        let sender = 1 - recipient;
        for placement in incoming {
            let (from, _) = inventories[sender]
                .get(placement.id)
                .ok_or(SettlementError::Packing(PackingError::Missing))?;
            transfers.push(Transfer {
                id: placement.id,
                sender,
                recipient,
                from: from.y * 8 + from.x,
                to: placement.slot,
            });
        }
    }
    Ok(Exchange {
        transfers,
        balances: final_balances,
    })
}
