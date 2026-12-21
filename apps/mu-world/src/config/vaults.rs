use serde::Deserialize;

use crate::profile::{VAULT_FEE_NOTICE, VAULT_LOCKED_NOTICE};

/// Per-account extra vault positions; position zero is always present.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VaultConfig {
    pub extra_count: u16,
    pub fee_notice: String,
    pub locked_notice: String,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            extra_count: 3,
            fee_notice: VAULT_FEE_NOTICE.to_owned(),
            locked_notice: VAULT_LOCKED_NOTICE.to_owned(),
        }
    }
}
