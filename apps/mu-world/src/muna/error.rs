//! Why a world's kits could not be prepared, with where the operator wrote each choice.

use std::fmt;
use std::num::{NonZeroU64, NonZeroUsize};

use content::MunaLimits;

use crate::luau_module::SourceError;

#[derive(Debug, thiserror::Error)]
pub enum MunaError {
    #[error("{at}: muna.api is {found}, but this server runs MUna API {expected}")]
    Api { at: String, found: u8, expected: u8 },
    #[error("{at}: muna.limits.timeout_ms exceeds the supported deadline range")]
    DeadlineRange { at: String },
    #[error("{at}: time limit exceeded (muna.limits.timeout_ms = {limit})")]
    TimedOut { at: String, limit: NonZeroU64 },
    #[error("{at}: muna.modules: module {name:?}{problem}")]
    Module {
        at: String,
        name: String,
        problem: Box<ModuleProblem>,
    },
    #[error("{file}:{line}: unknown item option {key:?}")]
    UnknownOption { file: String, line: usize, key: String },
    #[error(transparent)]
    Kits(#[from] content::ContentError),
}

#[derive(Debug, thiserror::Error)]
pub enum ModuleProblem {
    #[error(": {path}: {source}")]
    Source { path: String, source: SourceError },
    #[error(": {path}: the module sources exceed muna.limits.source_bytes = {total} for all modules")]
    OverBudget { path: String, total: NonZeroUsize },
    #[error(" is the same file as module {other:?}, declared at {other_at}: {path}")]
    SameFile {
        other: String,
        other_at: String,
        path: String,
    },
    #[error("{limit}: {source}")]
    Compile { limit: Exhausted, source: muna::Error },
    #[error(", class {class}{limit}: {source}")]
    Run {
        class: String,
        limit: Exhausted,
        source: muna::Error,
    },
}

/// The setting behind a budget failure, named so the operator knows what to raise.
#[derive(Debug, Clone, Copy)]
pub struct Exhausted(Option<(&'static str, u64)>);

impl Exhausted {
    /// MUna reports text only; these lines carry no script position, unlike a module's own `error`.
    pub(super) fn of(error: &muna::Error, limits: MunaLimits) -> Self {
        let number = |value: NonZeroUsize| u64::try_from(value.get()).unwrap_or(u64::MAX);
        let found = error.message.lines().find_map(|line| match line {
            "time limit exceeded" | "runtime error: time limit exceeded" => {
                Some(("timeout_ms", limits.timeout_ms.get()))
            }
            "memory error: not enough memory" | "runtime error: memory budget is too small for a Luau state" => {
                Some(("memory_bytes", number(limits.memory_bytes)))
            }
            "runtime error: starter copy limit exceeded" => {
                Some(("additions_per_class", number(limits.additions_per_class)))
            }
            _ => None,
        });
        Self(found)
    }
}

impl fmt::Display for Exhausted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.map_or(Ok(()), |(name, value)| {
            write!(formatter, " (muna.limits.{name} = {value})")
        })
    }
}
