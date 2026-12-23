use game::{LevelTier, LevelTiers};

#[test]
fn the_levels_where_a_percentage_changes_are_the_start_of_each_tier() {
    let tiers = [(1, 1), (100, 2), (201, 3)].map(|(from_level, percent)| LevelTier { from_level, percent });
    let tiers = LevelTiers::new(tiers.to_vec()).unwrap();

    assert_eq!(tiers.thresholds().collect::<Vec<_>>(), [1, 100, 201]);
}
