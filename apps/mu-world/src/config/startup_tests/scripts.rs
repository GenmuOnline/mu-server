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

#[cfg(unix)]
#[test]
fn a_scripts_folder_linked_out_of_the_generation_is_refused() {
    let world = Scratch::new("scripts-folder-link");
    world.copy_generation(&example_config().world.generation);
    let outside = Scratch::new("scripts-folder-target");
    outside.write("fee.luau", FEE);
    std::os::unix::fs::symlink(&outside.0, world.0.join("scripts")).expect("link the folder");
    let mut config = example_config();
    config.world.generation = world.0.clone();
    config.commands.movement = None;
    let error = startup_error(config, &world.0.join("scripts/fee.luau")).expect("a folder outside the generation");
    assert!(error.contains("must be inside"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_linked_subfolder_that_leaves_the_generation_scripts_is_refused() {
    let (scratch, config) = scratch_world("scripts-subfolder-link");
    let outside = Scratch::new("scripts-subfolder-target");
    outside.write("fee.luau", FEE);
    std::os::unix::fs::symlink(&outside.0, scratch.0.join("scripts/more")).expect("link the folder");
    let error = startup_error(config, &scratch.0.join("scripts/more/fee.luau")).expect("an escaping folder");
    assert!(error.contains("must be inside"), "{error}");
}

#[test]
fn a_death_zen_rule_outside_the_generation_scripts_is_not_loaded() {
    let (scratch, config) = scratch_world("scripts-death-zen");
    let rule = "MUna.on_death_zen_loss(function() return 0 end)";
    scratch.write("death_zen.luau", rule);
    scratch.write("scripts/death_zen.luau", rule);
    for (path, loaded) in [("scripts/death_zen.luau", true), ("death_zen.luau", false)] {
        assert_eq!(death_zen_is_scripted(&config, &scratch.0.join(path)), loaded, "{path}");
    }
}

fn death_zen_is_scripted(config: &Config, path: &Path) -> bool {
    let generation = config.load_generation().expect("valid generation");
    let module = crate::config::DeathZenModuleConfig {
        path: path.to_owned(),
        memory_bytes: 4_194_304.try_into().unwrap(),
        execution_milliseconds: 2_000.try_into().unwrap(),
        concurrent_evaluations: 1.try_into().unwrap(),
        waiting_evaluations: 0,
    };
    let scripts = crate::luau_module::Scripts::of(&config.world.generation);
    let rules = generation.game_rules().death.as_ref();
    crate::death_zen::DeathZen::prepare(Some(&module), &scripts, rules, 3)
        .expect("a rule problem never stops the world")
        .is_scripted()
}

#[cfg(unix)]
#[test]
fn an_experience_rule_linked_out_of_the_generation_scripts_is_refused() {
    let (scratch, config) = scratch_world("scripts-experience-link");
    let rule = scratch.0.join("scripts/monster_experience.luau");
    let outside = scratch.0.join("monster_experience.luau");
    std::fs::rename(&rule, &outside).expect("move the rule out");
    std::os::unix::fs::symlink(&outside, &rule).expect("create the link");
    let generation = config.load_generation().expect("valid generation");
    let error = crate::session::GameServices::prepare_rules(&config, &generation)
        .err()
        .expect("an escaping link");
    assert!(
        error.starts_with("monster experience: ") && error.contains("must be inside"),
        "{error}"
    );
}
