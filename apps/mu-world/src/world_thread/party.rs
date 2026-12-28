//! Parties on the world thread: who may ask whom, and who is told what changed.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use game::party::{Answer, Answered, Departure, Invitation, PartyRefusal, PartySlots, Reach};
use game::{PlayerId, World};
use runtime::Outbox;

use super::experience::level_in;
use super::{Attachment, Client, Simulation, ToWorld, WorldHandle};

mod messages;
#[cfg(test)]
mod tests;

// The numbers the client turns into its refusal notices.
const BUSY: u8 = 0;
const DENIED: u8 = 1;
const FULL: u8 = 2;
const UNAVAILABLE: u8 = 3;
const ALREADY_GROUPED: u8 = 4;
const LEVEL_GAP: u8 = 5;

/// What a player asks about parties, with players and places as their client numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartyAction {
    Invite(u16),
    Answer { inviter: u16, accept: bool },
    List,
    Leave(u8),
}

impl WorldHandle {
    /// False only when the world thread no longer takes requests.
    pub(crate) fn party(&self, player: PlayerId, index: u16, outbox: Outbox, action: PartyAction) -> bool {
        self.send(ToWorld::Party {
            player,
            index,
            outbox,
            action,
        })
        .is_ok()
    }
}

impl Simulation {
    pub(super) fn handle_party(
        &mut self,
        (player, index, outbox): (PlayerId, u16, &Outbox),
        action: PartyAction,
        at: Instant,
    ) {
        self.expire_party_invitations(at);
        if !self.trade_connection_matches(player, index, outbox) {
            return;
        }
        let now = self.party_time(at);
        match action {
            PartyAction::Invite(target) => self.invite_to_party(player, target, now),
            PartyAction::Answer { inviter, accept } => self.answer_party(player, inviter, accept, now),
            PartyAction::List => self.party_list(player, self.party_slots(player)),
            PartyAction::Leave(place) => self.leave_party_place(player, place),
        }
    }

    pub(super) fn expire_party_invitations(&mut self, at: Instant) {
        let now = self.party_time(at);
        let Some(parties) = &mut self.parties else {
            return;
        };
        for invitation in parties.expire(now) {
            self.party_result(invitation.inviter, BUSY);
        }
    }

    /// Tells each party the life of its members, when the round is due.
    pub(super) fn show_party_life(&mut self) {
        let Some(parties) = &mut self.parties else {
            return;
        };
        for slots in parties.due_for_life(self.now) {
            self.party_life(slots);
        }
    }

    // The world clock only moves on each turn, too coarse to time an invitation asked between two.
    fn party_time(&self, at: Instant) -> Duration {
        at.saturating_duration_since(self.party_epoch)
    }

    /// Drops the invitation of a player who lost the connection, and tells the other one.
    pub(super) fn cancel_party_invitation(&mut self, player: PlayerId) {
        let Some(parties) = &mut self.parties else {
            return;
        };
        let Some(invitation) = parties.invitation_of(player) else {
            return;
        };
        parties.cancel_invitation(player);
        let other = if invitation.inviter == player {
            invitation.invitee
        } else {
            invitation.inviter
        };
        self.party_result(other, BUSY);
    }

    /// Gives up the place of a player who leaves the world.
    pub(super) fn quit_party(&mut self, player: PlayerId) {
        self.cancel_party_invitation(player);
        self.remove_from_party(player, player);
    }

    /// Whether the player waits on an invitation, as either side of it.
    pub(super) fn party_pending(&self, player: PlayerId) -> bool {
        self.parties
            .as_ref()
            .is_some_and(|parties| parties.invitation_of(player).is_some())
    }

    /// A returning client has forgotten its party.
    pub(super) fn restore_party_list(&self, player: PlayerId) {
        if let Some(slots) = self.party_slots(player) {
            self.party_list(player, Some(slots));
        }
    }

    pub(super) fn publish_party_visibility(&self, player: PlayerId) {
        if let Some(slots) = self.party_slots(player) {
            for member in slots.into_iter().flatten().filter(|&member| member != player) {
                self.party_list(member, Some(slots));
            }
        }
    }

    fn party_slots(&self, player: PlayerId) -> Option<PartySlots> {
        self.parties.as_ref()?.slots_of(player)
    }

    /// The player in view that the client means by `number`; its own connection names itself.
    fn invitee_in_view(&self, inviter: PlayerId, number: u16) -> Option<PlayerId> {
        let own = self.clients.get(&inviter).and_then(Client::connection);
        if own.is_some_and(|connection| connection.index == number) {
            return Some(inviter);
        }
        self.world
            .sightings(inviter)
            .into_iter()
            .map(|seen| seen.player)
            .find(|player| {
                let client = self.clients.get(player);
                client.is_some_and(|client| client.index.number() == number)
            })
    }

    fn reach(&self, from: PlayerId, to: PlayerId) -> Reach {
        let online = matches!(
            self.clients.get(&to).map(|client| &client.attachment),
            Some(Attachment::Online(connection)) if !connection.outbox.is_closed()
        );
        if !online || !self.sees(from, to) || !self.sees(to, from) {
            Reach::Unavailable
        } else if [from, to].into_iter().any(|player| self.party_busy(player)) {
            Reach::Busy
        } else {
            Reach::Available
        }
    }

    pub(super) fn sees(&self, viewer: PlayerId, other: PlayerId) -> bool {
        self.world.sightings(viewer).iter().any(|seen| seen.player == other)
    }

    fn party_busy(&self, player: PlayerId) -> bool {
        let selecting = self.clients.get(&player).and_then(Client::connection);
        self.trade_busy(player) || selecting.is_some_and(|connection| connection.vault_selecting)
    }

