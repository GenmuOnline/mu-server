//! The configuration file: read, checked as a whole, and turned into the world directory.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use protocol::login::MAX_HOST_LENGTH;
use serde::Deserialize;
use tokio::sync::watch;

use crate::directory::{Directory, World, WorldState};

const HIGHEST_CODE: u16 = 999;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub client: ClientConfig,
    #[serde(default)]
    pub limits: LimitsConfig,
    #[serde(default)]
    pub log: LogConfig,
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

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {}: {source}", path.display())]
    Read { path: PathBuf, source: std::io::Error },
    #[error("{}: {source}", path.display())]
    Parse { path: PathBuf, source: toml::de::Error },
    #[error("{}: world code {code} is used twice", path.display())]
    DuplicateCode { path: PathBuf, code: u16 },
    #[error("{}: world {code} has a host of {length} bytes; the client reads at most {MAX_HOST_LENGTH}", path.display())]
    HostTooLong { path: PathBuf, code: u16, length: usize },
    #[error("{}: world code {code} is above {HIGHEST_CODE}", path.display())]
    CodeTooHigh { path: PathBuf, code: u16 },
    #[cfg(feature = "obfuscation")]
    #[error("{}: world code {code} is above {highest}, the highest the client can choose with obfuscation", path.display())]
    CodeTooHighForObfuscation { path: PathBuf, code: u16, highest: u16 },
    #[cfg(feature = "obfuscation")]
    #[error("{}: world code {code} is above {highest}, and obfuscation stays on until a restart", path.display())]
    CodeTooHighForRunningObfuscation { path: PathBuf, code: u16, highest: u16 },
    #[error("{}: obfuscation is on but this build has no obfuscation", path.display())]
    ObfuscationNotBuilt { path: PathBuf },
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
        code: config.code,
        name: config.name.clone(),
        host: config.host.clone(),
        port: config.port,
        state,
        visible: config.visible,
    }
}

pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })?;
    parse(&text, path)
}

fn parse(text: &str, path: &Path) -> Result<Config, ConfigError> {
    let config: Config = toml::from_str(text).map_err(|source| ConfigError::Parse {
        path: path.to_owned(),
        source,
    })?;
    check(&config, path)?;
    Ok(config)
}

fn check(config: &Config, path: &Path) -> Result<(), ConfigError> {
    check_obfuscation_built(config, path)?;
    let mut seen = Vec::new();
    for world in &config.worlds {
        check_world(world, config.client.obfuscation, path)?;
        if seen.contains(&world.code) {
            return Err(ConfigError::DuplicateCode {
                path: path.to_owned(),
                code: world.code,
            });
        }
        seen.push(world.code);
    }
    Ok(())
}

fn check_obfuscation_built(config: &Config, path: &Path) -> Result<(), ConfigError> {
    if config.client.obfuscation && !cfg!(feature = "obfuscation") {
        return Err(ConfigError::ObfuscationNotBuilt { path: path.to_owned() });
    }
    Ok(())
}

fn check_world(world: &WorldConfig, obfuscation: bool, path: &Path) -> Result<(), ConfigError> {
    let path = path.to_owned();
    if world.code > HIGHEST_CODE {
        return Err(ConfigError::CodeTooHigh { path, code: world.code });
    }
    if world.host.len() > MAX_HOST_LENGTH {
        return Err(ConfigError::HostTooLong {
            path,
            code: world.code,
            length: world.host.len(),
        });
    }
    check_obfuscated_code(world.code, obfuscation, path)
}

#[cfg(feature = "obfuscation")]
fn check_obfuscated_code(code: u16, obfuscation: bool, path: PathBuf) -> Result<(), ConfigError> {
    let highest = obfuscation::HIGHEST_WORLD_CODE;
    if obfuscation && code > highest {
        return Err(ConfigError::CodeTooHighForObfuscation { path, code, highest });
    }
    Ok(())
}

#[cfg(not(feature = "obfuscation"))]
fn check_obfuscated_code(_code: u16, _obfuscation: bool, _path: PathBuf) -> Result<(), ConfigError> {
    Ok(())
}

// The layer chosen at the start stays until a restart, whatever the new file says.
#[cfg(feature = "obfuscation")]
fn check_running_obfuscation(next: &Config, running: bool, path: &Path) -> Result<(), ConfigError> {
    let highest = obfuscation::HIGHEST_WORLD_CODE;
    match next.worlds.iter().find(|world| running && world.code > highest) {
        Some(world) => Err(ConfigError::CodeTooHighForRunningObfuscation {
            path: path.to_owned(),
            code: world.code,
            highest,
        }),
        None => Ok(()),
    }
}

