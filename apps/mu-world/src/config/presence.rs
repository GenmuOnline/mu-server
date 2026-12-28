use std::num::{NonZeroU32, NonZeroU64};
use std::time::Duration;

use serde::Deserialize;
use toml::Spanned;

use super::login::nonzero_seconds;
use super::{Config, ConfigProblem};
use crate::presence::PresenceLimits;

// Login can purge after one day, even if another installation keeps history longer.
const MAX_RECEIPT_FLOOR_SECONDS: u64 = 24 * 60 * 60;
const DEFAULT_RESEND_BUDGET_SECONDS: u64 = MAX_RECEIPT_FLOOR_SECONDS / 2;
const FLOOR: &str = "presence.receipt_retention_floor_seconds";
const RESEND: &str = "presence.receipt_resend_seconds";
const ACQUIRE: &str = "database.acquire_seconds";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PresenceConfig {
    pub ping_wait_seconds: NonZeroU64,
    pub world_stale_seconds: NonZeroU64,
    pub reconnect_seconds: NonZeroU64,
    pub receipt_retention_floor_seconds: NonZeroU64,
    pub receipt_resend_seconds: Option<NonZeroU64>,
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
            receipt_resend_seconds: None,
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
        let timeout = settings.database.acquire_seconds.get();
        let floor = config.receipt_retention_floor_seconds.get();
        let resend = match config.receipt_resend_seconds {
            Some(seconds) => seconds.get(),
            // The default half-floor budget includes the last write.
            None if floor == MAX_RECEIPT_FLOOR_SECONDS => DEFAULT_RESEND_BUDGET_SECONDS.saturating_sub(timeout),
            None => DEFAULT_RESEND_BUDGET_SECONDS,
        };
        Self {
            staff_role_check: Duration::from_secs(u64::from(settings.world.staff_role_check_seconds.get())),
            database_connections: settings.database.connections,
            database_timeout: Duration::from_secs(timeout),
            retry_interval: Duration::from_secs(settings.registry.renew_seconds.get()),
            ping_wait: Duration::from_secs(config.ping_wait_seconds.get()),
            world_stale_after: Duration::from_secs(config.world_stale_seconds.get()),
            reconnect_grace: Duration::from_secs(config.reconnect_seconds.get()),
            receipt_retention_floor: Duration::from_secs(floor),
            receipt_resend: Duration::from_secs(resend),
            save_interval: Duration::from_secs(u64::from(config.save_interval_seconds.get())),
            safe_zone_grace: Duration::from_secs(config.safe_zone_seconds.get()),
            ground_lifetime: Duration::from_secs(settings.world.ground_item_lifetime_seconds.get()),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ReceiptDocument {
    presence: ReceiptDeclarations,
    database: DatabaseDeclaration,
}

#[derive(Default, Deserialize)]
struct ReceiptDeclarations {
    receipt_retention_floor_seconds: Option<Spanned<u64>>,
    receipt_resend_seconds: Option<Spanned<u64>>,
}

#[derive(Default, Deserialize)]
struct DatabaseDeclaration {
    acquire_seconds: Option<Spanned<u64>>,
}

pub(super) fn check_receipts(config: &Config, text: &str) -> Result<(), ConfigProblem> {
    let declarations: ReceiptDocument = toml::from_str(text)?;
    let floor_at = declarations.presence.receipt_retention_floor_seconds.as_ref();
    let resend_at = declarations.presence.receipt_resend_seconds.as_ref();
    let acquire_at = declarations.database.acquire_seconds.as_ref();
    let fail = |at: Option<&Spanned<u64>>, reason| ConfigProblem::ReceiptBudget {
        line: at
            .and_then(|value| text.get(..value.span().start))
            .map_or(1, |before| before.bytes().filter(|&byte| byte == b'\n').count() + 1),
        reason,
    };
    let floor = config.presence.receipt_retention_floor_seconds.get();
    let timeout = config.database.acquire_seconds.get();
    if floor > MAX_RECEIPT_FLOOR_SECONDS {
        return Err(fail(
            floor_at,
            format!("{FLOOR} is {floor}: the maximum guaranteed floor is {MAX_RECEIPT_FLOOR_SECONDS}"),
        ));
    }
    if floor <= timeout {
        return Err(fail(
            floor_at.or(acquire_at),
            format!("{FLOOR} ({floor}) must exceed {ACQUIRE} ({timeout}) to allow {RESEND}"),
        ));
    }
    let resend = PresenceLimits::from(config).receipt_resend.as_secs();
    if resend == 0 || resend.checked_add(timeout).is_none_or(|wait| wait > floor / 2) {
        let configured = config
            .presence
            .receipt_resend_seconds
            .map_or(DEFAULT_RESEND_BUDGET_SECONDS, NonZeroU64::get);
        return Err(fail(
            resend_at.or(floor_at).or(acquire_at),
            format!("{RESEND} ({configured}) plus {ACQUIRE} ({timeout}) must fit within half of {FLOOR} ({floor})"),
        ));
    }
    Ok(())
}
