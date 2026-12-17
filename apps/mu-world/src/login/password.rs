use std::sync::Arc;

use argon2::Argon2;
use argon2::password_hash::PasswordVerifier;
use protocol::profiles::Secret;
use storage::AccountForLogin;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tracing::{error, trace};

use super::failures::Attempt;

const DUMMY_HASH: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$ZHVtbXktbG9naW4tc2FsdA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

pub(super) struct PasswordChecks {
    permits: Arc<Semaphore>,
    limit: usize,
}

impl PasswordChecks {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(limit)),
            limit,
        }
    }

    pub(super) async fn reserve(&self) -> Option<PasswordCheck> {
        let permit = Arc::clone(&self.permits).acquire_owned().await.ok()?;
        Some(PasswordCheck {
            permit: Arc::new(permit),
            limit: self.limit,
        })
    }
}

pub(super) struct PasswordCheck {
    permit: Arc<OwnedSemaphorePermit>,
    limit: usize,
}

impl PasswordCheck {
    pub(super) async fn verify(
        &self,
        password: Option<Secret>,
        account: Option<AccountForLogin>,
        attempt: Attempt,
    ) -> Option<Option<AccountForLogin>> {
        self.run(move || {
            let password_hash = account
                .as_ref()
                .filter(|_| password.is_some())
                .map_or(DUMMY_HASH, |account| account.password_hash.as_str());
            let candidate = password.as_ref().map_or("", Secret::expose);
            let matches = Argon2::default()
                .verify_password(candidate.as_bytes(), password_hash)
                .is_ok();
            let account = account.filter(|_| matches && password.is_some());
            if account.is_none() {
                attempt.fail();
            }
            account
        })
        .await
    }

    pub(super) async fn run<T, Check>(&self, check: Check) -> Option<T>
    where
        T: Send + 'static,
        Check: FnOnce() -> T + Send + 'static,
    {
        let permit = Arc::clone(&self.permit);
        let limit = self.limit;
        tokio::task::spawn_blocking(move || {
            trace!(
                active = limit - permit.semaphore().available_permits(),
                limit, "checking password"
            );
            let result = check();
            // The worker keeps its slot if the connection closes during the computation.
            drop(permit);
            result
        })
        .await
        .inspect_err(|_| error!("the password worker stopped"))
        .ok()
    }
}
