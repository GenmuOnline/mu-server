//! The configuration file: read, checked as a whole, and turned into the world directory.

use std::net::SocketAddr;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use protocol::WorldCode;
use protocol::profiles::webzen_1_02i::connect::WorldAddress;
use protocol::profiles::webzen_1_02i::{HIGHEST_WORLD_CODE, NAME};
use serde::Deserialize;

use crate::directory::{Directory, World, WorldState};

const MAX_HOST_LENGTH: usize = WorldAddress::HOST_MAX_LENGTH;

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
    #[serde(default, rename = "world")]
    pub worlds: Vec<WorldConfig>,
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
#[serde(rename_all = "lowercase")]
pub enum WorldStateConfig {
    Open,
    Full,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldConfig {
    pub code: u16,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub state: WorldStateConfig,
    #[serde(default = "visible_by_default")]
    pub visible: bool,
}

fn visible_by_default() -> bool {
    true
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
    #[error("world code {code} is used twice")]
    DuplicateCode { code: u16 },
    #[error("world {code} has a host of {length} bytes; the client reads at most {MAX_HOST_LENGTH}")]
    HostTooLong { code: u16, length: usize },
    #[error("world code {code} is above {highest}, the highest the profile {profile} shows")]
    CodeTooHigh {
        code: u16,
        highest: u16,
        profile: &'static str,
    },
    #[cfg(feature = "obfuscation")]
    #[error("world code {code} is above {highest}, the highest the client can choose with obfuscation")]
    CodeTooHighForObfuscation { code: u16, highest: u16 },
    #[cfg(feature = "obfuscation")]
    #[error("world code {code} is above {highest}, and obfuscation stays on until a restart")]
    CodeTooHighForRunningObfuscation { code: u16, highest: u16 },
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
    pub fn directory(&self) -> Directory {
        Directory::new(self.worlds.iter().map(world_of).collect())
    }
}

fn world_of(config: &WorldConfig) -> World {
    let state = match config.state {
        WorldStateConfig::Open => WorldState::Open { load: 0 },
        WorldStateConfig::Full => WorldState::Full,
        WorldStateConfig::Closed => WorldState::Closed,
    };
    World {
        code: WorldCode::new(config.code),
        name: config.name.clone(),
        host: config.host.clone(),
        port: config.port,
        state,
        visible: config.visible,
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
    check_obfuscation_built(config)?;
    let mut seen = Vec::new();
    for world in &config.worlds {
        check_world(world, config.client.obfuscation)?;
        if seen.contains(&world.code) {
            return Err(ConfigProblem::DuplicateCode { code: world.code });
        }
        seen.push(world.code);
    }
    Ok(())
}

fn check_obfuscation_built(config: &Config) -> Result<(), ConfigProblem> {
    if config.client.obfuscation && !cfg!(feature = "obfuscation") {
        return Err(ConfigProblem::ObfuscationNotBuilt);
    }
    Ok(())
}

fn check_world(world: &WorldConfig, obfuscation: bool) -> Result<(), ConfigProblem> {
    if WorldCode::new(world.code) > HIGHEST_WORLD_CODE {
        return Err(ConfigProblem::CodeTooHigh {
            code: world.code,
            highest: HIGHEST_WORLD_CODE.number(),
            profile: NAME,
        });
    }
    if world.host.len() > MAX_HOST_LENGTH {
        return Err(ConfigProblem::HostTooLong {
            code: world.code,
            length: world.host.len(),
        });
    }
    check_obfuscated_code(world.code, obfuscation)
}

#[cfg(feature = "obfuscation")]
fn check_obfuscated_code(code: u16, obfuscation: bool) -> Result<(), ConfigProblem> {
    let highest = obfuscation::HIGHEST_WORLD_CODE;
    if obfuscation && WorldCode::new(code) > highest {
        return Err(ConfigProblem::CodeTooHighForObfuscation {
            code,
            highest: highest.number(),
        });
    }
    Ok(())
}

#[cfg(not(feature = "obfuscation"))]
fn check_obfuscated_code(_code: u16, _obfuscation: bool) -> Result<(), ConfigProblem> {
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
        assert_eq!(config.worlds.len(), 1);
        assert_eq!(config.worlds[0].port, 55901);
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

    #[test]
    fn rejects_a_repeated_world_code() {
        let twice = format!(
            "{}\n[[world]]\ncode = 0\nname = \"Copy\"\nhost = \"192.0.2.11\"\nport = 55902\nstate = \"open\"\n",
            example()
        );
        assert!(message_of(&twice).contains("world code 0 is used twice"));
    }

    #[test]
    fn rejects_a_host_the_client_cannot_read() {
        let message = message_of(&example_with("192.0.2.10", "192.0.2.100.200.30"));
        assert!(message.contains("host of 18 bytes"), "{message}");
    }

    #[test]
    fn rejects_a_code_above_what_the_profile_shows() {
        let text = example()
            .replace("obfuscation = true", "obfuscation = false")
            .replace("code = 0", "code = 500");
        let message = message_of(&text);
        assert!(
            message.contains("above 499") && message.contains("webzen-1.02i"),
            "{message}"
        );
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn rejects_a_code_the_obfuscated_client_cannot_choose() {
        let message = message_of(&example().replace("code = 0", "code = 21"));
        assert!(
            message.contains("above 20") && message.contains("obfuscation"),
            "{message}"
        );
    }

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
            .position(|line| line == "visible = true")
            .expect("the example shows `visible`");
        let message = message_of(&example_with("visible = true", "visibel = true"));
        assert!(message.contains(&format!("line {line},")), "{message}");
        assert!(message.contains("visibel"), "{message}");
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
