use game::ClassKey;

use super::{Scratch, load, within_outer_timeout, without_obfuscation};

const BUDGET: &str = "source_bytes = 65536\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\n\
                      preparation_milliseconds = 60000\nmax_points = 100";

const PLUS_ONE: &str = "MUna.on_stat_points(function(level_up, classes)
    if level_up.class.key == 'dark_knight' and level_up.level >= 221 then
        return level_up.default_points + 1
    end
    return level_up.default_points
end)";

/// A world whose generation is a copy of the bundled one, with its configuration inside.
fn world(name: &str, rule: Option<(&str, &str)>) -> Scratch {
    let scratch = Scratch::with_scripts(name);
    let mut text = without_obfuscation().replace("generation = \"../generations/season-1\"", "generation = \".\"");
    if let Some((source, budget)) = rule {
        scratch.write("scripts/points.luau", source);
        text.push_str(&format!(
            "\n[stat_points_module]\npath = 'scripts/points.luau'\n{budget}\n"
        ));
    }
    scratch.write("world.toml", &text);
    scratch
}

fn points(scratch: &Scratch) -> Result<Vec<(String, u16, u16)>, String> {
    let config = load(&scratch.0.join("world.toml")).map_err(|error| error.to_string())?;
    let generation = config.load_database_generation().map_err(|error| error.to_string())?;
    let progression = generation.game_rules().progression.as_ref().expect("progression");
    let at = |class: &str, level| progression.points_at(&ClassKey(class.to_owned()), level);
    Ok(["dark_knight", "dark_wizard", "magic_gladiator", "dark_lord"]
        .into_iter()
        .map(|class| (class.to_owned(), at(class, 220).unwrap(), at(class, 221).unwrap()))
        .collect())
}

fn table(rows: [(u16, u16); 4]) -> Vec<(String, u16, u16)> {
    ["dark_knight", "dark_wizard", "magic_gladiator", "dark_lord"]
        .into_iter()
        .zip(rows)
        .map(|(class, (before, after))| (class.to_owned(), before, after))
        .collect()
}

fn refusal(name: &str, source: &str, budget: &str) -> String {
    points(&world(name, Some((source, budget)))).expect_err("the world must not start")
}

/// For a rule that only a limit can stop.
fn guarded_refusal(name: &'static str, source: &'static str, budget: String) -> String {
    within_outer_timeout(move || refusal(name, source, &budget))
}

#[test]
fn without_a_stat_points_module_the_table_is_the_configured_one() {
    let scratch = world("points-default", None);

    assert_eq!(points(&scratch), Ok(table([(5, 6), (5, 6), (7, 7), (7, 7)])));
}

#[test]
fn a_stat_points_module_changes_only_the_rows_it_decides() {
    let scratch = world("points-module", Some((PLUS_ONE, BUDGET)));

    assert_eq!(points(&scratch), Ok(table([(5, 7), (5, 6), (7, 7), (7, 7)])));
}

#[test]
fn a_stat_points_rule_that_fails_only_at_the_last_level_stops_the_start() {
    let source = "MUna.on_stat_points(function(level_up)
        if level_up.level == 400 then error('last level') end
        return 1
    end)";

    let error = refusal("points-last-level", source, BUDGET);

    for part in [
        "world.toml:",
        ": stat_points_module.path: ",
        "points.luau:2:",
        "level 400",
        "class ",
        "call: ",
        "last level",
    ] {
        assert!(error.contains(part), "{part}: {error}");
    }
}

#[test]
fn a_stat_points_rule_cannot_exceed_the_configured_maximum() {
    let source = "MUna.on_stat_points(function() return 101 end)";

    let error = refusal("points-maximum", source, BUDGET);

    assert!(error.contains("from 0 to 100, not 101"), "{error}");
    assert!(error.contains("level 2"), "{error}");
}

#[test]
fn a_stat_points_source_over_its_budget_names_the_limit() {
    let budget = BUDGET.replace("source_bytes = 65536", "source_bytes = 8");

    let error = refusal("points-source", PLUS_ONE, &budget);

    assert!(error.contains("(stat_points_module.source_bytes = 8)"), "{error}");
}

#[test]
fn a_stat_points_call_that_never_ends_names_the_call_limit() {
    let budget = BUDGET.replace("execution_milliseconds = 2000", "execution_milliseconds = 1000");
    let source = "MUna.on_stat_points(function() while true do end end)";

    let error = guarded_refusal("points-call-time", source, budget);

    assert!(
        error.contains("(stat_points_module.execution_milliseconds = 1000)"),
        "{error}"
    );
}

#[test]
fn a_stat_points_preparation_over_its_total_time_names_the_total_limit() {
    let budget = BUDGET.replace("preparation_milliseconds = 60000", "preparation_milliseconds = 1000");
    let source = "MUna.on_stat_points(function() while true do end end)";

    let error = guarded_refusal("points-total-time", source, budget);

    assert!(
        error.contains("(stat_points_module.preparation_milliseconds = 1000)"),
        "{error}"
    );
}

#[test]
fn a_stat_points_rule_over_its_memory_budget_names_the_limit() {
    let source = "MUna.on_stat_points(function()
        local kept = {}
        while true do kept[#kept + 1] = { #kept } end
    end)";
    let budget = BUDGET.replace("memory_bytes = 4194304", "memory_bytes = 1048576");

    let error = guarded_refusal("points-memory", source, budget);

    assert!(error.contains("(stat_points_module.memory_bytes = 1048576)"), "{error}");
}

#[test]
fn a_stat_points_module_must_live_in_the_generation_scripts() {
    let scratch = world("points-outside", Some((PLUS_ONE, BUDGET)));
    scratch.write("outside.luau", PLUS_ONE);
    let text = std::fs::read_to_string(scratch.0.join("world.toml")).expect("read the world");
    scratch.write("world.toml", &text.replace("scripts/points.luau", "outside.luau"));

    let error = points(&scratch).expect_err("outside the boundary");

    assert!(error.contains("must be inside"), "{error}");
}

#[test]
fn a_stat_points_module_needs_progression_rules() {
    let scratch = world("points-without-progression", Some((PLUS_ONE, BUDGET)));
    for file in ["generation.toml", "profiles/repack-1.02i.toml"] {
        let text = std::fs::read_to_string(scratch.0.join(file)).expect("read the rules");
        scratch.write(file, &without_progression(&text));
    }
    let config = load(&scratch.0.join("world.toml")).expect("load the world");

    let error = config.load_database_generation().expect_err("nothing to replace");

    assert!(error.to_string().contains("[progression]"), "{error}");
}

fn without_progression(text: &str) -> String {
    let mut skipping = false;
    let kept = text.lines().filter(|line| {
        if line.starts_with('[') {
            skipping = line.starts_with("[progression");
        }
        !skipping
    });
    kept.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_stat_points_module_must_state_its_maximum() {
    let budget = BUDGET.replace("\nmax_points = 100", "");

    let error = refusal("points-no-maximum", PLUS_ONE, &budget);

    assert!(error.contains("max_points"), "{error}");
}
