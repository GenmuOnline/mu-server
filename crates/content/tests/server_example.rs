mod support;

use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;

use content::{ContentError, Generation, load_for_world};
use game::{Arrival, Cell, Dice, Direction, HitRules, MapNumber, Path as Walk, World};

struct NoRolls;

impl Dice for NoRolls {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        panic!("unexpected roll with {sides} sides during a walk");
    }
}

fn load_servers() -> Result<(Generation, Generation), ContentError> {
    let content = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = content.join("../../generations/season-1");
    let standard = load_for_world(&folder, "repack-1.02i", None, None).map(|server| server.generation)?;
    let custom = load_for_world(
        &folder,
        "repack-1.02i",
        Some(&content.join("tests/fixtures/server.toml")),
        None,
    )
    .map(|server| server.generation)?;
    Ok((standard, custom))
}

#[test]
fn switching_the_example_to_public_access_requires_zero_priority() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let input = std::fs::read_to_string(root.join("config/content.example.toml")).expect("example settings");
    let directory = support::TestDirectory::new().expect("test directory");
    let path = directory.path().join("world.toml");
    std::fs::write(&path, input.replace("access = \"group\"", "access = \"public\"")).expect("public settings");
    let error = load_for_world(&root.join("generations/season-1"), "repack-1.02i", Some(&path), None)
        .map(|server| server.generation)
        .expect_err("public loot with positive priority accepted")
        .to_string();
    assert!(
        error.contains("world.toml") && error.contains("loot.access") && error.contains("loot.priority_seconds is 30"),
        "{error}"
    );
}

#[test]
fn the_server_example_applies_the_reward_and_combat_overrides() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = root.join("generations/season-1");
    let input = std::fs::read_to_string(root.join("config/content.example.toml"))?;
    let mut enabled = input.clone();
    for key in [
        "[combat]",
        "lucky_hit_percent =",
        "lucky_damage_percent =",
        "excellent_extra_percent =",
        "[loot.monsters]",
        "excellent_mask_below =",
    ] {
        enabled = enabled.replace(&format!("# {key}"), key);
    }
    let settings = support::TestDirectory::new()?;
    let path = settings.path().join("world.toml");
    std::fs::write(&path, &input)?;
    let original = load_for_world(&folder, "repack-1.02i", Some(&path), None)?.generation;
    std::fs::write(&path, enabled)?;
    let world = load_for_world(&folder, "repack-1.02i", Some(&path), None)?.generation;
    let rules = world.game_rules();
    assert_eq!(
        rules.rewards.monster_experience_multiplier.get().to_bits(),
        5.0_f64.to_bits()
    );
    assert_eq!(
        rules.combat,
        HitRules {
            lucky_hit_percent: 17,
            lucky_damage_percent: 35,
            excellent_extra_percent: 40,
        }
    );
    std::fs::write(
        &path,
        "[loot.monsters]\nexcellent_mask_below = [100, 50, 25, 0, 0, 0]\n",
    )?;
    let explicit = load_for_world(&folder, "repack-1.02i", Some(&path), None)?.generation;
    assert_eq!(rules.loot.for_monsters(), explicit.game_rules().loot.for_monsters());
    assert_ne!(rules.loot.for_monsters(), original.game_rules().loot.for_monsters());
    Ok(())
}

#[test]
fn two_servers_can_give_the_same_elf_different_spawns_and_paces() -> Result<(), ContentError> {
    let (standard, custom) = load_servers()?;

    assert_eq!(
        position_after_350_ms(standard),
        Some((MapNumber(3), Cell { x: 176, y: 112 }))
    );
    assert_eq!(
        position_after_350_ms(custom),
        Some((MapNumber(0), Cell { x: 133, y: 127 }))
    );
    Ok(())
}

fn position_after_350_ms(generation: Generation) -> Option<(MapNumber, Cell)> {
    let hits = generation.game_rules().combat;
    let engagement = generation.game_rules().monster_engagement;
    let elf = generation
        .classes
        .into_iter()
        .find(|class| class.key.0 == "fairy_elf")?;
    let mut world = World::with_visibility(generation.maps, generation.visibility_update, hits, engagement);
    let mut facts = Vec::new();
    let arrival = Arrival {
        name: "Walker".into(),
        class: elf.key,
        map: elf.start_map,
        cell: elf.start_cell,
        facing: Direction::East,
    };
    let path = Walk {
        from: arrival.cell,
        steps: vec![Direction::East],
        facing: Direction::East,
    };
    let player = world.enter(arrival, &mut facts).ok()?;
    world.walk(player, path, Duration::ZERO, &mut facts);
    world.advance(Duration::from_millis(350), &mut NoRolls, &mut facts);
    world.where_is(player)
}

#[test]
fn the_server_can_change_when_parallel_walkers_become_visible() -> Result<(), ContentError> {
    let (standard, custom) = load_servers()?;
    for (generation, expected_changes) in [(standard, 0), (custom, 4)] {
        let map = MapNumber(0);
        let hits = generation.game_rules().combat;
        let engagement = generation.game_rules().monster_engagement;
        let mut world = World::with_visibility(generation.maps, generation.visibility_update, hits, engagement);
        let mut facts = Vec::new();
        for (x, name) in [(133, "West"), (149, "East")] {
            let cell = Cell { x, y: 127 };
            let player = world
                .enter(
                    Arrival {
                        name: name.into(),
                        class: game::ClassKey("dark_knight".into()),
                        map,
                        cell,
                        facing: Direction::East,
                    },
                    &mut facts,
                )
                .unwrap();
            let path = Walk {
                from: cell,
                steps: vec![Direction::East],
                facing: Direction::East,
            };
            world.walk(player, path, Duration::ZERO, &mut facts);
        }
        assert_eq!(facts.len(), 2);
        facts.clear();
        world.advance(Duration::from_millis(400), &mut NoRolls, &mut facts);
        assert_eq!(facts.len(), expected_changes);
    }
    Ok(())
}

#[test]
fn the_server_can_set_different_levels_for_the_dark_lord_and_magic_gladiator() -> Result<(), ContentError> {
    let (standard, custom) = load_servers()?;

    let requirement = |generation: &Generation, key: &str| {
        generation
            .classes
            .iter()
            .find(|class| class.key.0 == key)
            .unwrap()
            .needs_a_character_of_level
    };
    assert_eq!(requirement(&standard, "magic_gladiator"), Some(220));
    assert_eq!(requirement(&standard, "dark_lord"), None);
    assert_eq!(requirement(&custom, "magic_gladiator"), None);
    assert_eq!(requirement(&custom, "dark_lord"), Some(300));
    Ok(())
}
