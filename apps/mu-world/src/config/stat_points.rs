use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use serde::Deserialize;

/// The optional MUna rule for the points of each level reached, evaluated at startup and on reload.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StatPointsModuleConfig {
    pub(crate) path: PathBuf,
    pub(crate) source_bytes: NonZeroUsize,
    pub(crate) memory_bytes: NonZeroUsize,
    pub(crate) execution_milliseconds: NonZeroU64,
    /// The whole preparation, from the reading to the last level of the last class.
    pub(crate) preparation_milliseconds: NonZeroU64,
    pub(crate) max_points: u16,
}
