//! Everything a world's files have to prove before it is announced.

use content::Generation;

use crate::config::Config;
use crate::program::StartError;
use crate::session::{GameServices, SessionRules};

/// What the simulation and the services start from, all valid together.
pub(crate) struct PreparedWorld {
    pub(crate) generation: Generation,
    pub(crate) rules: SessionRules,
}

impl PreparedWorld {
    /// Fails on the first invalid rate, kit or rule, leaving nothing to serve.
    pub(crate) fn of(config: &Config) -> Result<Self, StartError> {
        let generation = config.load_database_generation()?;
        let rules = GameServices::prepare_rules(config, &generation).map_err(StartError::GameRules)?;
        Ok(Self { generation, rules })
    }
}
