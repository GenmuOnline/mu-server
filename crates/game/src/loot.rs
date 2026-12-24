//! What one death leaves on the floor: the draws made at once and the Zen priced later.

mod chance;
mod item;
#[cfg(test)]
mod roll_tests;
mod rules;
mod zen;
#[cfg(test)]
mod zen_tests;

pub use item::{DropDurability, LevelDrops, LootCandidate, MonsterDropTableError, MonsterDropTables};
pub use rules::{
    AdditionalTier, ExtraZenRules, MonsterDropNumbers, MonsterDropRules, MonsterDropRulesError, OptionOdds,
};
pub use zen::{ZenAmounts, ZenLoss, zen_amount};

use crate::items::ItemInstance;
use crate::{Cell, Dice, KillRates, MonsterKind};

/// The piles that wait for the base experience of their death.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZenRoll {
    /// Whether the ordinary pile was drawn.
    pub ordinary: bool,
    /// Where the four extra piles land, if they were drawn.
    pub extra_offsets: Option<[CellOffset; 4]>,
}

/// A displacement from the cell of a death.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CellOffset {
    /// Columns.
    pub x: i8,
    /// Rows.
    pub y: i8,
}

impl CellOffset {
    /// The cell this far from `cell`, or `None` outside the map.
    pub fn from_cell(self, cell: Cell) -> Option<Cell> {
        Some(Cell {
            x: cell.x.checked_add_signed(self.x)?,
            y: cell.y.checked_add_signed(self.y)?,
        })
    }
}

/// Everything about one death that its draws depend on.
#[derive(Clone, Copy, Debug)]
pub struct LootDeath<'a> {
    /// Species of the monster.
    pub monster: &'a MonsterKind,
    /// Rates in force when it died.
    pub rates: KillRates,
    /// VIP bonus to the chance of an item, added to the world's rate.
    pub vip_drop_bonus_percent: u32,
    /// Candidates of each monster level.
    pub tables: &'a MonsterDropTables,
}

/// What one death leaves, drawn once in its own turn.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LootRoll {
    /// The item, if any.
    pub item: Option<ItemInstance>,
    /// The Zen piles still to be priced.
    pub zen: ZenRoll,
}

/// Draws everything a death leaves; call it once for each death.
pub fn roll(death: &LootDeath<'_>, rules: &MonsterDropRules, dice: &mut dyn Dice) -> LootRoll {
    let item = item::draw(death, rules, dice);
    let zen = draw_zen(death, rules, item.is_some(), dice);
    LootRoll { item, zen }
}

// A zero Zen rate spends no rolls, so those that follow stay as they were.
fn draw_zen(death: &LootDeath<'_>, rules: &MonsterDropRules, has_item: bool, dice: &mut dyn Dice) -> ZenRoll {
    if death.rates.zen_amount_multiplier() == 0.0 {
        return ZenRoll {
            ordinary: false,
            extra_offsets: None,
        };
    }
    let numbers = rules.numbers();
    let ordinary = !has_item && dice.roll(death.monster.money_rate) < numbers.zen_threshold;
    let extra_offsets = numbers
        .extra_zen
        .filter(|extra| dice.roll(extra.one_in) == extra.remainder)
        .map(|extra| std::array::from_fn(|_| extra.offset(dice)));
    ZenRoll {
        ordinary,
        extra_offsets,
    }
}
