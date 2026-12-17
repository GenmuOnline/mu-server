//! What each `account` command does, and what it tells the operator.

use argon2::Argon2;
use argon2::password_hash::PasswordHasher;
use runtime::{Lines, Secret};
use storage::{AccountSummary, Ban, Database, NewAccount, StorageError};

use crate::command::AccountCommand;
use crate::store::Store;

/// What the packet carries.
const LONGEST_NAME: usize = 10;
const LONGEST_PASSWORD: usize = 10;
const PERSONAL_CODE_DIGITS: usize = 7;

#[derive(Debug, thiserror::Error)]
pub enum AccountProblem {
    #[error("there is no database: the variable of `[database] url_env` is not set")]
    NoDatabase,
    #[error("an account name has 1 to {LONGEST_NAME} letters or digits, without accents or spaces")]
    InvalidName,
    #[error(
        "the password has 1 to {LONGEST_PASSWORD} characters, without accents or spaces: that is what the client can send"
    )]
    InvalidPassword,
    #[error("the personal code is exactly {PERSONAL_CODE_DIGITS} digits: that is all the client lets the player type")]
    InvalidPersonalCode,
    #[error("the {what} was not typed")]
    NotTyped { what: &'static str },
    #[error("the account `{0}` already exists")]
    NameTaken(String),
    #[error("there is no account `{0}`")]
    NoSuchAccount(String),
    #[error("cannot hash the {what}")]
    Hashing { what: &'static str },
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Runs one command and gives the text to print, for a success or a failure alike.
pub async fn run(store: Option<&Store>, command: AccountCommand, lines: &mut Lines) -> String {
    match execute(store, command, lines).await {
        Ok(text) => text,
        Err(problem) => problem.to_string(),
    }
}

async fn execute(store: Option<&Store>, command: AccountCommand, lines: &mut Lines) -> Result<String, AccountProblem> {
    let store = store.ok_or(AccountProblem::NoDatabase)?;
    match command {
        AccountCommand::Create { account } => create(store, &account, lines).await,
        AccountCommand::Password { account } => change_password(store, &account, lines).await,
        AccountCommand::Ban { account, days } => ban(store, &account, days.map(std::num::NonZeroU32::get)).await,
        AccountCommand::Unban { account } => unban(store, &account).await,
        AccountCommand::Show { account } => show(store, &account).await,
    }
}

async fn create(store: &Store, account: &str, lines: &mut Lines) -> Result<String, AccountProblem> {
    check_name(account)?;
    let password = ask(lines, Credential::Password, "password").await?;
    let code = ask(lines, Credential::PersonalCode, "personal code").await?;
    let password_hash = hash(password, Credential::Password).await?;
    let code_hash = hash(code, Credential::PersonalCode).await?;
    match store
        .ready()
        .await?
        .create_account(account, &password_hash, &code_hash)
        .await?
    {
        NewAccount::Created(_) => Ok(format!("account `{account}` created")),
        NewAccount::NameTaken => Err(AccountProblem::NameTaken(account.to_owned())),
    }
}

async fn change_password(store: &Store, account: &str, lines: &mut Lines) -> Result<String, AccountProblem> {
    check_name(account)?;
    let found = find(store.ready().await?, account).await?;
    let password = ask(lines, Credential::Password, "new password").await?;
    let password_hash = hash(password, Credential::Password).await?;
    store.ready().await?.change_password(found.id, &password_hash).await?;
    Ok(format!("password of `{}` changed", found.login_name))
}

async fn ban(store: &Store, account: &str, days: Option<u32>) -> Result<String, AccountProblem> {
    let database = store.ready().await?;
    let found = find(database, account).await?;
    database.ban_account(found.id, days).await?;
    let shown = find(database, account).await?;
    Ok(format!("`{}`: {}", shown.login_name, describe_ban(&shown.ban)))
}

async fn unban(store: &Store, account: &str) -> Result<String, AccountProblem> {
    let database = store.ready().await?;
    let found = find(database, account).await?;
    database.lift_ban(found.id).await?;
    Ok(format!("`{}` is not banned", found.login_name))
}

async fn show(store: &Store, account: &str) -> Result<String, AccountProblem> {
    let found = find(store.ready().await?, account).await?;
    Ok(format!(
        "`{}`, created {}, {}",
        found.login_name,
        found.created_at,
        describe_ban(&found.ban)
    ))
}

fn describe_ban(ban: &Ban) -> String {
    match ban {
        Ban::None => "not banned".to_owned(),
        Ban::Until(moment) => format!("banned until {moment}"),
        Ban::Forever => "banned until it is lifted".to_owned(),
    }
}

async fn find(database: &Database, account: &str) -> Result<AccountSummary, AccountProblem> {
    database
        .find_account(account)
        .await?
        .ok_or_else(|| AccountProblem::NoSuchAccount(account.to_owned()))
}

fn check_name(account: &str) -> Result<(), AccountProblem> {
    let fits = (1..=LONGEST_NAME).contains(&account.len()) && account.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if fits { Ok(()) } else { Err(AccountProblem::InvalidName) }
}

#[derive(Clone, Copy)]
enum Credential {
    Password,
    PersonalCode,
}

impl Credential {
    fn label(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::PersonalCode => "personal code",
        }
    }

    fn accepts(self, text: &str) -> bool {
        match self {
            Self::Password => {
                (1..=LONGEST_PASSWORD).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
            }
            Self::PersonalCode => text.len() == PERSONAL_CODE_DIGITS && text.bytes().all(|byte| byte.is_ascii_digit()),
        }
    }

    fn refusal(self) -> AccountProblem {
        match self {
            Self::Password => AccountProblem::InvalidPassword,
            Self::PersonalCode => AccountProblem::InvalidPersonalCode,
        }
    }
}

async fn ask(lines: &mut Lines, credential: Credential, prompt: &str) -> Result<Secret, AccountProblem> {
    let secret = lines.ask_secret(prompt).await.ok_or(AccountProblem::NotTyped {
        what: credential.label(),
    })?;
    if credential.accepts(secret.expose()) {
        Ok(secret)
    } else {
        Err(credential.refusal())
    }
}

/// On its own thread: hashing takes tens of milliseconds, and the server keeps answering meanwhile.
async fn hash(secret: Secret, credential: Credential) -> Result<String, AccountProblem> {
    let text = secret.expose().to_owned();
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(text.as_bytes())
            .map(|hash| hash.to_string())
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or(AccountProblem::Hashing {
        what: credential.label(),
    })
}

#[cfg(test)]
mod tests;
