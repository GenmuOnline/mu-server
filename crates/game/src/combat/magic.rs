//! Magic damage of a cast skill.

use super::DamageRange;

/// Magic damage of a Dark Wizard or Magic Gladiator before a skill adds its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Wizardry {
    /// Energy with the additions of the wings and the right hand.
    pub damage: DamageRange,
    /// Percentage the item in the right hand adds to each end.
    pub rise: u32,
    /// Flat magic damage from drinks and effects, added after defense.
    pub bonus: u32,
}

impl Wizardry {
    /// The range of a skill: its damage at the bottom, half as much again at the top, then the rise.
    pub fn skill_damage(self, damage: u16) -> DamageRange {
        let damage = u32::from(damage);
        DamageRange {
            min: self.raised(self.damage.min.saturating_add(damage)),
            max: self.raised(self.damage.max.saturating_add(damage + damage / 2)),
        }
    }

    fn raised(self, end: u32) -> u32 {
        let added = u64::from(end) * u64::from(self.rise) / 100;
        end.saturating_add(u32::try_from(added).unwrap_or(u32::MAX))
    }
}
