//! The leveling rules a world gets from the generation, the profile and its overrides.

use std::fs;
use std::path::{Path, PathBuf};

use game::{ClassKey, ProgressionRules};

mod support;

use support::TestDirectory;

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn load(profile: &str, settings: Option<&str>) -> Result<ProgressionRules, content::ContentError> {
    let directory = TestDirectory::new().unwrap_or_else(|reason| panic!("no directory: {reason}"));
    let path = settings.map(|text| {
        let path = directory.path().join("world.toml");
        fs::write(&path, text).unwrap_or_else(|reason| panic!("writing {path:?}: {reason}"));
        path
    });
    let generation = content::load_for_database(&season_one(), profile, path.as_deref(), None)?;
    let rules = generation.generation.game_rules().progression.clone();
    Ok(rules.unwrap_or_else(|| panic!("missing progression rules")))
}

fn repack(settings: &str) -> Result<ProgressionRules, content::ContentError> {
    load("repack-1.02i", Some(settings))
}

fn points(rules: &ProgressionRules, class: &str, level: u16) -> u16 {
    let points = rules.points_at(&ClassKey(class.into()), level);
    points.unwrap_or_else(|| panic!("no table for {class}"))
}

#[test]
fn the_repack_gives_six_points_from_level_221_and_seven_to_two_classes() {
    let rules = load("repack-1.02i", None).unwrap();
    assert_eq!((rules.maximum_level, rules.maximum_stat_value), (400, 64_000));
    for class in ["dark_knight", "dark_wizard", "fairy_elf"] {
        let earned = [2, 220, 221, 400].map(|level| points(&rules, class, level));
        assert_eq!(earned, [5, 5, 6, 6], "{class}");
    }
    for class in ["magic_gladiator", "dark_lord"] {
        let earned = [2, 220, 221].map(|level| points(&rules, class, level));
        assert_eq!(earned, [7, 7, 7], "{class}");
    }
}

#[test]
fn a_world_override_replaces_the_tiers_of_one_class_only() {
    let rules = repack("[progression.stat_points.dark_knight]\nby_level = [{ from_level = 2, points = 9 }]\n").unwrap();
    assert_eq!(points(&rules, "dark_knight", 221), 9);
    assert_eq!(points(&rules, "dark_wizard", 221), 6);
    assert_eq!(rules.maximum_level, 400);
}

#[test]
fn each_limit_is_overridden_on_its_own() {
    let rules = repack("[progression]\nmaximum_level = 300\n").unwrap();
    assert_eq!((rules.maximum_level, rules.maximum_stat_value), (300, 64_000));
}

fn refusal(settings: &str) -> String {
    let Err(error) = repack(settings) else {
        panic!("accepted {settings:?}");
    };
    error.to_string()
}

#[test]
fn broken_tiers_are_refused_with_their_class() {
    for by_level in [
        "[]",
        "[{ from_level = 3, points = 5 }]",
        "[{ from_level = 2, points = 5 }, { from_level = 2, points = 6 }]",
    ] {
        let error = refusal(&format!(
            "[progression.stat_points.dark_knight]\nby_level = {by_level}\n"
        ));
        assert!(error.contains("progression.stat_points.dark_knight"), "{error}");
        assert!(error.contains("world.toml:"), "{error}");
    }
}

#[test]
fn points_that_do_not_fit_the_balance_are_refused() {
    for points in ["65536", "-1", "2.5"] {
        let error = refusal(&format!(
            "[progression.stat_points.dark_knight]\nby_level = [{{ from_level = 2, points = {points} }}]\n"
        ));
        assert!(error.contains("world.toml:2"), "{error}");
    }
}

#[test]
fn an_unknown_class_is_refused() {
    let error = refusal("[progression.stat_points.summoner]\nby_level = [{ from_level = 2, points = 5 }]\n");
    assert!(error.contains("summoner"), "{error}");
}

#[test]
fn an_unknown_field_is_refused() {
    let error = refusal("[progression]\nmax_level = 300\n");
    assert!(error.contains("max_level"), "{error}");
}

#[test]
fn a_lower_cap_that_strands_an_inherited_tier_names_both_files() {
    let error = refusal("[progression]\nmaximum_level = 200\n");
    assert!(error.contains("repack-1.02i.toml:"), "{error}");
    assert!(error.contains("world.toml:2"), "{error}");
}

const GENERATION: &str = "generation.toml";

