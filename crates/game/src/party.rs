//! Who is in a party with whom, and who has been asked to join one.

mod invitations;
mod roster;

use std::time::Duration;

use thiserror::Error;

use crate::{Cell, PlayerId};
use invitations::Invitations;
use roster::Roster;

const MOST_MEMBERS: u8 = 5;

/// Members in order with no gap between them, where the first place is the leader's.
pub type PartySlots = [Option<PlayerId>; 5];

/// Limits every party of a world follows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PartyRules {
    max_members: u8,
    max_level_difference: u16,
    invitation_timeout: Duration,
    life_interval: Duration,
    experience_range: u8,
}

/// Limits no party could work with.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum PartyRulesError {
    /// The member limit does not fit between two players and the party places.
    #[error("a party holds 2 to 5 members, not {0}")]
    MemberLimit(u8),
    /// Invitations would expire as they are sent.
    #[error("the invitation timeout must be longer than zero")]
    InvitationTimeout,
    /// Life would be told without pause.
    #[error("the life interval must be longer than zero")]
    LifeInterval,
    /// No member could be close enough to share.
    #[error("the experience range must be longer than zero")]
    ExperienceRange,
}

impl PartyRules {
    /// Checks the limits a profile asks for.
    pub fn new(
        max_members: u8,
        max_level_difference: u16,
        invitation_timeout: Duration,
        life_interval: Duration,
        experience_range: u8,
    ) -> Result<Self, PartyRulesError> {
        if !(2..=MOST_MEMBERS).contains(&max_members) {
            return Err(PartyRulesError::MemberLimit(max_members));
        }
        if invitation_timeout.is_zero() {
            return Err(PartyRulesError::InvitationTimeout);
        }
        if life_interval.is_zero() {
            return Err(PartyRulesError::LifeInterval);
        }
        if experience_range == 0 {
            return Err(PartyRulesError::ExperienceRange);
        }
        Ok(Self {
            max_members,
            max_level_difference,
            invitation_timeout,
            life_interval,
            experience_range,
        })
    }

    /// Most members a party holds.
    pub fn max_members(self) -> u8 {
        self.max_members
    }

    /// Widest level difference a newcomer may have with any member.
    pub fn max_level_difference(self) -> u16 {
        self.max_level_difference
    }

    /// Time an invitation waits for its answer.
    pub fn invitation_timeout(self) -> Duration {
        self.invitation_timeout
    }

    /// Time between two rounds telling each party the life of its members.
    pub fn life_interval(self) -> Duration {
        self.life_interval
    }

    /// Cells in a straight line from which a member no longer shares experience.
    pub fn experience_range(self) -> u8 {
        self.experience_range
    }
}

/// One player asking another to join.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Invitation {
    /// Player who asks, and leads the party if it is new.
    pub inviter: PlayerId,
    /// Player who is asked.
    pub invitee: PlayerId,
}

/// How the other player of an invitation stands right now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reach {
    /// Connected, in sight and free.
    Available,
    /// In the middle of another interaction.
    Busy,
    /// Gone, disconnected or out of sight.
    Unavailable,
}

impl Reach {
    fn require(self) -> Result<(), PartyRefusal> {
        match self {
            Self::Available => Ok(()),
            Self::Busy => Err(PartyRefusal::Busy),
            Self::Unavailable => Err(PartyRefusal::Unavailable),
        }
    }
}

/// What the invited player replies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answer {
    /// Join, given how the inviter stands now.
    Accept(Reach),
    /// Stay out.
    Decline,
}

/// What an answer led to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answered {
    /// The invited player is now a member of this party.
    Joined(PartySlots),
    /// The invited player stayed out.
    Declined,
}

/// What a member leaving did to the party.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Departure {
    /// The party goes on without the member.
    Left {
        /// Members who stay, in the same order, those behind the leaver one place up.
        remaining: PartySlots,
    },
    /// Nobody is in the party any more.
    Disbanded {
        /// Members it had until now.
        members: PartySlots,
    },
}

/// Why a party request changed no membership.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum PartyRefusal {
    /// No pending invitation matches the answer.
    #[error("there is no such invitation")]
    NoInvitation,
    /// One of the players is occupied or has a pending invitation.
    #[error("the player is busy")]
    Busy,
    /// The answer came too late.
    #[error("the invitation expired")]
    Expired,
    /// Every place the rules allow is taken.
    #[error("the party is full")]
    Full,
    /// The other player cannot be reached, or is the same player.
    #[error("the player is not available")]
    Unavailable,
    /// The invited player already has a party.
    #[error("the player is already in a party")]
    AlreadyGrouped,
    /// The newcomer's level is too far from a member's.
    #[error("the level difference is too wide")]
    LevelGap,
    /// Only the leader may do this.
    #[error("only the party leader can do this")]
    NotLeader,
    /// The player to remove is not in the party.
    #[error("the player is not in the party")]
    NotInParty,
}

/// Every party and pending invitation of a world.
#[derive(Debug)]
pub struct Parties {
    rules: PartyRules,
    roster: Roster,
    invitations: Invitations,
    next_life: Duration,
}

impl Parties {
    /// Starts with nobody grouped.
    pub fn new(rules: PartyRules) -> Self {
        Self {
            rules,
            roster: Roster::default(),
            invitations: Invitations::default(),
            next_life: rules.life_interval,
        }
    }

