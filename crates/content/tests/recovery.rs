mod support;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Duration;

use game::items::ItemKey;
use game::recovery::Potion;

fn season_one(settings: Option<&Path>) -> Result<content::Generation, content::ContentError> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    content::load_for_database(&folder, "repack-1.02i", settings, None).map(|server| server.generation)
}

#[test]
fn the_repack_profile_recovers_with_the_recorded_numbers() -> Result<(), Box<dyn Error>> {
    let generation = season_one(None)?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;
    assert!(!rules.refuse_full);
    assert_eq!(rules.pulse, Duration::from_secs(1));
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
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[recovery]\nrefuse_full = true\n")?;
    let generation = season_one(Some(&settings))?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;

    assert!(rules.refuse_full);
    Ok(())
}

#[test]
fn refusing_full_potions_requires_a_boolean() -> Result<(), Box<dyn Error>> {
    let directory = support::TestDirectory::new()?;
    let settings = directory.path().join("server.toml");
    fs::write(&settings, "[recovery]\nrefuse_full = 1\n")?;
    let Err(error) = season_one(Some(&settings)) else {
        return Err("accepted a numeric refuse_full".into());
    };
    let error = error.to_string();

    assert!(error.contains("server.toml:2:") && error.contains("boolean"), "{error}");
    Ok(())
}
