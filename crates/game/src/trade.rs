//! Runtime-only invitations and two-player offers.
pub mod settlement;
use crate::{Grid, Inventory, InventoryError, Position, Size};
use std::hash::Hash;

/// A staged item and its original caller-provided state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedItem<I, S> {
    /// Stable identity of the item.
    pub id: I,
    /// Original state to revalidate before settlement.
    pub state: S,
    /// Top-left cell in the offer.
    pub position: Position,
    /// Item footprint.
    pub size: Size,
}
/// One participant's proposed transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer<I, S> {
    /// Offered items.
    pub items: Vec<OfferedItem<I, S>>,
    /// Offered Zen.
    pub zen: u32,
}
/// Identity unique within the lifetime of its trade book.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TradeId(u64);
impl TradeId {
    /// Nonzero key usable for a reservation, if representable.
    pub fn reservation_key(self) -> Option<u64> {
        self.0.checked_add(1)
    }
}

/// An immutable proposal handed to the settlement caller once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradePlan<P, I, S> {
    /// Identity assigned to the original invitation.
    pub id: TradeId,
    /// Participants in invitation order.
    pub players: [P; 2],
    /// Offers in participant order.
    pub offers: [Offer<I, S>; 2],
    /// Revision both participants approved.
    pub revision: u64,
}
/// A rejected trade operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TradeError {
    /// A participant is already in a trade or invitation.
    Busy,
    /// No applicable invitation or trade exists.
    Missing,
    /// The invitation deadline has passed.
    Expired,
    /// The operation is invalid in this state.
    Invalid,
    /// Settlement has already been handed off.
    Submitted,
    /// The item's placement is invalid.
    Placement(InventoryError),
    /// The revision cannot advance.
    RevisionExhausted,
    /// The book has exhausted its unique trade identities.
    IdentityExhausted,
    /// The completion belongs to a different trade.
    TradeMismatch,
}
struct Side<I, S> {
    grid: Inventory<I>,
    offer: Offer<I, S>,
    approved: bool,
}
impl<I: Copy + Eq + Hash, S> Side<I, S> {
    fn new() -> Self {
        Self {
            grid: Inventory::new(Grid::offer()),
            offer: Offer {
                items: Vec::new(),
                zen: 0,
            },
            approved: false,
        }
    }
}
enum Phase<I, S> {
    Invited { deadline: u64 },
    Trading { sides: [Side<I, S>; 2], revision: u64 },
    Submitted,
}
type TradingSide<'a, I, S> = (&'a mut [Side<I, S>; 2], &'a mut u64, usize);

