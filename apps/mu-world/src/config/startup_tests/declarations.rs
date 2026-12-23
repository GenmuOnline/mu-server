use super::{Scratch, load, without_obfuscation};
use crate::config::RuleModule;

#[test]
fn each_rule_module_keeps_the_line_that_declared_it() {
    let scratch = Scratch::new("module-declarations");
    let text = format!(
        "{}\n[vaults.fee_module]\npath = 'scripts/fee.luau'\nmemory_bytes = 1\n\
         execution_milliseconds = 1\nconcurrent_evaluations = 1\n",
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
    ] {
        let line = 1 + text.lines().position(|line| line.starts_with(start)).expect(start);
        let expected = format!("{}:{line}: {key}", content::diagnostic_path(&file));
        assert_eq!(config.module_declaration(module), Some(expected));
    }
}
