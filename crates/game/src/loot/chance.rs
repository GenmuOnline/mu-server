use std::num::NonZeroU32;

use super::{LootDeath, LootRules};
use crate::{Dice, ExactDecimal};

// A fraction of a face is settled nine decimal places at a time.
const PLACES: usize = 9;
const FRACTION_SIDES: NonZeroU32 = NonZeroU32::MIN.saturating_add(999_999_999);

/// Whether a roll of the species divisor stays below `threshold × (rate + bonus / 100)`, without rounding.
pub(super) fn passes(death: &LootDeath<'_>, rules: &LootRules, dice: &mut dyn Dice) -> bool {
    let face = u128::from(dice.roll(death.monster.item_rate));
    let threshold = u64::from(rules.common_threshold);
    let world = death.rates.common_chance_decimal().times(threshold).split();
    let bonus = ExactDecimal::from(death.vip_drop_bonus_percent)
        .times(threshold)
        .percent()
        .split();
    let limit = world.plus(bonus);
    if face != limit.whole {
        return face < limit.whole;
    }
    let length = limit
        .fraction
        .iter()
        .rposition(|&digit| digit != 0)
        .map_or(0, |last| last + 1);
    below_fraction(&limit.fraction[..length], dice)
}

fn below_fraction(digits: &[u8], dice: &mut dyn Dice) -> bool {
    for group in digits.chunks(PLACES) {
        let expected = (0..PLACES).fold(0, |number, place| {
            number * 10 + u32::from(group.get(place).copied().unwrap_or(0))
        });
        let face = dice.roll(FRACTION_SIDES);
        if face != expected {
            return face < expected;
        }
    }
    false
}
