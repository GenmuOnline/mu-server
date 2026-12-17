use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use protocol::profiles::webzen_1_02i::game::{Login, Notice};
use protocol::profiles::{ReadError, Secret, WriteError};
use protocol::{Kind, Packet, TextEncoding};
use storage::{AccountForLogin, Database};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tracing::error;

use crate::config::Config;
use failures::Failures;
use password::PasswordChecks;

mod failures;
mod password;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct LoginAttempts(usize);

impl LoginAttempts {
    fn next(&mut self, limit: usize) -> Result<(), LoginRefusal> {
        if self.0 >= limit {
            return Err(LoginRefusal::TooManyAttempts);
        }
        self.0 += 1;
        Ok(())
    }
}

pub(crate) struct Authenticated {
    pub(crate) account: AccountForLogin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LoginRefusal {
    #[error("login arrived in clear")]
    Unencrypted,
    #[error("malformed login request")]
    Malformed,
    #[error("client version or serial differs")]
    ClientMismatch,
    #[error("too many login attempts")]
    TooManyAttempts,
    #[error("invalid login credentials")]
    InvalidCredentials,
    #[error("account is banned")]
    Banned,
    #[error("could not check the account")]
    DatabaseUnavailable,
}

impl LoginRefusal {
    pub(crate) fn code(self) -> Option<u8> {
        match self {
            Self::Unencrypted | Self::Malformed => None,
            Self::InvalidCredentials => Some(0),
            Self::Banned => Some(5),
            Self::ClientMismatch => Some(6),
            Self::DatabaseUnavailable => Some(7),
            Self::TooManyAttempts => Some(8),
        }
    }

    pub(crate) fn closes(self) -> bool {
        matches!(
            self,
            Self::Unencrypted | Self::Malformed | Self::ClientMismatch | Self::TooManyAttempts
        )
    }
}

struct LoginRequest {
    account: Secret,
    password: Option<Secret>,
    version: String,
    serial: String,
}

impl LoginRequest {
    fn read(packet: &Packet, encoding: TextEncoding) -> Result<Self, LoginRefusal> {
        if packet.kind() != Kind::C3 {
            return Err(LoginRefusal::Unencrypted);
        }
        let (login, password_is_text) = match Login::read(packet, encoding) {
            Ok(Some(login)) => (login, true),
            Err(ReadError::NotText { field: "password", .. }) => (
                Login::read(packet, TextEncoding::Windows1252)
                    .map_err(Self::refusal_for)?
                    .ok_or(LoginRefusal::Malformed)?,
                false,
            ),
            Err(error) => return Err(Self::refusal_for(error)),
            Ok(None) => return Err(LoginRefusal::Malformed),
        };
        Ok(Self {
            account: login.account,
            password: password_is_text.then_some(login.password),
            version: login.version,
            serial: login.serial,
        })
    }

    fn refusal_for(error: ReadError) -> LoginRefusal {
        match error {
            ReadError::NotText {
                field: "version" | "serial",
                ..
            } => LoginRefusal::ClientMismatch,
            _ => LoginRefusal::Malformed,
        }
    }
}

pub(crate) struct LoginService {
    database: Database,
    version: String,
    serial: String,
    encoding: TextEncoding,
    attempts_per_connection: usize,
    failures: Mutex<Failures>,
    checks: PasswordChecks,
    capacity: Arc<Semaphore>,
    database_notice: Notice,
    database_timeout: Duration,
}

impl LoginService {
    pub(crate) fn new(database: Database, config: &Config) -> Self {
        let slots = usize::try_from(config.world.max_players.get())
            .unwrap_or(Semaphore::MAX_PERMITS)
            .min(Semaphore::MAX_PERMITS);
        Self {
            database,
            version: config.client.version.clone(),
            serial: config.client.serial.clone(),
            encoding: config.client.text_encoding,
            attempts_per_connection: config.login.attempts_per_connection.get(),
            failures: Mutex::new(Failures::new(
                config.login.failure_window(),
                config.login.failures_per_account.get(),
                config.login.failures_per_address.get(),
            )),
            checks: PasswordChecks::new(config.login.concurrent_password_checks.get()),
            capacity: Arc::new(Semaphore::new(slots)),
            database_notice: Notice {
                text: config.login.database_notice.clone(),
            },
            database_timeout: Duration::from_secs(config.database.acquire_seconds.get()),
        }
    }

    pub(crate) fn is_request(packet: &Packet) -> bool {
        packet.code() == 0xF1 && packet.body().first() == Some(&0x01)
    }

    pub(crate) fn try_admit(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.capacity).try_acquire_owned().ok()
    }

    pub(crate) fn database_notice(&self) -> Result<Packet, WriteError> {
        self.database_notice.write(self.encoding)
    }

    pub(crate) async fn authenticate(
        &self,
        packet: &Packet,
        address: IpAddr,
        attempts: &mut LoginAttempts,
    ) -> Result<Authenticated, LoginRefusal> {
        let request = LoginRequest::read(packet, self.encoding)?;
        if request.version != self.version || request.serial != self.serial {
            return Err(LoginRefusal::ClientMismatch);
        }
        attempts.next(self.attempts_per_connection)?;
        let check = self.checks.reserve().await.ok_or(LoginRefusal::DatabaseUnavailable)?;
        let account_name = request.account.expose();
        if self.failures.lock().await.reached(account_name, address) {
            return Err(LoginRefusal::TooManyAttempts);
        }
        let account = self.find_account(account_name).await?;
        let verified = check
            .verify(request.password, account)
            .await
            .ok_or(LoginRefusal::DatabaseUnavailable)?;
        let Some(account) = verified else {
            self.failures.lock().await.record(account_name, address);
            return Err(LoginRefusal::InvalidCredentials);
        };
        if account.is_banned {
            return Err(LoginRefusal::Banned);
        }
        Ok(Authenticated { account })
    }

    async fn find_account(&self, name: &str) -> Result<Option<AccountForLogin>, LoginRefusal> {
        let lookup = tokio::time::timeout(self.database_timeout, self.database.find_account_for_login(name))
            .await
            .map_err(|_| {
                error!("database timed out checking a login");
                LoginRefusal::DatabaseUnavailable
            })?;
        lookup.map_err(|error| {
            error!(%error, "database could not check a login");
            LoginRefusal::DatabaseUnavailable
        })
    }
}
