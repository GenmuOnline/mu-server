//! The configuration file: read, checked as a whole, and turned into the world directory.

use std::net::SocketAddr;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use protocol::WorldCode;
use protocol::profiles::webzen_1_02i::HIGHEST_WORLD_CODE;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub client: ClientConfig,
    #[serde(default)]
    pub limits: LimitsConfig,
    #[serde(default)]
    pub log: LogConfig,
    #[serde(default)]
    pub console: ConsoleConfig,
    #[serde(default)]
    pub database: DatabaseConfig,
    #[serde(default)]
    pub worlds: WorldsConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub listen: SocketAddr,
    pub obfuscation: bool,
    pub launcher_version: LauncherVersion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct LauncherVersion {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl TryFrom<String> for LauncherVersion {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let parts: Vec<&str> = text.split('.').collect();
        let [major, minor, patch] = parts.as_slice() else {
            return Err(format!("launcher version `{text}` must be three numbers like 0.97.02"));
        };
        let number = |part: &str| {
            part.parse::<u8>()
                .map_err(|_| format!("launcher version `{text}` must be three numbers like 0.97.02"))
        };
        Ok(Self {
            major: number(major)?,
            minor: number(minor)?,
            patch: number(patch)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    pub connections: usize,
    pub connections_per_address: usize,
    pub request_bytes: usize,
    pub requests_per_second: u32,
    pub first_request_seconds: u64,
    pub idle_seconds: u64,
    pub write_seconds: u64,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            connections: 10_000,
            connections_per_address: 30,
            request_bytes: 64,
            requests_per_second: 20,
            first_request_seconds: 30,
            idle_seconds: 180,
            write_seconds: 10,
        }
    }
}

impl From<&LimitsConfig> for runtime::Limits {
    fn from(config: &LimitsConfig) -> Self {
        Self {
            connections: config.connections,
            connections_per_address: config.connections_per_address,
            request_bytes: config.request_bytes,
            requests_per_second: config.requests_per_second,
            first_request: Duration::from_secs(config.first_request_seconds),
            idle: Duration::from_secs(config.idle_seconds),
            write: Duration::from_secs(config.write_seconds),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogConfig {
    pub level: LogLevel,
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
    pub history_file: Option<PathBuf>,
    pub history_lines: NonZeroUsize,
    pub waiting_lines: NonZeroUsize,
}

const HISTORY_LINES: NonZeroUsize = match NonZeroUsize::new(1_000) {
    Some(lines) => lines,
    None => panic!("checked when compiling"),
};

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            interactive: true,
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
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl From<&LogConfig> for runtime::LogSettings {
    fn from(config: &LogConfig) -> Self {
        let level = match config.level {
            LogLevel::Error => tracing::Level::ERROR,
            LogLevel::Warn => tracing::Level::WARN,
            LogLevel::Info => tracing::Level::INFO,
            LogLevel::Debug => tracing::Level::DEBUG,
            LogLevel::Trace => tracing::Level::TRACE,
        };
        Self {
            level,
            directory: config.directory.clone(),
            files_kept: config.files_kept,
            waiting_lines: config.waiting_lines,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldsConfig {
    /// How often the list is read again from the database.
    pub refresh_seconds: NonZeroU64,
    /// A world that did not renew for longer than this shows as closed.
    pub seen_within_seconds: NonZeroU64,
}

const REFRESH_SECONDS: NonZeroU64 = match NonZeroU64::new(5) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

const SEEN_WITHIN_SECONDS: NonZeroU64 = match NonZeroU64::new(30) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl Default for WorldsConfig {
    fn default() -> Self {
        Self {
            refresh_seconds: REFRESH_SECONDS,
            seen_within_seconds: SEEN_WITHIN_SECONDS,
        }
    }
}

/// What is wrong with the configuration, and in which file.
#[derive(Debug, thiserror::Error)]
#[error("{}: {problem}", path.display())]
pub struct ConfigError {
    path: PathBuf,
    problem: ConfigProblem,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigProblem {
    #[error("cannot read it: {0}")]
    Read(#[source] std::io::Error),
    #[error(transparent)]
    Parse(#[from] toml::de::Error),
    #[error("obfuscation is on but this build has no obfuscation")]
    ObfuscationNotBuilt,
}

impl ConfigProblem {
    pub(crate) fn in_file(self, path: &Path) -> ConfigError {
        ConfigError {
            path: path.to_owned(),
            problem: self,
        }
    }
}

impl Config {
    /// The highest world code a client of this configuration can choose.
    pub fn highest_world_code(&self) -> WorldCode {
        highest_with(self.client.obfuscation)
    }
}

#[cfg(feature = "obfuscation")]
fn highest_with(obfuscation: bool) -> WorldCode {
    if obfuscation {
        HIGHEST_WORLD_CODE.min(obfuscation::HIGHEST_WORLD_CODE)
    } else {
        HIGHEST_WORLD_CODE
    }
}

#[cfg(not(feature = "obfuscation"))]
fn highest_with(_obfuscation: bool) -> WorldCode {
    HIGHEST_WORLD_CODE
}

pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|error| ConfigProblem::Read(error).in_file(path))?;
    parse(&text).map_err(|problem| problem.in_file(path))
}

fn parse(text: &str) -> Result<Config, ConfigProblem> {
    let config: Config = toml::from_str(text)?;
    check(&config)?;
    Ok(config)
}

fn check(config: &Config) -> Result<(), ConfigProblem> {
    if config.client.obfuscation && !cfg!(feature = "obfuscation") {
        return Err(ConfigProblem::ObfuscationNotBuilt);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod example {
    pub(crate) const EXAMPLE: &str = include_str!("../../../config/mu-login.example.toml");

    pub(crate) fn example() -> String {
        if cfg!(feature = "obfuscation") {
            EXAMPLE.to_owned()
        } else {
            EXAMPLE.replace("obfuscation = true", "obfuscation = false")
        }
    }

    pub(crate) fn example_with(from: &str, to: &str) -> String {
        let text = example();
        assert!(text.contains(from), "the example no longer has `{from}`");
        text.replacen(from, to, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::config::example::{example, example_with};

    fn parse_text(text: &str) -> Result<Config, ConfigProblem> {
        parse(text)
    }

    fn message_of(text: &str) -> String {
        parse_text(text).expect_err("the file must be rejected").to_string()
    }

    #[test]
    fn reads_the_example() {
        let config = parse_text(&example()).expect("the example loads");
        assert_eq!(config.client.listen, "0.0.0.0:44405".parse().expect("address"));
        assert_eq!(
            config.client.launcher_version,
            LauncherVersion {
                major: 0,
                minor: 97,
                patch: 2
            }
        );
        assert_eq!(config.worlds, WorldsConfig::default());
        assert_eq!(config.worlds.seen_within_seconds.get(), 30);
    }

    #[test]
    fn fills_in_the_default_limits() {
        let minimal = "[client]\nlisten = \"127.0.0.1:44405\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n";
        let config = parse_text(minimal).expect("minimal file");
        assert_eq!(config.limits.connections, 10_000);
        assert_eq!(config.limits.connections_per_address, 30);
        assert_eq!(config.limits.request_bytes, 64);
        assert_eq!(config.limits.requests_per_second, 20);
        assert_eq!(config.limits.first_request_seconds, 30);
        assert_eq!(config.limits.idle_seconds, 180);
        assert_eq!(config.limits.write_seconds, 10);
    }

    #[test]
    fn logs_to_the_console_only_by_default() {
        let minimal = "[client]\nlisten = \"127.0.0.1:44405\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n";
        let config = parse_text(minimal).expect("minimal file");
        let expected = LogConfig {
            level: LogLevel::Info,
            directory: None,
            files_kept: 14,
            waiting_lines: NonZeroUsize::new(128_000).expect("not zero"),
        };
        assert_eq!(config.log, expected);
    }

    #[test]
    fn the_console_is_interactive_without_a_history_file_by_default() {
        let minimal = "[client]\nlisten = \"127.0.0.1:44405\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n";
        let config = parse_text(minimal).expect("minimal file");
        assert_eq!(config.console, ConsoleConfig::default());
        assert!(config.console.interactive && config.console.history_file.is_none());
    }

    #[test]
    fn rejects_a_console_that_keeps_no_history_lines() {
        let message = message_of(&example_with("history_lines = 1000", "history_lines = 0"));
        assert!(message.contains("nonzero"), "{message}");
    }

    #[test]
    fn rejects_a_list_that_is_never_read_again() {
        let message = message_of(&example_with("refresh_seconds = 5", "refresh_seconds = 0"));
        assert!(message.contains("nonzero"), "{message}");
    }

    #[test]
    fn the_highest_world_code_is_the_profiles_without_obfuscation() {
        let config =
            parse_text(&example().replace("obfuscation = true", "obfuscation = false")).expect("the example loads");
        assert_eq!(config.highest_world_code().number(), 499);
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn the_highest_world_code_is_the_one_the_obfuscated_client_can_choose() {
        let config = parse_text(&example()).expect("the example loads");
        assert_eq!(config.highest_world_code().number(), 20);
    }

    #[test]
    fn rejects_a_log_that_cannot_wait_for_any_line() {
        let message = message_of(&example_with("waiting_lines = 128000", "waiting_lines = 0"));
        assert!(message.contains("nonzero"), "{message}");
    }

    #[test]
    fn rejects_an_unknown_log_level() {
        let message = message_of(&example_with("level = \"info\"", "level = \"loud\""));
        assert!(message.contains("unknown variant `loud`"), "{message}");
    }

    #[test]
    fn turns_the_seconds_into_durations() {
        let limits = runtime::Limits::from(&LimitsConfig {
            idle_seconds: 7,
            ..LimitsConfig::default()
        });
        assert_eq!(limits.idle, Duration::from_secs(7));
        assert_eq!(limits.first_request, Duration::from_secs(30));
    }

    #[cfg(feature = "obfuscation")]
    #[cfg(not(feature = "obfuscation"))]
    #[test]
    fn rejects_obfuscation_in_a_build_without_it() {
        assert!(message_of(crate::config::example::EXAMPLE).contains("no obfuscation"));
    }

    #[test]
    fn rejects_a_version_that_is_not_three_numbers() {
        for bad in ["0.97", "0.97.2.1", "a.b.c", "0.97.300"] {
            let message = message_of(&example_with("0.97.02", bad));
            assert!(message.contains("three numbers"), "{bad}: {message}");
        }
    }

    #[test]
    fn names_the_line_of_a_misspelled_field() {
        let line = 1 + example()
            .lines()
            .position(|line| line.starts_with("refresh_seconds"))
            .expect("the example shows `refresh_seconds`");
        let message = message_of(&example_with("refresh_seconds = 5", "refresh_secnds = 5"));
        assert!(message.contains(&format!("line {line},")), "{message}");
        assert!(message.contains("refresh_secnds"), "{message}");
    }

    #[test]
    fn names_the_file_it_could_not_read() {
        let message = load(Path::new("missing/mu-login.toml"))
            .expect_err("there is no such file")
            .to_string();
        assert!(
            message.starts_with("missing/mu-login.toml: cannot read it"),
            "{message}"
        );
    }
}