    /// Leaves an invitation waiting for its answer.
    pub fn invite(
        &mut self,
        invitation: Invitation,
        reach: Reach,
        level_of: impl Fn(PlayerId) -> u16,
        now: Duration,
    ) -> Result<(), PartyRefusal> {
        if invitation.inviter == invitation.invitee {
            return Err(PartyRefusal::Unavailable);
        }
        reach.require()?;
        self.require_free(invitation)?;
        self.require_close_levels(invitation, level_of)?;
        let deadline = now.saturating_add(self.rules.invitation_timeout);
        self.invitations.insert(invitation, deadline);
        Ok(())
    }

    /// Settles the invitation the answer names, whatever comes of it.
    pub fn answer(
        &mut self,
        invitation: Invitation,
        answer: Answer,
        level_of: impl Fn(PlayerId) -> u16,
        now: Duration,
    ) -> Result<Answered, PartyRefusal> {
        let pending = self
            .invitations
            .involving(invitation.invitee)
            .filter(|pending| pending.invitation == invitation)
            .ok_or(PartyRefusal::NoInvitation)?;
        self.invitations.remove(invitation.invitee);
        if now >= pending.deadline {
            return Err(PartyRefusal::Expired);
        }
        let Answer::Accept(reach) = answer else {
            return Ok(Answered::Declined);
        };
        reach.require()?;
        self.require_close_levels(invitation, level_of)?;
        self.roster
            .join(invitation.inviter, invitation.invitee, self.rules.max_members)
            .map(Answered::Joined)
            .ok_or(PartyRefusal::Full)
    }

    /// The pending invitation a player sent or received.
    pub fn invitation_of(&self, player: PlayerId) -> Option<Invitation> {
        self.invitations.involving(player).map(|pending| pending.invitation)
    }

    /// Drops the invitations whose deadline has come, earliest first.
    pub fn expire(&mut self, now: Duration) -> Vec<Invitation> {
        std::iter::from_fn(|| self.invitations.pop_expired(now)).collect()
    }

    /// Drops the invitation of a player who can no longer answer or be answered.
    pub fn cancel_invitation(&mut self, player: PlayerId) {
        self.invitations.remove(player);
    }

    /// Invitations waiting for an answer.
    pub fn pending_invitations(&self) -> usize {
        self.invitations.len()
    }

    /// The party a player belongs to.
    pub fn slots_of(&self, player: PlayerId) -> Option<PartySlots> {
        self.roster.slots_of(player)
    }

    /// Every party when a round of life is due, and none until the next one.
    pub fn due_for_life(&mut self, now: Duration) -> Vec<PartySlots> {
        if now < self.next_life {
            return Vec::new();
        }
        let interval = self.rules.life_interval;
        let following = self.next_life.saturating_add(interval);
        // A stalled world sends one round, not the ones it missed.
        self.next_life = if following > now {
            following
        } else {
            now.saturating_add(interval)
        };
        self.roster.parties().collect()
    }

    /// Whether a member is strictly closer to the monster than the range, which is excluded.
    pub fn in_experience_range(&self, member_cell: Cell, monster_cell: Cell) -> bool {
        let range = u32::from(self.rules.experience_range);
        member_cell.distance_squared(monster_cell) < range * range
    }

    /// Takes a member out of their party.
    pub fn leave(&mut self, player: PlayerId) -> Result<Departure, PartyRefusal> {
        let departure = self.roster.remove(player).ok_or(PartyRefusal::NotInParty)?;
        if let Departure::Disbanded {
            members: [Some(leader), ..],
        } = departure
        {
            self.invitations.remove(leader);
        }
        Ok(departure)
    }

    /// Lets a leader take a member out of the party.
    pub fn expel(&mut self, leader: PlayerId, member: PlayerId) -> Result<Departure, PartyRefusal> {
        match self.roster.leader_of(leader) {
            None => Err(PartyRefusal::NotInParty),
            Some(actual) if actual != leader => Err(PartyRefusal::NotLeader),
            Some(_) if self.roster.leader_of(member) != Some(leader) => Err(PartyRefusal::NotInParty),
            Some(_) => self.leave(member),
        }
    }

    fn require_free(&self, invitation: Invitation) -> Result<(), PartyRefusal> {
        let Invitation { inviter, invitee } = invitation;
        if self.invitation_of(inviter).is_some() || self.invitation_of(invitee).is_some() {
            return Err(PartyRefusal::Busy);
        }
        if self.roster.leader_of(inviter).is_some_and(|leader| leader != inviter) {
            return Err(PartyRefusal::NotLeader);
        }
        if self.roster.leader_of(invitee).is_some() {
            return Err(PartyRefusal::AlreadyGrouped);
        }
        Ok(())
    }

    fn require_close_levels(
        &self,
        invitation: Invitation,
        level_of: impl Fn(PlayerId) -> u16,
    ) -> Result<(), PartyRefusal> {
        let level = level_of(invitation.invitee);
        let members = self.slots_of(invitation.inviter).into_iter().flatten().flatten();
        let close = std::iter::once(invitation.inviter)
            .chain(members)
            .all(|member| level_of(member).abs_diff(level) <= self.rules.max_level_difference);
        close.then_some(()).ok_or(PartyRefusal::LevelGap)
    }
}
