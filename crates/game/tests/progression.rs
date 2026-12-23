//! The stat points a class earns for each level it reaches.

use std::collections::BTreeMap;

use game::{ClassKey, LevelPoints, PointTier, ProgressionRules};

fn tier(from_level: u16, points: u16) -> PointTier {
    PointTier { from_level, points }
}

fn knight_rules() -> ProgressionRules {
    let Some(points) = LevelPoints::new(vec![tier(2, 5), tier(221, 6)]) else {
        panic!("invalid tiers");
    };
    ProgressionRules {
        maximum_level: 400,
        maximum_stat_value: 64_000,
        stat_points: BTreeMap::from([(ClassKey("dark_knight".into()), points)]),
    }
}

#[test]
fn points_follow_the_level_that_was_just_reached() {
    let rules = knight_rules();
    let knight = ClassKey("dark_knight".into());
    for (level, points) in [(2, 5), (220, 5), (221, 6), (400, 6)] {
        assert_eq!(rules.points_at(&knight, level), Some(points), "level {level}");
    }
}

#[test]
fn a_class_without_a_table_has_no_answer() {
    assert_eq!(knight_rules().points_at(&ClassKey("dark_lord".into()), 2), None);
}

#[test]
fn tiers_must_cover_the_first_level_up_and_increase() {
    for refused in [vec![], vec![tier(3, 5)], vec![tier(2, 5), tier(2, 6)]] {
        assert_eq!(LevelPoints::new(refused.clone()), None, "{refused:?}");
    }
}

#[test]
fn level_zero_is_not_a_level_a_tier_can_start_at() {
    assert_eq!(LevelPoints::new(vec![tier(0, 5)]), None);
}
