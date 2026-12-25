//! Reading a world's Luau rule and giving each run its budget.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::rc::Rc;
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
        _ => None,
    });
    let found = found.or_else(|| refused_source(problem, memory_bytes).then_some(false));
    match found {
        Some(true) => format!(" ({table}.execution_milliseconds = {})", duration.as_millis()),
        Some(false) => format!(" ({table}.memory_bytes = {memory_bytes})"),
        None => String::new(),
    }
}

// The refusal of this crate, alone or after a path; a script's error never starts with a bare path.
fn refused_source(problem: &str, memory_bytes: NonZeroUsize) -> bool {
    let refusal = SourceError::TooLarge(memory_bytes.get()).to_string();
    let bare_path = |path: &str| path.contains(std::path::is_separator) && !path.contains(": ");
    problem
        .strip_suffix(&refusal)
        .is_some_and(|before| before.is_empty() || before.strip_suffix(": ").is_some_and(bare_path))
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

/// A module file that passed the boundary and may still be unread.
#[derive(Clone, Debug)]
pub(crate) struct Opened {
    source: Rc<Source>,
    /// Where the open file really is.
    pub(crate) file: PathBuf,
    /// The same for every name of one file.
    pub(crate) identity: FileId,
}

/// One file, held open so that its number cannot pass to another while its bytes are shared.
#[derive(Debug)]
struct Source {
    handle: File,
    text: OnceCell<String>,
}

impl Opened {
    /// Each caller keeps its own budget, whether or not the bytes were already taken.
    pub(crate) fn read(&self, maximum: usize) -> Result<String, SourceError> {
        if let Some(text) = self.source.text.get() {
            if text.len() > maximum {
                return Err(SourceError::TooLarge(maximum));
            }
            return Ok(text.clone());
        }
        // A refused attempt leaves the cursor past the start.
        (&self.source.handle).rewind()?;
        let text = read_bounded(&self.source.handle, maximum)?;
        Ok(self.source.text.get_or_init(|| text).clone())
    }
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

/// One preparation's view of the only folder a world's modules may come from.
pub(crate) struct Scripts {
    generation: PathBuf,
    /// The files already taken, by each path that reached them.
    seen: RefCell<BTreeMap<PathBuf, Opened>>,
    reads: RefCell<Vec<(PathBuf, String)>>,
}

impl Scripts {
    pub(crate) fn of(generation: &Path) -> Self {
        Self {
            generation: generation.to_owned(),
            seen: RefCell::default(),
            reads: RefCell::default(),
        }
    }

    pub(crate) fn module(&self, name: &str) -> PathBuf {
        self.generation.join("scripts").join(format!("{name}.luau"))
    }

    pub(crate) fn read(&self, path: &Path, maximum: usize) -> Result<String, SourceError> {
        self.read_opened((path, &self.open(path)?), maximum)
    }

    /// Every text taken is kept, so a reload can tell whether a module changed.
    pub(crate) fn read_opened(&self, (path, opened): (&Path, &Opened), maximum: usize) -> Result<String, SourceError> {
        let text = opened.read(maximum)?;
        self.reads.borrow_mut().push((path.to_owned(), text.clone()));
        Ok(text)
    }

    /// Each module's configured path and text, in the order they were read.
    pub(crate) fn reads(&self) -> Vec<(PathBuf, String)> {
        self.reads.borrow().clone()
    }

    /// A path keeps the file it first reached, even if another one takes its name.
    pub(crate) fn open(&self, path: &Path) -> Result<Opened, SourceError> {
        if let Some(seen) = self.seen(path) {
            return Ok(seen);
        }
        let resolved = path.canonicalize()?;
        let opened = match self.seen(&resolved) {
            Some(seen) => seen,
            None => self.open_new(&resolved)?,
        };
        self.seen.borrow_mut().insert(path.to_owned(), opened.clone());
        Ok(opened)
    }

    fn seen(&self, path: &Path) -> Option<Opened> {
        self.seen.borrow().get(path).cloned()
    }

    fn open_new(&self, resolved: &Path) -> Result<Opened, SourceError> {
        // A literal `scripts` under the real generation: a linked folder cannot move the boundary.
        let folder = self.generation.canonicalize()?.join("scripts");
        let outside = || SourceError::Outside(content::diagnostic_path(&self.generation.join("scripts")));
        if !resolved.starts_with(&folder) {
            return Err(outside());
        }
        let handle = open_regular(resolved)?;
        // The name can be swapped after that check, so the opened file is judged again.
        let file = opened_path(&handle, resolved)?;
        if !file.starts_with(&folder) {
            return Err(outside());
        }
        let identity = identity(&handle, &file)?;
        let source = self.shared(&identity).unwrap_or_else(|| {
            Rc::new(Source {
                handle,
                text: OnceCell::new(),
            })
        });
        let opened = Opened { source, file, identity };
        self.seen.borrow_mut().insert(resolved.to_owned(), opened.clone());
        Ok(opened)
    }

    /// Another name of a file already taken shares its bytes.
    fn shared(&self, identity: &FileId) -> Option<Rc<Source>> {
        let seen = self.seen.borrow();
        let same = seen.values().find(|earlier| earlier.identity == *identity);
        same.map(|earlier| Rc::clone(&earlier.source))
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

#[cfg(test)]
#[cfg(target_os = "linux")]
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

    /// A generation folder whose `scripts/` holds `rule.luau` with the text `first`.
    struct Folder(PathBuf);

    impl Folder {
        fn new(label: &str) -> Self {
            let root = std::env::temp_dir().join(format!("mu-world-once-{}-{label}", std::process::id()));
            std::fs::create_dir_all(root.join("scripts")).expect("create the folder");
            let folder = Self(root);
            folder.write("rule.luau", "first");
            folder
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join("scripts").join(name)
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.path(name), text).expect("write");
        }

        /// Puts another file under the name, as an editor or a deploy does.
        fn replace(&self, name: &str, text: &str) {
            self.write("incoming", text);
            std::fs::rename(self.path("incoming"), self.path(name)).expect("rename");
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_replaced_file_is_read_again_only_by_the_next_preparation() {
        let folder = Folder::new("replaced");
        let scripts = Scripts::of(&folder.0);
        let rule = folder.path("rule.luau");
        assert_eq!(scripts.read(&rule, 64).expect("first reading"), "first");
        folder.replace("rule.luau", "second");

        assert_eq!(scripts.read(&rule, 64).expect("same preparation"), "first");
        let next = Scripts::of(&folder.0).read(&rule, 64);
        assert_eq!(next.expect("next preparation"), "second");
    }

    #[test]
    fn every_name_of_a_file_gives_the_bytes_already_taken() {
        let folder = Folder::new("names");
        let rule = folder.path("rule.luau");
        std::os::unix::fs::symlink(&rule, folder.path("linked.luau")).expect("link");
        std::fs::hard_link(&rule, folder.path("hard.luau")).expect("hard link");
        let scripts = Scripts::of(&folder.0);
        let first = scripts.open(&folder.path("linked.luau")).expect("first name");
        assert_eq!(first.read(64).expect("first reading"), "first");
        // Written in place, so only a second reading could show it.
        folder.write("rule.luau", "edited");

        for name in ["rule.luau", "../scripts/rule.luau", "hard.luau"] {
            let opened = scripts.open(&folder.path(name)).expect(name);
            assert_eq!(opened.identity, first.identity, "{name}");
            assert_eq!(opened.read(64).expect(name), "first", "{name}");
        }
    }

    #[test]
    fn a_link_pointed_elsewhere_keeps_its_first_file() {
        let folder = Folder::new("retargeted");
        folder.write("other.luau", "other");
        let link = folder.path("linked.luau");
        std::os::unix::fs::symlink(folder.path("rule.luau"), &link).expect("link");
        let scripts = Scripts::of(&folder.0);
        assert_eq!(scripts.read(&link, 64).expect("first reading"), "first");
        std::fs::remove_file(&link).expect("unlink");
        std::os::unix::fs::symlink(folder.path("other.luau"), &link).expect("relink");

        assert_eq!(scripts.read(&link, 64).expect("same preparation"), "first");
    }

    #[test]
    fn each_reader_keeps_its_own_source_budget() {
        let folder = Folder::new("budgets");
        let rule = folder.path("rule.luau");
        let scripts = Scripts::of(&folder.0);
        let refused = scripts.read(&rule, 4);
        assert!(matches!(refused, Err(SourceError::TooLarge(4))), "{refused:?}");
        folder.replace("rule.luau", "second");

        assert_eq!(scripts.read(&rule, 5).expect("a wider budget"), "first");
        let refused = scripts.read(&rule, 4);
        assert!(matches!(refused, Err(SourceError::TooLarge(4))), "{refused:?}");
    }
}
