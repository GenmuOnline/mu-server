use serde::Deserialize;

/// Per-account extra vault positions; position zero is always present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VaultConfig {
    pub extra_count: u16,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self { extra_count: 3 }
    }
}
