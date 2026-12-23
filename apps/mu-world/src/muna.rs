//! The starter kits a world's MUna modules prepare before it is announced.

use std::path::Path;
use std::time::{Duration, Instant};

use content::{ClassData, Generation, MunaLimits, MunaModule, MunaSettings};
use muna::Module;

use self::additions::{Loaded, Preparation};
use crate::luau_module::Scripts;

mod additions;
mod bindings;
#[cfg(test)]
mod tests;
mod types;

pub(crate) use types::declarations;

/// The classes every new character is created from; `base` is left as it was.
pub(crate) fn prepare(folder: &Path, base: &Generation, settings: &MunaSettings) -> Result<Vec<ClassData>, String> {
    if settings.api != muna::API {
        return Err(format!(
            "{}: muna.api is {}, but this server runs MUna API {}",
            declared(settings, settings.api_line),
            settings.api,
            muna::API
        ));
    }
    if settings.modules.is_empty() {
        return Ok(base.classes.clone());
    }
    let limits = settings.limits;
    let deadline = Instant::now()
        .checked_add(Duration::from_millis(limits.timeout_ms.get()))
        .ok_or_else(|| "muna.limits.timeout_ms exceeds the supported deadline range".to_owned())?;
    let modules = load(&Scripts::of(folder), settings, deadline)?;
    let additions = Preparation { settings, deadline }.collect(&modules, base)?;
    let classes = base.starter_classes(&additions).map_err(|error| error.to_string())?;
    if Instant::now() >= deadline {
        let limit = limits.timeout_ms;
        return Err(format!("time limit exceeded (muna.limits.timeout_ms = {limit})"));
    }
    Ok(classes)
}

/// Reads and compiles the whole list before any module runs.
fn load<'a>(scripts: &Scripts, settings: &'a MunaSettings, deadline: Instant) -> Result<Vec<Loaded<'a>>, String> {
    let mut used = 0_usize;
    settings
        .modules
        .iter()
        .map(|selected| {
            load_one(scripts, settings, selected, &mut used, deadline).map_err(|error| {
                let at = declared(settings, selected.line);
                format!("{at}: module {:?}: {error}", selected.name)
            })
        })
        .collect()
}

fn load_one<'a>(
    scripts: &Scripts,
    settings: &MunaSettings,
    selected: &'a MunaModule,
    used: &mut usize,
    deadline: Instant,
) -> Result<Loaded<'a>, String> {
    let total = settings.limits.source_bytes;
    let file = scripts.module(&selected.name);
    let budget = |error: &str| format!("{error} (muna.limits.source_bytes = {total} for all modules)");
    let source = scripts.read(&file, total).map_err(|error| {
        if error.contains("-byte budget") {
            budget(&error)
        } else {
            error
        }
    })?;
    *used = used.saturating_add(source.len());
    if *used > total.get() {
        return Err(budget("the modules together are too large"));
    }
    let name = content::diagnostic_path(&file);
    let module = Module::compile(&name, &source, deadline)
        .map_err(|error| format!("{error}{}", exhausted_limit(&error.message, settings.limits)))?;
    Ok(Loaded {
        name: &selected.name,
        declared_at: selected.line,
        file,
        module,
    })
}

fn declared(settings: &MunaSettings, line: usize) -> String {
    format!("{}:{line}", content::diagnostic_path(&settings.file))
}

/// Names the setting behind a budget failure, so the operator knows what to raise.
fn exhausted_limit(problem: &str, limits: MunaLimits) -> String {
    let (name, value) = if problem.contains("time limit exceeded") {
        ("timeout_ms", limits.timeout_ms.to_string())
    } else if problem.contains("not enough memory") || problem.contains("memory budget") {
        ("memory_bytes", limits.memory_bytes.to_string())
    } else if problem.contains("starter copy limit exceeded") {
        ("additions_per_class", limits.additions_per_class.to_string())
    } else {
        return String::new();
    };
    format!(" (muna.limits.{name} = {value})")
}
