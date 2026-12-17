use std::num::NonZeroU64;
use std::time::Duration;

use serde::Deserialize;

use super::login::nonzero_seconds;
use crate::presence::PresenceLimits;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PresenceConfig {
    pub ping_wait_seconds: NonZeroU64,
    pub world_stale_seconds: NonZeroU64,
    pub reconnect_seconds: NonZeroU64,
    pub safe_zone_seconds: NonZeroU64,
    pub duplicate_notice: String,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            ping_wait_seconds: nonzero_seconds(3),
            world_stale_seconds: nonzero_seconds(120),
            reconnect_seconds: nonzero_seconds(60),
            safe_zone_seconds: nonzero_seconds(10),
            duplicate_notice: "Another login to this account was refused".to_owned(),
        }
    }
}

impl From<&PresenceConfig> for PresenceLimits {
    fn from(config: &PresenceConfig) -> Self {
        Self {
            ping_wait: Duration::from_secs(config.ping_wait_seconds.get()),
            world_stale_after: Duration::from_secs(config.world_stale_seconds.get()),
            reconnect_grace: Duration::from_secs(config.reconnect_seconds.get()),
            safe_zone_grace: Duration::from_secs(config.safe_zone_seconds.get()),
        }
    }
}