/// A copy of season 1 whose manifest went through `change`, with a profile that sets nothing.
fn edited_season(change: impl Fn(String) -> String) -> TestDirectory {
    let copy = TestDirectory::new().unwrap_or_else(|reason| panic!("no directory: {reason}"));
    copy_tree(&season_one(), copy.path());
    let manifest = copy.path().join(GENERATION);
    let text = fs::read_to_string(&manifest).unwrap_or_else(|reason| panic!("reading {manifest:?}: {reason}"));
    fs::write(&manifest, change(text)).unwrap_or_else(|reason| panic!("writing {manifest:?}: {reason}"));
    let plain = copy.path().join("profiles/plain.toml");
    fs::write(&plain, "").unwrap_or_else(|reason| panic!("writing {plain:?}: {reason}"));
    copy
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|reason| panic!("creating {to:?}: {reason}"));
    let entries = fs::read_dir(from).unwrap_or_else(|reason| panic!("reading {from:?}: {reason}"));
    for entry in entries {
        let entry = entry.unwrap_or_else(|reason| panic!("reading {from:?}: {reason}"));
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap_or_else(|reason| panic!("copying to {target:?}: {reason}"));
        }
    }
}

fn loaded(
    season: &TestDirectory,
    profile: &str,
    settings: Option<&str>,
) -> Result<Option<ProgressionRules>, content::ContentError> {
    let path = settings.map(|text| {
        let path = season.path().join("world.toml");
        fs::write(&path, text).unwrap_or_else(|reason| panic!("writing {path:?}: {reason}"));
        path
    });
    let generation = content::load_for_database(season.path(), profile, path.as_deref(), None)?;
    Ok(generation.generation.game_rules().progression.clone())
}

fn rejection(season: &TestDirectory, profile: &str, settings: Option<&str>) -> String {
    match loaded(season, profile, settings) {
        Err(error) => error.to_string(),
        Ok(rules) => panic!("accepted {rules:?}"),
    }
}

fn without_section(manifest: String) -> String {
    match manifest.split_once("[progression]") {
        Some((before, _)) => before.to_owned(),
        None => panic!("the manifest has no progression"),
    }
}

#[test]
fn the_generation_alone_gives_the_dark_lord_five_points() {
    let season = edited_season(|manifest| manifest);
    let rules = loaded(&season, "plain", None).unwrap().unwrap();
    let earned = [
        "dark_knight",
        "dark_wizard",
        "fairy_elf",
        "dark_lord",
        "magic_gladiator",
    ]
    .map(|class| points(&rules, class, 221));
    assert_eq!(earned, [5, 5, 5, 5, 7]);
}

#[test]
fn a_world_without_any_progression_has_no_rules() {
    let season = edited_season(without_section);
    assert_eq!(loaded(&season, "plain", None).unwrap(), None);
}

#[test]
fn tiers_without_limits_are_refused_wherever_they_are_declared() {
    let season = edited_season(without_section);
    let tiers = "[progression.stat_points.dark_knight]\nby_level = [{ from_level = 2, points = 9 }]\n";
    for (profile, settings) in [("plain", Some(tiers)), ("repack-1.02i", None)] {
        let error = rejection(&season, profile, settings);
        assert!(error.contains("progression.maximum_level"), "{error}");
    }
}

#[test]
fn tiers_of_the_generation_without_its_limits_are_refused() {
    let season = edited_season(|manifest| {
        let limits = "maximum_level = 400\nmaximum_stat_value = 64000\n";
        assert!(manifest.contains(limits), "no limits");
        manifest.replace(limits, "")
    });
    let error = rejection(&season, "plain", None);
    assert!(error.contains("progression.maximum_level"), "{error}");
}

#[test]
fn a_broken_tier_is_refused_even_when_a_later_layer_replaces_it() {
    let season = edited_season(|manifest| {
        let knight = "[progression.stat_points.dark_knight]\nby_level = [{ from_level = 2,";
        assert!(manifest.contains(knight), "no knight table");
        manifest.replace(
            knight,
            "[progression.stat_points.dark_knight]\nby_level = [{ from_level = 0,",
        )
    });
    let error = rejection(&season, "repack-1.02i", None);
    assert!(error.contains("generation.toml:"), "{error}");
    assert!(error.contains("progression.stat_points.dark_knight"), "{error}");
}

#[test]
fn a_class_without_points_is_named() {
    let season = edited_season(|manifest| {
        let lord = "[progression.stat_points.dark_lord]\nby_level = [{ from_level = 2, points = 5 }]\n";
        assert!(manifest.contains(lord), "no dark lord table");
        manifest.replace(lord, "")
    });
    let error = rejection(&season, "plain", None);
    assert!(error.contains("progression.stat_points.dark_lord"), "{error}");
}
