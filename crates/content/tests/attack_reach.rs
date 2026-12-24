mod support;

use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::AttackReachRules;
use support::TestDirectory;

const PROFILE: &str = "profiles/repack-1.02i.toml";

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The real generation with its profile edited.
fn altered(edit: impl FnOnce(&str) -> String) -> io::Result<TestDirectory> {
    let directory = TestDirectory::new()?;
    copy(&season_one(), directory.path())?;
    let path = directory.path().join(PROFILE);
    let text = fs::read_to_string(&path)?;
    let edited = edit(&text);
    assert_ne!(edited, text, "the edit changed nothing");
    fs::write(&path, edited)?;
    Ok(directory)
}

fn load(folder: &Path, settings: Option<&Path>) -> Result<Generation, ContentError> {
    load_for_world(folder, "repack-1.02i", settings, None).map(|server| server.generation)
}

fn rules(hand: u8, spear: u8, bow: u8) -> Option<AttackReachRules> {
    Some(AttackReachRules {
        hand: NonZeroU8::new(hand)?,
        spear: NonZeroU8::new(spear)?,
        bow: NonZeroU8::new(bow)?,
    })
}

#[test]
fn the_real_profile_reaches_as_far_as_main() {
    let generation = load(&season_one(), None).expect("season one");
    assert_eq!(generation.game_rules().attack_reach, rules(18, 22, 60));
}

#[test]
fn a_world_file_can_change_one_reach() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[attack_reach]\nbow_tenths = 70\n")?;
    let generation = load(&season_one(), Some(&settings)).expect("longer bows");
    assert_eq!(generation.game_rules().attack_reach, rules(18, 22, 70));
    Ok(())
}

#[test]
fn a_profile_without_the_table_has_no_reach() -> io::Result<()> {
    let directory = altered(|text| {
        let kept: Vec<_> = text.lines().filter(|line| !line.contains("_tenths")).collect();
        kept.join("\n").replace("[attack_reach]", "")
    })?;
    let generation = load(directory.path(), None).expect("no table");
    assert_eq!(generation.game_rules().attack_reach, None);
    Ok(())
}

#[test]
fn an_incomplete_table_names_the_missing_value() -> io::Result<()> {
    let directory = altered(|text| text.replace("spear_tenths = 22", ""))?;
    let error = load(directory.path(), None).expect_err("incomplete table");
    assert!(
        error
            .to_string()
            .ends_with("no value configured for attack_reach.spear_tenths"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_reach_of_zero_is_refused() -> io::Result<()> {
    let directory = altered(|text| text.replace("hand_tenths = 18", "hand_tenths = 0"))?;
    let error = load(directory.path(), None).expect_err("zero reach").to_string();
    assert!(error.contains("nonzero"), "{error}");
    Ok(())
}
