use std::collections::{BTreeMap, BTreeSet};

use crate::world::LocalPlayerId;
use crate::{Cell, ClassKey, Direction, PlayerId};

/// Controls when visibility is updated for scheduled steps with the same deadline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisibilityUpdate {
    /// Reports visibility changes once all steps due at the same time have been applied.
    Simultaneous,
    /// Reports visibility changes after each step in scheduler order.
    Sequential,
}

/// The public state of a player who has come into view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sighting {
    /// Visible player's identity.
    pub player: PlayerId,
    /// Visible player's name.
    pub name: String,
    /// Visible player's class.
    pub class: ClassKey,
    /// Current position.
    pub cell: Cell,
    /// End of the current walk, or the current position when standing.
    pub target: Cell,
    /// Current facing.
    pub facing: Direction,
}

/// A movement or visibility change addressed to a player.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fact {
    /// Players have come into view.
    Appeared {
        /// Recipient of the sightings.
        to: PlayerId,
        /// Players newly visible to the recipient.
        who: Vec<Sighting>,
    },
    /// Players have left view.
    Disappeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Players no longer visible to the recipient.
        who: Vec<PlayerId>,
    },
    /// A visible player has started a walk, turned, or stopped.
    Walking {
        /// Recipient of the update.
        to: PlayerId,
        /// Player whose movement changed.
        who: PlayerId,
        /// Destination of the walk, or the current cell when stopped.
        target: Cell,
        /// Facing to display.
        facing: Direction,
    },
    /// A walk was rejected.
    WalkRefused {
        /// Player who requested the walk.
        player: PlayerId,
        /// Their authoritative position.
        at: Cell,
    },
}

const BUCKET_SIDE: u8 = 16;

#[derive(Default)]
pub(crate) struct Grid {
    buckets: BTreeMap<Cell, BTreeSet<LocalPlayerId>>,
}

impl Grid {
    pub(crate) fn insert(&mut self, cell: Cell, player: LocalPlayerId) {
        self.buckets.entry(bucket(cell)).or_default().insert(player);
    }

    pub(crate) fn remove(&mut self, cell: Cell, player: LocalPlayerId) {
        let key = bucket(cell);
        if let Some(players) = self.buckets.get_mut(&key) {
            players.remove(&player);
            if players.is_empty() {
                self.buckets.remove(&key);
            }
        }
    }

    pub(crate) fn move_player(&mut self, from: Cell, to: Cell, player: LocalPlayerId) {
        if bucket(from) != bucket(to) {
            self.remove(from, player);
            self.insert(to, player);
        }
    }

    pub(crate) fn candidates(&self, center: Cell, radius: u8) -> impl Iterator<Item = LocalPlayerId> + '_ {
        let min = bucket(Cell {
            x: center.x.saturating_sub(radius),
            y: center.y.saturating_sub(radius),
        });
        let max = bucket(Cell {
            x: center.x.saturating_add(radius),
            y: center.y.saturating_add(radius),
        });
        (min.x..=max.x)
            .flat_map(move |x| self.buckets.range(Cell { x, y: min.y }..=Cell { x, y: max.y }))
            .flat_map(|(_, players)| players.iter().copied())
    }
}

fn bucket(cell: Cell) -> Cell {
    Cell {
        x: cell.x / BUCKET_SIDE,
        y: cell.y / BUCKET_SIDE,
    }
}
