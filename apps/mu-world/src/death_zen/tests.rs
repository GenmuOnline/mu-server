use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use game::{DeathRules, LevelTier, LevelTiers, MapNumber, RankPenalty, Reputation};
use muna::{DeathVault, DeathZenLoss};
use tokio::sync::OwnedSemaphorePermit;

use super::*;
use crate::luau_module::Scripts;
use crate::luau_module::captured_warnings::capture;

mod account;

const MODULE: &str = "mu_world::death_zen";
const SEVEN: &str = "MUna.on_death_zen_loss(function(death) if death.carried_zen < 7 then return 0 end return 7 end)";

#[tokio::test]
async fn without_a_module_the_default_loss_applies() {
    let losses = DeathZen::prepare(None, &scripts(), None, 3).unwrap();

    assert!(!losses.is_scripted());
    assert_eq!(backpack(&losses, death(50)).await, 100);
}

#[tokio::test]
async fn the_bundled_rule_keeps_the_default_loss() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1/scripts/death_zen_loss.luau");
    let losses = DeathZen::prepare(Some(&settings(path)), &scripts(), Some(&flat_rules(1)), 3).unwrap();

    assert_eq!(backpack(&losses, death(50)).await, 100);
}

#[tokio::test]
async fn a_rule_reads_the_death_and_replaces_the_default_loss() {
    let losses = rule(
        "MUna.on_death_zen_loss(function(death)
            if death.carried_zen == 0 then return 0 end
            return death.level * 1000 + death.reputation * 100 + death.map_number * 10 + 1
        end)",
    );
    let death = DeathZenLoss {
        map_number: 3,
        reputation: 2,
        carried_zen: 100_000,
        ..death(50)
    };

    assert_eq!(backpack(&losses, death).await, 50_231);
}

#[tokio::test]
async fn a_rule_can_take_no_zen() {
    let losses = rule("MUna.on_death_zen_loss(function() return 0 end)");

    assert_eq!(backpack(&losses, death(50)).await, 0);
}

#[tokio::test]
async fn a_rule_that_raises_during_play_charges_the_configured_loss_and_says_why() {
    let losses = rule(
        "MUna.on_death_zen_loss(function(death)
            if death.level > 1 then error('token-abc123') end
            return 0
        end)",
    );
    let (warnings, _subscriber) = capture(MODULE);

    assert_eq!(backpack(&losses, death(50)).await, 100);
    let warnings = warnings.lock().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    for part in [
        "the script failed",
        "module=death_zen.luau",
        "level=50",
        "reputation=3",
        "map_number=0",
        "vaults=4",
    ] {
        assert!(warnings[0].contains(part), "{part}: {warnings:?}");
    }
    assert!(!warnings[0].contains("token-abc123"), "{warnings:?}");
    assert!(!warnings[0].contains(" at line "), "{warnings:?}");
}

#[tokio::test]
async fn an_invalid_result_charges_the_configured_loss() {
    for (returned, cause) in [
        ("death.carried_zen + 1", "the loss exceeds carried_zen"),
        ("0.5", "a loss or position is not a whole number"),
    ] {
        let source = format!(
            "MUna.on_death_zen_loss(function(death) if death.level > 1 then return {returned} end return 0 end)"
        );
        let losses = rule(&source);
        let (warnings, _subscriber) = capture(MODULE);

        assert_eq!(backpack(&losses, death(50)).await, 100, "{returned}");
        let warnings = warnings.lock().unwrap();
        assert!(warnings[0].contains(cause), "{returned}: {warnings:?}");
    }
}

#[tokio::test]
async fn a_failed_rule_charges_the_percentage_of_the_level_and_rank_of_the_death() {
    let rules = rules(&[(1, 1), (100, 2), (200, 0), (201, 3)]);
    let source =
        "MUna.on_death_zen_loss(function(death) if death.carried_zen == 10000 then error('no') end return 0 end)";
    let losses =
        scripted(ScriptDeathZen::compile("death_zen.luau", source, &settings(PathBuf::new()), &rules, 3).unwrap());

    for (level, expected) in [(50, 100), (150, 200), (200, 0), (250, 300)] {
        let death = death_facts(&rules, level, Reputation::Hero, MapNumber(0), 10_000);
        assert_eq!(backpack(&losses, death).await, expected, "level {level}");
    }
}

