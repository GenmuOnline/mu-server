//! The wear and repair numbers of the shipped generation.

#[path = "support/copy.rs"]
mod copy;
mod support;

use std::path::Path;
use std::{fs, io};

use support::TestDirectory;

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
    assert_eq!(wear.periodic_points.get(), 1);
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

fn wearing_without_points(points: Option<&str>) -> io::Result<String> {
    let directory = TestDirectory::new()?;
    copy::generation(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1"),
        directory.path(),
    )?;
    let file = directory.path().join("content/wear.toml");
    let original = fs::read_to_string(&file)?;
    let declaration = original
        .lines()
        .find(|line| line.starts_with("periodic_points"))
        .ok_or_else(|| io::Error::other("the wear fixture must declare periodic_points"))?;
    fs::write(file, original.replacen(declaration, points.unwrap_or_default(), 1))?;
    let Err(error) = content::load_for_world(directory.path(), "repack-1.02i", None, None) else {
        panic!("loaded wear.toml with periodic points set to {points:?}");
    };
    Ok(error.to_string())
}

#[test]
fn periodic_wear_points_must_be_declared_in_the_wear_table() -> io::Result<()> {
    let error = wearing_without_points(None)?;
    assert!(
        error.contains("wear.toml:2: ") && error.contains("periodic_points"),
        "{error}"
    );
    Ok(())
}

#[test]
fn zero_periodic_wear_points_report_the_file_and_key_line() -> io::Result<()> {
    let error = wearing_without_points(Some("periodic_points = 0"))?;
    assert!(
        error.contains("wear.toml:8: ") && error.contains("periodic_points"),
        "{error}"
    );
    Ok(())
}
