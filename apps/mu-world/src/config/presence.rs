use std::num::{NonZeroU32, NonZeroU64};
use std::time::Duration;

use serde::Deserialize;

use super::login::nonzero_seconds;
use crate::presence::PresenceLimits;

// Login can purge after one day, even if another installation keeps history longer.
pub(super) const MAX_RECEIPT_FLOOR_SECONDS: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PresenceConfig {
    pub ping_wait_seconds: NonZeroU64,
    pub world_stale_seconds: NonZeroU64,
    pub reconnect_seconds: NonZeroU64,
    pub receipt_retention_floor_seconds: NonZeroU64,
    pub receipt_resend_seconds: NonZeroU64,
    pub save_interval_seconds: NonZeroU32,
    pub leave_seconds: NonZeroU64,
    pub leave_notice: String,
    pub safe_zone_seconds: NonZeroU64,
    pub duplicate_notice: String,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            ping_wait_seconds: nonzero_seconds(3),
            world_stale_seconds: nonzero_seconds(120),
            reconnect_seconds: nonzero_seconds(60),
            receipt_retention_floor_seconds: nonzero_seconds(MAX_RECEIPT_FLOOR_SECONDS),
            receipt_resend_seconds: nonzero_seconds(12 * 60 * 60),
            save_interval_seconds: const {
                match NonZeroU32::new(60) {
                    Some(seconds) => seconds,
                    None => panic!("checked when compiling"),
                }
            },
            safe_zone_seconds: nonzero_seconds(10),
            leave_seconds: nonzero_seconds(5),
            leave_notice: "Leaving in {seconds} s".to_owned(),
            duplicate_notice: "Another login to this account was refused".to_owned(),
        }
    }
}

impl From<&super::Config> for PresenceLimits {
    fn from(settings: &super::Config) -> Self {
        let config = &settings.presence;
        Self {
            database_connections: settings.database.connections,
            database_timeout: Duration::from_secs(settings.database.acquire_seconds.get()),
            retry_interval: Duration::from_secs(settings.registry.renew_seconds.get()),
            ping_wait: Duration::from_secs(config.ping_wait_seconds.get()),
            world_stale_after: Duration::from_secs(config.world_stale_seconds.get()),
            reconnect_grace: Duration::from_secs(config.reconnect_seconds.get()),
            receipt_retention_floor: Duration::from_secs(config.receipt_retention_floor_seconds.get()),
            receipt_resend: Duration::from_secs(config.receipt_resend_seconds.get()),
            save_interval: Duration::from_secs(u64::from(config.save_interval_seconds.get())),
            safe_zone_grace: Duration::from_secs(config.safe_zone_seconds.get()),
            ground_lifetime: Duration::from_secs(settings.world.ground_item_lifetime_seconds.get()),
        }
    }
}