#[tokio::test]
async fn a_default_above_the_carried_zen_never_overdraws() {
    let losses = DeathZen::prepare(None, &scripts(), None, 3).unwrap();
    let death = DeathZenLoss {
        carried_zen: 40,
        ..death(50)
    };

    assert_eq!(backpack(&losses, death).await, 40);
}

#[tokio::test]
async fn a_full_queue_charges_the_configured_loss_without_waiting() {
    let losses = rule(SEVEN);
    let _running = occupy(&losses);
    let (warnings, _subscriber) = capture(MODULE);

    assert_eq!(backpack(&losses, death(50)).await, 100);
    let warnings = warnings.lock().unwrap();
    assert!(warnings[0].contains("the waiting queue is full"), "{warnings:?}");
}

#[tokio::test]
async fn a_closed_evaluator_charges_the_configured_loss() {
    let losses = rule(SEVEN);
    let Rule::Script(script) = &losses.rule else {
        panic!("expected a scripted loss");
    };
    script.running.close();
    let (warnings, _subscriber) = capture(MODULE);

    assert_eq!(backpack(&losses, death(50)).await, 100);
    let warnings = warnings.lock().unwrap();
    assert!(warnings[0].contains("the evaluator is closed"), "{warnings:?}");
}

#[tokio::test]
async fn a_waiting_death_gets_the_rule_when_a_slot_frees() {
    let losses = queued_rule(SEVEN, 2_000);
    let running = occupy(&losses);

    let (loss, ()) = tokio::join!(backpack(&losses, death(50)), async { drop(running) });

    assert_eq!(loss, 7);
}

#[tokio::test]
async fn a_death_that_waits_past_its_deadline_charges_the_configured_loss() {
    let losses = queued_rule(SEVEN, 100);
    let _running = occupy(&losses);
    let (warnings, _subscriber) = capture(MODULE);

    assert_eq!(backpack(&losses, death(50)).await, 100);
    let warnings = warnings.lock().unwrap();
    assert!(warnings[0].contains("no free slot before the deadline"), "{warnings:?}");
}

#[tokio::test]
async fn only_the_configured_number_of_deaths_wait() {
    let losses = queued_rule(SEVEN, 2_000);
    let running = occupy(&losses);

    let (waiting, refused) = tokio::join!(backpack(&losses, death(50)), async {
        let refused = backpack(&losses, death(50)).await;
        drop(running);
        refused
    });

    assert_eq!((waiting, refused), (7, 100));
}

#[tokio::test]
async fn an_endless_rule_charges_the_configured_loss_and_frees_its_slot() {
    let mut settings = settings(PathBuf::new());
    settings.execution_milliseconds = 100.try_into().unwrap();
    let source = "MUna.on_death_zen_loss(function(death) if death.level > 1 then while true do end end if death.carried_zen < 7 then return 0 end return 7 end)";
    let losses = compiled(source, &settings);

    assert_eq!(backpack(&losses, death(50)).await, 100);
    let Rule::Script(script) = &losses.rule else {
        panic!("expected a scripted loss");
    };
    let permit = tokio::time::timeout(Duration::from_secs(2), script.running.acquire())
        .await
        .unwrap()
        .unwrap();
    drop(permit);
    assert_eq!(backpack(&losses, death(1)).await, 7);
}

#[test]
fn a_rule_that_returns_fractions_is_not_loaded() {
    let error = load_error(
        "MUna.on_death_zen_loss(function(death) return death.carried_zen * 0.05 end)",
        &flat_rules(1),
    );

    assert!(error.contains("a loss or position is not a whole number"), "{error}");
}

#[tokio::test]
async fn integer_division_takes_a_share_without_fractions() {
    let losses = rule("MUna.on_death_zen_loss(function(death) return death.carried_zen // 20 end)");
    let death = DeathZenLoss {
        carried_zen: 1_234,
        ..death(50)
    };

    assert_eq!(backpack(&losses, death).await, 61);
}

