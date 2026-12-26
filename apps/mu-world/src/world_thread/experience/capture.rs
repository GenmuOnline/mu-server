//! What one death fixes at the instant of its lethal blow.

use game::party::{Parties, PartySlots};
use game::{Finisher, Kill, PlayerId, Recipient, ShareMode};

use crate::monster_experience::Participant;
use crate::world_thread::{Attachment, Simulation};

/// A death with what its experience is judged with, never read again from the world.
pub(in crate::world_thread) struct ConfirmedDeath {
    /// Its mode and the level and bonus of its finisher are those at the blow.
    pub(super) kill: Kill,
    /// Contributors and eligible members, as the rule is lent them.
    pub(super) people: Vec<Participant>,
    /// Who may be paid: the eligible members of a party death, else the contributors.
    pub(super) recipients: Vec<Recipient>,
}

impl Simulation {
    /// To be called before anything else moves, so that places are those of the blow.
    pub(in crate::world_thread) fn confirm_deaths(&self, kills: impl IntoIterator<Item = Kill>) -> Vec<ConfirmedDeath> {
        kills.into_iter().map(|kill| self.confirm_death(kill)).collect()
    }

    fn confirm_death(&self, mut kill: Kill) -> ConfirmedDeath {
        let parties = self.parties.as_ref();
        let party = parties.and_then(|parties| Some((parties, parties.slots_of(kill.finisher.player)?)));
        kill.mode = if party.is_some() {
            ShareMode::Party
        } else {
            ShareMode::Individual
        };
        self.refresh_finisher(&mut kill.finisher);
        let contributors = kill.contributions.iter().map(|entry| entry.player);
        let lent = contributors.clone().filter_map(|player| self.participant(player));
        let mut people: Vec<_> = lent.collect();
        let recipients = match party {
            Some(party) => self.eligible_recipients(party, &kill, &mut people),
            None => contributors.filter_map(|player| self.recipient(player)).collect(),
        };
        ConfirmedDeath {
            kill,
            people,
            recipients,
        }
    }

    /// A held shot carries the values of its announcement, and the blow is what fixes them.
    fn refresh_finisher(&self, finisher: &mut Finisher) {
        finisher.level = self.level_of(finisher.player).unwrap_or(finisher.level);
        // A summon adds no bonus, whatever its owner wears.
        if finisher.summoned {
            return;
        }
        let client = self.clients.get(&finisher.player);
        if let Some(combat) = client.and_then(|client| client.combat.as_ref()) {
            finisher.zen_bonus_percent = combat.attributes().zen_bonus_percent;
        }
    }

    /// The members who share, adding to `people` those who did not contribute.
    fn eligible_recipients(
        &self,
        (parties, slots): (&Parties, PartySlots),
        kill: &Kill,
        people: &mut Vec<Participant>,
    ) -> Vec<Recipient> {
        let members = slots.into_iter().flatten();
        let mut recipients = Vec::new();
        for member in members.filter(|&member| self.shares_in(parties, member, kill)) {
            if !kill.contributions.iter().any(|entry| entry.player == member) {
                people.extend(self.participant(member));
            }
            recipients.extend(self.recipient(member));
        }
        recipients
    }

    /// Online, dead or alive, near enough to the monster and with a character to pay.
    fn shares_in(&self, parties: &Parties, member: PlayerId, kill: &Kill) -> bool {
        // Not the socket: it may close mid turn, and only the next turn takes the member offline.
        let online = matches!(
            self.clients.get(&member).map(|client| &client.attachment),
            Some(Attachment::Online(_))
        );
        let near = self
            .world
            .where_is(member)
            .is_some_and(|(map, cell)| map == kill.map && parties.in_experience_range(cell, kill.cell));
        online && near && self.level_of(member).is_some()
    }
}
