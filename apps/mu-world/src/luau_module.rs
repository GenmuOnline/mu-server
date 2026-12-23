//! Reading a world's Luau rule and giving each run its budget.

use std::fs::File;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use muna::Limits;

#[cfg(test)]
pub(crate) mod captured_warnings;

pub(crate) fn limits(memory_bytes: NonZeroUsize, duration: Duration) -> Option<Limits> {
    let deadline = Instant::now().checked_add(duration)?;
    Some(Limits { memory_bytes, deadline })
}

/// The only folder a world's modules may come from.
pub(crate) struct Scripts(PathBuf);

impl Scripts {
    pub(crate) fn of(generation: &Path) -> Self {
        Self(generation.join("scripts"))
    }

    pub(crate) fn module(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}.luau"))
    }

    /// Resolves links and `..` first, so what is read is what was checked.
    pub(crate) fn read(&self, path: &Path, maximum: NonZeroUsize) -> Result<String, String> {
        let file = path.canonicalize().map_err(|error| error.to_string())?;
        let folder = self.0.canonicalize().map_err(|error| {
            let folder = content::diagnostic_path(&self.0);
            format!("Luau modules must be inside {folder}: {error}")
        })?;
        if !file.starts_with(&folder) {
            let folder = content::diagnostic_path(&self.0);
            return Err(format!("Luau modules must be inside {folder}"));
        }
        read_source(&file, maximum)
    }
}

/// Reads at most one byte past the budget, so a huge file cannot fill memory.
pub(crate) fn read_source(path: &Path, maximum: NonZeroUsize) -> Result<String, String> {
    if !path.metadata().map_err(|error| error.to_string())?.is_file() {
        return Err("expected a regular Luau file".to_owned());
    }
    let mut bytes = Vec::new();
    let limit = u64::try_from(maximum.get()).unwrap_or(u64::MAX).saturating_add(1);
    File::open(path)
        .and_then(|file| file.take(limit).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if bytes.len() > maximum.get() {
        return Err(format!("Luau source exceeds the {}-byte budget", maximum.get()));
    }
    String::from_utf8(bytes).map_err(|error| error.to_string())
}
