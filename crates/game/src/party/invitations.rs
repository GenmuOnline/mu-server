//! Pending invitations, found by either player and expired by deadline.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::Invitation;
use crate::PlayerId;

#[derive(Clone, Copy, Debug)]
pub(super) struct Pending {
    pub(super) invitation: Invitation,
    pub(super) deadline: Duration,
}

/// Each player takes part in at most one, so both of them index it.
#[derive(Debug, Default)]
pub(super) struct Invitations {
    by_player: BTreeMap<PlayerId, Pending>,
    deadlines: BTreeSet<(Duration, PlayerId)>,
}

impl Invitations {
    pub(super) fn insert(&mut self, invitation: Invitation, deadline: Duration) {
        let pending = Pending { invitation, deadline };
        self.by_player.insert(invitation.inviter, pending);
        self.by_player.insert(invitation.invitee, pending);
        self.deadlines.insert((deadline, invitation.inviter));
    }

    pub(super) fn involving(&self, player: PlayerId) -> Option<Pending> {
        self.by_player.get(&player).copied()
    }

    pub(super) fn remove(&mut self, player: PlayerId) -> Option<Invitation> {
        let Pending { invitation, deadline } = self.by_player.remove(&player)?;
        self.by_player.remove(&invitation.inviter);
        self.by_player.remove(&invitation.invitee);
        self.deadlines.remove(&(deadline, invitation.inviter));
        Some(invitation)
    }

    pub(super) fn pop_expired(&mut self, now: Duration) -> Option<Invitation> {
        let &(deadline, inviter) = self.deadlines.first()?;
        if deadline > now {
            return None;
        }
        self.remove(inviter)
    }

    pub(super) fn len(&self) -> usize {
        self.deadlines.len()
    }
}
