use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandsConfig {
    #[serde(rename = "move")]
    pub movement: Option<MoveConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveConfig {
    pub module: PathBuf,
    pub memory_bytes: NonZeroUsize,
    pub execution_milliseconds: NonZeroU64,
    pub aliases: Option<Vec<String>>,
    #[serde(default)]
    pub travel: TravelConfig,
    #[serde(default)]
    pub staff: StaffConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TravelConfig {
    pub enabled: bool,
    pub arrivals: BTreeMap<String, ArrivalCell>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrivalCell {
    pub x: u8,
    pub y: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StaffConfig {
    pub enabled: bool,
    pub roles: Option<PathBuf>,
}

/// Names that `/move` already answers to or that the session takes first.
const TAKEN_NAMES: [&str; 8] = ["move", "gm", "post", "reset", "wh", "vault", "hide", "unhide"];

impl MoveConfig {
    /// The naming rules of MUna 17d5128 `src/commands.rs` for the world's own list, without a VM.
    pub(crate) fn check_aliases(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for (number, alias) in (1..).zip(self.aliases.iter().flatten()) {
            let origin = format!("world/move[{number}]");
            let malformed = |c: char| c == '/' || c.is_whitespace() || c.is_control();
            if alias.is_empty() || alias.contains(malformed) {
                return Err(format!("invalid command name {alias:?} in {origin}"));
            }
            let key = alias.to_ascii_lowercase();
            if TAKEN_NAMES.contains(&key.as_str()) {
                return Err(format!("reserved {key} in {origin}"));
            }
            if seen.contains(&key) {
                return Err(format!("duplicate {key} in {origin}"));
            }
            seen.insert(key);
        }
        Ok(())
    }
}

impl CommandsConfig {
    pub(super) fn resolve_paths(&mut self, directory: &Path) {
        if let Some(config) = &mut self.movement {
            config.module = directory.join(&config.module);
            config.staff.roles = config.staff.roles.take().map(|path| directory.join(path));
        }
    }
}