struct Entry<P, I, S> {
    id: TradeId,
    players: [P; 2],
    phase: Phase<I, S>,
}
/// Exclusive invitations and offers, with time supplied by the caller.
pub struct TradeBook<P, I, S> {
    entries: Vec<Entry<P, I, S>>,
    next_id: Option<u64>,
}
impl<P: Copy + Eq, I: Copy + Eq + Hash, S: Clone> Default for TradeBook<P, I, S> {
    fn default() -> Self {
        Self::new()
    }
}
impl<P: Copy + Eq, I: Copy + Eq + Hash, S: Clone> TradeBook<P, I, S> {
    /// Creates an empty trade book.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: Some(0),
        }
    }
    fn index(&self, player: P) -> Result<usize, TradeError> {
        self.entries
            .iter()
            .position(|entry| entry.players.contains(&player))
            .ok_or(TradeError::Missing)
    }
    /// Whether the player sent an invitation which has not been answered.
    pub fn is_inviter(&self, player: P) -> bool {
        self.index(player).ok().is_some_and(|index| {
            let entry = &self.entries[index];
            entry.players[0] == player && matches!(entry.phase, Phase::Invited { .. })
        })
    }
    /// Returns the unique identity of the player's invitation or trade.
    pub fn trade_id(&self, player: P) -> Option<TradeId> {
        self.index(player).ok().map(|index| self.entries[index].id)
    }
    /// Returns the participants reserved by an invitation or trade.
    pub fn participants(&self, player: P) -> Option<[P; 2]> {
        self.index(player).ok().map(|index| self.entries[index].players)
    }
    /// Reserves both players until the supplied exclusive deadline.
    pub fn invite(&mut self, from: P, to: P, deadline: u64) -> Result<(), TradeError> {
        if from == to {
            return Err(TradeError::Invalid);
        }
        if self.index(from).is_ok() || self.index(to).is_ok() {
            return Err(TradeError::Busy);
        }
        let id = self.next_id.ok_or(TradeError::IdentityExhausted)?;
        self.next_id = id.checked_add(1);
        self.entries.push(Entry {
            id: TradeId(id),
            players: [from, to],
            phase: Phase::Invited { deadline },
        });
        Ok(())
    }
    /// Accepts an unexpired invitation as its recipient.
    pub fn accept_invite(&mut self, player: P, now: u64) -> Result<(), TradeError> {
        let index = self.index(player)?;
        let entry = &mut self.entries[index];
        if entry.players[1] != player {
            return Err(TradeError::Invalid);
        }
        match entry.phase {
            Phase::Invited { deadline } if now >= deadline => {
                self.entries.remove(index);
                Err(TradeError::Expired)
            }
            Phase::Invited { .. } => {
                entry.phase = Phase::Trading {
                    sides: [Side::new(), Side::new()],
                    revision: 0,
                };
                Ok(())
            }
            Phase::Submitted => Err(TradeError::Submitted),
            Phase::Trading { .. } => Err(TradeError::Invalid),
        }
    }
    /// Declines an invitation as its recipient.
    pub fn decline(&mut self, player: P) -> Result<(), TradeError> {
        let index = self.index(player)?;
        let entry = &self.entries[index];
        if entry.players[1] != player || !matches!(entry.phase, Phase::Invited { .. }) {
            return Err(TradeError::Invalid);
        }
        self.entries.remove(index);
        Ok(())
    }
    /// Expires invitations and returns their participants.
    pub fn expire(&mut self, now: u64) -> Vec<[P; 2]> {
        let mut expired = Vec::new();
        self.entries.retain(|entry| {
            if matches!(entry.phase, Phase::Invited { deadline } if now >= deadline) {
                expired.push(entry.players);
                false
            } else {
                true
            }
        });
        expired
    }
    fn trading(&mut self, player: P) -> Result<TradingSide<'_, I, S>, TradeError> {
        let index = self.index(player)?;
        let entry = &mut self.entries[index];
        let side = usize::from(entry.players[1] == player);
        match &mut entry.phase {
            Phase::Trading { sides, revision } => Ok((sides, revision, side)),
            Phase::Submitted => Err(TradeError::Submitted),
            Phase::Invited { .. } => Err(TradeError::Invalid),
        }
    }
    fn edited(sides: &mut [Side<I, S>; 2], revision: &mut u64) -> Result<(), TradeError> {
        *revision = revision.checked_add(1).ok_or(TradeError::RevisionExhausted)?;
        sides[0].approved = false;
        sides[1].approved = false;
        Ok(())
    }
    /// Reads the caller's staged offer while the trade is open.
    pub fn offer(&self, player: P) -> Option<&Offer<I, S>> {
        let entry = &self.entries[self.index(player).ok()?];
        let side = usize::from(entry.players[1] == player);
        match &entry.phase {
            Phase::Trading { sides, .. } => Some(&sides[side].offer),
            _ => None,
        }
    }

    /// Reads both participants' approvals in invitation order.
    pub fn approvals(&self, player: P) -> Option<[bool; 2]> {
        let entry = &self.entries[self.index(player).ok()?];
        match &entry.phase {
            Phase::Trading { sides, .. } => Some([sides[0].approved, sides[1].approved]),
            _ => None,
        }
    }

    /// Stages an exact item and original state in the offer grid.
    pub fn add_item(&mut self, player: P, item: OfferedItem<I, S>) -> Result<(), TradeError> {
        let OfferedItem {
            id,
            state,
            position,
            size,
        } = item;
        let (sides, revision, side) = self.trading(player)?;
        if sides.iter().any(|s| s.offer.items.iter().any(|item| item.id == id)) {
            return Err(TradeError::Placement(InventoryError::Duplicate));
        }
        if *revision == u64::MAX {
            return Err(TradeError::RevisionExhausted);
        }
        sides[side]
            .grid
            .place(id, position, size)
            .map_err(TradeError::Placement)?;
        sides[side].offer.items.push(OfferedItem {
            id,
            state,
            position,
            size,
        });
        Self::edited(sides, revision)
    }
    /// Removes an item from the caller's offer.
    pub fn remove_item(&mut self, player: P, id: I) -> Result<OfferedItem<I, S>, TradeError> {
        let (sides, revision, side) = self.trading(player)?;
        let index = sides[side]
            .offer
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or(TradeError::Placement(InventoryError::Missing))?;
        if *revision == u64::MAX {
            return Err(TradeError::RevisionExhausted);
        }
        sides[side].grid.remove(id).map_err(TradeError::Placement)?;
        let item = sides[side].offer.items.remove(index);
        Self::edited(sides, revision)?;
        Ok(item)
    }
    /// Repositions an offered item.
    pub fn move_item(&mut self, player: P, id: I, position: Position) -> Result<(), TradeError> {
        let (sides, revision, side) = self.trading(player)?;
        let index = sides[side]
            .offer
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or(TradeError::Placement(InventoryError::Missing))?;
        if sides[side].offer.items[index].position == position {
            return Ok(());
        }
        if *revision == u64::MAX {
            return Err(TradeError::RevisionExhausted);
        }
        sides[side].grid.move_to(id, position).map_err(TradeError::Placement)?;
        sides[side].offer.items[index].position = position;
        Self::edited(sides, revision)
    }
    /// Replaces the offered Zen; the caller validates its configured limits and balance.
    pub fn offer_zen(&mut self, player: P, zen: u32) -> Result<(), TradeError> {
        let (sides, revision, side) = self.trading(player)?;
        if sides[side].offer.zen == zen {
            return Ok(());
        }
        if *revision == u64::MAX {
            return Err(TradeError::RevisionExhausted);
        }
        sides[side].offer.zen = zen;
        Self::edited(sides, revision)
    }
    /// Withdraws the caller's approval.
    pub fn unconfirm(&mut self, player: P) -> Result<(), TradeError> {
        let (sides, _, side) = self.trading(player)?;
        sides[side].approved = false;
        Ok(())
    }
    /// Confirms the current revision and hands it off once when both agree.
    pub fn confirm(&mut self, player: P) -> Result<Option<TradePlan<P, I, S>>, TradeError> {
        let index = self.index(player)?;
        let players = self.entries[index].players;
        let id = self.entries[index].id;
        let (sides, revision, side) = self.trading(player)?;
        sides[side].approved = true;
        if !sides[1 - side].approved {
            return Ok(None);
        }
        let plan = TradePlan {
            id,
            players,
            offers: [sides[0].offer.clone(), sides[1].offer.clone()],
            revision: *revision,
        };
        self.entries[index].phase = Phase::Submitted;
        Ok(Some(plan))
    }
    /// Cancels an invitation or an undispatched trade and releases both players.
    pub fn cancel(&mut self, player: P) -> Result<(), TradeError> {
        let index = self.index(player)?;
        if matches!(self.entries[index].phase, Phase::Submitted) {
            return Err(TradeError::Submitted);
        }
        self.entries.remove(index);
        Ok(())
    }
    /// Releases both players only for the matching submitted trade.
    pub fn finish(&mut self, player: P, id: TradeId) -> Result<(), TradeError> {
        let index = self.index(player)?;
        if self.entries[index].id != id {
            return Err(TradeError::TradeMismatch);
        }
        if !matches!(self.entries[index].phase, Phase::Submitted) {
            return Err(TradeError::Invalid);
        }
        self.entries.remove(index);
        Ok(())
    }
}
