use super::{LootDeath, MonsterDropRules};
use crate::{Dice, ExactDecimal};

/// Whether a roll of the species divisor stays below `threshold × (rate + bonus / 100)`, without rounding.
pub(super) fn passes(death: &LootDeath<'_>, rules: &MonsterDropRules, dice: &mut dyn Dice) -> bool {
    let face = u128::from(dice.roll(death.monster.item_rate));
    // A world without common drops gives none to anyone, whatever the bonus.
    if death.rates.common_chance_multiplier() == 0.0 {
        return false;
    }
    let threshold = u64::from(rules.numbers().common_threshold);
    let world = death.rates.common_chance_decimal().times(threshold).split();
    let bonus = ExactDecimal::from(death.vip_drop_bonus_percent)
        .times(threshold)
        .percent()
        .split();
    // A limit too large to hold is above every face.
    let Some(limit) = world.zip(bonus).and_then(|(world, bonus)| world.plus(bonus)) else {
        return true;
    };
    face < limit.whole || (face == limit.whole && limit.fraction.iter().any(|&digit| digit != 0))
}
