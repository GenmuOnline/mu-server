//! What one death leaves on the floor: the draws made at once and the Zen priced later.

mod chance;
mod item;
#[cfg(test)]
mod roll_tests;
mod zen;
#[cfg(test)]
mod zen_tests;

pub use item::{LevelDrops, LootCandidate, LootTables};
pub use zen::{ZenAmounts, ZenLoss, zen_amount};

use std::num::{NonZeroU8, NonZeroU32};

use crate::items::{ItemCatalog, ItemInstance};
use crate::{Cell, Dice, ExactDecimal, KillRates, MonsterKind};

/// The configured numbers of monster drops.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LootRules {
    /// The common chance is this over the species divisor, before rates and bonuses.
    pub common_threshold: u32,
    /// One death in this many takes the Excellent route; without it there is none.
    pub excellent_one_in: Option<NonZeroU32>,
    /// A death without an item leaves its ordinary pile when a roll of the money divisor is below this.
    pub zen_threshold: u32,
    /// Zen added to the ordinary pile after its percent.
    pub zen_extra: ExactDecimal,
    /// The chance of extra piles; without it there are none.
    pub extra_zen: Option<ExtraZenRules>,
}

/// How often the extra piles come out and where they land.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtraZenRules {
    /// Sides of the roll.
    pub one_in: NonZeroU32,
    /// The face that drops the piles.
    pub remainder: u32,
    /// Lowest offset from the cell of the death on each axis.
    pub offset_from: i8,
    /// How many consecutive offsets each axis can take, starting at `offset_from`.
    pub offset_count: NonZeroU8,
}

impl ExtraZenRules {
    fn offset(self, dice: &mut dyn Dice) -> CellOffset {
        let mut axis = || {
            let step = dice.roll(self.offset_count.into());
            self.offset_from
                .saturating_add_unsigned(u8::try_from(step).unwrap_or(u8::MAX))
        };
        let x = axis();
        CellOffset { x, y: axis() }
    }
}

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
    pub tables: &'a LootTables,
    /// Definitions of the candidates.
    pub catalog: &'a ItemCatalog,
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
pub fn roll(death: &LootDeath<'_>, rules: &LootRules, dice: &mut dyn Dice) -> LootRoll {
    let item = item::draw(death, rules, dice);
    let zen = draw_zen(death, rules, item.is_some(), dice);
    LootRoll { item, zen }
}

// A zero Zen rate spends no rolls, so those that follow stay as they were.
fn draw_zen(death: &LootDeath<'_>, rules: &LootRules, has_item: bool, dice: &mut dyn Dice) -> ZenRoll {
    if death.rates.zen_amount_multiplier() == 0.0 {
        return ZenRoll {
            ordinary: false,
            extra_offsets: None,
        };
    }
    let ordinary = !has_item && dice.roll(death.monster.money_rate) < rules.zen_threshold;
    let extra_offsets = rules
        .extra_zen
        .filter(|extra| dice.roll(extra.one_in) == extra.remainder)
        .map(|extra| std::array::from_fn(|_| extra.offset(dice)));
    ZenRoll {
        ordinary,
        extra_offsets,
    }
}
