//! What the modules ask for, as additions the starter kit rules understand.

use std::path::{Path, PathBuf};
use std::time::Instant;

use content::{Generation, MunaLimits, MunaSettings, StarterAddition};
use game::ClassKey;
use game::items::{ItemKey, OptionKind};
use muna::{Catalog, ItemDefinition, Module, StarterGrant};

use crate::luau_module::FileId;

use super::{Exhausted, ModuleProblem, MunaError, bindings};

/// One selected module, compiled, with the source file its requests point back to.
pub(super) struct Loaded<'a> {
    pub(super) name: &'a str,
    pub(super) declared_at: usize,
    /// The same for every name of the file that was read.
    pub(super) identity: FileId,
    /// The path the settings name, as diagnostics show it.
    pub(super) file: PathBuf,
    pub(super) module: Module,
}

pub(super) struct Preparation<'a> {
    pub(super) settings: &'a MunaSettings,
    pub(super) deadline: Instant,
}

impl Preparation<'_> {
    /// Every class runs the modules in the declared order.
    pub(super) fn collect(&self, modules: &[Loaded<'_>], base: &Generation) -> Result<Vec<StarterAddition>, MunaError> {
        let views = bindings::items(base.items());
        let items: Vec<&dyn ItemDefinition> = views.iter().map(|item| -> &dyn ItemDefinition { item }).collect();
        let classes: Vec<&str> = base.classes.iter().map(|class| class.key.0.as_str()).collect();
        let mut additions = Vec::new();
        for class in &base.classes {
            let mut remaining = self.settings.limits.additions_per_class.get();
            for loaded in modules {
                let catalog = Catalog {
                    classes: &classes,
                    items: &items,
                };
                let grants = self.ask(loaded, catalog, &class.key, remaining)?;
                let copies: usize = grants.iter().map(|grant| usize::from(grant.count.get())).sum();
                remaining = remaining.saturating_sub(copies);
                let asked = grants
                    .into_iter()
                    .map(|grant| addition(&class.key, &loaded.file, grant));
                additions.extend(asked.collect::<Result<Vec<_>, _>>()?);
            }
        }
        Ok(additions)
    }

    fn ask(
        &self,
        loaded: &Loaded<'_>,
        catalog: Catalog<'_>,
        class: &ClassKey,
        remaining: usize,
    ) -> Result<Vec<StarterGrant>, MunaError> {
        let limits: MunaLimits = self.settings.limits;
        loaded
            .module
            .prepare_kit(catalog, &class.0, remaining, limits.memory_bytes, self.deadline)
            .map_err(|source| MunaError::Module {
                at: super::declared(self.settings, loaded.declared_at),
                name: loaded.name.to_owned(),
                problem: Box::new(ModuleProblem::Run {
                    class: class.0.clone(),
                    limit: Exhausted::of(&source, limits),
                    source,
                }),
            })
    }
}

fn addition(class: &ClassKey, file: &Path, grant: StarterGrant) -> Result<StarterAddition, MunaError> {
    let options = grant
        .options
        .into_iter()
        .map(|(key, grade)| {
            let kind = OptionKind::from_key(&key).ok_or_else(|| MunaError::UnknownOption {
                file: content::diagnostic_path(file),
                line: grant.line,
                key,
            })?;
            Ok((kind, grade))
        })
        .collect::<Result<_, MunaError>>()?;
    Ok(StarterAddition {
        class: class.clone(),
        item: ItemKey(grant.item),
        slot: grant.slot,
        count: grant.count,
        level: grant.level,
        durability: grant.durability,
        options,
        file: file.to_owned(),
        line: grant.line,
    })
}
