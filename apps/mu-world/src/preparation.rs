//! Everything a world's files have to prove before it is announced.

use content::Generation;

use crate::config::Config;
use crate::luau_module::Scripts;
use crate::program::StartError;
use crate::session::{GameServices, SessionRules};

#[cfg(test)]
mod tests;

/// What the simulation and the services start from, all valid together.
pub(crate) struct PreparedWorld {
    pub(crate) generation: Generation,
    pub(crate) rules: SessionRules,
}

impl PreparedWorld {
    /// Fails on the first invalid rate, kit or rule, leaving nothing to serve.
    pub(crate) fn of(config: &Config) -> Result<Self, StartError> {
        Self::from_sources(config, &Scripts::of(&config.world.generation))
    }

    /// Every rule of one preparation sees each Luau file as it was first read.
    fn from_sources(config: &Config, scripts: &Scripts) -> Result<Self, StartError> {
        let generation = config.database_generation_from(scripts)?;
        let rules = GameServices::prepare_rules_from(config, &generation, scripts).map_err(StartError::GameRules)?;
        Ok(Self { generation, rules })
    }
}
