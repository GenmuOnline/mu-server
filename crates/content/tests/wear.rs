//! The wear and repair numbers of the shipped generation.

use std::path::Path;

fn season() -> content::Generation {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    content::load_for_world(&path, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap_or_else(|e| panic!("invalid season: {e}"))
}

#[test]
fn season_one_carries_the_original_wear_and_repair_numbers() {
    let settings = season().wear.expect("season-1 declares wear.toml");
    let wear = &settings.wear;
    assert_eq!(
        [
            wear.normal_weapon_limit,
            wear.bow_limit,
            wear.staff_limit,
            wear.armor_limit,
            wear.periodic_limit
        ],
        [564, 780, 1_050, 69, 564]
    );
    assert_eq!((wear.periodic_interval.get(), wear.shield_factor), (10, 5));
    assert_eq!(wear.periodic_points, 1);
    assert_eq!(wear.armor_factors.len(), 4);
    assert_eq!(wear.companion_wear[3].divisors.map(|divisor| divisor.get()), [20, 10]);
    assert_eq!(wear.transformation_wear.divisors.map(|divisor| divisor.get()), [50, 1]);
    let repair = settings.repair;
    assert_eq!(
        (
            repair.price_cap,
            repair.broken_percent,
            repair.self_surcharge_percent,
            repair.self_minimum_level
        ),
        (1_000_000_000, 40, 5, 50)
    );
    assert_eq!(settings.repairers, [243, 246, 251]);
}
