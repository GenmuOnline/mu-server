use std::num::NonZeroU32;

use thiserror::Error;

use super::{LootRules, ZenRoll};
use crate::{ExactDecimal, ExperienceProposal, KillRates, MAX_CARRIED_ZEN};

/// What each drawn pile is worth, or why it is lost.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZenAmounts {
    /// The ordinary pile; `None` if it was not drawn or is worth nothing.
    pub ordinary: Option<Result<NonZeroU32, ZenLoss>>,
    /// Each of the extra piles; `None` if they were not drawn or are worth nothing.
    pub extra: Option<Result<NonZeroU32, ZenLoss>>,
}

/// Why a drawn pile cannot be paid.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ZenLoss {
    /// The individual shares do not fit together.
    #[error("the sum of the base experience shares overflows")]
    BaseOverflow,
    /// The base times the Zen rate does not fit.
    #[error("base {base} times the Zen rate overflows")]
    ProductOverflow {
        /// Base experience of the death.
        base: u64,
    },
    /// The pile would hold more than a character can carry.
    #[error("a pile of {amount} Zen is above the most a character carries")]
    AboveCap {
        /// What the pile would hold.
        amount: u128,
    },
}

/// Prices the drawn piles from the accepted proposal and the rates of its death.
///
/// `percent` is the money bonus of whoever gave the last blow, taken at the death.
pub fn zen_amount(
    roll: &ZenRoll,
    proposal: &ExperienceProposal,
    rates: KillRates,
    rules: &LootRules,
    percent: &ExactDecimal,
) -> ZenAmounts {
    let product = scaled_base(proposal, rates);
    if product == Ok(0) {
        return ZenAmounts {
            ordinary: None,
            extra: None,
        };
    }
    let ordinary = |product: u64| {
        let bonus = percent.times(product).percent().split();
        let added = bonus.plus(rules.zen_extra.times(1).split()).whole;
        pile(added.saturating_add(u128::from(product)))
    };
    ZenAmounts {
        ordinary: roll.ordinary.then(|| product.and_then(ordinary)),
        extra: roll
            .extra_offsets
            .map(|_| product.and_then(|product| pile(u128::from(product)))),
    }
}

// The base experience of the death times its Zen rate, truncated once.
fn scaled_base(proposal: &ExperienceProposal, rates: KillRates) -> Result<u64, ZenLoss> {
    let base = match proposal.party_total {
        Some(total) => total,
        None => proposal
            .shares
            .iter()
            .try_fold(0_u64, |sum, share| sum.checked_add(share.base_experience))
            .ok_or(ZenLoss::BaseOverflow)?,
    };
    let scaled = rates.zen_amount_decimal().times(base).split().whole;
    u64::try_from(scaled).map_err(|_| ZenLoss::ProductOverflow { base })
}

fn pile(amount: u128) -> Result<NonZeroU32, ZenLoss> {
    u32::try_from(amount)
        .ok()
        .filter(|&amount| amount <= MAX_CARRIED_ZEN)
        .and_then(NonZeroU32::new)
        .ok_or(ZenLoss::AboveCap { amount })
}
