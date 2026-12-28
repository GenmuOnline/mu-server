//! The pulses and route limit a world's monsters wander with.

#[path = "support/copy.rs"]
mod copy;
mod support;

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::engagement::EngagementRules;
use game::{HitRules, LifecycleRules, MonsterLimits, MonsterRules, SummonRules};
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
fn a_world_accepts_combat_overrides_for_lucky_hits_and_excellent_damage() -> Result<(), Box<dyn std::error::Error>> {
    let expect = |lucky_hit_percent, lucky_damage_percent, excellent_extra_percent| HitRules {
        lucky_hit_percent,
        lucky_damage_percent,
        excellent_extra_percent,
    };
    let bundled = load_for_world(&season_one(), "repack-1.02i", None, None)?.generation;
    let bundled = bundled.game_rules().combat;
    assert_eq!(bundled, expect(3, 20, 20));
    let same =
        load_with("[combat]\nlucky_hit_percent = 3\nlucky_damage_percent = 20\nexcellent_extra_percent = 20\n")??;
    assert_eq!(same.game_rules().combat, bundled);
    let different =
        load_with("[combat]\nlucky_hit_percent = 17\nlucky_damage_percent = 35\nexcellent_extra_percent = 40\n")??;
    assert_eq!(different.game_rules().combat, expect(17, 35, 40));
    assert_ne!(different.game_rules().combat, bundled);

    let changed = load_with("[combat]\nlucky_hit_percent = 0\nexcellent_extra_percent = 40\n")?
        .expect("a world may override individual settings");
    assert_eq!(changed.game_rules().combat, expect(0, 20, 40));

    for field in ["lucky_hit_percent", "lucky_damage_percent", "excellent_extra_percent"] {
        let error = rejection(&format!("[combat]\n{field} = 101\n"))?;
        let expected = format!("world.toml:2: combat.{field} must be between 0 and 100, got 101");
        assert!(error.contains(&expected), "{error}");
    }
    Ok(())
}

