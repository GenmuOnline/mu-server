//! Support skills: the numbers a catalog gives them and what they are worth.

use std::num::NonZeroU16;

use crate::items::Requirements;

/// A value that grows with the level of the skill and the energy of the caster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Growth {
    /// Added once for the skill, and once more for each of its levels.
    pub per_level: u16,
    /// Energy of the caster per extra point.
    pub energy_divisor: NonZeroU16,
}

/// What a support skill does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    /// Gives back life at once.
    Heal(Growth),
}

// The original uses level 0 for anything past the highest skill level.
const HIGHEST_SKILL_LEVEL: u8 = 7;

impl Growth {
    fn base(self, skill_level: u8) -> u32 {
        let level = if skill_level > HIGHEST_SKILL_LEVEL {
            0
        } else {
            skill_level
        };
        u32::from(self.per_level) * (u32::from(level) + 1)
    }

    /// The value with the energy share truncated before anything else.
    pub(crate) fn truncated(self, stats: Requirements, skill_level: u8) -> u32 {
        self.base(skill_level) + u32::from(stats.energy / self.energy_divisor)
    }
}
