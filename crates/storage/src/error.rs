use sqlx::error::Error as SqlxError;

/// "Not there" is a value of each query; these are the two ways a query can break.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StorageError {
    #[error("the database does not answer: {0}")]
    Unavailable(String),
    #[error("the database refused the request: {0}")]
    Failed(String),
}

/// Never copies the database's own message: it quotes the failing row, password included.
pub(crate) fn classify(operation: &str, error: &SqlxError) -> StorageError {
    match error {
        SqlxError::Io(_) | SqlxError::PoolTimedOut | SqlxError::PoolClosed | SqlxError::WorkerCrashed => {
            StorageError::Unavailable(format!("{operation}: {error}"))
        }
        SqlxError::Database(refusal) => {
            let code = refusal.code().map(|code| code.into_owned()).unwrap_or_default();
            let what = format!(
                "{operation}: database error {code} {}",
                refusal.constraint().unwrap_or_default()
            );
            if code.starts_with("08") || code.starts_with("57P") {
                StorageError::Unavailable(what)
            } else {
                StorageError::Failed(what)
            }
        }
        SqlxError::Configuration(_) => StorageError::Failed(format!("{operation}: the database address is not valid")),
        other => StorageError::Failed(format!("{operation}: {other}")),
    }
}
