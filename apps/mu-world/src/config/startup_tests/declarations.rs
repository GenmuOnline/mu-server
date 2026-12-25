use super::{Scratch, load, with_vault_fee_module, within_outer_timeout, without_obfuscation};
use crate::config::RuleModule;

#[test]
fn each_rule_module_keeps_the_line_that_declared_it() {
    let scratch = Scratch::new("module-declarations");
    let text = format!(
        "{}\n[vaults.fee_module]\npath = 'scripts/fee.luau'\nmemory_bytes = 1\n\
         execution_milliseconds = 1\nconcurrent_evaluations = 1\n\n\
         [death_zen_module]\npath = 'scripts/death.luau'\nmemory_bytes = 1\n\
         execution_milliseconds = 1\nconcurrent_evaluations = 1\nwaiting_evaluations = 0\n",
        without_obfuscation()
    );
    scratch.write("world.toml", &text);
    let file = scratch.0.join("world.toml");
    let config = load(&file).expect("valid configuration");
    for (module, start, key) in [
        (RuleModule::Move, "module = ", "commands.move.module"),
        (
            RuleModule::VaultFee,
            "path = 'scripts/fee.luau'",
            "vaults.fee_module.path",
        ),
        (
            RuleModule::DeathZen,
            "path = 'scripts/death.luau'",
            "death_zen_module.path",
        ),
    ] {
        let line = 1 + text.lines().position(|line| line.starts_with(start)).expect(start);
        let expected = format!("{}:{line}: {key}", content::diagnostic_path(&file));
        assert_eq!(config.module_declaration(module), Some(expected));
    }
}

const FILTER: &str = "MUna.on_command('move', function(_, command) return command:allow() end)";
const FEE: &str = "MUna.on_vault_withdrawal_fee(function() return 0 end)";
const BROKEN_FEE: &str =
    "MUna.on_vault_withdrawal_fee(function(w) if w.kind == 'zen' then error('broken') end return 0 end)";

/// Loads the world from a real file, so that every declaration has a line.
fn startup_error(name: &str, files: [&str; 2], edit: impl Fn(&str) -> String) -> (String, String) {
    let scratch = Scratch::with_scripts(name);
    let [filter, fee] = files;
    scratch.write("scripts/move.luau", filter);
    scratch.write("scripts/vault_fee.luau", fee);
    scratch.write("roles.example.toml", "[game_master]\nmay = ['player.move']");
    let generation = scratch.0.to_str().expect("UTF-8 scratch path");
    let example = without_obfuscation()
        .replace("../generations/season-1", generation)
        .replace("execution_milliseconds = 50", "execution_milliseconds = 2000")
        .replace("enabled = false", "enabled = true");
    let world = edit(&example);
    scratch.write("world.toml", &world);
    let config = load(&scratch.0.join("world.toml")).expect("valid world configuration");
    let content = config.load_generation().expect("valid generation");
    let error = crate::session::GameServices::prepare_rules(&config, &content)
        .err()
        .expect("the module must keep the world closed");
    (error, world)
}

fn declared_at(document: &str, start: &str, key: &str) -> String {
    let line = 1 + document
        .lines()
        .position(|line| line.starts_with(start))
        .expect("the declaration is in the file");
    format!("world.toml:{line}: {key}")
}

#[test]
fn a_broken_move_module_points_to_its_declaration() {
    let (error, world) = startup_error("declared-move", ["local =", FEE], str::to_owned);
    let declared = declared_at(&world, "module = ", "commands.move.module");
    assert!(error.contains(&declared) && error.contains("move.luau:1:"), "{error}");
}

#[test]
fn a_reserved_alias_points_to_the_world_list() {
    let (error, world) = startup_error("declared-alias", [FILTER, FEE], |world| {
        world.replace("aliases = [\"warp\"]", "aliases = [\"wh\"]")
    });
    let declared = declared_at(&world, "aliases = ", "commands.move.aliases");
    assert!(error.contains(&declared), "{error}");
}

#[test]
fn a_broken_vault_fee_module_points_to_its_declaration() {
    let (error, world) = startup_error("declared-fee", [FILTER, BROKEN_FEE], with_vault_fee_module);
    let declared = declared_at(&world, "path = 'scripts/vault_fee.luau'", "vaults.fee_module.path");
    assert!(error.contains(&declared) && error.contains("Zen"), "{error}");
}

#[test]
fn an_endless_vault_fee_module_names_the_time_limit() {
    let endless = "MUna.on_vault_withdrawal_fee(function() while true do end end)";
    let (error, _) = within_outer_timeout(move || {
        startup_error("declared-fee-loop", [FILTER, endless], |world| {
            with_vault_fee_module(world).replace(
                "execution_milliseconds = 2000\nconcurrent",
                "execution_milliseconds = 90\nconcurrent",
            )
        })
    });
    assert!(
        error.contains("vaults.fee_module.execution_milliseconds = 90"),
        "{error}"
    );
}

#[test]
fn an_oversized_move_module_names_the_memory_limit() {
    let oversized = " ".repeat(1_048_577);
    let (error, _) = startup_error("declared-move-size", [&oversized, FEE], str::to_owned);
    assert!(error.contains("commands.move.memory_bytes = 1048576"), "{error}");
}
