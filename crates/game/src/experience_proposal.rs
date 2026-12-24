use crate::{KillId, PlayerId};

/// Base experience a world rule proposes for one death, before caps, rates and bonuses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExperienceProposal {
    /// The death it answers.
    pub kill: KillId,
    /// One share for each recipient, in the order the recipients were supplied to the rule.
    pub shares: Vec<ExperienceShare>,
    /// Common total before division, present only for a party death.
    pub party_total: Option<u64>,
}

/// The base experience of one recipient.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExperienceShare {
    /// Who receives it.
    pub recipient: PlayerId,
    /// Value before the level cap, the world's rate and any bonus.
    pub base_experience: u64,
}
