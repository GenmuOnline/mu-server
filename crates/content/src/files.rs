//! What one load read, so that a later load can tell which files changed.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::{ContentError, Source, reloadable};

/// The bytes of each file by its path, without the declarations that can change while the world runs.
pub type FileDigests = BTreeMap<PathBuf, Vec<u8>>;

#[derive(Default)]
pub(crate) struct Reader(FileDigests);

impl Reader {
    pub(crate) fn open(&mut self, path: PathBuf) -> Result<Source, ContentError> {
        let source = Source::open(path)?;
        self.record(&source);
        Ok(source)
    }

    pub(crate) fn record(&mut self, source: &Source) {
        self.0.insert(source.path.clone(), source.text.clone().into_bytes());
    }

    /// For the files that declare reward rates or the module list next to everything else.
    pub(crate) fn record_without_reloadable(&mut self, source: &Source) {
        let fixed = reloadable::excise(source);
        self.0.insert(source.path.clone(), fixed.into_bytes());
    }

    pub(crate) fn digests(self) -> FileDigests {
        self.0
    }
}
