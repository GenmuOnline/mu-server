use std::num::NonZeroU32;

use super::{HitRules, PERCENT};
use crate::Dice;

/// Whether a swing connects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Accuracy {
    /// The swing fails.
    Miss,
    /// The swing connects.
    Full,
    /// A lucky swing against a target too evasive for the attacker, at a share of the damage.
    Reduced,
}

/// Rolls a swing of the given attack success rate against the given block rate.
pub fn roll_accuracy(attack_rating: u32, evasion: u32, dice: &mut dyn Dice) -> Accuracy {
    roll_accuracy_with(attack_rating, evasion, HitRules::default(), dice)
}

pub(super) fn roll_accuracy_with(attack_rating: u32, evasion: u32, rules: HitRules, dice: &mut dyn Dice) -> Accuracy {
    if attack_rating < evasion {
        return match dice.roll(PERCENT) < u32::from(rules.lucky_hit_percent) {
            true => Accuracy::Reduced,
            false => Accuracy::Miss,
        };
    }
    // Only zero evasion lets a zero rating get here, and it cannot roll.
    let Some(sides) = NonZeroU32::new(attack_rating) else {
        return Accuracy::Miss;
    };
    // The roll is doubled before the remainder, as the repack's executable does.
    let doubled = u64::from(dice.roll(sides)) * 2 % u64::from(attack_rating);
    match doubled < u64::from(evasion) {
        true => Accuracy::Miss,
        false => Accuracy::Full,
    }
}
