mod support;

use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::{AttackSpeedError, AttackSpeedMode, AttackSpeedRules};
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

/// The real generation with one line of its profile replaced.
fn altered(line: &str, replacement: &str) -> io::Result<TestDirectory> {
    let directory = TestDirectory::new()?;
    copy(&season_one(), directory.path())?;
    let path = directory.path().join(PROFILE);
    let text = fs::read_to_string(&path)?;
    assert!(text.contains(line), "the profile no longer has {line:?}");
    fs::write(&path, text.replacen(line, replacement, 1))?;
    Ok(directory)
}

fn load(folder: &Path, settings: Option<&Path>) -> Result<Generation, ContentError> {
    load_for_world(folder, "repack-1.02i", settings, None).map(|server| server.generation)
}

fn rules(mode: AttackSpeedMode) -> Result<AttackSpeedRules, AttackSpeedError> {
    let two = NonZeroU8::MIN.saturating_add(1);
    let ms = Duration::from_millis;
    AttackSpeedRules::new(mode, two, ms(800), Duration::from_micros(5_330), ms(200))
}

#[test]
fn the_real_profile_only_observes_the_1_02i_attack_pace() {
    let generation = load(&season_one(), None).expect("season one");
    assert_eq!(
        generation.game_rules().attack_speed,
        rules(AttackSpeedMode::Observe).ok()
    );
}

#[test]
fn a_world_file_can_start_limiting_without_repeating_the_values() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[attack_speed]\nmode = 'limit'\n")?;
    let generation = load(&season_one(), Some(&settings)).expect("limiting world");
    assert_eq!(generation.game_rules().attack_speed, rules(AttackSpeedMode::Limit).ok());
    Ok(())
}

#[test]
fn a_profile_without_the_table_has_no_attack_pace() -> io::Result<()> {
    let directory = altered("[attack_speed]", "[attack_speed_removed]")?;
    let path = directory.path().join(PROFILE);
    let text = fs::read_to_string(&path)?;
    let (kept, _) = text.split_once("[attack_speed_removed]").expect("marker");
    fs::write(&path, kept)?;
    let generation = load(directory.path(), None).expect("no table");
    assert_eq!(generation.game_rules().attack_speed, None);
    Ok(())
}

#[test]
fn an_incomplete_table_names_the_missing_value() -> io::Result<()> {
    let directory = altered("minimum_interval_milliseconds = 200", "")?;
    let error = load(directory.path(), None).expect_err("incomplete table");
    assert!(
        error
            .to_string()
            .ends_with("no value configured for attack_speed.minimum_interval_milliseconds"),
        "{error}"
    );
    Ok(())
}

#[test]
fn an_unusable_value_is_reported_where_it_is_written() -> io::Result<()> {
    let cases = [
        ("mode = \"observe\"", "mode = \"ban\"", "unknown variant `ban`"),
        ("credits = 2", "credits = 0", "nonzero"),
        ("credits = 2", "credits = 3", "at most 2 attack credits"),
        (
            "base_interval_milliseconds = 800",
            "base_interval_milliseconds = 0",
            "nonzero",
        ),
        (
            "milliseconds_per_speed = 5.33",
            "milliseconds_per_speed = -1.0",
            "milliseconds_per_speed",
        ),
        (
            "milliseconds_per_speed = 5.33",
            "milliseconds_per_speed = nan",
            "milliseconds_per_speed",
        ),
        (
            "milliseconds_per_speed = 5.33",
            "milliseconds_per_speed = 1e300",
            "milliseconds_per_speed",
        ),
        (
            "minimum_interval_milliseconds = 200",
            "minimum_interval_milliseconds = 0",
            "nonzero",
        ),
        (
            "minimum_interval_milliseconds = 200",
            "minimum_interval_milliseconds = 801",
            "exceeds the base interval",
        ),
        (
            "credits = 2",
            "credits = 2\nsanction = true",
            "unknown field `sanction`",
        ),
    ];
    for (line, replacement, reason) in cases {
        let directory = altered(line, replacement)?;
        let error = load(directory.path(), None).expect_err(replacement).to_string();
        let path = directory.path().join(PROFILE);
        let text = fs::read_to_string(&path)?;
        let written = replacement.lines().last().expect("replacement");
        let number = 1 + text.lines().position(|line| line.starts_with(written)).expect("line");
        let location = format!("{}:{number}: ", content::diagnostic_path(&path));
        assert!(error.starts_with(&location), "{replacement}: {error}");
        assert!(error.contains(reason), "{replacement}: {error}");
    }
    Ok(())
}