#[test]
fn the_rule_must_answer_before_the_character_comes_back() {
    let mut settings = settings(PathBuf::from("slow.luau"));
    settings.execution_milliseconds = 5_000.try_into().unwrap();

    let error = DeathZen::prepare(Some(&settings), &scripts(), Some(&flat_rules(1)), 3)
        .err()
        .expect("the deadline reaches the respawn");

    assert!(error.contains("respawn"), "{error}");
}

#[test]
fn a_rule_that_cannot_price_an_empty_backpack_is_not_loaded() {
    let error = load_error("MUna.on_death_zen_loss(function() return 50 end)", &flat_rules(1));

    assert!(
        error.contains("startup sample: the loss exceeds carried_zen"),
        "{error}"
    );
}

#[test]
fn startup_tries_a_rule_with_a_world_that_takes_no_zen() {
    let source = "MUna.on_death_zen_loss(function(death)
        assert(death.default_loss_zen == 0)
        return 0
    end)";

    let prepared = ScriptDeathZen::compile("free.luau", source, &settings(PathBuf::new()), &flat_rules(0), 3);

    assert_eq!(prepared.err(), None);
}

#[test]
fn a_rule_that_overdraws_with_the_world_percentages_is_not_loaded() {
    let error = load_error(
        "MUna.on_death_zen_loss(function(death) return death.default_loss_zen * 2 end)",
        &rules(&[(100, 100)]),
    );

    assert!(error.contains("the loss exceeds carried_zen"), "{error}");
}

#[test]
fn a_rule_needs_a_game_profile_with_death_rules() {
    let error = DeathZen::prepare(Some(&settings(PathBuf::from("death_zen.luau"))), &scripts(), None, 3)
        .err()
        .expect("there is no configured loss to fall back on");

    assert!(error.contains("[death]"), "{error}");
}

#[test]
fn a_rule_path_that_is_not_a_regular_file_is_rejected() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    let error = DeathZen::prepare(Some(&settings(directory)), &scripts(), Some(&flat_rules(1)), 3)
        .err()
        .expect("a directory is not a rule");

    assert!(error.contains("expected a regular Luau file"), "{error}");
}

#[tokio::test]
async fn a_missing_rule_leaves_the_world_charging_the_configured_loss() {
    let losses = DeathZen::prepare(
        Some(&settings(PathBuf::from("no-such-rule.luau"))),
        &scripts(),
        Some(&flat_rules(1)),
        3,
    )
    .unwrap();
    let (warnings, _subscriber) = capture(MODULE);

    losses.report_unloaded();
    assert_eq!(backpack(&losses, death(50)).await, 100);

    let warnings = warnings.lock().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("death Zen rule not loaded"), "{warnings:?}");
    assert!(warnings[0].contains("no-such-rule.luau"), "{warnings:?}");
}

#[test]
fn a_rule_that_cannot_load_is_reported_without_its_source() {
    for (source, cause) in [
        ("local = 'token-abc123'", "does not compile at line 1"),
        ("local key = 'token-abc123'", "missing registration"),
        ("error('token-abc123')", "the script failed at line 1"),
    ] {
        let error = load_error(source, &flat_rules(1));

        assert!(error.contains(cause), "{source}: {error}");
        assert!(!error.contains("token-abc123"), "{error}");
    }
}

#[test]
fn the_facts_of_a_death_carry_the_loss_of_the_world_profile() {
    let rules = rules(&[(1, 1), (100, 2), (200, 0), (201, 3)]);
    let loss = |level| death_facts(&rules, level, Reputation::Hero, MapNumber(3), 10_000).default_loss_zen;

    assert_eq!([loss(50), loss(150), loss(200), loss(250)], [100, 200, 0, 300]);
    let facts = death_facts(&rules, 50, Reputation::Murderer, MapNumber(3), 10_000);
    assert_eq!((facts.reputation, facts.map_number, facts.carried_zen), (6, 3, 10_000));
}

