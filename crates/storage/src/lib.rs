//! The PostgreSQL database: connection, migrations and the queries about accounts.

mod accounts;
mod database;
mod error;

pub use accounts::{AccountForLogin, AccountId, AccountSummary, Ban, NewAccount};
pub use database::{Database, PoolLimits};
pub use error::StorageError;
