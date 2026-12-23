//! The experience curve and what each share of a proposal is worth.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::{ClassKey, ExperienceProposal, Kill, KillId, PlayerId, ShareMode};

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
    #[error("the proposal answers another death")]
    OtherDeath,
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
    /// The accumulated experience of a recipient does not fit.
    #[error("the accumulated experience of {0:?} overflows")]
    ExperienceOverflow(PlayerId),
    /// The free points of a recipient do not fit.
    #[error("the stat points of {0:?} overflow")]
    PointsOverflow(PlayerId),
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

/// A checked proposal, ready to be applied to the world once.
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
        return Err(ProposalError::OtherDeath);
    }
    let eligible: BTreeSet<PlayerId> = match kill.mode {
        ShareMode::Individual => kill.contributions.iter().map(|entry| entry.player).collect(),
        ShareMode::Party => party.iter().copied().collect(),
    };
    match (kill.mode, proposal.party_total) {
        (ShareMode::Party, None) => return Err(ProposalError::MissingTotal),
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

/// Caps each share at its level, then applies the rate plus the VIP bonus once; all or nothing.
pub fn grant(
    kill: &Kill,
    party: &[PlayerId],
    proposal: &ExperienceProposal,
    recipients: &[Recipient],
) -> Result<ExperienceGrant, GrantError> {
    validate_proposal(kill, party, proposal)?;
    let known: BTreeMap<_, _> = recipients.iter().map(|one| (one.player, one)).collect();
    let rate = kill.rates.monster_experience_multiplier();
    let shares = proposal
        .shares
        .iter()
        .map(|share| {
            let player = share.recipient;
            let recipient = known.get(&player).ok_or(GrantError::UnknownRecipient(player))?;
            let base = share.base_experience.min(experience_to_leave(recipient.level));
            let experience = scaled(base, rate, recipient.vip_bonus_percent).ok_or(GrantError::Overflow(player))?;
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

/// `base * (rate + bonus / 100)` without intermediate rounding, truncated once.
fn scaled(base: u64, rate: f64, bonus_percent: u32) -> Option<u64> {
    let bonus = u128::from(base).checked_mul(u128::from(bonus_percent))?;
    let total = hundredths(base, rate)?.checked_add(bonus)?;
    u64::try_from(total / 100).ok()
}

/// Whole hundredths of `base * rate`; dropping the rest cannot change the truncated result.
fn hundredths(base: u64, rate: f64) -> Option<u128> {
    let bits = rate.to_bits();
    let (exponent, fraction) = ((bits >> 52) & 0x7ff, bits & ((1 << 52) - 1));
    // The rate is `mantissa * 2^(exponent - 1075)`.
    let (mantissa, exponent) = match exponent {
        0 => (fraction, 1),
        _ => (fraction | (1 << 52), exponent),
    };
    let product = u128::from(base).checked_mul(u128::from(mantissa))?.checked_mul(100)?;
    if product == 0 {
        return Some(0);
    }
    match exponent.checked_sub(1075) {
        Some(up) => product.checked_mul(1_u128.checked_shl(u32::try_from(up).ok()?)?),
        None => Some(product.checked_shr(u32::try_from(1075 - exponent).ok()?).unwrap_or(0)),
    }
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
