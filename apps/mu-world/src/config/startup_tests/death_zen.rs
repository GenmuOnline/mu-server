use super::*;

#[test]
fn a_world_has_no_death_zen_rule_unless_it_configures_one() {
    assert_eq!(example_config().death_zen_module, None);
}

#[test]
fn resolves_the_death_zen_module_relative_to_the_config() {
    let scratch = Scratch::new("relative-death-zen");
    let example = without_obfuscation().replace(
        "[supervision]",
        "[death_zen_module]\npath = 'scripts/death_zen_loss.luau'\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\nconcurrent_evaluations = 1\nwaiting_evaluations = 1\n\n[supervision]",
    );
    scratch.write("world.toml", &example);
    let config = load(&scratch.0.join("world.toml")).expect("load a config in another directory");
    assert_eq!(
        config.death_zen_module.unwrap().path,
        scratch.0.join("scripts/death_zen_loss.luau")
    );
}

#[test]
fn a_death_zen_rule_with_a_syntax_error_does_not_stop_the_world() {
    let scratch = Scratch::new("death-zen-syntax");
    scratch.write("death_zen_loss.luau", "local =");

    assert_eq!(prepare_with(&scratch.0.join("death_zen_loss.luau")), Ok(()));
}

#[test]
fn startup_refuses_a_directory_as_the_death_zen_rule() {
    let scratch = Scratch::new("death-zen-directory");

    let error = prepare_with(&scratch.0).expect_err("a directory is not a rule");

    assert!(error.contains("death Zen loss"), "{error}");
    assert!(error.contains(&content::diagnostic_path(&scratch.0)), "{error}");
}

#[test]
fn an_unknown_death_zen_setting_is_still_rejected() {
    let error = rejected_change(
        "[supervision]",
        "[death_zen_module]\npath = 'rule.luau'\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\nconcurrent_evaluations = 1\nwaiting_evaluations = 1\nfallback = 0\n\n[supervision]",
    );

    assert!(error.contains("unknown field `fallback`"), "{error}");
}

fn prepare_with(path: &std::path::Path) -> Result<(), String> {
    let mut config = example_config();
    config.commands.movement = None;
    config.death_zen_module = Some(crate::config::DeathZenModuleConfig {
        path: path.to_owned(),
        memory_bytes: 4_194_304.try_into().unwrap(),
        execution_milliseconds: 2_000.try_into().unwrap(),
        concurrent_evaluations: 1.try_into().unwrap(),
        waiting_evaluations: 0,
    });
    let generation = config.load_generation().expect("valid generation");
    crate::session::GameServices::prepare_rules(&config, &generation).map(drop)
}
