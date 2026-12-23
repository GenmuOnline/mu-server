use std::path::Path;

use super::{Config, Scratch, VaultFeeModuleConfig, example_config};

const FEE: &str = "MUna.on_vault_withdrawal_fee(function() return 7 end)";

fn scratch_world(name: &str) -> (Scratch, Config) {
    let scratch = Scratch::with_scripts(name);
    let mut config = example_config();
    config.world.generation = scratch.0.clone();
    config.commands.movement = None;
    (scratch, config)
}

fn startup_error(mut config: Config, fee_module: &Path) -> Option<String> {
    config.vaults.fee_module = Some(VaultFeeModuleConfig {
        path: fee_module.to_owned(),
        memory_bytes: 4_194_304.try_into().unwrap(),
        execution_milliseconds: 2_000.try_into().unwrap(),
        concurrent_evaluations: 1.try_into().unwrap(),
    });
    let generation = config.load_generation().expect("valid generation");
    crate::session::GameServices::prepare_rules(&config, &generation).err()
}

#[test]
fn a_module_inside_the_generation_scripts_is_loaded() {
    let (scratch, config) = scratch_world("scripts-inside");
    scratch.write("scripts/fee.luau", FEE);
    assert_eq!(startup_error(config, &scratch.0.join("scripts/fee.luau")), None);
}

#[test]
fn a_module_outside_the_generation_scripts_is_refused() {
    let (scratch, config) = scratch_world("scripts-outside");
    scratch.write("fee.luau", FEE);
    for path in ["fee.luau", "scripts/../fee.luau"] {
        let error = startup_error(config.clone(), &scratch.0.join(path)).expect(path);
        assert!(error.contains("must be inside"), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_leaves_the_generation_scripts_is_refused() {
    let (scratch, config) = scratch_world("scripts-link");
    scratch.write("fee.luau", FEE);
    let link = scratch.0.join("scripts/fee.luau");
    std::os::unix::fs::symlink(scratch.0.join("fee.luau"), &link).expect("create the link");
    let error = startup_error(config, &link).expect("an escaping link");
    assert!(error.contains("must be inside"), "{error}");
}

#[test]
fn a_move_module_outside_the_generation_scripts_is_refused() {
    let (scratch, mut config) = scratch_world("scripts-move");
    scratch.write(
        "move.luau",
        "MUna.on_command('move', {aliases = {'travel'}}, function() end)",
    );
    let mut movement = example_config().commands.movement.expect("the example enables /move");
    movement.module = scratch.0.join("move.luau");
    movement.travel.enabled = true;
    config.commands.movement = Some(movement);
    let generation = config.load_generation().expect("valid generation");
    let error = crate::session::GameServices::prepare_rules(&config, &generation)
        .err()
        .expect("a module outside scripts");
    assert!(error.contains("/move") && error.contains("must be inside"), "{error}");
}