#[tokio::test]
async fn the_capped_amount_recipe_of_the_guide_works_on_any_backpack() {
    let recipe = guide_block("< 1000");
    let losses = rule(recipe);

    for (carried_zen, expected) in [(0, 0), (999, 999), (1_000, 1_000), (1_001, 1_000)] {
        let death = DeathZenLoss {
            carried_zen,
            default_loss_zen: 0,
            ..death(50)
        };
        assert_eq!(backpack(&losses, death).await, expected, "carrying {carried_zen}");
    }
}

/// Prepares a rule as a world does, from a file of its own `scripts/`, under an outer guard.
fn refused_at_start(label: &str, source: &str, memory_bytes: usize, milliseconds: u64) -> String {
    let root = std::env::temp_dir().join(format!("mu-world-zen-{}-{label}", std::process::id()));
    std::fs::create_dir_all(root.join("scripts")).expect("create the folder");
    let path = root.join("scripts/death_zen.luau");
    std::fs::write(&path, source).expect("write the rule");
    let mut settings = settings(path);
    settings.memory_bytes = NonZeroUsize::new(memory_bytes).unwrap();
    settings.execution_milliseconds = milliseconds.try_into().unwrap();
    let (finished, result) = std::sync::mpsc::channel();
    let folder = root.clone();
    std::thread::spawn(move || {
        let losses = DeathZen::prepare(Some(&settings), &Scripts::of(&folder), Some(&flat_rules(1)), 3).unwrap();
        let (warnings, _subscriber) = capture(MODULE);
        losses.report_unloaded();
        let scripted = losses.is_scripted();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let charged = runtime.block_on(backpack(&losses, death(50)));
        let warnings = warnings.lock().unwrap().clone();
        finished.send((scripted, charged, warnings))
    });
    let outcome = result.recv_timeout(Duration::from_secs(30));
    let _ = std::fs::remove_dir_all(&root);
    let (scripted, charged, warnings) = outcome.expect("the preparation must finish within the outer timeout");
    assert_eq!((scripted, charged), (false, 100), "the configured loss applies");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    warnings.into_iter().next().unwrap()
}

#[test]
fn a_rule_out_of_time_while_loading_names_the_limit() {
    let source = "local key = 'token-abc123'\nwhile true do end";

    let warning = refused_at_start("load-time", source, 4_194_304, 1_000);

    assert!(warning.contains("time limit exceeded"), "{warning}");
    assert!(
        warning.contains("(death_zen_module.execution_milliseconds = 1000)"),
        "{warning}"
    );
    assert!(!warning.contains("token-abc123"), "{warning}");
}

#[test]
fn a_rule_out_of_time_in_a_startup_sample_names_the_limit() {
    let source = "MUna.on_death_zen_loss(function() local key = 'token-abc123' while true do end end)";

    let warning = refused_at_start("sample-time", source, 4_194_304, 1_000);

    assert!(warning.contains("startup sample: time limit exceeded"), "{warning}");
    assert!(
        warning.contains("(death_zen_module.execution_milliseconds = 1000)"),
        "{warning}"
    );
    assert!(!warning.contains("token-abc123"), "{warning}");
}

#[test]
fn a_rule_out_of_memory_at_start_names_the_limit() {
    let grow = "local kept = { 'token-abc123' } while true do kept[#kept + 1] = { #kept } end";
    for (label, source) in [
        ("load-memory", grow.to_owned()),
        (
            "sample-memory",
            format!("MUna.on_death_zen_loss(function() {grow} end)"),
        ),
    ] {
        let warning = refused_at_start(label, &source, 1_048_576, 4_000);

        assert!(warning.contains("memory budget exceeded"), "{label}: {warning}");
        assert!(
            warning.contains("(death_zen_module.memory_bytes = 1048576)"),
            "{label}: {warning}"
        );
        assert!(!warning.contains("token-abc123"), "{label}: {warning}");
    }
}

