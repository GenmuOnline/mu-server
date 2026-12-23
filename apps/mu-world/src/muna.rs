//! The starter kits a world's MUna modules prepare before it is announced.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use content::{ClassData, Generation, MunaModule, MunaSettings};
use muna::Module;

use self::additions::{Loaded, Preparation};
use crate::luau_module::{Scripts, Source, SourceError};

mod additions;
mod bindings;
mod error;
#[cfg(test)]
mod tests;
mod types;

pub use error::{Exhausted, ModuleProblem, MunaError};
pub(crate) use types::declarations;

/// Prepared classes, still to be handed over within the preparation's deadline.
#[derive(Debug)]
pub(crate) struct Prepared {
    classes: Vec<ClassData>,
    deadline: Option<Deadline>,
}

#[derive(Debug)]
struct Deadline {
    at: Instant,
    settings: String,
    limit: std::num::NonZeroU64,
}

impl Prepared {
    pub(crate) fn classes(&self) -> &[ClassData] {
        &self.classes
    }

    /// The classes, only if the host's own checks also ended in time.
    pub(crate) fn in_time(self) -> Result<Vec<ClassData>, MunaError> {
        match self.deadline {
            Some(deadline) if Instant::now() >= deadline.at => Err(MunaError::TimedOut {
                at: deadline.settings,
                limit: deadline.limit,
            }),
            _ => Ok(self.classes),
        }
    }
}

pub(crate) fn check_api(settings: &MunaSettings) -> Result<(), MunaError> {
    if settings.api == muna::API {
        return Ok(());
    }
    Err(MunaError::Api {
        at: declared(settings, settings.api_line),
        found: settings.api,
        expected: muna::API,
    })
}

/// The classes every new character is created from; `base` is left as it was.
pub(crate) fn prepare(folder: &Path, base: &Generation, settings: &MunaSettings) -> Result<Prepared, MunaError> {
    check_api(settings)?;
    if settings.modules.is_empty() {
        let classes = base.classes.clone();
        return Ok(Prepared {
            classes,
            deadline: None,
        });
    }
    let file = content::diagnostic_path(&settings.file);
    let limit = settings.limits.timeout_ms;
    let at = Instant::now()
        .checked_add(Duration::from_millis(limit.get()))
        .ok_or_else(|| MunaError::DeadlineRange { at: file.clone() })?;
    let modules = load(&Scripts::of(folder), settings, at)?;
    let additions = Preparation { settings, deadline: at }.collect(&modules, base)?;
    let deadline = Deadline {
        at,
        settings: file,
        limit,
    };
    Ok(Prepared {
        classes: base.starter_classes(&additions)?,
        deadline: Some(deadline),
    })
}

/// Reads and compiles the whole list before any module runs.
fn load<'a>(scripts: &Scripts, settings: &'a MunaSettings, deadline: Instant) -> Result<Vec<Loaded<'a>>, MunaError> {
    let mut remaining = settings.limits.source_bytes.get();
    let mut loaded: Vec<Loaded<'a>> = Vec::new();
    for selected in &settings.modules {
        let failed = |problem| MunaError::Module {
            at: declared(settings, selected.line),
            name: selected.name.clone(),
            problem: Box::new(problem),
        };
        let source = read(scripts, settings, selected, remaining).map_err(failed)?;
        check_new(settings, &loaded, &source.file).map_err(failed)?;
        remaining = remaining.saturating_sub(source.text.len());
        let file = scripts.module(&selected.name);
        let module = compile(&file, &source.text, settings, deadline).map_err(failed)?;
        loaded.push(Loaded {
            name: &selected.name,
            declared_at: selected.line,
            source: source.file,
            file,
            module,
        });
    }
    Ok(loaded)
}

/// Takes no more than what the earlier modules left of the shared budget.
fn read(
    scripts: &Scripts,
    settings: &MunaSettings,
    selected: &MunaModule,
    remaining: usize,
) -> Result<Source, ModuleProblem> {
    let file = scripts.module(&selected.name);
    let path = content::diagnostic_path(&file);
    scripts.read(&file, remaining).map_err(|source| match source {
        SourceError::TooLarge(_) => ModuleProblem::OverBudget {
            path,
            total: settings.limits.source_bytes,
        },
        source => ModuleProblem::Source { path, source },
    })
}

// Two names for one file would hand out its items twice.
fn check_new(settings: &MunaSettings, loaded: &[Loaded<'_>], source: &PathBuf) -> Result<(), ModuleProblem> {
    let same = loaded.iter().find(|earlier| &earlier.source == source);
    same.map_or(Ok(()), |earlier| {
        Err(ModuleProblem::SameFile {
            other: earlier.name.to_owned(),
            other_at: declared(settings, earlier.declared_at),
            path: content::diagnostic_path(source),
        })
    })
}

fn compile(file: &Path, text: &str, settings: &MunaSettings, deadline: Instant) -> Result<Module, ModuleProblem> {
    let name = content::diagnostic_path(file);
    Module::compile(&name, text, deadline).map_err(|source| ModuleProblem::Compile {
        limit: Exhausted::of(&source, settings.limits),
        source,
    })
}

fn declared(settings: &MunaSettings, line: usize) -> String {
    format!("{}:{line}", content::diagnostic_path(&settings.file))
}
