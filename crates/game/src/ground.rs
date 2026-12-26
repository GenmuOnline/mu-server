use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::party::Parties;
use crate::{Cell, PlayerId};

/// What a floor entry stands for.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum GroundIdentity {
    /// An item that exists in storage and was dropped by a character.
    Stored(u128),
    /// What a monster left: it lives only in memory until someone picks it up.
    Loot(u64),
}

/// Who can collect a drop while its priority period is active.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LootPriority {
    /// Only the awarded character.
    Individual(PlayerId),
    /// The awarded character and their current party.
    Group(PlayerId),
    /// Anyone who can reach the drop.
    Public,
}

/// Who may take a drop, and until when, on the clock of the simulation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GroundClaim {
    access: LootPriority,
    shared_from: Duration,
    expires_at: Duration,
}

impl GroundClaim {
    /// Periods count from `appeared`. Configuration has already checked that they fit the clock.
    pub fn new(access: LootPriority, appeared: Duration, priority: Duration, lifetime: Duration) -> Self {
        Self {
            access,
            shared_from: appeared.saturating_add(priority),
            expires_at: appeared.saturating_add(lifetime),
        }
    }

    /// Both deadlines are over on reaching them. Group access uses the roster at pickup.
    pub(crate) fn allows(self, player: PlayerId, now: Duration, parties: Option<&Parties>) -> bool {
        !self.expired(now) && (now >= self.shared_from || self.has_priority(player, parties))
    }

    fn has_priority(self, player: PlayerId, parties: Option<&Parties>) -> bool {
        match self.access {
            LootPriority::Individual(owner) => player == owner,
            LootPriority::Group(owner) => {
                player == owner
                    || parties
                        .and_then(|parties| parties.slots_of(owner))
                        .is_some_and(|members| members.contains(&Some(player)))
            }
            LootPriority::Public => true,
        }
    }

    fn expired(self, now: Duration) -> bool {
        now >= self.expires_at
    }
}

struct Entry<I> {
    item: I,
    cell: Cell,
    confirmed: bool,
    drop_ticket: u64,
    picking_up: Option<u64>,
    claim: Option<GroundClaim>,
}

/// Bounded per-map ground keys, reservations and sparse spatial lookup.
pub struct GroundIndex<I> {
    next_ticket: u64,
    cursor: u16,
    free: BTreeSet<u16>,
    entries: BTreeMap<u16, Entry<I>>,
    rows: BTreeMap<u8, BTreeSet<(u8, u16)>>,
}

impl<I: Clone + Eq> Default for GroundIndex<I> {
    fn default() -> Self {
        Self {
            next_ticket: 0,
            cursor: 0,
            free: (0..300).collect(),
            entries: BTreeMap::new(),
            rows: BTreeMap::new(),
        }
    }
}

impl<I: Clone + Eq> GroundIndex<I> {
    /// Creates a map index within the client's 0 through 999 key range.
    pub fn new(capacity: u16) -> Option<Self> {
        (capacity > 0 && capacity <= 1000).then(|| Self {
            next_ticket: 0,
            cursor: 0,
            free: (0..capacity).collect(),
            entries: BTreeMap::new(),
            rows: BTreeMap::new(),
        })
    }

    /// Reserves a key for an item that has not yet committed.
    pub fn reserve_drop(&mut self, item: I, cell: Cell) -> Option<(u16, u64)> {
        let ticket = self.ticket()?;
        let key = self
            .free
            .range(self.cursor..)
            .next()
            .copied()
            .or_else(|| self.free.first().copied())?;
        self.free.remove(&key);
        self.cursor = key + 1;
        self.entries.insert(
            key,
            Entry {
                item,
                cell,
                confirmed: false,
                drop_ticket: ticket,
                picking_up: None,
                claim: None,
            },
        );
        self.rows.entry(cell.y).or_default().insert((cell.x, key));
        Some((key, ticket))
    }

    /// Publishes at once a drop that nothing has to commit, under its claim.
    pub(crate) fn place(&mut self, item: I, cell: Cell, claim: GroundClaim) -> Option<u16> {
        let (key, _) = self.reserve_drop(item, cell)?;
        let entry = self.entries.get_mut(&key)?;
        entry.confirmed = true;
        entry.claim = Some(claim);
        Some(key)
    }

