//! The pulses and route limit a world's monsters wander with.

#[path = "support/copy.rs"]
mod copy;
mod support;

use std::num::{NonZeroU8, NonZeroU16};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::{LifecycleRules, MonsterLimits, MonsterRules, SummonRules};
use support::TestDirectory;

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn load_with(settings: &str) -> io::Result<Result<Generation, ContentError>> {
    let directory = TestDirectory::new()?;
    let path = directory.path().join("world.toml");
    fs::write(&path, settings)?;
    Ok(load_for_world(&season_one(), "repack-1.02i", Some(&path), None).map(|server| server.generation))
}

fn rejection(settings: &str) -> io::Result<String> {
    let Err(error) = load_with(settings)? else {
        panic!("the settings should be rejected: {settings}");
    };
    Ok(error.to_string())
}

#[test]
fn a_world_can_limit_birth_attempts_and_pending_monster_messages() -> io::Result<()> {
    let defaults = MonsterLimits {
        birth_attempts: NonZeroU16::MIN.saturating_add(99),
        pending_messages: NonZeroU8::MIN.saturating_add(9),
    };
    assert_eq!(load_with("")?.expect("defaults").game_rules().monster_limits, defaults);

    let changed = load_with("[monsters]\nbirth_attempts = 2\npending_messages = 3\n")?
        .expect("a world may choose its birth and monster message limits");
    assert_eq!(
        changed.game_rules().monster_limits,
        MonsterLimits {
            birth_attempts: NonZeroU16::MIN.saturating_add(1),
            pending_messages: NonZeroU8::MIN.saturating_add(2),
        }
    );
    for key in ["birth_attempts", "pending_messages"] {
        let error = rejection(&format!("[monsters]\n{key} = 0\n"))?;
        assert!(error.contains("world.toml:2: ") && error.contains(key), "{error}");
    }
    Ok(())
}

