//! One world load carries its skills, summons, leveling rules and MUna selection together.

mod support;

use std::error::Error;
use std::fs;
use std::path::Path;

use content::load_for_world;
use game::items::ItemSkill;
use game::skills::{SkillAction, SkillKey};
use support::TestDirectory;

const SEASON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const EXAMPLE: &str = include_str!("../../../config/muna.example.toml");
const BOW: &str = "key = \"short_bow\"";

#[test]
fn a_reload_granting_a_missing_skill_leaves_the_world_ready_for_a_retry() -> Result<(), Box<dyn Error>> {
    let root = TestDirectory::new()?;
    let settings = root.path().join("world.toml");
    fs::write(&settings, EXAMPLE)?;
    let season = Path::new(SEASON);
    let server = load_for_world(season, "repack-1.02i", Some(&settings), None)?;
    let mut generation = server.generation;
    let granted = Some(ItemSkill::Grants(SkillKey("triple_shot".to_owned())));

    assert!(server.muna.is_some());
    assert!(generation.game_rules().progression.is_some());
    let summons: Vec<_> = generation
        .skills()
        .kinds()
        .filter_map(|skill| match &skill.action {
            SkillAction::Summon { monster } => Some(monster),
            _ => None,
        })
        .collect();
    assert_eq!(summons.len(), 7);
    for monster in summons {
        assert!(generation.monsters.iter().any(|kind| &kind.key == monster));
    }

    let items = fs::read_to_string(season.join("content/items.toml"))?;
    let (before, bow) = items.split_once(BOW).ok_or("no short bow record")?;
    let bow = bow.replacen("durability = 20", "durability = 23", 1);
    let changed = format!("{before}{BOW}{bow}");
    let file = root.path().join("items.toml");
    fs::write(&file, changed.replace("\"triple_shot\"", "\"no_such_skill\""))?;
    let error = generation
        .reload_items(&file)
        .err()
        .ok_or("an unknown skill was accepted")?;
    assert!(error.to_string().contains("unknown skill"), "{error}");
    let kept = generation.items().get("short_bow").ok_or("no short bow")?;
    assert_eq!((kept.durability, &kept.skill), (20, &granted));

    fs::write(&file, changed)?;
    generation.reload_items(&file)?;
    let reloaded = generation.items().get("short_bow").ok_or("no short bow")?;
    assert_eq!((reloaded.durability, &reloaded.skill), (23, &granted));
    Ok(())
}
