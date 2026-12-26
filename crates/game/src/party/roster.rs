//! Who holds each place of every party, with no free place between two members.

use std::collections::BTreeMap;

use super::{Departure, PartySlots};
use crate::PlayerId;

/// Parties are keyed by their leader, who cannot leave without disbanding them.
#[derive(Debug, Default)]
pub(super) struct Roster {
    parties: BTreeMap<PlayerId, PartySlots>,
    leaders: BTreeMap<PlayerId, PlayerId>,
}

impl Roster {
    pub(super) fn leader_of(&self, player: PlayerId) -> Option<PlayerId> {
        self.leaders.get(&player).copied()
    }

    pub(super) fn slots_of(&self, player: PlayerId) -> Option<PartySlots> {
        self.parties.get(&self.leader_of(player)?).copied()
    }

    pub(super) fn parties(&self) -> impl Iterator<Item = PartySlots> {
        self.parties.values().copied()
    }

    /// Adds the member last, forming the party if needed, unless it is full.
    pub(super) fn join(&mut self, leader: PlayerId, member: PlayerId, max_members: u8) -> Option<PartySlots> {
        let mut slots = self
            .slots_of(leader)
            .unwrap_or_else(|| std::array::from_fn(|place| (place == 0).then_some(leader)));
        let free = slots
            .iter_mut()
            .take(usize::from(max_members))
            .find(|slot| slot.is_none())?;
        *free = Some(member);
        self.parties.insert(leader, slots);
        self.leaders.insert(leader, leader);
        self.leaders.insert(member, leader);
        Some(slots)
    }

    /// Disbands when the leader goes or a single member would remain.
    pub(super) fn remove(&mut self, member: PlayerId) -> Option<Departure> {
        let leader = self.leader_of(member)?;
        let slots = self.slots_of(member)?;
        if member == leader || slots.iter().flatten().count() <= 2 {
            self.parties.remove(&leader);
            for player in slots.iter().flatten() {
                self.leaders.remove(player);
            }
            return Some(Departure::Disbanded { members: slots });
        }
        let mut staying = slots.into_iter().flatten().filter(|&player| player != member);
        let remaining = std::array::from_fn(|_| staying.next());
        self.parties.insert(leader, remaining);
        self.leaders.remove(&member);
        Some(Departure::Left { remaining })
    }
}