#[test]
fn a_budget_failure_keeps_its_line_and_names_its_limit() {
    let time = " (death_zen_module.execution_milliseconds = 2000)";
    let memory = " (death_zen_module.memory_bytes = 4194304)";
    for (message, expected) in [
        (
            "runtime error: death_zen.luau:2: token-abc123\ntime limit exceeded",
            format!("time limit exceeded at line 2{time}"),
        ),
        (
            "memory error: not enough memory\nstack traceback:\n\tdeath_zen.luau:3: in ?",
            format!("memory budget exceeded at line 3{memory}"),
        ),
        // A script that only quotes a budget has exhausted none.
        (
            "runtime error: death_zen.luau:1: not enough memory",
            "memory budget exceeded at line 1".to_owned(),
        ),
    ] {
        let cause = located_cause(message, "death_zen.luau", &settings(PathBuf::new()));

        assert_eq!(cause, expected, "{message}");
    }
}

#[test]
fn a_compilation_past_its_deadline_names_the_limit_and_a_syntax_error_its_line() {
    let settings = settings(PathBuf::new());
    let failure = |source, deadline| {
        let error = Module::compile("death_zen.luau", source, deadline)
            .err()
            .expect("a failure");
        compile_cause(&error.message, "death_zen.luau", &settings)
    };

    let late = failure("local key = 'token-abc123'", Instant::now());
    let broken = failure("local = 'token-abc123'", Instant::now() + Duration::from_secs(30));

    assert_eq!(
        late,
        "time limit exceeded (death_zen_module.execution_milliseconds = 2000)"
    );
    assert_eq!(broken, "does not compile at line 1");
}

#[test]
fn only_the_refusal_of_the_source_budget_names_the_memory_limit() {
    let settings = settings(PathBuf::new());
    let refusal = "Luau source exceeds the 4194304-byte budget";
    let memory = " (death_zen_module.memory_bytes = 4194304)";

    for real in [refusal.to_owned(), format!("scripts/death_zen.luau: {refusal}")] {
        assert_eq!(exhausted(&real, &settings), memory, "{real}");
    }
    for quoted in [
        "runtime error: death_zen.luau:1: invalid 8-byte budget".to_owned(),
        format!("runtime error: death_zen.luau:1: {refusal}"),
        format!("runtime error: {refusal}"),
        format!("runtime error: scripts/death_zen.luau: {refusal}"),
        "scripts/death_zen.luau: Luau source exceeds the 8-byte budget".to_owned(),
    ] {
        assert_eq!(exhausted(&quoted, &settings), "", "{quoted}");
    }
}

fn load_error(source: &str, rules: &DeathRules) -> String {
    ScriptDeathZen::compile("death_zen.luau", source, &settings(PathBuf::new()), rules, 3)
        .err()
        .expect("the rule must not load")
}

#[tokio::test]
async fn without_a_module_only_the_main_vault_percentage_reaches_the_vaults() {
    let losses = DeathZen::prepare(None, &scripts(), None, 3).unwrap();

    let taken = losses.losses(death(50), account()).await;

    assert!(!losses.is_scripted());
    assert_eq!(
        (taken.carried, taken.vaults),
        (100, vec![(0, 500), (1, 0), (2, 0), (3, 0)])
    );
}

#[tokio::test]
async fn a_single_amount_keeps_the_configured_vault_losses() {
    let losses = rule(SEVEN);

    let taken = losses.losses(death(50), account()).await;

    assert!(losses.is_scripted());
    assert_eq!(
        (taken.carried, taken.vaults),
        (7, vec![(0, 500), (1, 0), (2, 0), (3, 0)])
    );
}

#[tokio::test]
async fn a_rule_reads_every_vault_by_its_position() {
    let losses = rule(
        "MUna.on_death_zen_loss(function(death)
            local taken = {}
            for _, vault in ipairs(death.vaults) do
                if vault.selected then taken[vault.position] = vault.zen // 100 end
            end
            return 0, taken
        end)",
    );

    let taken = losses.losses(death(50), account()).await;

    assert_eq!(
        (taken.carried, taken.vaults),
        (0, vec![(0, 0), (1, 0), (2, 70), (3, 0)])
    );
}

