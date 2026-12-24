use std::error::Error;
use std::path::Path;
use std::time::Duration;

use game::items::ItemKey;
use game::recovery::Potion;

fn season_one() -> Result<content::Generation, content::ContentError> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    content::load_for_database(&folder, "repack-1.02i", None, None).map(|server| server.generation)
}

#[test]
fn the_repack_profile_recovers_with_the_recorded_numbers() -> Result<(), Box<dyn Error>> {
    let generation = season_one()?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;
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
