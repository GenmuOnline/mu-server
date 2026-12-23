//! Reading a world's Luau rule and giving each run its budget.

use std::fs::File;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::{Duration, Instant};

use muna::Limits;

#[cfg(test)]
pub(crate) mod captured_warnings;

pub(crate) fn limits(memory_bytes: NonZeroUsize, duration: Duration) -> Option<Limits> {
    let deadline = Instant::now().checked_add(duration)?;
    Some(Limits { memory_bytes, deadline })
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
