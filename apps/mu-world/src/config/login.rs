use std::num::{NonZeroU64, NonZeroUsize};
use std::time::Duration;

use protocol::TextEncoding;
use protocol::profiles::custom_1_02_09::game::Notice;
use serde::Deserialize;
use tokio::sync::Semaphore;

use super::ConfigProblem;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoginConfig {
    pub timeout_seconds: NonZeroU64,
    pub attempts_per_connection: NonZeroUsize,
    pub failures_per_account: NonZeroUsize,
    pub failures_per_address: NonZeroUsize,
    pub failure_window_seconds: NonZeroU64,
    pub concurrent_password_checks: NonZeroUsize,
    pub database_notice: String,
}

impl Default for LoginConfig {
    fn default() -> Self {
        Self {
            timeout_seconds: nonzero_seconds(30),
            attempts_per_connection: nonzero_count(3),
            failures_per_account: nonzero_count(5),
            failures_per_address: nonzero_count(20),
            failure_window_seconds: nonzero_seconds(900),
            concurrent_password_checks: nonzero_count(4),
            database_notice: "The database cannot check your account right now".to_owned(),
        }
    }
}

impl LoginConfig {
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds.get())
    }

    pub(crate) fn failure_window(&self) -> Duration {
        Duration::from_secs(self.failure_window_seconds.get())
    }

    pub(super) fn check(&self, encoding: TextEncoding) -> Result<(), ConfigProblem> {
        if self.concurrent_password_checks.get() > Semaphore::MAX_PERMITS {
            return Err(ConfigProblem::TooManyPasswordChecks(
                self.concurrent_password_checks.get(),
            ));
        }
        if self.database_notice.trim().is_empty() {
            return Err(ConfigProblem::EmptyDatabaseNotice);
        }
        Notice {
            text: self.database_notice.clone(),
        }
        .write(encoding)
        .map_err(ConfigProblem::InvalidDatabaseNotice)?;
        Ok(())
    }
}

const fn nonzero_count(value: usize) -> NonZeroUsize {
    match NonZeroUsize::new(value) {
        Some(value) => value,
        None => panic!("checked when compiling"),
    }
}

pub(super) const fn nonzero_seconds(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(value) => value,
        None => panic!("checked when compiling"),
    }
}
