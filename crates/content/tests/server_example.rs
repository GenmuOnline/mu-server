use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;

use content::{ContentError, Generation, load, load_for_server};
use game::{Arrival, Cell, Dice, Direction, MapNumber, Path as Walk, World};

struct ScriptedDice;

impl Dice for ScriptedDice {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        panic!("unexpected roll with {sides} sides during a walk");
    }
}

fn load_servers() -> Result<(Generation, Generation), ContentError> {
    let content = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = content.join("../../generations/season-1");
    let standard = load(&folder)?;
    let custom = load_for_server(&folder, &content.join("tests/fixtures/server.toml"))?;
    Ok((standard, custom))
}

#[test]
fn the_servers_example_settings_load() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    load_for_server(
        &root.join("generations/season-1"),
        &root.join("config/content.example.toml"),
    )
    .unwrap();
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
    let elf = generation
        .classes
        .into_iter()
        .find(|class| class.key.0 == "fairy_elf")?;
    let mut world = World::with_visibility(generation.maps, generation.visibility_update);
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
    world.advance(Duration::from_millis(350), &mut ScriptedDice, &mut facts);
    world.where_is(player)
}

#[test]
fn the_server_can_change_when_parallel_walkers_become_visible() -> Result<(), ContentError> {
    let (standard, custom) = load_servers()?;
    for (generation, expected_changes) in [(standard, 0), (custom, 4)] {
        let map = MapNumber(0);
        let mut world = World::with_visibility(generation.maps, generation.visibility_update);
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
        world.advance(Duration::from_millis(400), &mut ScriptedDice, &mut facts);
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