#[tokio::test]
async fn an_invalid_vault_amount_charges_everything_as_configured() {
    for (returned, cause) in [
        ("{[2] = 7001}", "a vault loss exceeds its balance"),
        ("{[9] = 1}", "the table names a vault outside the list"),
        ("{[2] = 0.5}", "a loss or position is not a whole number"),
        ("7", "the vault losses are not a plain table"),
    ] {
        let source = format!(
            "MUna.on_death_zen_loss(function(death) if death.level > 1 then return 9, {returned} end return 0 end)"
        );
        let losses = rule(&source);
        let (warnings, _subscriber) = capture(MODULE);

        let taken = losses.losses(death(50), account()).await;

        assert_eq!(
            (taken.carried, taken.vaults),
            (100, vec![(0, 500), (1, 0), (2, 0), (3, 0)]),
            "{returned}"
        );
        let warnings = warnings.lock().unwrap();
        assert!(warnings[0].contains("vaults=4"), "{returned}: {warnings:?}");
        assert!(warnings[0].contains(cause), "{returned}: {warnings:?}");
    }
}

#[test]
fn the_samples_offer_only_the_vaults_the_world_allows() {
    let source = "MUna.on_death_zen_loss(function() return 0, {[2] = 0} end)";
    let settings = settings(PathBuf::new());

    let allowed = ScriptDeathZen::compile("third.luau", source, &settings, &flat_rules(1), 2);
    let missing = ScriptDeathZen::compile("third.luau", source, &settings, &flat_rules(1), 1);

    assert_eq!((allowed.is_ok(), missing.is_ok()), (true, false));
}

#[test]
fn only_the_main_vault_has_a_configured_loss() {
    let mut rules = flat_rules(1);
    rules.ranks[1].main_vault_zen = LevelTiers::new(vec![LevelTier {
        from_level: 1,
        percent: 2,
    }])
    .unwrap();
    let penalty = rules.penalty(Reputation::Hero);
    let facts = |position| {
        let vault = death_vault(penalty, 50, position, 50_000, position == 1).unwrap();
        (vault.zen, vault.selected, vault.default_loss_zen)
    };

    assert_eq!([facts(0), facts(1)], [(50_000, false, 1_000), (50_000, true, 0)]);
}

#[test]
fn a_balance_too_large_for_a_rule_is_left_out() {
    let rules = flat_rules(1);

    let vault = death_vault(rules.penalty(Reputation::Hero), 50, 0, u64::from(u32::MAX) + 1, false);

    assert!(vault.is_none());
}

async fn backpack(losses: &DeathZen, death: DeathZenLoss) -> u32 {
    losses.losses(death, empty_vaults()).await.carried
}

fn empty_vaults() -> Vec<DeathVault> {
    (0..=3).map(|position| vault(position, 0, false, 0)).collect()
}

// Every position of the world, out of order so places in the list differ from positions.
fn account() -> Vec<DeathVault> {
    vec![
        vault(2, 7_000, true, 0),
        vault(0, 50_000, false, 500),
        vault(3, 0, false, 0),
        vault(1, 0, false, 0),
    ]
}

fn vault(position: u16, zen: u32, selected: bool, default_loss_zen: u32) -> DeathVault {
    DeathVault {
        position,
        zen,
        selected,
        default_loss_zen,
    }
}

#[tokio::test]
async fn the_vault_examples_of_the_guide_work() {
    for (marker, expected) in [
        ("vault.selected", (100, vec![(0, 0), (1, 0), (2, 70), (3, 0)])),
        ("[0] =", (0, vec![(0, 500), (1, 0), (2, 0), (3, 0)])),
    ] {
        let losses = rule(guide_block(marker));

        let taken = losses.losses(death(50), account()).await;

        assert_eq!((taken.carried, taken.vaults), expected, "{marker}");
    }
}

fn guide_block(marker: &str) -> &'static str {
    include_str!("../../../../docs/specs/perdida-de-zen.md")
        .split("```luau\n")
        .filter_map(|block| block.split("```").next())
        .find(|block| block.contains(marker))
        .expect("the guide shows the example")
}

