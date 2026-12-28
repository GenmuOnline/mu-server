//! Locations of the game profile and rule module declarations, for diagnostics.

use serde::Deserialize;
use toml::Spanned;

use super::Config;

/// A Luau rule the configuration names by path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleModule {
    Move,
    VaultFee,
    DeathZen,
    StatPoints,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct DeclarationLines {
    game_profile: Option<usize>,
    movement: Option<usize>,
    move_aliases: Option<usize>,
    vault_fee: Option<usize>,
    death_zen: Option<usize>,
    stat_points: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Document {
    world: Option<World>,
    commands: Commands,
    vaults: Vaults,
    death_zen_module: Option<PathModule>,
    stat_points_module: Option<PathModule>,
}

#[derive(Deserialize)]
struct World {
    game_profile: Spanned<String>,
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
    aliases: Option<Spanned<Vec<String>>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Vaults {
    fee_module: Option<PathModule>,
}

#[derive(Deserialize)]
struct PathModule {
    path: Spanned<String>,
}

impl DeclarationLines {
    /// Reads a document the full configuration already accepted.
    pub(super) fn read(text: &str) -> Self {
        let document: Document = toml::from_str(text).unwrap_or_default();
        let line = |offset: usize| 1 + text.get(..offset).unwrap_or_default().matches('\n').count();
        let movement = document.commands.movement.as_ref();
        Self {
            game_profile: document.world.map(|world| line(world.game_profile.span().start)),
            movement: movement.map(|movement| line(movement.module.span().start)),
            move_aliases: movement
                .and_then(|movement| movement.aliases.as_ref())
                .map(|aliases| line(aliases.span().start)),
            vault_fee: document.vaults.fee_module.map(|fee| line(fee.path.span().start)),
            death_zen: document.death_zen_module.map(|rule| line(rule.path.span().start)),
            stat_points: document.stat_points_module.map(|rule| line(rule.path.span().start)),
        }
    }
}

impl Config {
    pub(super) fn game_profile_declaration(&self) -> Option<String> {
        self.declared(self.declaration_lines.game_profile, "world.game_profile")
    }

    /// `file:line: key` of a module's declaration, when the configuration came from a file.
    pub fn module_declaration(&self, module: RuleModule) -> Option<String> {
        let lines = &self.declaration_lines;
        let (line, key) = match module {
            RuleModule::Move => (lines.movement, "commands.move.module"),
            RuleModule::VaultFee => (lines.vault_fee, "vaults.fee_module.path"),
            RuleModule::DeathZen => (lines.death_zen, "death_zen_module.path"),
            RuleModule::StatPoints => (lines.stat_points, "stat_points_module.path"),
        };
        self.declared(line, key)
    }

    fn declared(&self, line: Option<usize>, key: &str) -> Option<String> {
        let file = content::diagnostic_path(self.config_file.as_ref()?);
        Some(format!("{file}:{}: {key}", line?))
    }

    /// What goes before a module's error: its declaration, or nothing without a file.
    pub(crate) fn module_origin(&self, module: RuleModule) -> String {
        prefix(self.module_declaration(module))
    }

    /// Adds the alias list's declaration when the registry blames the world's own list.
    pub(crate) fn move_origin(&self, problem: &str) -> String {
        let aliases = || prefix(self.declared(self.declaration_lines.move_aliases, "commands.move.aliases"));
        // A rejected list says nothing about the module, which may be switched off.
        let movement = self.commands.movement.as_ref();
        if movement.is_some_and(|movement| movement.check_aliases().is_err()) {
            return aliases();
        }
        let mut origin = self.module_origin(RuleModule::Move);
        if problem.contains(" world/move[") {
            origin.push_str(&aliases());
        }
        origin
    }
}

fn prefix(declaration: Option<String>) -> String {
    declaration.map_or_else(String::new, |declaration| format!("{declaration}: "))
}
