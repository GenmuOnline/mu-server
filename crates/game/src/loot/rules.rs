use std::num::{NonZeroU8, NonZeroU32};

use thiserror::Error;

use crate::{Dice, ExactDecimal};

use super::CellOffset;

// Option odds are faces of a hundred-sided roll.
const CERTAINTY: u32 = 100;
const HIGHEST_ADDITIONAL: u8 = 7;

/// The configured numbers of monster drops, before they are checked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterDropNumbers {
    /// The common chance is this over the species divisor, before rates and bonuses.
    pub common_threshold: u32,
    /// The Excellent route is face one of a roll this wide; without it there is none.
    pub excellent_one_in: Option<NonZeroU32>,
    /// A death without an item leaves its ordinary pile when a roll of the money divisor is below this.
    pub zen_threshold: u32,
    /// Zen added to the ordinary pile after its percent.
    pub zen_extra: ExactDecimal,
    /// The chance of extra piles; without it there are none.
    pub extra_zen: Option<ExtraZenRules>,
    /// Skill and luck of a common item.
    pub common_options: OptionOdds,
    /// Skill and luck of an Excellent item.
    pub excellent_options: OptionOdds,
    /// Threshold of each mask attempt; the first guarantees an Excellent bit.
    pub excellent_mask_below: [u8; 6],
    /// The additional option, one tier for each face of its three-sided roll.
    pub additional: [AdditionalTier; 3],
}

/// The faces of a hundred an option roll must stay below.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OptionOdds {
    /// For the item's skill.
    pub skill_below: u32,
    /// For luck.
    pub luck_below: u32,
}

/// What one tier of the additional option needs and gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdditionalTier {
    /// The face of a hundred the roll must stay below.
    pub below: u32,
    /// The grade it gives.
    pub grade: u8,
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

/// Why drop numbers cannot be used.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum MonsterDropRulesError {
    /// Face one never comes out of a one-sided roll.
    #[error("the Excellent route needs a roll of at least two sides")]
    ExcellentNeverDrops,
    /// The first mask attempt must be certain and further attempts cannot become more likely.
    #[error("the Excellent mask must start at 100 and its thresholds cannot increase")]
    ExcellentMask,
    /// The winning face is not one of the roll.
    #[error("extra Zen remainder {remainder} is not below {one_in}")]
    ExtraRemainder {
        /// The winning face.
        remainder: u32,
        /// Sides of the roll.
        one_in: NonZeroU32,
    },
    /// The farthest offset does not fit a cell displacement.
    #[error("extra Zen offsets from {from} over {count} cells do not fit")]
    ExtraOffsets {
        /// Lowest offset.
        from: i8,
        /// How many offsets.
        count: NonZeroU8,
    },
    /// An option face above a hundred.
    #[error("option odds of {below} are above a hundred")]
    OptionOdds {
        /// The configured face.
        below: u32,
    },
    /// A grade no item can hold.
    #[error("additional grade {grade} is not between 1 and 7")]
    AdditionalGrade {
        /// The configured grade.
        grade: u8,
    },
}

/// Drop numbers that every roll can honour.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterDropRules(MonsterDropNumbers);

impl MonsterDropRules {
    /// Refuses numbers that could never come out or would build an invalid item.
    pub fn new(numbers: MonsterDropNumbers) -> Result<Self, MonsterDropRulesError> {
        if numbers.excellent_one_in == Some(NonZeroU32::MIN) {
            return Err(MonsterDropRulesError::ExcellentNeverDrops);
        }
        Self::check_excellent_mask(numbers.excellent_mask_below)?;
        if let Some(extra) = numbers.extra_zen {
            extra.check()?;
        }
        check_options(&numbers)?;
        Ok(Self(numbers))
    }

    /// Verifies an Excellent mask before a configuration layer can replace it.
    pub fn check_excellent_mask(thresholds: [u8; 6]) -> Result<(), MonsterDropRulesError> {
        if u32::from(thresholds[0]) != CERTAINTY || !thresholds.windows(2).all(|pair| pair[0] >= pair[1]) {
            return Err(MonsterDropRulesError::ExcellentMask);
        }
        Ok(())
    }

    /// The fixed Zen added to the ordinary pile.
    pub fn zen_extra(&self) -> ExactDecimal {
        self.0.zen_extra
    }

    pub(super) fn numbers(&self) -> &MonsterDropNumbers {
        &self.0
    }
}

fn check_options(numbers: &MonsterDropNumbers) -> Result<(), MonsterDropRulesError> {
    let odds = [numbers.common_options, numbers.excellent_options];
    let faces = odds.iter().flat_map(|odds| [odds.skill_below, odds.luck_below]);
    let mut faces = faces.chain(numbers.additional.iter().map(|tier| tier.below));
    if let Some(below) = faces.find(|&below| below > CERTAINTY) {
        return Err(MonsterDropRulesError::OptionOdds { below });
    }
    let mut grades = numbers.additional.iter().map(|tier| tier.grade);
    match grades.find(|grade| !(1..=HIGHEST_ADDITIONAL).contains(grade)) {
        Some(grade) => Err(MonsterDropRulesError::AdditionalGrade { grade }),
        None => Ok(()),
    }
}

impl ExtraZenRules {
    fn check(self) -> Result<(), MonsterDropRulesError> {
        if self.remainder >= self.one_in.get() {
            return Err(MonsterDropRulesError::ExtraRemainder {
                remainder: self.remainder,
                one_in: self.one_in,
            });
        }
        let farthest = self.offset_from.checked_add_unsigned(self.offset_count.get() - 1);
        match farthest {
            Some(_) => Ok(()),
            None => Err(MonsterDropRulesError::ExtraOffsets {
                from: self.offset_from,
                count: self.offset_count,
            }),
        }
    }

    pub(super) fn offset(self, dice: &mut dyn Dice) -> CellOffset {
        let mut axis = || {
            let step = dice.roll(self.offset_count.into());
            self.offset_from
                .saturating_add_unsigned(u8::try_from(step).unwrap_or(u8::MAX))
        };
        let x = axis();
        CellOffset { x, y: axis() }
    }
}
