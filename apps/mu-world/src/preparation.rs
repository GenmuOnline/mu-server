//! Everything a world's files have to prove before it is announced, and what a reload compares with.

use std::path::PathBuf;

use content::{FileDigests, Generation, MunaLimits};
use game::KillRates;

use crate::config::{Config, Content};
use crate::luau_module::Scripts;
use crate::move_command::checked_roles;
use crate::program::StartError;
use crate::session::{GameServices, SessionRules};

#[cfg(test)]
mod tests;

/// What the simulation and the services start from, all valid together.
pub(crate) struct PreparedWorld {
    /// With the classes every new character starts from.
    pub(crate) generation: Generation,
    pub(crate) rules: SessionRules,
    pub(crate) startup: Startup,
}

/// What stays fixed until the process ends: a reload is prepared against this.
pub(crate) struct Startup {
    pub(crate) snapshot: Snapshot,
    /// The maps, catalog and classes as the files declare them, before any module.
    pub(crate) generation: Generation,
    pub(crate) muna_limits: Option<MunaLimits>,
    pub(crate) path: PathBuf,
}

/// One reading of the world's files, as far as it can be compared with another.
pub(crate) struct Snapshot {
    pub(crate) config: Config,
    pub(crate) files: FileDigests,
    /// The staff permissions file, only when staff moves are enabled.
    pub(crate) roles: Option<Vec<u8>>,
    /// The death Zen rule, which only a restart can change.
    pub(crate) death_script: Option<String>,
    pub(crate) has_muna: bool,
}

impl Snapshot {
    pub(crate) fn of(
        config: Config,
        files: FileDigests,
        has_muna: bool,
        death_script: Option<String>,
    ) -> Result<Self, String> {
        let roles = staff_roles(&config)?;
        Ok(Self {
            config,
            files,
            roles,
            death_script,
            has_muna,
        })
    }
}

/// The death Zen rule as it is now on disk, within its own budget.
pub(crate) fn death_script(config: &Config) -> Option<String> {
    let rule = config.death_zen_module.as_ref()?;
    let scripts = Scripts::of(&config.world.generation);
    scripts.read(&rule.path, rule.memory_bytes.get()).ok()
}

fn staff_roles(config: &Config) -> Result<Option<Vec<u8>>, String> {
    let movement = config.commands.movement.as_ref();
    let Some(staff) = movement.map(|moves| &moves.staff).filter(|staff| staff.enabled) else {
        return Ok(None);
    };
    let path = staff
        .roles
        .as_deref()
        .ok_or_else(|| "commands.move.staff.roles is required when staff moves are enabled".to_owned())?;
    checked_roles(path).map(Some)
}

pub(crate) fn kill_rates(generation: &Generation) -> Result<KillRates, String> {
    let rewards = &generation.game_rules().rewards;
    KillRates::new(
        rewards.monster_experience_multiplier.get(),
        rewards.common_chance_multiplier.get(),
        rewards.zen_amount_multiplier.get(),
    )
    .ok_or_else(|| "invalid reward rates".to_owned())
}

impl PreparedWorld {
    /// Fails on the first invalid rate, kit or rule, leaving nothing to serve.
    pub(crate) fn of(config: &Config) -> Result<Self, StartError> {
        Self::from_sources(config, &Scripts::of(&config.world.generation))
    }

    /// Every rule of one preparation sees each Luau file as it was first read.
    fn from_sources(config: &Config, scripts: &Scripts) -> Result<Self, StartError> {
        let Content {
            generation: base,
            muna,
            files,
        } = config.database_content()?;
        let mut generation = base.clone();
        config.apply_modules(&mut generation, muna.as_ref(), scripts)?;
        let rules = GameServices::prepare_rules_from(config, &generation, scripts).map_err(StartError::GameRules)?;
        // Nothing is read again: a reload compares with exactly what is in use.
        let snapshot = Snapshot {
            config: config.clone(),
            files,
            roles: rules.staff_roles(),
            death_script: rules.death_script(),
            has_muna: muna.is_some(),
        };
        let startup = Startup {
            snapshot,
            generation: base,
            muna_limits: muna.map(|settings| settings.limits),
            path: config.file().map(PathBuf::from).unwrap_or_default(),
        };
        Ok(Self {
            generation,
            rules,
            startup,
        })
    }
}
