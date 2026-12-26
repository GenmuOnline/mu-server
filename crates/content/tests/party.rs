mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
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

fn without_party(text: &str) -> String {
    let fields = [
        "[party]",
        "max_members",
        "max_level_difference",
        "invitation_seconds",
        "life_interval_milliseconds",
        "experience_range",
    ];
    let kept: Vec<_> = text
        .lines()
        .filter(|line| !fields.iter().any(|field| line.starts_with(field)))
        .collect();
    kept.join("\n")
}

fn world(table: &str) -> io::Result<(TestDirectory, PathBuf)> {
    let directory = TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, format!("[party]\n{table}\n"))?;
    Ok((directory, settings))
}

fn load(folder: &Path, settings: Option<&Path>) -> Result<Generation, ContentError> {
    load_for_world(folder, "repack-1.02i", settings, None).map(|server| server.generation)
}

fn party(generation: &Generation) -> Option<(u8, u16, Duration)> {
    let rules = generation.game_rules().party.as_ref()?;
    Some((
        rules.max_members(),
        rules.max_level_difference(),
        rules.invitation_timeout(),
    ))
}

fn rules(members: u8, levels: u16, seconds: u64) -> Option<(u8, u16, Duration)> {
    Some((members, levels, Duration::from_secs(seconds)))
}

/// The diagnostic of a world file whose second line is wrong.
fn world_rejection(line: &str) -> io::Result<String> {
    let (_directory, settings) = world(line)?;
    let Err(error) = load(&season_one(), Some(&settings)) else {
        return Err(io::Error::other(format!("{line} was accepted")));
    };
    let error = error.to_string();
    assert!(error.contains("server.toml:2:"), "{error}");
    Ok(error)
}

#[test]
fn the_real_profile_takes_five_members_130_levels_apart_and_five_seconds_to_answer() {
    let generation = load(&season_one(), None).expect("season one");
    assert_eq!(party(&generation), rules(5, 130, 5));
}

#[test]
fn a_world_file_can_change_one_value() -> io::Result<()> {
    let (_directory, settings) = world("max_members = 2")?;
    let generation = load(&season_one(), Some(&settings)).expect("a party of two");
    assert_eq!(party(&generation), rules(2, 130, 5));
    Ok(())
}

#[test]
fn each_value_comes_from_the_world_then_the_profile_then_the_generation() -> io::Result<()> {
    let directory = altered(|text| format!("{}\n[party]\nmax_level_difference = 100\n", without_party(text)))?;
    let manifest = directory.path().join("generation.toml");
    let mut text = fs::read_to_string(&manifest)?;
    text.push_str("\n[party]\nmax_members = 3\nmax_level_difference = 50\ninvitation_seconds = 9\n");
    text.push_str("life_interval_milliseconds = 750\nexperience_range = 7\n");
    fs::write(&manifest, text)?;
    let (_world, settings) = world("max_members = 4")?;
    let generation = load(directory.path(), Some(&settings)).expect("three layers");
    assert_eq!(party(&generation), rules(4, 100, 9));
    assert_eq!(life_interval(&generation), Some(Duration::from_millis(750)));
    assert_eq!(experience_range(&generation), Some(7));
    Ok(())
}

#[test]
fn a_world_that_declares_no_party_table_has_no_party_rules() -> io::Result<()> {
    let directory = altered(without_party)?;
    let generation = load(directory.path(), None).expect("no table");
    assert_eq!(party(&generation), None);
    Ok(())
}

#[test]
fn an_incomplete_table_names_the_missing_value() -> io::Result<()> {
    for field in ["max_members", "max_level_difference", "invitation_seconds"] {
        let directory = altered(|text| {
            let kept: Vec<_> = text.lines().filter(|line| !line.starts_with(field)).collect();
            kept.join("\n")
        })?;
        let error = load(directory.path(), None).expect_err(field).to_string();
        let reason = format!("no value configured for party.{field}");
        assert!(error.ends_with(&reason), "{error}");
    }
    Ok(())
}

#[test]
fn a_profile_value_out_of_range_names_its_file_and_line() -> io::Result<()> {
    let directory = altered(|text| text.replace("max_members = 5", "max_members = 6"))?;
    let text = fs::read_to_string(directory.path().join(PROFILE))?;
    let line = 1 + text.lines().take_while(|line| !line.starts_with("max_members")).count();
    let error = load(directory.path(), None).expect_err("six members").to_string();
    assert!(error.contains(&format!("repack-1.02i.toml:{line}:")), "{error}");
    assert!(error.contains("party.max_members"), "{error}");
    Ok(())
}

#[test]
fn more_members_than_the_client_shows_are_refused() -> io::Result<()> {
    let error = world_rejection("max_members = 6")?;
    assert!(error.contains("party.max_members"), "{error}");
    assert!(error.contains("client"), "{error}");
    Ok(())
}