#[tokio::test]
async fn a_rule_is_not_asked_about_a_vault_list_that_is_not_the_whole_account() {
    let losses = rule(
        "MUna.on_death_zen_loss(function(death)
            if #death.vaults == 4 then return 0, {} end
            return death.carried_zen, {}
        end)",
    );
    let main = || vault(0, 50_000, false, 500);
    let mut repeated = account();
    repeated.push(main());
    let mut foreign = account();
    foreign.push(vault(9, 1_000, false, 1_000));

    for (vaults, cause, expected) in [
        (vec![main()], "the vault list is incomplete", vec![(0, 500)]),
        (Vec::new(), "the vault list is incomplete", vec![]),
        (repeated, "a vault is repeated", vec![(1, 0), (2, 0), (3, 0)]),
        (
            foreign,
            "a vault is not allowed in this world",
            vec![(0, 500), (1, 0), (2, 0), (3, 0)],
        ),
    ] {
        let (warnings, _subscriber) = capture(MODULE);

        let taken = losses.losses(death(50), vaults).await;

        assert_eq!((taken.carried, taken.vaults), (100, expected), "{cause}");
        let warnings = warnings.lock().unwrap();
        assert!(warnings[0].contains(cause), "{warnings:?}");
    }
}

#[tokio::test]
async fn without_a_rule_the_main_vault_alone_is_a_valid_list() {
    let losses = DeathZen::prepare(None, &scripts(), None, 3).unwrap();
    let (warnings, _subscriber) = capture(MODULE);

    let taken = losses.losses(death(50), vec![vault(0, 50_000, false, 500)]).await;

    assert_eq!((taken.carried, taken.vaults), (100, vec![(0, 500)]));
    assert_eq!(*warnings.lock().unwrap(), Vec::<String>::new());
}

#[test]
fn startup_tries_the_level_where_the_world_takes_the_most() {
    let mut late_vault = rules(&[(1, 1), (300, 5), (400, 2)]);
    let backpack_only = dearest_death(&late_vault).1.level;
    late_vault.ranks[2].main_vault_zen = LevelTiers::new(vec![LevelTier {
        from_level: 500,
        percent: 100,
    }])
    .unwrap();

    assert_eq!((backpack_only, dearest_death(&late_vault).1.level), (300, 500));
}

fn scripted(script: ScriptDeathZen) -> DeathZen {
    DeathZen {
        extra_count: 3,
        rule: Rule::Script(script),
        source: None,
    }
}

fn flat_rules(percent: u8) -> DeathRules {
    rules(&[(1, percent)])
}

fn rules(zen: &[(u16, u8)]) -> DeathRules {
    let tiers = zen
        .iter()
        .map(|&(from_level, percent)| LevelTier { from_level, percent });
    let rank = RankPenalty {
        experience: LevelTiers::default(),
        zen: LevelTiers::new(tiers.collect()).unwrap(),
        main_vault_zen: LevelTiers::default(),
        item_drop: None,
    };
    DeathRules {
        respawn_after: Duration::from_secs(5),
        respawn_pulse_milliseconds: 1_000.try_into().unwrap(),
        hero_system: true,
        pvp_item_drop: None,
        respawn_attempts: 50,
        respawn_areas: BTreeMap::new(),
        ranks: std::array::from_fn(|_| rank.clone()),
    }
}

fn rule(source: &str) -> DeathZen {
    compiled(source, &settings(PathBuf::new()))
}

fn queued_rule(source: &str, milliseconds: u64) -> DeathZen {
    let mut settings = settings(PathBuf::new());
    settings.waiting_evaluations = 1;
    settings.execution_milliseconds = milliseconds.try_into().unwrap();
    compiled(source, &settings)
}

fn compiled(source: &str, settings: &DeathZenModuleConfig) -> DeathZen {
    scripted(ScriptDeathZen::compile("death_zen.luau", source, settings, &flat_rules(1), 3).unwrap())
}

// Takes the only running slot and its place in the queue, as an evaluation would.
fn occupy(losses: &DeathZen) -> (OwnedSemaphorePermit, OwnedSemaphorePermit) {
    let Rule::Script(script) = &losses.rule else {
        panic!("expected a scripted loss");
    };
    let admitted = script.admitted.clone().try_acquire_owned().unwrap();
    (admitted, script.running.clone().try_acquire_owned().unwrap())
}

