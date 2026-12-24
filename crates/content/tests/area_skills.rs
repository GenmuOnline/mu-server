mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::skills::AreaLimits;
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

fn limits(milliseconds: u64, lists_per_cast: u8, targets_per_list: u8) -> Option<AreaLimits> {
    Some(AreaLimits {
        window: Duration::from_millis(milliseconds),
        lists_per_cast,
        targets_per_list,
    })
}

#[test]
fn the_real_profile_takes_five_lists_of_five_for_eight_seconds() {
    let generation = load(&season_one(), None).expect("season one");
    assert_eq!(generation.game_rules().area_skills, limits(8000, 5, 5));
}

#[test]
fn a_world_file_can_change_one_limit() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[skills.area]\nlists_per_cast = 3\n")?;
    let generation = load(&season_one(), Some(&settings)).expect("fewer lists");
    assert_eq!(generation.game_rules().area_skills, limits(8000, 3, 5));
    Ok(())
}

#[test]
fn a_profile_without_the_table_has_no_area_limits() -> io::Result<()> {
    let directory = altered(|text| {
        let kept: Vec<_> = text
            .lines()
            .filter(|line| {
                !["window_milliseconds", "lists_per_cast", "targets_per_list"]
                    .iter()
                    .any(|field| line.starts_with(field))
            })
            .collect();
        kept.join("\n").replace("[skills.area]", "")
    })?;
    let generation = load(directory.path(), None).expect("no table");
    assert_eq!(generation.game_rules().area_skills, None);
    Ok(())
}

#[test]
fn an_incomplete_table_names_the_missing_value() -> io::Result<()> {
    let directory = altered(|text| text.replace("targets_per_list = 5", ""))?;
    let error = load(directory.path(), None).expect_err("incomplete table");
    assert!(
        error
            .to_string()
            .ends_with("no value configured for skills.area.targets_per_list"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_limit_of_zero_is_refused() -> io::Result<()> {
    let directory = altered(|text| text.replace("lists_per_cast = 5", "lists_per_cast = 0"))?;
    let error = load(directory.path(), None).expect_err("zero lists").to_string();
    assert!(error.contains("nonzero"), "{error}");
    Ok(())
}