#[test]
fn the_repack_profile_wanders_at_the_original_pace() {
    let generation = load_for_world(&season_one(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("the bundled generation");

    assert_eq!(
        generation.game_rules().monsters,
        MonsterRules {
            summon: SummonRules {
                leash_cells: NonZeroU8::MIN.saturating_add(13),
                roam_cells: NonZeroU8::MIN.saturating_add(14),
                step: Duration::from_millis(200),
                follow_wait: Duration::from_millis(1000),
            },
            decision: Duration::from_millis(500),
            path_step: Duration::from_millis(300),
            path_nodes: 14,
            path_retreats: 9,
            rest: Duration::from_millis(500),
            stuck_rest: Duration::from_millis(1000),
            destination_attempts: NonZeroU8::MIN.saturating_add(9),
            diagonal_percent: NonZeroU16::MIN.saturating_add(129),
            chase: Duration::from_millis(400),
            blocked: Duration::from_millis(400),
            flee: Duration::from_millis(800),
            reaction: Duration::from_millis(100),
        }
    );
}

#[test]
fn the_repack_profile_keeps_the_original_death_timings() {
    let generation = load_for_world(&season_one(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("the bundled generation");

    assert_eq!(
        generation.game_rules().monster_lifecycle,
        LifecycleRules {
            state_pulse: Duration::from_millis(1000),
            respawn_grace: Duration::from_millis(1000),
            contribution_lapse: Duration::from_millis(20_000),
            contribution_slots: NonZeroU8::MIN.saturating_add(39),
            contribution_reach: 20,
        }
    );
}

#[test]
fn a_world_overrides_the_death_timings() -> io::Result<()> {
    let generation = load_with(
        "[monsters]\nstate_pulse_milliseconds = 250\nrespawn_grace_milliseconds = 3000\n\
         contribution_lapse_milliseconds = 7000\n\
         contribution_slots = 3\ncontribution_reach_cells = 5\n",
    )?
    .expect("valid settings");

    assert_eq!(
        generation.game_rules().monster_lifecycle,
        LifecycleRules {
            state_pulse: Duration::from_millis(250),
            respawn_grace: Duration::from_millis(3000),
            contribution_lapse: Duration::from_millis(7000),
            contribution_slots: NonZeroU8::MIN.saturating_add(2),
            contribution_reach: 5,
        }
    );
    Ok(())
}

#[test]
fn a_death_timing_of_zero_is_rejected_where_it_is_written() -> io::Result<()> {
    for field in [
        "state_pulse_milliseconds",
        "respawn_grace_milliseconds",
        "contribution_lapse_milliseconds",
    ] {
        let error = rejection(&format!("[monsters]\n{field} = 0\n"))?;

        assert!(error.contains("world.toml:2: "), "{error}");
    }
    Ok(())
}

#[test]
fn a_contribution_limit_outside_one_to_255_is_rejected_where_it_is_written() -> io::Result<()> {
    for field in ["contribution_slots", "contribution_reach_cells"] {
        for value in [0, 256] {
            let error = rejection(&format!("[monsters]\n{field} = {value}\n"))?;

            assert!(error.contains("world.toml:2: "), "{error}");
        }
    }
    Ok(())
}

#[test]
fn a_world_overrides_one_monster_rule_without_changing_the_others() -> io::Result<()> {
    let generation = load_with("[monsters]\ndecision_milliseconds = 750\n")?.expect("valid settings");

    assert_eq!(
        generation.game_rules().monsters,
        MonsterRules {
            summon: SummonRules {
                leash_cells: NonZeroU8::MIN.saturating_add(13),
                roam_cells: NonZeroU8::MIN.saturating_add(14),
                step: Duration::from_millis(200),
                follow_wait: Duration::from_millis(1000),
            },
            decision: Duration::from_millis(750),
            path_step: Duration::from_millis(300),
            path_nodes: 14,
            path_retreats: 9,
            rest: Duration::from_millis(500),
            stuck_rest: Duration::from_millis(1000),
            destination_attempts: NonZeroU8::MIN.saturating_add(9),
            diagonal_percent: NonZeroU16::MIN.saturating_add(129),
            chase: Duration::from_millis(400),
            blocked: Duration::from_millis(400),
            flee: Duration::from_millis(800),
            reaction: Duration::from_millis(100),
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

#[test]
fn a_world_overrides_the_rests_and_search_limits() -> io::Result<()> {
    let generation = load_with(
        "[monsters]\npath_retreats = 0\nrest_milliseconds = 700\nstuck_milliseconds = 1400\n\
         destination_attempts = 3\ndiagonal_percent = 100\n",
    )?
    .expect("valid settings");

    let rules = generation.game_rules().monsters;

    assert_eq!(rules.path_retreats, 0);
    assert_eq!(
        (rules.rest, rules.stuck_rest),
        (Duration::from_millis(700), Duration::from_millis(1400))
    );
    assert_eq!(
        (rules.destination_attempts.get(), rules.diagonal_percent.get()),
        (3, 100)
    );
    Ok(())
}

#[test]
fn a_monster_limit_of_zero_is_rejected_where_it_is_written() -> io::Result<()> {
    for field in [
        "rest_milliseconds",
        "stuck_milliseconds",
        "destination_attempts",
        "diagonal_percent",
        "chase_milliseconds",
        "blocked_milliseconds",
        "flee_milliseconds",
        "reaction_milliseconds",
        "summon_leash_cells",
        "summon_roam_cells",
        "summon_step_milliseconds",
        "summon_follow_milliseconds",
    ] {
        let error = rejection(&format!("[monsters]\n{field} = 0\n"))?;

        assert!(error.contains("world.toml:2: "), "{error}");
    }
    Ok(())
}

#[test]
fn a_declared_monsters_table_names_each_missing_limit_at_its_source() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    copy::generation(&season_one(), directory.path())?;
    let path = ["generation.toml", "profiles/repack-1.02i.toml"]
        .into_iter()
        .map(|file| directory.path().join(file))
        .find(|path| fs::read_to_string(path).is_ok_and(|text| text.contains("birth_attempts = ")))
        .expect("the shipped content declares the limits");
    let original = fs::read_to_string(&path)?;
    let line = original
        .lines()
        .position(|line| line == "[monsters]")
        .expect("monsters table")
        + 1;
    let file = path.file_name().expect("file name").to_string_lossy();
    let mut failures = Vec::new();
    for key in ["birth_attempts", "pending_messages"] {
        let declaration = original.lines().find(|line| line.starts_with(key)).expect("limit");
        fs::write(&path, original.replacen(declaration, "", 1))?;
        let result = load_for_world(directory.path(), "repack-1.02i", None, None);
        let expected = format!("{file}:{line}: missing rule monsters.{key}");
        match result {
            Ok(_) => failures.push(format!("loaded a generation without monsters.{key}")),
            Err(error) if !error.to_string().contains(&expected) => failures.push(error.to_string()),
            Err(_) => {}
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
