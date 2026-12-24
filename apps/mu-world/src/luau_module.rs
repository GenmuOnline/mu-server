//! Reading a world's Luau rule and giving each run its budget.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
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

/// Names the setting behind a budget failure, so the operator knows what to raise.
pub(crate) fn exhausted_budget(problem: &str, table: &str, memory_bytes: NonZeroUsize, duration: Duration) -> String {
    // A script's own `error` puts its position before the text, so only whole causes count.
    let mut causes = problem
        .lines()
        .map(|line| line.rsplit_once("): ").map_or(line, |(_, cause)| cause));
    let found = causes.find_map(|cause| match cause {
        "time limit exceeded" | "execution time limit exceeded" | "runtime error: time limit exceeded" => Some(true),
        "memory error: not enough memory"
        | "runtime error: memory budget is too small for a Luau state"
        | "memory budget exceeded" => Some(false),
        _ => cause.ends_with("-byte budget").then_some(false),
    });
    match found {
        Some(true) => format!(" ({table}.execution_milliseconds = {})", duration.as_millis()),
        Some(false) => format!(" ({table}.memory_bytes = {memory_bytes})"),
        None => String::new(),
    }
}

/// Why a module's source could not be taken.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("Luau modules must be inside {0}")]
    Outside(String),
    #[error("expected a regular Luau file")]
    NotAFile,
    #[error("Luau source exceeds the {0}-byte budget")]
    TooLarge(usize),
    #[error(transparent)]
    Encoding(#[from] std::string::FromUtf8Error),
}

/// A module file that passed the boundary and is still to be read.
#[derive(Debug)]
pub(crate) struct Opened {
    /// The path asked for, before links are resolved.
    pub(crate) configured: PathBuf,
    handle: File,
    /// Where the open file really is.
    pub(crate) file: PathBuf,
    /// The same for every name of one file.
    pub(crate) identity: FileId,
}

#[cfg(unix)]
pub(crate) type FileId = (u64, u64);

#[cfg(unix)]
fn identity(handle: &File, _file: &Path) -> io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;

    let metadata = handle.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

// Without a stable file number in the standard library, hard links pass as two files.
#[cfg(not(unix))]
pub(crate) type FileId = PathBuf;

#[cfg(not(unix))]
fn identity(_handle: &File, file: &Path) -> io::Result<FileId> {
    Ok(file.to_owned())
}

/// The only folder a world's modules may come from.
pub(crate) struct Scripts {
    generation: PathBuf,
    reads: RefCell<Vec<(PathBuf, String)>>,
}

impl Scripts {
    pub(crate) fn of(generation: &Path) -> Self {
        Self {
            generation: generation.to_owned(),
            reads: RefCell::default(),
        }
    }

    pub(crate) fn module(&self, name: &str) -> PathBuf {
        self.generation.join("scripts").join(format!("{name}.luau"))
    }

    pub(crate) fn read(&self, path: &Path, maximum: usize) -> Result<String, SourceError> {
        self.read_opened(&self.open(path)?, maximum)
    }

    /// Every text taken is kept, so a reload can tell whether a module changed.
    pub(crate) fn read_opened(&self, opened: &Opened, maximum: usize) -> Result<String, SourceError> {
        let text = read_bounded(&opened.handle, maximum)?;
        self.reads.borrow_mut().push((opened.configured.clone(), text.clone()));
        Ok(text)
    }

    pub(crate) fn open(&self, path: &Path) -> Result<Opened, SourceError> {
        let resolved = path.canonicalize()?;
        // A literal `scripts` under the real generation: a linked folder cannot move the boundary.
        let folder = self.generation.canonicalize()?.join("scripts");
        let outside = || SourceError::Outside(content::diagnostic_path(&self.generation.join("scripts")));
        if !resolved.starts_with(&folder) {
            return Err(outside());
        }
        let handle = open_regular(&resolved)?;
        // The name can be swapped after that check, so the opened file is judged again.
        let file = opened_path(&handle, &resolved)?;
        if !file.starts_with(&folder) {
            return Err(outside());
        }
        let identity = identity(&handle, &file)?;
        Ok(Opened {
            configured: path.to_owned(),
            handle,
            file,
            identity,
        })
    }

    /// Each module's configured path and text, in the order they were read.
    pub(crate) fn into_reads(self) -> Vec<(PathBuf, String)> {
        self.reads.into_inner()
    }
}

#[cfg(target_os = "linux")]
fn opened_path(file: &File, _resolved: &Path) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;

    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

// The standard library cannot name an open file elsewhere, so the checked name stands.
#[cfg(not(target_os = "linux"))]
fn opened_path(_file: &File, resolved: &Path) -> io::Result<PathBuf> {
    Ok(resolved.to_owned())
}

fn open_regular(path: &Path) -> Result<File, SourceError> {
    // Asked before opening too, because opening a pipe would wait for a writer.
    if !path.metadata()?.is_file() {
        return Err(SourceError::NotAFile);
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(SourceError::NotAFile);
    }
    Ok(file)
}

/// Reads at most one byte past the budget, so a huge file cannot fill memory.
fn read_bounded(file: &File, maximum: usize) -> Result<String, SourceError> {
    let mut bytes = Vec::new();
    let limit = u64::try_from(maximum).unwrap_or(u64::MAX).saturating_add(1);
    file.take(limit).read_to_end(&mut bytes)?;
    if bytes.len() > maximum {
        return Err(SourceError::TooLarge(maximum));
    }
    Ok(String::from_utf8(bytes)?)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_opened_file_is_named_even_if_its_link_changes() {
        let folder = std::env::temp_dir().join(format!("mu-world-opened-{}", std::process::id()));
        std::fs::create_dir(&folder).expect("create the folder");
        let real = folder.canonicalize().expect("the folder");
        std::fs::write(real.join("first"), "").expect("write");
        std::fs::write(real.join("second"), "").expect("write");
        std::os::unix::fs::symlink(real.join("first"), real.join("link")).expect("link");
        let file = File::open(real.join("link")).expect("open");
        std::fs::remove_file(real.join("link")).expect("unlink");
        std::os::unix::fs::symlink(real.join("second"), real.join("link")).expect("swap");
        let opened = opened_path(&file, &real.join("link")).expect("a name");
        std::fs::remove_dir_all(&folder).expect("remove the folder");
        assert_eq!(opened, real.join("first"));
    }
}
