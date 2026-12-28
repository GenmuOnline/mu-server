use std::fs;
use std::time::Duration;

use super::{Config, PROFILE, Scratch, append, example_config, load, refuses, without_obfuscation};

const SETTINGS: &str = "world-settings.toml";

#[test]
fn file_monsters_require_death_rules_at_the_selected_profile() {
    let (_scratch, world, _) = monster_world("file-monsters-missing-death");
    refuses(&world, &["world.toml:14: world.game_profile", PROFILE, "[death]"]);
}

#[test]
fn file_monsters_accept_death_rules_from_each_layer() {
    let (scratch, world, death) = monster_world("file-monsters-layered-death");

    for file in ["generation.toml", PROFILE, SETTINGS] {
        let original = fs::read_to_string(scratch.0.join(file)).expect("read layer");
        append(&scratch, file, &death);
        let generation = world
            .load_generation()
            .unwrap_or_else(|error| panic!("{file}: {error}"));
        assert_eq!(generation.monsters.first().expect("file monster").key, "bull_fighter");
        assert!(!generation.spawns.is_empty(), "file spawns loaded");
        assert_eq!(
            generation
                .game_rules()
                .death
                .as_ref()
                .expect("resolved death rules")
                .respawn_after,
            Duration::from_secs(5),
            "{file}"
        );
        scratch.write(file, &original);
    }
}

fn monster_world(name: &str) -> (Scratch, Config, String) {
    let scratch = Scratch::new(name);
    let generation = example_config().world.generation;
    scratch.copy_generation(&generation);
    for file in ["content/monsters.toml", "content/spawns.toml"] {
        fs::copy(generation.join(file), scratch.0.join(file)).expect("copy file population");
    }
    let profile = fs::read_to_string(scratch.0.join(PROFILE)).expect("read copied profile");
    let (before, after) = profile.split_once("[death]").expect("death rules");
    let (death, progression) = after.split_once("[progression.").expect("progression rules");
    scratch.write(PROFILE, &format!("{before}[progression.{progression}"));
    scratch.write(SETTINGS, "");
    let text = without_obfuscation()
        .replace("../generations/season-1", ".")
        .replace("[world]", "[world]\ncontent_settings = 'world-settings.toml'");
    scratch.write("world.toml", &text);
    let world = load(&scratch.0.join("world.toml")).expect("world configuration");
    (scratch, world, format!("\n[death]{death}"))
}