    fn invite_to_party(&mut self, inviter: PlayerId, target: u16, now: Duration) {
        let Some(invitee) = self.invitee_in_view(inviter, target) else {
            let code = if self.parties.is_some() { UNAVAILABLE } else { DENIED };
            return self.party_result(inviter, code);
        };
        let reach = self.reach(inviter, invitee);
        let invitation = Invitation { inviter, invitee };
        let Some(parties) = &mut self.parties else {
            return self.party_result(inviter, DENIED);
        };
        let level = |player| party_level(&self.clients, &self.world, player);
        if let Err(refusal) = parties.invite(invitation, reach, level, now) {
            if let Some(code) = refusal_code(refusal) {
                self.party_result(inviter, code);
            }
        } else if !self.party_invitation(invitee, inviter) {
            if let Some(parties) = &mut self.parties {
                parties.cancel_invitation(inviter);
            }
            self.party_result(inviter, UNAVAILABLE);
        }
    }

    fn answer_party(&mut self, invitee: PlayerId, number: u16, accept: bool, now: Duration) {
        let Some(invitation) = self.invitation_from(invitee, number) else {
            return;
        };
        let answer = self.party_answer(invitation, accept);
        let Some(parties) = &mut self.parties else {
            return;
        };
        let level = |player| party_level(&self.clients, &self.world, player);
        let answered = parties.answer(invitation, answer, level, now);
        let current = parties.slots_of(invitation.inviter);
        self.tell_answer(invitation, answered, current);
    }

    /// The invitation waiting for `invitee`, unless the answer names someone else and so leaves it alone.
    fn invitation_from(&self, invitee: PlayerId, number: u16) -> Option<Invitation> {
        let pending = self.parties.as_ref()?.invitation_of(invitee)?;
        let inviter = self.clients.get(&pending.inviter)?;
        (pending.invitee == invitee && inviter.index.number() == number).then_some(pending)
    }

    fn party_answer(&self, Invitation { inviter, invitee }: Invitation, accept: bool) -> Answer {
        if accept {
            Answer::Accept(self.reach(invitee, inviter))
        } else {
            Answer::Decline
        }
    }

    fn tell_answer(
        &self,
        invitation: Invitation,
        answered: Result<Answered, PartyRefusal>,
        current: Option<PartySlots>,
    ) {
        match answered {
            Ok(Answered::Joined(slots)) => {
                self.party_welcome(invitation);
                self.list_to_members(slots);
            }
            Ok(Answered::Declined) => self.party_result(invitation.inviter, DENIED),
            Err(PartyRefusal::Full) => {
                self.party_result(invitation.inviter, FULL);
                self.party_result(invitation.invitee, FULL);
                if let Some(slots) = current {
                    self.list_to_members(slots);
                }
            }
            // The inviter only learns that its invitation is over.
            Err(refusal) => {
                if let Some(code) = refusal_code(refusal) {
                    self.party_result(invitation.inviter, BUSY);
                    self.party_result(invitation.invitee, code);
                }
            }
        }
    }

    fn leave_party_place(&mut self, player: PlayerId, place: u8) {
        let slots = self.party_slots(player);
        if let Some(member) = slots.and_then(|slots| slots.get(usize::from(place)).copied().flatten()) {
            self.remove_from_party(player, member);
        }
    }

    /// Takes `member` out at the request of `actor`, who may be the same player.
    fn remove_from_party(&mut self, actor: PlayerId, member: PlayerId) {
        let Some(parties) = &mut self.parties else {
            return;
        };
        let Some([Some(leader), ..]) = parties.slots_of(member) else {
            return;
        };
        // Read first, because disbanding the party withdraws it.
        let invitation = parties.invitation_of(leader);
        let departure = if actor == member {
            parties.leave(member)
        } else {
            parties.expel(actor, member)
        };
        // Removing someone without being the leader is ignored: the client expects no result for it.
        let Ok(departure) = departure else {
            return;
        };
        if let (Departure::Disbanded { .. }, Some(invitation)) = (departure, invitation) {
            self.party_result(invitation.invitee, BUSY);
            if member != invitation.inviter {
                self.party_result(invitation.inviter, BUSY);
            }
        }
        self.announce_departure(member, departure);
    }

    fn announce_departure(&self, departed: PlayerId, departure: Departure) {
        match departure {
            Departure::Left { remaining } => {
                self.party_ended(departed);
                self.list_to_members(remaining);
            }
            Departure::Disbanded { members } => {
                for member in members.into_iter().flatten() {
                    self.party_ended(member);
                }
            }
        }
    }

    fn list_to_members(&self, slots: PartySlots) {
        for member in slots.into_iter().flatten() {
            self.party_list(member, Some(slots));
        }
    }
}

fn party_level(clients: &BTreeMap<PlayerId, Client>, world: &World, player: PlayerId) -> u16 {
    // Only a player without a character has no level.
    level_in(clients, world, player).unwrap_or(1)
}

fn refusal_code(refusal: PartyRefusal) -> Option<u8> {
    match refusal {
        PartyRefusal::Busy | PartyRefusal::NotLeader | PartyRefusal::Expired => Some(BUSY),
        PartyRefusal::Full => Some(FULL),
        PartyRefusal::Unavailable => Some(UNAVAILABLE),
        PartyRefusal::AlreadyGrouped => Some(ALREADY_GROUPED),
        PartyRefusal::LevelGap => Some(LEVEL_GAP),
        PartyRefusal::NoInvitation | PartyRefusal::NotInParty => None,
    }
}
