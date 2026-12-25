//! Where the configuration file declared each rule module, for diagnostics.

use serde::Deserialize;
use toml::Spanned;

use super::Config;

/// A Luau rule the configuration names by path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleModule {
    Move,
    VaultFee,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ModuleLines {
    movement: Option<usize>,
    vault_fee: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Document {
    commands: Commands,
    vaults: Vaults,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Commands {
    #[serde(rename = "move")]
    movement: Option<Movement>,
}

#[derive(Deserialize)]
struct Movement {
    module: Spanned<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Vaults {
    fee_module: Option<FeeModule>,
}

#[derive(Deserialize)]
struct FeeModule {
    path: Spanned<String>,
}

impl ModuleLines {
    /// Reads a document the full configuration already accepted.
    pub(super) fn read(text: &str) -> Self {
        let document: Document = toml::from_str(text).unwrap_or_default();
        let line = |value: &Spanned<String>| {
            let before = text.get(..value.span().start).unwrap_or_default();
            1 + before.matches('\n').count()
        };
        Self {
            movement: document.commands.movement.map(|movement| line(&movement.module)),
            vault_fee: document.vaults.fee_module.map(|fee| line(&fee.path)),
        }
    }
}

impl Config {
    /// `file:line: key` of a module's declaration, when the configuration came from a file.
    pub fn module_declaration(&self, module: RuleModule) -> Option<String> {
        let (line, key) = match module {
            RuleModule::Move => (self.module_lines.movement, "commands.move.module"),
            RuleModule::VaultFee => (self.module_lines.vault_fee, "vaults.fee_module.path"),
        };
        let file = content::diagnostic_path(self.config_file.as_ref()?);
        Some(format!("{file}:{}: {key}", line?))
    }
}
