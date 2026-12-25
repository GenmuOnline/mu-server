//! The experience curve and what each share of a proposal is worth.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::{ClassKey, ExactDecimal, ExperienceProposal, Kill, KillId, PlayerId, ShareMode};

/// Experience that leaves `level` behind; level zero asks for none.
pub fn experience_to_leave(level: u16) -> u64 {
    let level = u64::from(level);
    let over = level.saturating_sub(350);
    10 * level * level * (level + 9) + 1000 * over * over * (over + 9)
}

/// What the world knows about a player who may receive experience.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Recipient {
    /// The player.
    pub player: PlayerId,
    /// Level whose threshold caps the share.
    pub level: u16,
    /// VIP experience bonus held for this death.
    pub vip_bonus_percent: u32,
}

/// A proposal does not answer the death it claims to.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ProposalError {
    /// It names another death.
    #[error("the proposal answers {answered:?}, not {death:?}")]
    OtherDeath {
        /// The death being resolved.
        death: KillId,
        /// The death the proposal names.
        answered: KillId,
    },
    /// A share goes to somebody the death does not reward.
    #[error("{0:?} takes no part in the death")]
    Stranger(PlayerId),
    /// A recipient is listed twice.
    #[error("{0:?} has two shares")]
    Duplicate(PlayerId),
    /// An eligible player has no share.
    #[error("{0:?} has no share")]
    Missing(PlayerId),
    /// A party death came without its common total.
    #[error("a party death needs its common total")]
    MissingTotal,
    /// A party death with nobody eligible came with a total to share.
    #[error("a party without eligible members takes a total of zero, not {0}")]
    TotalWithoutMembers(u64),
    /// An individual death came with a common total.
    #[error("an individual death takes no common total")]
    UnexpectedTotal,
}

/// Nothing can be granted for a proposal.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum GrantError {
    /// The proposal does not match the death.
    #[error(transparent)]
    Proposal(#[from] ProposalError),
    /// The level and bonus of an eligible player were not supplied.
    #[error("nothing is known about {0:?}")]
    UnknownRecipient(PlayerId),
    /// The amount of a share does not fit.
    #[error("the experience of {0:?} overflows")]
    Overflow(PlayerId),
}

/// What a character has grown so far.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Progress {
    /// Current level.
    pub level: u16,
    /// Accumulated experience.
    pub experience: u64,
    /// Points not yet spent on attributes.
    pub unspent_stat_points: u16,
}

/// Largest experience a character can hold, which storage keeps as a signed column.
pub const MAXIMUM_EXPERIENCE: u64 = i64::MAX.unsigned_abs();

/// A grant was not applied, and nobody received anything.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum ExperienceError {
    /// The death was already resolved, or was never awaiting experience.
    #[error("death {0:?} is not awaiting experience")]
    NotAwaited(KillId),
    /// The answer came when the death no longer accepts one.
    #[error("death {0:?} waited too long for its experience")]
    Expired(KillId),
    /// The answer cannot be priced.
    #[error(transparent)]
    Refused(#[from] GrantError),
    /// The host never recorded what a present recipient has grown.
    #[error("no progress is recorded for {0:?}")]
    MissingProgress(PlayerId),
    /// The accumulated experience of a recipient does not fit.
    #[error("the accumulated experience of {0:?} overflows")]
    ExperienceOverflow(PlayerId),
    /// The free points of a recipient do not fit.
    #[error("{points} points of level {level} do not fit on the {balance} of {player:?}")]
    PointsOverflow {
        /// The recipient.
        player: PlayerId,
        /// Level being reached.
        level: u16,
        /// Free points already held.
        balance: u16,
        /// Points that level is worth.
        points: u16,
    },
    /// No points are configured for a recipient's class.
    #[error("no stat points are configured for class {0:?}")]
    NoStatPoints(ClassKey),
}

/// The experience one player is about to receive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Share {
    /// Who receives it.
    pub player: PlayerId,
    /// Amount after the cap, the world's rate and the bonus.
    pub experience: u64,
}

