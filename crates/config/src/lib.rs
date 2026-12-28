//! The sections every program reads, `[log]`, `[console]` and `[database]`, and what they become.

use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::PathBuf;
use std::time::Duration;

use runtime::ConsoleTheme;
use serde::Deserialize;

mod schema_update;

pub use schema_update::{SchemaUpdateError, When, bring_up_to_date};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogConfig {
    pub level: LogLevel,
    pub targets: BTreeMap<String, LogLevel>,
    pub directory: Option<PathBuf>,
    pub files_kept: usize,
    pub waiting_lines: NonZeroUsize,
}

// The default of tracing-appender; past it, lines are dropped rather than slowing a player down.
const WAITING_LINES: NonZeroUsize = match NonZeroUsize::new(128_000) {
    Some(lines) => lines,
    None => panic!("checked when compiling"),
};

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            targets: BTreeMap::new(),
            directory: None,
            files_kept: 14,
            waiting_lines: WAITING_LINES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConsoleConfig {
    pub interactive: bool,
    #[serde(with = "ConsoleThemeDef")]
    pub theme: ConsoleTheme,
    pub history_file: Option<PathBuf>,
    pub history_lines: NonZeroUsize,
    pub waiting_lines: NonZeroUsize,
}

#[derive(Deserialize)]
#[serde(remote = "ConsoleTheme", rename_all = "lowercase")]
enum ConsoleThemeDef {
    Jade,
    Violet,
    Amber,
    Mono,
}

const HISTORY_LINES: NonZeroUsize = match NonZeroUsize::new(1_000) {
    Some(lines) => lines,
    None => panic!("checked when compiling"),
};

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            interactive: true,
            theme: ConsoleTheme::default(),
            history_file: None,
            history_lines: HISTORY_LINES,
            waiting_lines: HISTORY_LINES,
        }
    }
}

impl From<&ConsoleConfig> for runtime::ConsoleSettings {
    fn from(config: &ConsoleConfig) -> Self {
        Self {
            interactive: config.interactive,
            theme: config.theme,
            history_file: config.history_file.clone(),
            history_lines: config.history_lines,
            waiting_lines: config.waiting_lines,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseConfig {
    /// The name of the variable that holds the address; the address itself never goes in the file.
    pub url_env: String,
    pub connections: NonZeroU32,
    pub acquire_seconds: NonZeroU64,
    pub schema_updates: SchemaUpdates,
}

/// What a program does when the database lacks migrations it carries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SchemaUpdates {
    /// Lists them and waits for a yes on a terminal; with no terminal it does not start.
    #[default]
    Ask,
    Apply,
}

const DATABASE_CONNECTIONS: NonZeroU32 = match NonZeroU32::new(5) {
    Some(connections) => connections,
    None => panic!("checked when compiling"),
};

const DATABASE_ACQUIRE_SECONDS: NonZeroU64 = match NonZeroU64::new(5) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url_env: "DATABASE_URL".to_owned(),
            connections: DATABASE_CONNECTIONS,
            acquire_seconds: DATABASE_ACQUIRE_SECONDS,
            schema_updates: SchemaUpdates::default(),
        }
    }
}

impl From<&DatabaseConfig> for storage::PoolLimits {
    fn from(config: &DatabaseConfig) -> Self {
        Self {
            connections: config.connections.get(),
            acquire: Duration::from_secs(config.acquire_seconds.get()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl From<LogLevel> for tracing::level_filters::LevelFilter {
    fn from(level: LogLevel) -> Self {
        match level {
            LogLevel::Off => tracing::level_filters::LevelFilter::OFF,
            LogLevel::Error => tracing::level_filters::LevelFilter::ERROR,
            LogLevel::Warn => tracing::level_filters::LevelFilter::WARN,
            LogLevel::Info => tracing::level_filters::LevelFilter::INFO,
            LogLevel::Debug => tracing::level_filters::LevelFilter::DEBUG,
            LogLevel::Trace => tracing::level_filters::LevelFilter::TRACE,
        }
    }
}

impl From<&LogConfig> for runtime::LogSettings {
    fn from(config: &LogConfig) -> Self {
        Self {
            level: config.level.into(),
            targets: config
                .targets
                .iter()
                .map(|(name, level)| (name.clone(), (*level).into()))
                .collect(),
            directory: config.directory.clone(),
            files_kept: config.files_kept,
            waiting_lines: config.waiting_lines,
        }
    }
}

#[cfg(test)]
mod tests;