#[cfg(not(feature = "obfuscation"))]
fn check_running_obfuscation(_next: &Config, _running: bool, _path: &Path) -> Result<(), ConfigError> {
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReloadReport {
    pub worlds: usize,
    pub restart_needed: Vec<&'static str>,
}

pub fn reload(
    path: &Path,
    current: &Config,
    directory: &watch::Sender<Arc<Directory>>,
) -> Result<ReloadReport, ConfigError> {
    let next = load(path)?;
    check_running_obfuscation(&next, current.client.obfuscation, path)?;
    directory.send_replace(Arc::new(next.directory()));
    Ok(ReloadReport {
        worlds: next.worlds.len(),
        restart_needed: restart_needed(current, &next),
    })
}

fn restart_needed(current: &Config, next: &Config) -> Vec<&'static str> {
    let mut names = Vec::new();
    if current.client.listen != next.client.listen {
        names.push("client.listen");
    }
    if current.client.obfuscation != next.client.obfuscation {
        names.push("client.obfuscation");
    }
    if current.client.launcher_version != next.client.launcher_version {
        names.push("client.launcher_version");
    }
    if current.limits != next.limits {
        names.push("limits");
    }
    if current.log != next.log {
        names.push("log");
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../config/mu-login.example.toml");

    fn parse_text(text: &str) -> Result<Config, ConfigError> {
        parse(text, Path::new("mu-login.toml"))
    }

    fn example() -> String {
        if cfg!(feature = "obfuscation") {
            EXAMPLE.to_owned()
        } else {
            EXAMPLE.replace("obfuscation = true", "obfuscation = false")
        }
    }

    fn example_with(from: &str, to: &str) -> String {
        let text = example();
        assert!(text.contains(from), "the example no longer has `{from}`");
        text.replacen(from, to, 1)
    }

    fn message_of(text: &str) -> String {
        parse_text(text).expect_err("the file must be rejected").to_string()
    }

    fn scratch_file(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mu-login-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("mu-login.toml");
        std::fs::write(&path, text).expect("write config");
        path
    }

    fn directory_of(config: &Config) -> watch::Sender<Arc<Directory>> {
        watch::channel(Arc::new(config.directory())).0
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
    fn rejects_a_code_above_999() {
        let text = example()
            .replace("obfuscation = true", "obfuscation = false")
            .replace("code = 0", "code = 1000");
        assert!(message_of(&text).contains("above 999"));
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn rejects_a_code_the_obfuscated_client_cannot_choose() {
        let message = message_of(&example().replace("code = 0", "code = 21"));
        assert!(message.contains("above 20"), "{message}");
    }

    #[cfg(not(feature = "obfuscation"))]
    #[test]
    fn rejects_obfuscation_in_a_build_without_it() {
        assert!(message_of(EXAMPLE).contains("no obfuscation"));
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
        let message = message_of(&example_with("visible = true", "visibel = true"));
        assert!(message.contains("mu-login.toml"), "{message}");
        assert!(message.contains("line 21"), "{message}");
        assert!(message.contains("visibel"), "{message}");
    }

    #[test]
    fn a_broken_file_keeps_the_previous_list() {
        let path = scratch_file("broken", &example());
        let current = load(&path).expect("good file");
        let directory = directory_of(&current);
        std::fs::write(&path, "[client\nlisten =").expect("break the file");
        assert!(reload(&path, &current, &directory).is_err());
        assert_eq!(directory.borrow().entries().len(), 1);
    }

    #[test]
    fn a_good_file_changes_the_list_for_open_connections() {
        let path = scratch_file("good", &example());
        let current = load(&path).expect("good file");
        let directory = directory_of(&current);
        let connection = directory.subscribe();
        std::fs::write(&path, example_with("state = \"open\"", "state = \"closed\"")).expect("edit the file");
        let report = reload(&path, &current, &directory).expect("reload");
        assert_eq!(
            report,
            ReloadReport {
                worlds: 1,
                restart_needed: vec![]
            }
        );
        assert_eq!(connection.borrow().entries()[0].load, 128);
    }

    #[test]
    fn changed_limits_and_launcher_version_ask_for_a_restart() {
        let path = scratch_file("limits", &example());
        let current = load(&path).expect("good file");
        let directory = directory_of(&current);
        let edited = example_with("idle_seconds = 180", "idle_seconds = 60").replace("0.97.02", "0.97.03");
        std::fs::write(&path, edited).expect("edit the file");
        let report = reload(&path, &current, &directory).expect("reload");
        assert_eq!(report.restart_needed, ["client.launcher_version", "limits"]);
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn a_reload_keeps_to_the_codes_the_running_obfuscation_can_send() {
        let path = scratch_file("running-layer", &example());
        let current = load(&path).expect("good file");
        let directory = directory_of(&current);
        let edited = example_with("obfuscation = true", "obfuscation = false").replace("code = 0", "code = 25");
        std::fs::write(&path, edited).expect("edit the file");
        let message = reload(&path, &current, &directory)
            .expect_err("code 25 is refused")
            .to_string();
        assert!(message.contains("obfuscation stays on until a restart"), "{message}");
        assert_eq!(directory.borrow().entries()[0].code, 0);
    }

    #[test]
    fn a_changed_log_asks_for_a_restart() {
        let path = scratch_file("log", &example());
        let current = load(&path).expect("good file");
        let directory = directory_of(&current);
        std::fs::write(&path, example_with("level = \"info\"", "level = \"debug\"")).expect("edit the file");
        let report = reload(&path, &current, &directory).expect("reload");
        assert_eq!(report.restart_needed, ["log"]);
    }

    #[test]
    fn a_changed_port_asks_for_a_restart() {
        let path = scratch_file("restart", &example());
        let current = load(&path).expect("good file");
        let directory = directory_of(&current);
        std::fs::write(&path, example_with("44405", "44406")).expect("edit the file");
        let report = reload(&path, &current, &directory).expect("reload");
        assert_eq!(report.restart_needed, ["client.listen"]);
    }
}