/// A checked and priced proposal: what each recipient of one death would receive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExperienceGrant {
    pub(crate) kill: KillId,
    pub(crate) mode: ShareMode,
    pub(crate) monster: u16,
    pub(crate) finisher: PlayerId,
    pub(crate) finishing_damage: u32,
    pub(crate) shares: Vec<Share>,
}

impl ExperienceGrant {
    /// The amounts, in the order the proposal listed them.
    pub fn shares(&self) -> &[Share] {
        &self.shares
    }
}

/// One share each for the contributors, or for `party`, which alone carries a total.
pub fn validate_proposal(kill: &Kill, party: &[PlayerId], proposal: &ExperienceProposal) -> Result<(), ProposalError> {
    if proposal.kill != kill.id {
        return Err(ProposalError::OtherDeath {
            death: kill.id,
            answered: proposal.kill,
        });
    }
    let eligible: BTreeSet<PlayerId> = match kill.mode {
        ShareMode::Individual => kill.contributions.iter().map(|entry| entry.player).collect(),
        ShareMode::Party => party.iter().copied().collect(),
    };
    match (kill.mode, proposal.party_total) {
        (ShareMode::Party, None) => return Err(ProposalError::MissingTotal),
        (ShareMode::Party, Some(total)) if eligible.is_empty() && total != 0 => {
            return Err(ProposalError::TotalWithoutMembers(total));
        }
        (ShareMode::Individual, Some(_)) => return Err(ProposalError::UnexpectedTotal),
        _ => {}
    }
    let mut seen = BTreeSet::new();
    for share in &proposal.shares {
        if !eligible.contains(&share.recipient) {
            return Err(ProposalError::Stranger(share.recipient));
        }
        if !seen.insert(share.recipient) {
            return Err(ProposalError::Duplicate(share.recipient));
        }
    }
    match eligible.difference(&seen).next() {
        Some(&absent) => Err(ProposalError::Missing(absent)),
        None => Ok(()),
    }
}

/// Caps each share at its level and applies rate plus VIP bonus once; a rate of zero grants zero.
pub fn grant(
    kill: &Kill,
    party: &[PlayerId],
    proposal: &ExperienceProposal,
    recipients: &[Recipient],
) -> Result<ExperienceGrant, GrantError> {
    validate_proposal(kill, party, proposal)?;
    let known: BTreeMap<_, _> = recipients.iter().map(|one| (one.player, one)).collect();
    let rate = ExactDecimal::canonical(kill.rates.monster_experience_multiplier());
    let shares = proposal
        .shares
        .iter()
        .map(|share| {
            let player = share.recipient;
            let recipient = known.get(&player).ok_or(GrantError::UnknownRecipient(player))?;
            let base = share.base_experience.min(experience_to_leave(recipient.level));
            let experience = rate
                .and_then(|rate| scaled(base, rate, recipient.vip_bonus_percent))
                .filter(|&amount| amount <= MAXIMUM_EXPERIENCE)
                .ok_or(GrantError::Overflow(player))?;
            Ok(Share { player, experience })
        })
        .collect::<Result<_, GrantError>>()?;
    Ok(ExperienceGrant {
        kill: kill.id,
        mode: kill.mode,
        monster: kill.object_index,
        finisher: kill.finisher.player,
        finishing_damage: kill.finishing_damage,
        shares,
    })
}

/// `base * (rate + bonus / 100)` over the rate's canonical decimal, truncated once.
fn scaled(base: u64, rate: ExactDecimal, bonus_percent: u32) -> Option<u64> {
    // A world that turned experience off grants none, whatever the bonus.
    if rate == ExactDecimal::ZERO {
        return Some(0);
    }
    let bonus = ExactDecimal::from(bonus_percent).times(base).percent().split()?;
    u64::try_from(rate.times(base).split()?.plus(bonus)?.whole).ok()
}

#[cfg(test)]
mod tests {
    use super::experience_to_leave;

    #[test]
    fn the_curve_matches_the_game_server_below_and_above_level_350() {
        assert_eq!(experience_to_leave(0), 0);
        assert_eq!(experience_to_leave(1), 100);
        assert_eq!(experience_to_leave(387), 656_059_240);
    }
}
