//! The pulses and route limit a world's monsters wander with.

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::MonsterRules;
use support::TestDirectory;

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn load_with(settings: &str) -> io::Result<Result<Generation, ContentError>> {
    let directory = TestDirectory::new()?;
    let path = directory.path().join("world.toml");
    fs::write(&path, settings)?;
    Ok(load_for_world(&season_one(), "repack-1.02i", Some(&path), None))
}

fn rejection(settings: &str) -> io::Result<String> {
    let Err(error) = load_with(settings)? else {
        panic!("the settings should be rejected: {settings}");
    };
    Ok(error.to_string())
}

#[test]
fn the_repack_profile_wanders_at_the_original_pace() {
    let generation = load_for_world(&season_one(), "repack-1.02i", None, None).expect("the bundled generation");

    assert_eq!(
        generation.game_rules().monsters,
        MonsterRules {
            decision: Duration::from_millis(500),
            path_step: Duration::from_millis(300),
            path_nodes: 14,
        }
    );
}

#[test]
fn a_world_overrides_one_monster_rule_without_changing_the_others() -> io::Result<()> {
    let generation = load_with("[monsters]\ndecision_milliseconds = 750\n")?.expect("valid settings");

    assert_eq!(
        generation.game_rules().monsters,
        MonsterRules {
            decision: Duration::from_millis(750),
            path_step: Duration::from_millis(300),
            path_nodes: 14,
        }
    );
    Ok(())
}

#[test]
fn a_monster_pulse_of_zero_is_rejected_where_it_is_written() -> io::Result<()> {
    for field in ["decision_milliseconds", "path_step_milliseconds"] {
        let error = rejection(&format!("[monsters]\n{field} = 0\n"))?;

        assert!(error.contains("world.toml:2: "), "{error}");
    }
    Ok(())
}

#[test]
fn a_route_must_be_able_to_hold_both_of_its_ends() -> io::Result<()> {
    let error = rejection("[monsters]\npath_nodes = 1\n")?;

    assert!(
        error.contains("world.toml:2: monsters.path_nodes must be at least 2, got 1"),
        "{error}"
    );
    Ok(())
}
