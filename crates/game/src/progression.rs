//! How far a character grows and what each level is worth, without I/O.

use std::collections::BTreeMap;

use crate::ClassKey;

/// Points earned by reaching a level, from that level until the next tier starts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PointTier {
    /// First level reached that earns these points.
    pub from_level: u16,
    /// Free points earned.
    pub points: u16,
}

/// The points of one class by the level reached.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LevelPoints(Vec<PointTier>);

impl LevelPoints {
    /// Requires strictly increasing levels from 1 on, the first one covering level 2.
    pub fn new(tiers: Vec<PointTier>) -> Option<Self> {
        let covers_first = tiers.first().is_some_and(|tier| (1..=2).contains(&tier.from_level));
        let ordered = tiers.windows(2).all(|pair| pair[0].from_level < pair[1].from_level);
        (covers_first && ordered).then_some(Self(tiers))
    }

    fn at(&self, level: u16) -> u16 {
        let reached = self.0.partition_point(|tier| tier.from_level <= level);
        let tier = reached.checked_sub(1).and_then(|index| self.0.get(index));
        tier.map_or(0, |tier| tier.points)
    }
}

/// Everything a world configures about levelling up.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgressionRules {
    /// A character of this level levels up no further.
    pub maximum_level: u16,
    /// Highest value a single attribute can reach.
    pub maximum_stat_value: u16,
    /// Points by class.
    pub stat_points: BTreeMap<ClassKey, LevelPoints>,
}

impl ProgressionRules {
    /// The only lookup of level-up points; `None` for a class without a table.
    pub fn points_at(&self, class: &ClassKey, attained_level: u16) -> Option<u16> {
        self.stat_points.get(class).map(|points| points.at(attained_level))
    }
}
