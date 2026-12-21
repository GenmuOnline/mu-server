use std::num::{NonZeroU16, NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::profile::{VAULT_FEE_NOTICE, VAULT_LOCKED_NOTICE};

/// Per-world settings for account vaults.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VaultConfig {
    pub extra_count: u16,
    pub withdrawal_fee_zen: Option<u32>,
    pub(crate) fee_module: Option<VaultFeeModuleConfig>,
    pub fee_notice: String,
    pub locked_notice: String,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            extra_count: 3,
            withdrawal_fee_zen: None,
            fee_module: None,
            fee_notice: VAULT_FEE_NOTICE.to_owned(),
            locked_notice: VAULT_LOCKED_NOTICE.to_owned(),
        }
    }
}

impl VaultConfig {
    pub(super) fn resolve_paths(&mut self, directory: &Path) {
        if let Some(settings) = &mut self.fee_module {
            settings.path = directory.join(&settings.path);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VaultFeeModuleConfig {
    pub(crate) path: PathBuf,
    pub(crate) memory_bytes: NonZeroUsize,
    pub(crate) execution_milliseconds: NonZeroU64,
    pub(crate) concurrent_evaluations: NonZeroU16,
}