fn scripts() -> Scripts {
    Scripts::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1"))
}

fn settings(path: PathBuf) -> DeathZenModuleConfig {
    DeathZenModuleConfig {
        path,
        memory_bytes: NonZeroUsize::new(4_194_304).unwrap(),
        execution_milliseconds: 2_000.try_into().unwrap(),
        concurrent_evaluations: 1.try_into().unwrap(),
        waiting_evaluations: 0,
    }
}

fn death(level: u16) -> DeathZenLoss {
    DeathZenLoss {
        level,
        reputation: 3,
        map_number: 0,
        carried_zen: 10_000,
        default_loss_zen: 100,
    }
}

#[test]
fn startup_also_checks_an_account_with_no_available_vault_selected() {
    let error = load_error(
        "MUna.on_death_zen_loss(function(death)
            for _, vault in ipairs(death.vaults) do
                if vault.selected then return 0, {} end
            end
            return death.carried_zen + 1
        end)",
        &flat_rules(1),
    );
    assert!(
        error.contains("startup sample: the loss exceeds carried_zen"),
        "{error}"
    );
}

#[tokio::test]
async fn a_balance_dressed_as_a_line_number_stays_out_of_the_log() {
    let losses = rule(
        "MUna.on_death_zen_loss(function(death)
            if death.level > 1 then error('death_zen.luau:' .. death.vaults[1].zen .. ':', 0) end
            return 0
        end)",
    );
    let (warnings, _subscriber) = capture(MODULE);

    assert_eq!(losses.losses(death(50), account()).await.carried, 100);
    let warnings = warnings.lock().unwrap();
    assert!(warnings[0].contains("the script failed"), "{warnings:?}");
    assert!(!warnings[0].contains("50000"), "{warnings:?}");
}

#[tokio::test]
async fn a_death_past_its_deadline_never_reaches_a_worker() {
    let mut losses = rule(SEVEN);
    let Rule::Script(script) = &mut losses.rule else {
        panic!("expected a scripted loss");
    };
    script.duration = Duration::ZERO;
    let (warnings, _subscriber) = capture(MODULE);

    assert_eq!(backpack(&losses, death(50)).await, 100);

    let Rule::Script(script) = &losses.rule else {
        panic!("expected a scripted loss");
    };
    assert_eq!(script.running.available_permits(), 1);
    let warnings = warnings.lock().unwrap();
    assert!(warnings[0].contains("time limit exceeded"), "{warnings:?}");
}

#[tokio::test]
async fn the_largest_account_is_decided_within_an_adequate_budget() {
    let losses = DeathZen {
        extra_count: LARGEST,
        rule: Rule::Script(large_account_rule(64, LARGEST).unwrap()),
        source: None,
    };
    let vaults = (0..=LARGEST).rev().map(|position| vault(position, 100, false, 0));

    let taken = losses.losses(death(50), vaults.collect()).await;

    assert_eq!(taken.carried, 7);
    assert_eq!(taken.vaults.len(), usize::from(LARGEST) + 1);
    assert!(taken.vaults.is_sorted());
}

#[test]
fn a_memory_budget_too_small_for_the_whole_account_is_reported_at_load() {
    assert!(large_account_rule(2, 3).is_ok());

    let error = large_account_rule(2, LARGEST).err().expect("the list does not fit");

    assert!(error.contains("memory budget exceeded"), "{error}");
}

const LARGEST: u16 = 32_767;

fn large_account_rule(mebibytes: usize, extra_count: u16) -> Result<ScriptDeathZen, String> {
    let mut settings = settings(PathBuf::new());
    settings.memory_bytes = NonZeroUsize::new(mebibytes * 1_048_576).unwrap();
    settings.execution_milliseconds = 10_000.try_into().unwrap();
    ScriptDeathZen::compile("death_zen.luau", SEVEN, &settings, &flat_rules(1), extra_count)
}
