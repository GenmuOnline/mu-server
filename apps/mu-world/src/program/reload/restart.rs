//! What a new reading asks a restart for, compared with what the world started from.

use std::path::{Path, PathBuf};

use crate::config::{Config, WorldConfig};
use crate::preparation::Snapshot;

pub(super) struct Restart {
    /// Each setting once, in the order the operator reads them.
    pub(super) names: Vec<&'static str>,
    /// Nothing of the reading can be applied to the running world.
    pub(super) keeps_everything: bool,
}

impl Restart {
    pub(super) fn line(&self) -> Option<String> {
        (!self.names.is_empty()).then(|| self.names.join(", "))
    }
}

pub(super) fn compare(start: &Snapshot, read: &Snapshot) -> Restart {
    let selection = selection_changes(&start.config, &read.config);
    let sections = section_changes(start, read);
    let generation = files_changed(start, read).then_some("generation");
    let keeps_everything = !selection.is_empty() || changes_modality(start, read);
    Restart {
        names: selection.into_iter().chain(sections).chain(generation).collect(),
        keeps_everything,
    }
}

fn selection_changes(start: &Config, read: &Config) -> Vec<&'static str> {
    let (start, read) = (&start.world, &read.world);
    [
        ("world.game_profile", start.game_profile != read.game_profile),
        ("world.generation", start.generation != read.generation),
        (
            "world.content_settings",
            start.content_settings != read.content_settings,
        ),
    ]
    .into_iter()
    .filter_map(|(name, changed)| changed.then_some(name))
    .collect()
}

fn section_changes(start: &Snapshot, read: &Snapshot) -> Vec<&'static str> {
    let (before, after) = (&start.config, &read.config);
    let mut world = after.world.clone();
    world.game_profile.clone_from(&before.world.game_profile);
    world.generation.clone_from(&before.world.generation);
    world.content_settings.clone_from(&before.world.content_settings);
    [
        ("world", world != before.world),
        ("client", after.client != before.client),
        ("registry", after.registry != before.registry),
        ("shutdown", after.shutdown != before.shutdown),
        ("supervision", after.supervision != before.supervision),
        ("limits", after.limits != before.limits),
        ("login", after.login != before.login),
        ("presence", after.presence != before.presence),
        ("vaults", vaults_changed(before, after)),
        ("death_zen_module", death_rule_changed(start, read)),
        ("stat_points_module", points_budgets_changed(before, after)),
        ("commands", commands_changed(start, read)),
        ("log", after.log != before.log),
        ("protocol_trace", after.protocol_trace != before.protocol_trace),
        ("console", after.console != before.console),
        ("database", after.database != before.database),
    ]
    .into_iter()
    .filter_map(|(name, changed)| changed.then_some(name))
    .collect()
}

// The fee module's path is one of the things that change while the world runs.
fn vaults_changed(before: &Config, after: &Config) -> bool {
    let mut vaults = after.vaults.clone();
    if let (Some(read), Some(start)) = (&mut vaults.fee_module, &before.vaults.fee_module) {
        read.path.clone_from(&start.path);
    }
    vaults != before.vaults
}

fn death_rule_changed(start: &Snapshot, read: &Snapshot) -> bool {
    start.config.death_zen_module != read.config.death_zen_module || start.death_script != read.death_script
}

// The path is reloadable and a removed module leaves the configured table.
fn points_budgets_changed(before: &Config, after: &Config) -> bool {
    let Some(read) = &after.stat_points_module else {
        return false;
    };
    let mut read = read.clone();
    if let Some(start) = &before.stat_points_module {
        read.path.clone_from(&start.path);
    }
    before.stat_points_module.as_ref() != Some(&read)
}

fn commands_changed(start: &Snapshot, read: &Snapshot) -> bool {
    let mut commands = read.config.commands.clone();
    if let (Some(read), Some(start)) = (&mut commands.movement, &start.config.commands.movement) {
        read.module.clone_from(&start.module);
    }
    commands != start.config.commands || start.roles != read.roles
}

/// What would need new limits, permissions or a new way of charging for operations in flight.
fn changes_modality(start: &Snapshot, read: &Snapshot) -> bool {
    let moves = |config: &Config| {
        let movement = config.commands.movement.as_ref();
        movement.map(|moves| (moves.travel.enabled, moves.staff.enabled))
    };
    let fee = |config: &Config| {
        (
            config.vaults.fee_module.is_some(),
            config.vaults.withdrawal_fee_zen.is_some(),
        )
    };
    let first_points = start.config.stat_points_module.is_none() && read.config.stat_points_module.is_some();
    start.has_muna != read.has_muna
        || first_points
        || moves(&start.config) != moves(&read.config)
        || fee(&start.config) != fee(&read.config)
}

// Files that the selection itself replaced say nothing more than the selection.
fn files_changed(start: &Snapshot, read: &Snapshot) -> bool {
    let replaced = replaced_files(&start.config, &read.config);
    let compared = |path: &Path| !replaced.iter().any(|gone| path.starts_with(gone));
    let differs = |path: &PathBuf| compared(path) && start.files.get(path) != read.files.get(path);
    start.files.keys().chain(read.files.keys()).any(differs)
}

fn replaced_files(start: &Config, read: &Config) -> Vec<PathBuf> {
    let (start, read) = (&start.world, &read.world);
    let mut replaced = Vec::new();
    let profile = |world: &WorldConfig| {
        world
            .generation
            .join("profiles")
            .join(format!("{}.toml", world.game_profile))
    };
    if start.generation != read.generation {
        replaced.extend([start.generation.clone(), read.generation.clone()]);
    }
    if start.game_profile != read.game_profile {
        replaced.extend([profile(start), profile(read)]);
    }
    if start.content_settings != read.content_settings {
        replaced.extend(
            [&start.content_settings, &read.content_settings]
                .into_iter()
                .flatten()
                .cloned(),
        );
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::example::EXAMPLE;

    #[test]
    fn adding_or_removing_disabled_movement_changes_modality() {
        let mut declared: Config = toml::from_str(EXAMPLE).expect("the example configuration");
        let movement = declared.commands.movement.as_mut().expect("a movement section");
        movement.travel.enabled = false;
        movement.staff.enabled = false;
        let mut absent = declared.clone();
        absent.commands.movement = None;

        let declared = Snapshot::of(declared, Default::default(), false, None).expect("disabled movement");
        let absent = Snapshot::of(absent, Default::default(), false, None).expect("no movement section");
        assert!(changes_modality(&absent, &declared));
        assert!(changes_modality(&declared, &absent));
    }
}
