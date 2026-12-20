use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use protocol::profiles::custom_1_02_09::game::{Login, Notice};
use protocol::profiles::{ReadError, Secret, WriteError};
use protocol::{Kind, Packet, TextEncoding};
use storage::{AccountForLogin, AccountId, Database};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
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
        let login = Self::decode(packet, encoding)?.ok_or(LoginRefusal::Malformed)?;
        let password = Some(login.password).filter(|password| {
            let bytes = password.expose().as_bytes();
            !bytes.is_empty() && bytes.iter().all(u8::is_ascii_graphic)
        });
        Ok(Self {
            account: login.account,
            password,
            version: login.version,
            serial: login.serial,
        })
    }

    fn account_name(&self) -> Option<&str> {
        let name = self.account.expose();
        (!name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(name)
    }

    fn decode(packet: &Packet, encoding: TextEncoding) -> Result<Option<Login>, LoginRefusal> {
        let decoded = match Self::decode_password(packet, encoding) {
            Err(ReadError::NotText { field: "account", .. }) => {
                let mut body = packet.body().to_vec();
                // An empty XOR account lets the generated reader recover the version and serial.
                let Some(first_account_byte) = body.get_mut(1) else {
                    return Err(LoginRefusal::Malformed);
                };
                *first_account_byte = 0xfc;
                let sanitized = Packet::encrypted_short(packet.code(), &body).map_err(|_| LoginRefusal::Malformed)?;
                Self::decode_password(&sanitized, encoding)
            }
            decoded => decoded,
        };
        decoded.map_err(Self::refusal_for)
    }

    fn decode_password(packet: &Packet, encoding: TextEncoding) -> Result<Option<Login>, ReadError> {
        match Login::read(packet, encoding) {
            Err(ReadError::NotText { field: "password", .. }) => Login::read(packet, TextEncoding::Windows1252),
            decoded => decoded,
        }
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
    failures: Failures,
    personal_code_failures: Failures<AccountId>,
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
            failures: Failures::new(
                config.login.failure_window(),
                config.login.failures_per_account.get(),
                config.login.failures_per_address.get(),
            ),
            personal_code_failures: Failures::new(
                config.login.failure_window(),
                config.login.failures_per_account.get(),
                config.login.failures_per_address.get(),
            ),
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

    pub(crate) async fn verify_personal_code(
        &self,
        code: Option<Secret>,
        account: &AccountForLogin,
        address: IpAddr,
    ) -> Result<bool, LoginRefusal> {
        let Ok(attempt) = self.personal_code_failures.reserve_id(account.id, address).await else {
            return Ok(false);
        };
        let code =
            code.filter(|value| value.expose().len() == 7 && value.expose().bytes().all(|byte| byte.is_ascii_digit()));
        let (Some(code), Some(hash)) = (code, account.personal_code_hash.clone()) else {
            attempt.fail();
            return Ok(false);
        };
        let check = self.checks.reserve().await.ok_or(LoginRefusal::DatabaseUnavailable)?;
        check
            .run(move || {
                use argon2::password_hash::PasswordVerifier;
                let matches = argon2::Argon2::default()
                    .verify_password(code.expose().as_bytes(), hash.as_str())
                    .is_ok();
                if !matches {
                    attempt.fail();
                }
                matches
            })
            .await
            .ok_or(LoginRefusal::DatabaseUnavailable)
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
        let attempt = self.failures.reserve(request.account.expose(), address).await?;
        let account = match request.account_name() {
            Some(name) if request.password.is_some() => self.find_account(name).await?,
            _ => None,
        };
        let check = self.checks.reserve().await.ok_or(LoginRefusal::DatabaseUnavailable)?;
        let verified = check
            .verify(request.password, account, attempt)
            .await
            .ok_or(LoginRefusal::DatabaseUnavailable)?;
        let account = verified.ok_or(LoginRefusal::InvalidCredentials)?;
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
