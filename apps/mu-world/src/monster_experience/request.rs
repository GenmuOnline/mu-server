//! What one death lends the rule, detached from the world so that it can be evaluated anywhere.

use std::num::{NonZeroU16, NonZeroU32};

use game::{ClassKey, Kill, KillId, PlayerId, ShareMode};
use muna::{ExperienceContributor, ExperienceMember, ExperienceRecipient};
use thiserror::Error;

/// A player as they were when the death was confirmed.
#[derive(Clone, Debug)]
pub(crate) struct Participant {
    pub(crate) player: PlayerId,
    pub(crate) level: NonZeroU16,
    pub(crate) class: ClassKey,
}

/// The facts of a death cannot be lent to the rule.
#[derive(Debug, Eq, Error, PartialEq)]
pub(crate) enum RequestError {
    #[error("a recipient of the death has no known level and class")]
    UnknownParticipant,
    #[error("the finisher has level zero")]
    FinisherLevel,
    #[error("a contribution has no damage")]
    NoDamage,
    #[error("the death has more recipients than ordinals")]
    TooManyRecipients,
}

pub(crate) struct ExperienceRequest {
    kill: KillId,
    monster_level: u16,
    max_life: NonZeroU32,
    finisher_level: NonZeroU16,
    party: bool,
    /// The player of ordinal `n` sits at `n - 1`.
    lent: Vec<Participant>,
    contributions: Vec<(ExperienceRecipient, NonZeroU32)>,
    members: Vec<ExperienceRecipient>,
}

impl ExperienceRequest {
    /// `people` knows at least every contributor and member; `party` counts only for a party death.
    pub(crate) fn new(kill: &Kill, people: &[Participant], party: &[PlayerId]) -> Result<Self, RequestError> {
        let mut request = Self {
            kill: kill.id,
            monster_level: kill.monster_level,
            max_life: kill.max_life,
            finisher_level: NonZeroU16::new(kill.finisher.level).ok_or(RequestError::FinisherLevel)?,
            party: kill.mode == ShareMode::Party,
            lent: Vec::new(),
            contributions: Vec::new(),
            members: Vec::new(),
        };
        for contribution in &kill.contributions {
            let damage = NonZeroU32::new(contribution.damage).ok_or(RequestError::NoDamage)?;
            let recipient = request.ordinal(contribution.player, people)?;
            request.contributions.push((recipient, damage));
        }
        let members: &[PlayerId] = if request.party { party } else { &[] };
        for &player in members {
            let recipient = request.ordinal(player, people)?;
            request.members.push(recipient);
        }
        Ok(request)
    }

    fn ordinal(&mut self, player: PlayerId, people: &[Participant]) -> Result<ExperienceRecipient, RequestError> {
        let at = if let Some(at) = self.lent.iter().position(|lent| lent.player == player) {
            at
        } else {
            let person = people.iter().find(|person| person.player == player);
            self.lent.push(person.ok_or(RequestError::UnknownParticipant)?.clone());
            self.lent.len() - 1
        };
        u16::try_from(at + 1)
            .ok()
            .and_then(NonZeroU16::new)
            .map(ExperienceRecipient)
            .ok_or(RequestError::TooManyRecipients)
    }

    /// Inline size plus what it owns on the heap.
    pub(crate) fn lent_bytes(&self) -> usize {
        let classes: usize = self.lent.iter().map(|lent| lent.class.0.len()).sum();
        std::mem::size_of::<Self>()
            + std::mem::size_of_val(self.lent.as_slice())
            + std::mem::size_of_val(self.contributions.as_slice())
            + std::mem::size_of_val(self.members.as_slice())
            + classes
    }

    pub(super) fn kill(&self) -> KillId {
        self.kill
    }

    pub(super) fn monster_level(&self) -> u16 {
        self.monster_level
    }

    pub(super) fn max_life(&self) -> NonZeroU32 {
        self.max_life
    }

    pub(super) fn finisher_level(&self) -> NonZeroU16 {
        self.finisher_level
    }

    pub(super) fn is_party(&self) -> bool {
        self.party
    }

    pub(super) fn player(&self, recipient: ExperienceRecipient) -> Option<PlayerId> {
        Some(self.participant(recipient)?.player)
    }

    pub(super) fn contributions(&self) -> Option<Vec<ExperienceContributor<'_>>> {
        self.contributions
            .iter()
            .map(|&(recipient, damage)| {
                let member = self.member(recipient)?;
                Some(ExperienceContributor { member, damage })
            })
            .collect()
    }

    pub(super) fn members(&self) -> Option<Vec<ExperienceMember<'_>>> {
        self.members.iter().map(|&recipient| self.member(recipient)).collect()
    }

    fn member(&self, recipient: ExperienceRecipient) -> Option<ExperienceMember<'_>> {
        let person = self.participant(recipient)?;
        Some(ExperienceMember {
            recipient,
            level: person.level,
            class: &person.class.0,
        })
    }

    fn participant(&self, recipient: ExperienceRecipient) -> Option<&Participant> {
        self.lent.get(usize::from(recipient.0.get()) - 1)
    }
}
