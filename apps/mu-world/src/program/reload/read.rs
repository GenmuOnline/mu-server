//! Reads the files again and prepares what a running world could take from them.

use content::{ClassData, Generation, MunaSettings};

use super::restart::{self, Restart};
use crate::characters::classes::Classes;
use crate::config::{self, Config, MoveConfig};
use crate::luau_module::Scripts;
use crate::preparation::{Snapshot, Startup, death_script, kill_rates};
use crate::revision::GameRevision;
use crate::session::GameServices;

pub(super) enum Reading {
    /// Something needs a restart before any of it can be applied.
    Kept(Restart),
    /// A candidate over the running data; its number is given when it is published.
    Candidate(Box<GameRevision>, Restart),
}

/// Blocks while it reads and runs modules, within the budgets the world started with.
pub(super) fn read(startup: &Startup) -> Result<Reading, String> {
    let config = config::load(&startup.path).map_err(|error| error.to_string())?;
    let content = config.database_content().map_err(|error| error.to_string())?;
    if let Some(settings) = &content.muna {
        crate::muna::check_api(settings).map_err(|error| config.muna_closed(error).to_string())?;
    }
    let death = death_script(&config);
    let read = Snapshot::of(config, content.files, content.muna.is_some(), death)?;
    let restart = restart::compare(&startup.snapshot, &read);
    if restart.keeps_everything {
        return Ok(Reading::Kept(restart));
    }
    let rates = kill_rates(&content.generation)?;
    let effective = effective(&startup.snapshot.config, &read.config);
    let scripts = Scripts::of(&effective.world.generation);
    let classes = classes(startup, &effective, &scripts, content.muna)?;
    let (moves, vault_fees) = GameServices::prepare_reloadable(&effective, &scripts, &startup.generation)?;
    let experience = GameServices::prepare_experience(&effective, &scripts, &startup.generation)?;
    check_declared_aliases(&effective, &read.config, &startup.generation)?;
    let candidate = GameRevision {
        number: 0,
        rates,
        sources: scripts.into_reads(),
        classes: Classes::from(&classes[..]),
        moves,
        vault_fees,
        experience,
    };
    Ok(Reading::Candidate(Box::new(candidate), restart))
}

// The new file keeps its lines for diagnostics, with the running limits, permissions and aliases.
fn effective(started: &Config, read: &Config) -> Config {
    let mut effective = read.clone();
    effective.world = started.world.clone();
    effective.client = started.client.clone();
    effective.limits = started.limits.clone();
    effective.vaults = started.vaults.clone();
    if let (Some(fee), Some(new)) = (&mut effective.vaults.fee_module, &read.vaults.fee_module) {
        fee.path.clone_from(&new.path);
    }
    effective.death_zen_module = started.death_zen_module.clone();
    effective.commands = started.commands.clone();
    if let (Some(moves), Some(new)) = (&mut effective.commands.movement, &read.commands.movement) {
        moves.module.clone_from(&new.module);
        moves.staff.roles.clone_from(&new.staff.roles);
    }
    effective
}

fn classes(
    startup: &Startup,
    effective: &Config,
    scripts: &Scripts,
    read: Option<MunaSettings>,
) -> Result<Vec<ClassData>, String> {
    let base = &startup.generation;
    let (Some(mut settings), Some(limits)) = (read, startup.muna_limits) else {
        return Ok(base.classes.clone());
    };
    if settings.modules.len() > limits.modules.get() {
        let maximum = limits.modules;
        return Err(format!("muna.modules has more than muna.limits.modules ({maximum})"));
    }
    settings.limits = limits;
    effective
        .module_kits(scripts, base, &settings)
        .map_err(|error| error.to_string())
}

// A list that waits for a restart must still be one the next start accepts.
fn check_declared_aliases(effective: &Config, read: &Config, generation: &Generation) -> Result<(), String> {
    let aliases = |config: &Config| {
        config
            .commands
            .movement
            .as_ref()
            .and_then(|moves| moves.aliases.clone())
    };
    let declared = aliases(read);
    if declared.is_none() || declared == aliases(effective) {
        return Ok(());
    }
    let mut declaring = effective.clone();
    if let Some(MoveConfig { aliases, .. }) = &mut declaring.commands.movement {
        *aliases = declared;
    }
    let scripts = Scripts::of(&declaring.world.generation);
    GameServices::prepare_reloadable(&declaring, &scripts, generation).map(drop)
}
