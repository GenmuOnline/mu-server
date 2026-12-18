use std::collections::BTreeMap;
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

impl CommandsConfig {
    pub(super) fn resolve_paths(&mut self, directory: &Path) {
        if let Some(config) = &mut self.movement {
            config.module = directory.join(&config.module);
            config.staff.roles = config.staff.roles.take().map(|path| directory.join(path));
        }
    }
}