    /// Who may take the drop at `key`; `None` when anyone may, for as long as it lies there.
    pub(crate) fn claim(&self, key: u16) -> Option<GroundClaim> {
        self.entries.get(&key)?.claim
    }

    /// Removes what has outlived its claim; a drop being picked up waits for the outcome.
    pub(crate) fn expire(&mut self, now: Duration) -> Vec<(Cell, I)> {
        let due: Vec<u16> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.picking_up.is_none() && entry.claim.is_some_and(|claim| claim.expired(now)))
            .map(|(&key, _)| key)
            .collect();
        due.into_iter()
            .filter_map(|key| self.remove(key))
            .map(|entry| (entry.cell, entry.item))
            .collect()
    }

    /// Publishes a committed drop only if the same item still owns its key.
    pub fn confirm_drop(&mut self, key: u16, ticket: u64, item: &I) -> bool {
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        if entry.item != *item || entry.drop_ticket != ticket || entry.confirmed {
            return false;
        }
        entry.confirmed = true;
        true
    }

    /// Removes an uncommitted reservation belonging to this item.
    pub fn cancel_drop(&mut self, key: u16, ticket: u64, item: &I) -> bool {
        if !self
            .entries
            .get(&key)
            .is_some_and(|entry| entry.item == *item && entry.drop_ticket == ticket && !entry.confirmed)
        {
            return false;
        }
        self.remove(key);
        true
    }

    /// Reserves a confirmed drop only if its original generation still owns the key.
    pub fn reserve_expiration(&mut self, key: u16, ticket: u64, item: &I) -> Option<(I, Cell, u64)> {
        let entry = self.entries.get(&key)?;
        if entry.drop_ticket != ticket || entry.item != *item {
            return None;
        }
        self.reserve_pickup(key)
    }

    /// Reserves a confirmed item for one pickup attempt.
    pub fn reserve_pickup(&mut self, key: u16) -> Option<(I, Cell, u64)> {
        let ticket = self.ticket()?;
        let entry = self.entries.get_mut(&key)?;
        if !entry.confirmed || entry.picking_up.is_some() {
            return None;
        }
        entry.picking_up = Some(ticket);
        Some((entry.item.clone(), entry.cell, ticket))
    }

    /// Resolves a pickup reservation, removing the item only after commit.
    pub fn finish_pickup(&mut self, key: u16, ticket: u64, item: &I, committed: bool) -> bool {
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        if entry.item != *item || entry.picking_up != Some(ticket) {
            return false;
        }
        if committed {
            self.remove(key);
        } else {
            entry.picking_up = None;
        }
        true
    }

    fn ticket(&mut self) -> Option<u64> {
        self.next_ticket = self.next_ticket.checked_add(1)?;
        Some(self.next_ticket)
    }

    /// Returns confirmed items in the inclusive viewport, ordered by key.
    pub fn visible(&self, center: Cell, radius: u8) -> Vec<(u16, Cell, &I)> {
        let mut result = Vec::new();
        let rows = self
            .rows
            .range(center.y.saturating_sub(radius)..=center.y.saturating_add(radius));
        let keys = rows.flat_map(|(_, row)| {
            row.range((center.x.saturating_sub(radius), 0)..=(center.x.saturating_add(radius), u16::MAX))
        });
        for &(_, key) in keys {
            let Some(entry) = self.entries.get(&key).filter(|entry| entry.confirmed) else {
                continue;
            };
            result.push((key, entry.cell, &entry.item));
        }
        result.sort_unstable_by_key(|(key, _, _)| *key);
        result
    }

    /// Returns a confirmed item by its map-local key.
    pub fn get(&self, key: u16) -> Option<(Cell, &I)> {
        let entry = self.entries.get(&key).filter(|entry| entry.confirmed)?;
        Some((entry.cell, &entry.item))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn remove(&mut self, key: u16) -> Option<Entry<I>> {
        let entry = self.entries.remove(&key)?;
        if let Some(row) = self.rows.get_mut(&entry.cell.y) {
            row.remove(&(entry.cell.x, key));
            if row.is_empty() {
                self.rows.remove(&entry.cell.y);
            }
        }
        self.free.insert(key);
        Some(entry)
    }
}
