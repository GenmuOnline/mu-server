use std::num::{NonZeroU16, NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use serde::Deserialize;

/// The optional MUna rule for the Zen lost on a death by a monster.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeathZenModuleConfig {
    pub(crate) path: PathBuf,
    pub(crate) memory_bytes: NonZeroUsize,
    pub(crate) execution_milliseconds: NonZeroU64,
    pub(crate) concurrent_evaluations: NonZeroU16,
    /// Deaths that may wait for a free evaluation, each within its own deadline.
    pub(crate) waiting_evaluations: u16,
}