#[test]
fn a_world_accepts_replacement_odds_for_the_excellent_mask() -> Result<(), Box<dyn std::error::Error>> {
    let bundled = load_for_world(&season_one(), "repack-1.02i", None, None)?.generation;
    let bundled = bundled.game_rules().loot.for_monsters();
    assert!(bundled.is_some());
    let same = load_with("[loot.monsters]\nexcellent_mask_below = [100, 32, 32, 0, 0, 0]\n")??;
    assert_eq!(same.game_rules().loot.for_monsters(), bundled);
    let different = load_with("[loot.monsters]\nexcellent_mask_below = [100, 50, 25, 0, 0, 0]\n")??;
    assert!(different.game_rules().loot.for_monsters().is_some());
    assert_ne!(different.game_rules().loot.for_monsters(), bundled);
    for invalid in [
        "[100, 0]",
        "[100, 50, 25, 0, 0, 0, 0]",
        "[99, 50, 25, 0, 0, 0]",
        "[100, 101, 0, 0, 0, 0]",
        "[100, 0, 50, 0, 0, 0]",
    ] {
        let error = rejection(&format!("[loot.monsters]\nexcellent_mask_below = {invalid}\n"))?;
        assert!(
            error.contains("world.toml:2: loot.monsters.excellent_mask_below"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn a_world_can_override_monster_engagement_turns_and_odds() -> io::Result<()> {
    let defaults = EngagementRules {
        noticed_turns: NonZeroU8::MIN.saturating_add(29),
        hit_turns: NonZeroU8::MIN.saturating_add(9),
        blocked_turns: NonZeroU8::MIN.saturating_add(9),
        flee_turns: NonZeroU8::MIN.saturating_add(1),
        interrupted_turns: NonZeroU8::MIN,
        rest_one_in: NonZeroU32::MIN.saturating_add(1),
        summon_neighbor_one_in: NonZeroU32::MIN.saturating_add(2),
        interrupt_min_damage: NonZeroU32::MIN.saturating_add(4),
        interrupt_one_in: NonZeroU32::MIN.saturating_add(25),
    };
    assert_eq!(
        load_with("")?
            .expect("bundled settings")
            .game_rules()
            .monster_engagement,
        defaults
    );
    let generation = load_with("[monsters.engagement]\nnoticed_turns = 4\nhit_turns = 5\ninterrupt_one_in = 7\n")?
        .expect("a world may tune engagement and interruption rules");
    assert_eq!(
        generation.game_rules().monster_engagement,
        EngagementRules {
            noticed_turns: NonZeroU8::MIN.saturating_add(3),
            hit_turns: NonZeroU8::MIN.saturating_add(4),
            interrupt_one_in: NonZeroU32::MIN.saturating_add(6),
            ..defaults
        }
    );

    for key in [
        "noticed_turns",
        "rest_one_in",
        "interrupt_min_damage",
        "interrupt_one_in",
    ] {
        let error = rejection(&format!("[monsters.engagement]\n{key} = 0\n"))?;
        assert!(error.contains("world.toml:2: ") && error.contains(key), "{error}");
    }
    Ok(())
}

type EngagementValue = fn(&EngagementRules) -> u32;

#[test]
fn engagement_counters_and_odds_respect_their_nonzero_integer_ranges() -> io::Result<()> {
    let counters: [(&str, EngagementValue); 5] = [
        ("noticed_turns", |rules| rules.noticed_turns.get().into()),
        ("hit_turns", |rules| rules.hit_turns.get().into()),
        ("blocked_turns", |rules| rules.blocked_turns.get().into()),
        ("flee_turns", |rules| rules.flee_turns.get().into()),
        ("interrupted_turns", |rules| rules.interrupted_turns.get().into()),
    ];
    let odds_and_damage: [(&str, EngagementValue); 4] = [
        ("rest_one_in", |rules| rules.rest_one_in.get()),
        ("summon_neighbor_one_in", |rules| rules.summon_neighbor_one_in.get()),
        ("interrupt_min_damage", |rules| rules.interrupt_min_damage.get()),
        ("interrupt_one_in", |rules| rules.interrupt_one_in.get()),
    ];
    for ((key, read), max) in counters
        .into_iter()
        .map(|field| (field, u32::from(u8::MAX)))
        .chain(odds_and_damage.into_iter().map(|field| (field, u32::MAX)))
    {
        for value in [0, 1, 256, u32::MAX] {
            let settings = format!("[monsters.engagement]\n{key} = {value}\n");
            if (1..=max).contains(&value) {
                let generation = load_with(&settings)?.unwrap_or_else(|error| panic!("{key} = {value}: {error}"));
                assert_eq!(read(&generation.game_rules().monster_engagement), value, "{key}");
            } else {
                let error = rejection(&settings)?;
                assert!(
                    error.contains("world.toml:2: ") && error.contains(key),
                    "{key} = {value}: {error}"
                );
            }
        }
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
            hunt_game_masters: true,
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
            reflect_delay: Duration::from_millis(10),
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
            hunt_game_masters: true,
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
            reflect_delay: Duration::from_millis(10),
        }
    );
    Ok(())
}

#[test]
fn a_world_overrides_the_monster_reflection_delay() -> io::Result<()> {
    let generation = load_with("[monsters]\nreflect_delay_milliseconds = 15\n")?.expect("valid settings");
    assert_eq!(
        generation.game_rules().monsters.reflect_delay,
        Duration::from_millis(15)
    );
    Ok(())
}

#[test]
fn missing_monster_reflection_delay_is_reported_by_name() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    copy::generation(&season_one(), directory.path())?;
    for file in ["generation.toml", "profiles/repack-1.02i.toml"] {
        let path = directory.path().join(file);
        let original = fs::read_to_string(&path)?;
        let declaration = original
            .lines()
            .find(|line| line.starts_with("reflect_delay_milliseconds = "))
            .expect("the shipped reflection delay");
        fs::write(path, original.replacen(declaration, "", 1))?;
    }
    let Err(error) = load_for_world(directory.path(), "repack-1.02i", None, None) else {
        panic!("loaded a monster table without monsters.reflect_delay_milliseconds");
    };
    assert!(
        error.to_string().contains("monsters.reflect_delay_milliseconds"),
        "{error}"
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
        "reflect_delay_milliseconds",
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

#[test]
fn a_declared_engagement_table_requires_every_key_across_the_layers() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    copy::generation(&season_one(), directory.path())?;
    let declaration = ["generation.toml", "profiles/repack-1.02i.toml"]
        .into_iter()
        .map(|file| directory.path().join(file))
        .find(|path| fs::read_to_string(path).is_ok_and(|text| text.contains("[monsters.engagement]")))
        .expect("the generation declares the engagement rules");
    let original = fs::read_to_string(&declaration)?;
    let table_line = original
        .lines()
        .position(|line| line == "[monsters.engagement]")
        .expect("rule table")
        + 1;
    let file = declaration.file_name().expect("file name").to_string_lossy();
    let mut failures = Vec::new();
    for key in [
        "noticed_turns",
        "hit_turns",
        "blocked_turns",
        "flee_turns",
        "interrupted_turns",
        "rest_one_in",
        "summon_neighbor_one_in",
        "interrupt_min_damage",
        "interrupt_one_in",
    ] {
        let line = original
            .lines()
            .find(|line| line.starts_with(key))
            .expect("required key");
        fs::write(&declaration, original.replacen(line, "", 1))?;
        let expected = format!("{file}:{table_line}: missing rule monsters.engagement.{key}");
        match load_for_world(directory.path(), "repack-1.02i", None, None) {
            Ok(_) => failures.push(format!("loaded a generation without monsters.engagement.{key}")),
            Err(error) if !error.to_string().contains(&expected) => failures.push(error.to_string()),
            Err(_) => {}
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}

#[test]
fn a_missing_engagement_key_is_reported_at_the_latest_table_declaration() -> io::Result<()> {
    let directory = TestDirectory::new()?;
    copy::generation(&season_one(), directory.path())?;
    let declaration = directory.path().join("generation.toml");
    let original = fs::read_to_string(&declaration)?;
    let key_line = original
        .lines()
        .find(|line| line.starts_with("blocked_turns ="))
        .expect("blocked turns in the generation");
    fs::write(&declaration, original.replacen(key_line, "", 1))?;
    let world = directory.path().join("world.toml");
    fs::write(&world, "# Local settings\n\n[monsters.engagement]\nrest_one_in = 7\n")?;

    let Err(error) = load_for_world(directory.path(), "repack-1.02i", Some(&world), None) else {
        panic!("a world overlay cannot replace a missing rule with an unrelated one");
    };
    let expected = "world.toml:3: missing rule monsters.engagement.blocked_turns";
    assert!(error.to_string().ends_with(expected), "{error}");
    Ok(())
}

#[test]
fn a_world_can_restore_the_original_game_master_hunt_rule() -> io::Result<()> {
    let generation = load_with("[monsters]\nhunt_game_masters = false\n")?.expect("valid settings");
    assert!(!generation.game_rules().monsters.hunt_game_masters);
    Ok(())
}
