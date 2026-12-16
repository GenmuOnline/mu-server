//! The configuration file: read and checked as a whole.

use std::net::SocketAddr;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

/// What the client reads: the address of a world is 15 bytes in the world list.
const HOST_BYTES: usize = 15;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub world: WorldConfig,
    pub client: ClientConfig,
    #[serde(default)]
    pub registry: RegistryConfig,
    #[serde(default)]
    pub log: LogConfig,
    #[serde(default)]
    pub console: ConsoleConfig,
    #[serde(default)]
    pub database: DatabaseConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldConfig {
    pub id: i16,
    pub name: String,
    /// What the client is told to connect to.
    pub host: String,
    pub max_players: NonZeroU32,
    /// False: the world can be chosen but is not shown.
    pub listed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub listen: SocketAddr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RegistryConfig {
    /// How often the world says in the database that it is alive.
    pub renew_seconds: NonZeroU64,
    /// Another `mu-world` with the same number waits while this one renewed within this time.
    pub takeover_seconds: NonZeroU64,
}

const RENEW_SECONDS: NonZeroU64 = match NonZeroU64::new(10) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

const TAKEOVER_SECONDS: NonZeroU64 = match NonZeroU64::new(30) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl Default for RegistryConfig {
    fn default() -> Self {
        Self {
            renew_seconds: RENEW_SECONDS,
            takeover_seconds: TAKEOVER_SECONDS,
        }
    }
}

impl From<&RegistryConfig> for crate::registry::RegistrySettings {
    fn from(config: &RegistryConfig) -> Self {
        Self {
            renew_every: Duration::from_secs(config.renew_seconds.get()),
            takeover_after: Duration::from_secs(config.takeover_seconds.get()),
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
    #[error("world.id is {0}: a world number is 0 or more")]
    NegativeWorldId(i16),
    #[error("world.name is empty")]
    EmptyName,
    #[error("world.host `{host}` is {bytes} bytes: the client reads 1 to {HOST_BYTES}")]
    HostLength { host: String, bytes: usize },
    #[error(
        "registry.takeover_seconds ({takeover}) must be longer than registry.renew_seconds ({renew}), \
         or a world that is alive could be taken between two renewals"
    )]
    TakeoverTooShort { takeover: u64, renew: u64 },
}

impl ConfigProblem {
    fn in_file(self, path: &Path) -> ConfigError {
        ConfigError {
            path: path.to_owned(),
            problem: self,
        }
    }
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
    let world = &config.world;
    if world.id < 0 {
        return Err(ConfigProblem::NegativeWorldId(world.id));
    }
    if world.name.trim().is_empty() {
        return Err(ConfigProblem::EmptyName);
    }
    if world.host.is_empty() || world.host.len() > HOST_BYTES {
        return Err(ConfigProblem::HostLength {
            host: world.host.clone(),
            bytes: world.host.len(),
        });
    }
    let registry = &config.registry;
    if registry.takeover_seconds <= registry.renew_seconds {
        return Err(ConfigProblem::TakeoverTooShort {
            takeover: registry.takeover_seconds.get(),
            renew: registry.renew_seconds.get(),
        });
    }
    Ok(())
}

impl From<&Config> for storage::WorldAnnouncement {
    fn from(config: &Config) -> Self {
        Self {
            id: storage::WorldId::new(config.world.id),
            name: config.world.name.clone(),
            address: config.world.host.clone(),
            port: config.client.listen.port(),
            max_players: config.world.max_players.get(),
            is_listed: config.world.listed,
        }
    }
}

#[cfg(test)]
pub(crate) mod example {
    pub(crate) const EXAMPLE: &str = include_str!("../../../config/mu-world.example.toml");

    pub(crate) fn example_with(from: &str, to: &str) -> String {
        assert!(EXAMPLE.contains(from), "the example no longer has `{from}`");
        EXAMPLE.replacen(from, to, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::config::example::{EXAMPLE, example_with};

    fn message_of(text: &str) -> String {
        parse(text).expect_err("the file must be rejected").to_string()
    }

    #[test]
    fn reads_the_example() {
        let config = parse(EXAMPLE).expect("the example loads");
        assert_eq!(config.world.id, 0);
        assert_eq!(config.world.host, "192.0.2.10");
        assert_eq!(config.client.listen.port(), 55901);
        assert_eq!(config.registry, RegistryConfig::default());
        assert_eq!(config.registry.renew_seconds.get(), 10);
        assert_eq!(config.registry.takeover_seconds.get(), 30);
    }

    #[test]
    fn announces_what_the_file_says() {
        let announced = storage::WorldAnnouncement::from(&parse(EXAMPLE).expect("the example loads"));
        assert_eq!(
            announced,
            storage::WorldAnnouncement {
                id: storage::WorldId::new(0),
                name: "Main".to_owned(),
                address: "192.0.2.10".to_owned(),
                port: 55901,
                max_players: 1000,
                is_listed: true,
            }
        );
    }

    #[test]
    fn a_host_of_fifteen_bytes_is_accepted() {
        assert!(parse(&example_with("192.0.2.10", "255.255.255.255")).is_ok());
    }

    #[test]
    fn rejects_a_host_the_client_cannot_read() {
        let message = message_of(&example_with("192.0.2.10", "mu.example.invalid"));
        assert!(
            message.contains("mu.example.invalid") && message.contains("1 to 15"),
            "{message}"
        );
    }

    #[test]
    fn rejects_a_negative_world_number() {
        let message = message_of(&example_with("id = 0", "id = -1"));
        assert!(message.contains("0 or more"), "{message}");
    }

    #[test]
    fn rejects_a_world_with_no_places() {
        let message = message_of(&example_with("max_players = 1000", "max_players = 0"));
        assert!(message.contains("nonzero"), "{message}");
    }

    #[test]
    fn rejects_a_takeover_time_a_live_world_could_miss() {
        for takeover in ["10", "5"] {
            let message = message_of(&example_with(
                "takeover_seconds = 30",
                &format!("takeover_seconds = {takeover}"),
            ));
            assert!(message.contains("must be longer than"), "{takeover}: {message}");
        }
    }

    #[test]
    fn fills_in_what_the_file_leaves_out() {
        let minimal = "[world]\nid = 1\nname = \"Two\"\nhost = \"192.0.2.10\"\nmax_players = 10\nlisted = false\n\n\
                       [client]\nlisten = \"127.0.0.1:55902\"\n";
        let config = parse(minimal).expect("minimal file");
        assert_eq!(config.registry, RegistryConfig::default());
        assert_eq!(config.log, LogConfig::default());
        assert_eq!(config.console, ConsoleConfig::default());
        assert_eq!(config.database, DatabaseConfig::default());
    }

    #[test]
    fn rejects_an_unknown_log_level() {
        let message = message_of(&example_with("level = \"info\"", "level = \"loud\""));
        assert!(message.contains("unknown variant `loud`"), "{message}");
    }

    #[test]
    fn names_the_line_of_a_misspelled_field() {
        let line = 1 + EXAMPLE
            .lines()
            .position(|line| line.starts_with("renew_seconds"))
            .expect("the example shows `renew_seconds`");
        let message = message_of(&example_with("renew_seconds = 10", "renew_secnds = 10"));
        assert!(message.contains(&format!("line {line},")), "{message}");
        assert!(message.contains("renew_secnds"), "{message}");
    }

    #[test]
    fn names_the_file_it_could_not_read() {
        let message = load(Path::new("missing/mu-world.toml"))
            .expect_err("there is no such file")
            .to_string();
        assert!(
            message.starts_with("missing/mu-world.toml: cannot read it"),
            "{message}"
        );
    }
}
