mod support;

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use game::items::ItemKey;
use game::recovery::Potion;

fn season_one(settings: Option<&Path>) -> Result<content::Generation, content::ContentError> {
    load(&season_one_path(), settings)
}

fn season_one_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn load(folder: &Path, settings: Option<&Path>) -> Result<content::Generation, content::ContentError> {
    content::load_for_database(folder, "repack-1.02i", settings, None).map(|server| server.generation)
}

fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let to = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn altered_profile(edit: impl FnOnce(&str) -> String) -> std::io::Result<support::TestDirectory> {
    let directory = support::TestDirectory::new()?;
    copy_tree(&season_one_path(), directory.path())?;
    let path = directory.path().join("profiles/repack-1.02i.toml");
    let text = fs::read_to_string(&path)?;
    let changed = edit(&text);
    assert_ne!(text, changed);
    fs::write(path, changed)?;
    Ok(directory)
}

fn world_settings(directory: &Path, value: &str) -> std::io::Result<PathBuf> {
    let settings = directory.join("server.toml");
    fs::write(&settings, format!("[recovery]\nrefuse_full = {value}\n"))?;
    Ok(settings)
}

#[test]
fn the_repack_profile_declares_refuse_full_off_and_keeps_the_recorded_numbers() -> Result<(), Box<dyn Error>> {
    let generation = season_one(None)?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;
    assert!(!rules.refuse_full);
    assert_eq!(rules.pulse, Duration::from_secs(1));
    assert_eq!(rules.kill_delay, Duration::from_millis(2000));
    assert_eq!(rules.kill_bonus_divisor.get(), 8);
    assert_eq!(rules.kill_queue_capacity.get(), 10);
    assert_eq!((rules.resources.every_pulses, rules.resources.mana_per_mille), (3, 37));
    assert_eq!(
        rules.potions.get(&ItemKey("large_healing_potion".to_owned())),
        Some(&Potion::Life {
            flat: 300,
            per_level: 2,
            percent: 40
        })
    );
    Ok(())
}

#[test]
fn a_world_can_enable_refusing_full_potions() -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    let settings = world_settings(directory.path(), "true")?;
    let generation = season_one(Some(&settings))?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;

    assert!(rules.refuse_full);
    let profile = season_one(None)?;
    let mut inherited = profile
        .game_rules()
        .recovery
        .clone()
        .ok_or("no profile recovery rules")?;
    inherited.refuse_full = true;
    assert_eq!(*rules, inherited);
    Ok(())
}

#[test]
fn the_repack_profile_must_declare_the_full_potion_rule() -> Result<(), Box<dyn Error>> {
    let directory = altered_profile(|text| text.replace("refuse_full = false\n", ""))?;
    let Err(error) = load(directory.path(), None) else {
        return Err("loaded a recovery profile without refuse_full".into());
    };
    assert!(error.to_string().contains("recovery.refuse_full"), "{error}");
    Ok(())
}

#[test]
fn a_world_can_turn_off_the_profiles_full_potion_rule() -> Result<(), Box<dyn Error>> {
    let directory = altered_profile(|text| text.replace("refuse_full = false", "refuse_full = true"))?;
    let profile = load(directory.path(), None)?;
    assert!(
        profile
            .game_rules()
            .recovery
            .as_ref()
            .ok_or("no recovery rules")?
            .refuse_full
    );
    let settings = world_settings(directory.path(), "false")?;
    let world = load(directory.path(), Some(&settings))?;

    assert!(
        !world
            .game_rules()
            .recovery
            .as_ref()
            .ok_or("no recovery rules")?
            .refuse_full
    );
    Ok(())
}

#[test]
fn refusing_full_potions_requires_a_boolean() -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    let settings = world_settings(directory.path(), "1")?;
    let Err(error) = season_one(Some(&settings)) else {
        return Err("accepted a numeric refuse_full".into());
    };
    let error = error.to_string();

    assert!(error.contains("server.toml:2:") && error.contains("boolean"), "{error}");
    Ok(())
}

#[test]
fn a_world_can_override_the_kill_recovery_delay_and_share() -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(
        &settings,
        "[recovery]\nkill_delay_milliseconds = 3000\nkill_bonus_divisor = 4\n",
    )?;
    let generation = season_one(Some(&settings))?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;
    assert_eq!(rules.kill_delay, Duration::from_secs(3));
    assert_eq!(rules.kill_bonus_divisor.get(), 4);
    Ok(())
}

#[test]
fn a_recovery_profile_must_declare_the_kill_delay() -> Result<(), Box<dyn Error>> {
    missing_kill_setting("kill_delay_milliseconds", "2000")
}

#[test]
fn a_recovery_profile_must_declare_the_kill_bonus_divisor() -> Result<(), Box<dyn Error>> {
    missing_kill_setting("kill_bonus_divisor", "8")
}

fn missing_kill_setting(key: &str, value: &str) -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    copy_tree(&season_one_path(), directory.path())?;
    let path = directory.path().join("profiles/repack-1.02i.toml");
    let text = fs::read_to_string(&path)?;
    fs::write(path, text.replace(&format!("{key} = {value}\n"), ""))?;
    let Err(error) = load(directory.path(), None) else {
        return Err(format!("loaded recovery rules without {key}").into());
    };
    let error = error.to_string();
    assert!(
        error.contains("repack-1.02i.toml:") && error.contains(&format!("recovery.{key}")),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_zero_kill_bonus_divisor_names_the_file_and_key_line() -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[recovery]\nkill_bonus_divisor = 0\n")?;
    let Err(error) = season_one(Some(&settings)) else {
        return Err("accepted a zero kill bonus divisor".into());
    };
    assert!(
        error
            .to_string()
            .ends_with("server.toml:2: recovery.kill_bonus_divisor must be positive"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_recovery_profile_must_declare_the_kill_queue_capacity() -> Result<(), Box<dyn Error>> {
    missing_kill_setting("kill_queue_capacity", "10")
}

#[test]
fn a_zero_kill_queue_capacity_names_the_file_and_key_line() -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[recovery]\nkill_queue_capacity = 0\n")?;
    let Err(error) = season_one(Some(&settings)) else {
        return Err("accepted a zero kill queue capacity".into());
    };
    assert!(
        error
            .to_string()
            .ends_with("server.toml:2: recovery.kill_queue_capacity must be positive"),
        "{error}"
    );
    Ok(())
}
