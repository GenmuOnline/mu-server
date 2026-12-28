//! Reads the files again and prepares what a running world could take from them.

use content::{ClassData, Generation, MunaSettings};

use super::restart::{self, Restart};
use crate::characters::classes::Classes;
use crate::config::{self, Config, MoveConfig};
use crate::luau_module::Scripts;
use crate::move_command;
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
    let content = config.reload_content().map_err(|error| error.to_string())?;
    let death = death_script(&config);
    let read = Snapshot::of(config, content.files, content.muna.is_some(), death)?;
    let restart = restart::compare(&startup.snapshot, &read);
    if let Some(settings) = &content.muna {
        let running = startup.muna_limits.filter(|_| !restart.keeps_everything);
        settings
            .check_module_count(running.map(|limits| limits.modules))
            .map_err(|error| error.to_string())?;
        crate::muna::check_api(settings).map_err(|error| read.config.muna_closed(error).to_string())?;
    }
    if let Some(moves) = &read.config.commands.movement {
        move_command::check_declarations(moves, &content.generation)
            .map_err(|error| refused_moves(&read.config, &error))?;
    }
    if restart.keeps_everything {
        return Ok(Reading::Kept(restart));
    }
    let rates = kill_rates(&content.generation)?;
    let effective = effective(&startup.snapshot.config, &read.config);
    let scripts = Scripts::of(&effective.world.generation);
    let mut generation = startup.generation.clone();
    generation.classes = classes(startup, &effective, &scripts, content.muna)?;
    effective
        .apply_stat_points(&mut generation, &scripts)
        .map_err(|error| error.to_string())?;
    let (moves, vault_fees) = GameServices::prepare_reloadable(&effective, &scripts, &generation)?;
    let experience = GameServices::prepare_experience(&effective, &scripts, &generation)
        .map_err(|error| format!("monster experience: {error}"))?;
    // Taken before the alias check, which is not part of what gets published.
    let sources = scripts.reads();
    check_declared_aliases(&effective, &read.config, &scripts, &generation)?;
    let candidate = GameRevision {
        number: 0,
        rates,
        sources,
        classes: Classes::from(&generation.classes[..]),
        moves,
        vault_fees,
        experience,
        progression: generation.game_rules().progression.clone(),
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
    // Budgets added for the first time wait for a restart; removing the module applies now.
    let points = started.stat_points_module.clone().zip(read.stat_points_module.as_ref());
    effective.stat_points_module = points.map(|(mut running, new)| {
        running.path.clone_from(&new.path);
        running
    });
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
    settings.limits = limits;
    effective
        .module_kits(scripts, base, &settings)
        .map_err(|error| error.to_string())
}

// A list that waits for a restart must still be one the next start accepts, even an omitted one.
fn check_declared_aliases(
    effective: &Config,
    read: &Config,
    scripts: &Scripts,
    generation: &Generation,
) -> Result<(), String> {
    let (Some(running), Some(new)) = (&effective.commands.movement, &read.commands.movement) else {
        return Ok(());
    };
    if new.aliases == running.aliases || !(running.travel.enabled || running.staff.enabled) {
        return Ok(());
    }
    let declaring = MoveConfig {
        aliases: new.aliases.clone(),
        ..running.clone()
    };
    move_command::check_names(&declaring, scripts, generation).map_err(|error| refused_moves(read, &error))
}

fn refused_moves(read: &Config, problem: &str) -> String {
    format!("/move: {}{problem}", read.move_origin(problem))
}
