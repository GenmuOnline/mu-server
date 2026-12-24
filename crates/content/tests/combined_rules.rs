//! One world load carries its skills, summons, leveling rules and MUna selection together.

mod support;

use std::error::Error;
use std::fs;
use std::path::Path;

use content::load_for_world;
use game::skills::{SkillEffect, SkillKey};
use support::TestDirectory;

const SEASON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const EXAMPLE: &str = include_str!("../../../config/muna.example.toml");

#[test]
fn item_reloads_keep_skill_references_beside_the_rest_of_the_world() -> Result<(), Box<dyn Error>> {
    let root = TestDirectory::new()?;
    let settings = root.path().join("world.toml");
    fs::write(&settings, EXAMPLE)?;
    let season = Path::new(SEASON);
    let server = load_for_world(season, "repack-1.02i", Some(&settings), None)?;
    let mut generation = server.generation;

    assert!(server.muna.is_some());
    assert!(generation.game_rules().progression.is_some());
    for skill in generation.skills().kinds() {
        if let SkillEffect::Summon { species } = skill.effect {
            assert!(generation.monsters.iter().any(|kind| kind.number == species));
        }
    }

    let items = fs::read_to_string(season.join("content/items.toml"))?;
    let file = root.path().join("items.toml");
    fs::write(&file, items.replace("\"triple_shot\"", "\"no_such_skill\""))?;
    let error = generation
        .reload_items(&file)
        .err()
        .ok_or("an unknown skill was accepted")?;
    assert!(error.to_string().contains("unknown skill"), "{error}");
    fs::write(&file, items)?;
    generation.reload_items(&file)?;
    let short_bow = generation.items().get("short_bow").ok_or("no short bow")?;
    assert_eq!(short_bow.skill, Some(SkillKey("triple_shot".to_owned())));
    Ok(())
}