#[test]
fn a_party_of_fewer_than_two_is_refused() -> io::Result<()> {
    for members in [0, 1] {
        let error = world_rejection(&format!("max_members = {members}"))?;
        assert!(error.contains("party.max_members"), "{error}");
        assert!(error.contains("at least 2"), "{error}");
    }
    Ok(())
}

#[test]
fn an_invitation_that_expires_at_once_is_refused() -> io::Result<()> {
    let error = world_rejection("invitation_seconds = 0")?;
    assert!(error.contains("party.invitation_seconds must be positive"), "{error}");
    Ok(())
}

#[test]
fn an_invitation_the_clock_cannot_reach_is_refused() -> io::Result<()> {
    let error = world_rejection(&format!("invitation_seconds = {}", i64::MAX))?;
    assert!(
        error.contains("party.invitation_seconds exceeds the clock's supported duration"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_misspelled_value_is_refused() -> io::Result<()> {
    let error = world_rejection("max_member = 4")?;
    assert!(error.contains("unknown field"), "{error}");
    assert!(error.contains("max_member"), "{error}");
    Ok(())
}

fn life_interval(generation: &Generation) -> Option<Duration> {
    let rules = generation.game_rules().party.as_ref()?;
    Some(rules.life_interval())
}

#[test]
fn the_real_profile_tells_party_life_every_second() {
    let generation = load(&season_one(), None).expect("season one");
    assert_eq!(life_interval(&generation), Some(Duration::from_secs(1)));
}

#[test]
fn a_world_file_can_change_how_often_party_life_is_told() -> io::Result<()> {
    let (_directory, settings) = world("life_interval_milliseconds = 250")?;
    let generation = load(&season_one(), Some(&settings)).expect("a quicker round");
    assert_eq!(life_interval(&generation), Some(Duration::from_millis(250)));
    Ok(())
}

#[test]
fn a_party_table_without_the_life_interval_names_it() -> io::Result<()> {
    let table = "[party]\nmax_members = 5\nmax_level_difference = 130\ninvitation_seconds = 5\nexperience_range = 10\n";
    let directory = altered(|text| format!("{}\n{table}", without_party(text)))?;
    let error = load(directory.path(), None)
        .expect_err("life_interval_milliseconds")
        .to_string();
    assert!(
        error.ends_with("repack-1.02i.toml: no value configured for party.life_interval_milliseconds"),
        "{error}"
    );
    Ok(())
}

#[test]
fn party_life_told_without_pause_is_refused() -> io::Result<()> {
    let error = world_rejection("life_interval_milliseconds = 0")?;
    assert!(
        error.contains("party.life_interval_milliseconds must be positive"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_life_interval_alone_does_not_declare_a_party() -> io::Result<()> {
    let directory = altered(without_party)?;
    let (_world, settings) = world("life_interval_milliseconds = 250")?;
    let error = load(directory.path(), Some(&settings)).expect_err("part of the rules");
    assert!(
        error.to_string().ends_with("no value configured for party.max_members"),
        "{error}"
    );
    Ok(())
}

fn experience_range(generation: &Generation) -> Option<u8> {
    let rules = generation.game_rules().party.as_ref()?;
    Some(rules.experience_range())
}

#[test]
fn the_real_profile_shares_experience_closer_than_ten_cells() {
    let generation = load(&season_one(), None).expect("season one");
    assert_eq!(experience_range(&generation), Some(10));
}

#[test]
fn a_world_file_can_change_how_close_experience_is_shared() -> io::Result<()> {
    let (_directory, settings) = world("experience_range = 4")?;
    let generation = load(&season_one(), Some(&settings)).expect("a shorter range");
    assert_eq!(experience_range(&generation), Some(4));
    Ok(())
}

#[test]
fn a_party_table_without_the_experience_range_names_it() -> io::Result<()> {
    let table = "[party]\nmax_members = 5\nmax_level_difference = 130\ninvitation_seconds = 5\nlife_interval_milliseconds = 1000\n";
    let directory = altered(|text| format!("{}\n{table}", without_party(text)))?;
    let error = load(directory.path(), None).expect_err("experience_range").to_string();
    assert!(
        error.ends_with("repack-1.02i.toml: no value configured for party.experience_range"),
        "{error}"
    );
    Ok(())
}

#[test]
fn an_experience_range_nobody_can_be_within_is_refused() -> io::Result<()> {
    let error = world_rejection("experience_range = 0")?;
    assert!(error.contains("party.experience_range must be positive"), "{error}");
    Ok(())
}

#[test]
fn an_experience_range_alone_does_not_declare_a_party() -> io::Result<()> {
    let directory = altered(without_party)?;
    let (_world, settings) = world("experience_range = 4")?;
    let error = load(directory.path(), Some(&settings)).expect_err("part of the rules");
    assert!(
        error.to_string().ends_with("no value configured for party.max_members"),
        "{error}"
    );
    Ok(())
}
