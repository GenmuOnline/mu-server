//! The configuration file: read, checked as a whole, and turned into the world directory.

use std::net::SocketAddr;
use std::num::{NonZeroU8, NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::time::Duration;

use config::{ConsoleConfig, DatabaseConfig, LogConfig};
use protocol::WorldCode;
use protocol::profiles::custom_1_02_09::{HIGHEST_WORLD_CODE, MAX_CHARACTER_SLOTS};
use serde::Deserialize;

use crate::directory::FullWorlds;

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
    #[serde(default)]
    pub characters: CharactersConfig,
    #[serde(default)]
    pub item_history: ItemHistoryConfig,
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
    pub outbox_bytes: usize,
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
            outbox_bytes: 64 * 1024,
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
            outbox_bytes: config.outbox_bytes,
            requests_per_second: config.requests_per_second,
            first_request: Duration::from_secs(config.first_request_seconds),
            idle: Duration::from_secs(config.idle_seconds),
            write: Duration::from_secs(config.write_seconds),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldsConfig {
    pub panel_request_rows: NonZeroU8,
    /// Time allowed for the local world when both programs start together.
    pub startup_wait_seconds: u32,
    /// How often the list is read again from the database.
    pub refresh_seconds: NonZeroU64,
    /// A world that did not renew for longer than this shows as closed.
    pub seen_within_seconds: NonZeroU64,
    /// Let players reach a full world to reclaim their reserved places.
    pub allow_full_world_selection: bool,
}

impl WorldsConfig {
    pub(crate) fn full_worlds(self) -> FullWorlds {
        if self.allow_full_world_selection {
            FullWorlds::Selectable
        } else {
            FullWorlds::Unavailable
        }
    }
}

const PANEL_REQUEST_ROWS: NonZeroU8 = match NonZeroU8::new(8) {
    Some(rows) => rows,
    None => panic!("checked when compiling"),
};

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
            panel_request_rows: PANEL_REQUEST_ROWS,
            startup_wait_seconds: 5,
            refresh_seconds: REFRESH_SECONDS,
            seen_within_seconds: SEEN_WITHIN_SECONDS,
            allow_full_world_selection: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CharactersConfig {
    pub per_account: NonZeroU8,
    pub retention_days: NonZeroU32,
    pub purge_interval_seconds: NonZeroU32,
}

const CHARACTERS_PER_ACCOUNT: NonZeroU8 = match NonZeroU8::new(5) {
    Some(slots) => slots,
    None => panic!("checked when compiling"),
};

const RETENTION_DAYS: NonZeroU32 = match NonZeroU32::new(30) {
    Some(days) => days,
    None => panic!("checked when compiling"),
};

const PURGE_INTERVAL_SECONDS: NonZeroU32 = match NonZeroU32::new(24 * 60 * 60) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl Default for CharactersConfig {
    fn default() -> Self {
        Self {
            per_account: CHARACTERS_PER_ACCOUNT,
            retention_days: RETENTION_DAYS,
            purge_interval_seconds: PURGE_INTERVAL_SECONDS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItemHistoryConfig {
    pub retention_days: Retention,
    pub purge_interval_seconds: NonZeroU32,
    pub batch_rows: NonZeroU32,
    pub batch_pause_milliseconds: u32,
}

/// How long the item history is kept; `0` in the file means never delete it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u32")]
pub enum Retention {
    Days(NonZeroU32),
    Forever,
}

/// A century: far past any plan, and well inside what PostgreSQL can subtract from now.
const LONGEST_RETENTION_DAYS: u32 = 36_500;

impl TryFrom<u32> for Retention {
    type Error = String;

    fn try_from(days: u32) -> Result<Self, String> {
        match NonZeroU32::new(days) {
            None => Ok(Self::Forever),
            Some(days) if days.get() <= LONGEST_RETENTION_DAYS => Ok(Self::Days(days)),
            Some(days) => Err(format!(
                "retention_days is {days}, more than the {LONGEST_RETENTION_DAYS} allowed; use 0 to keep it forever"
            )),
        }
    }
}

const ITEM_HISTORY_RETENTION_DAYS: NonZeroU32 = match NonZeroU32::new(30) {
    Some(days) => days,
    None => panic!("checked when compiling"),
};

const ITEM_HISTORY_BATCH_ROWS: NonZeroU32 = match NonZeroU32::new(1_000) {
    Some(rows) => rows,
    None => panic!("checked when compiling"),
};

impl Default for ItemHistoryConfig {
    fn default() -> Self {
        Self {
            retention_days: Retention::Days(ITEM_HISTORY_RETENTION_DAYS),
            purge_interval_seconds: PURGE_INTERVAL_SECONDS,
            batch_rows: ITEM_HISTORY_BATCH_ROWS,
            batch_pause_milliseconds: 100,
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
    #[error("[characters] per_account is {0}, but the client has only {MAX_CHARACTER_SLOTS} character slots")]
    CharacterSlots(NonZeroU8),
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
    if usize::from(config.characters.per_account.get()) > MAX_CHARACTER_SLOTS {
        return Err(ConfigProblem::CharacterSlots(config.characters.per_account));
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
    fn full_world_selection_is_optional() {
        let old = example_with("allow_full_world_selection = false", "");
        let enabled = example_with(
            "allow_full_world_selection = false",
            "allow_full_world_selection = true",
        );
        assert!(!parse_text(&old).expect("old file").worlds.allow_full_world_selection);
        assert!(parse_text(&enabled).expect("enabled").worlds.allow_full_world_selection);
    }

    #[test]
    fn fills_in_the_default_limits() {
        let minimal = "[client]\nlisten = \"127.0.0.1:44405\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n";
        let config = parse_text(minimal).expect("minimal file");
        assert_eq!(config.limits.connections, 10_000);
        assert_eq!(config.limits.connections_per_address, 30);
        assert_eq!(config.limits.request_bytes, 64);
        assert_eq!(config.limits.outbox_bytes, 65_536);
        assert_eq!(config.limits.requests_per_second, 20);
        assert_eq!(config.limits.first_request_seconds, 30);
        assert_eq!(config.limits.idle_seconds, 180);
        assert_eq!(config.limits.write_seconds, 10);
    }

    #[test]
    fn logs_to_the_console_only_by_default() {
        let minimal = "[client]\nlisten = \"127.0.0.1:44405\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n";
        let config = parse_text(minimal).expect("minimal file");
        assert_eq!(config.log, LogConfig::default());
        assert!(config.log.directory.is_none());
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
    fn character_settings_reject_values_outside_the_supported_range() {
        for (field, value, problem) in [
            ("per_account", 0, "nonzero"),
            ("per_account", 6, "only 5 character slots"),
            ("retention_days", 0, "nonzero"),
            ("purge_interval_seconds", 0, "nonzero"),
        ] {
            let setting = example()
                .lines()
                .find(|line| line.starts_with(field))
                .expect("the example shows the setting")
                .to_owned();
            let text = example_with(&setting, &format!("{field} = {value}"));
            let message = message_of(&text);
            assert!(message.contains(problem), "{message}");
        }
    }

    #[test]
    fn item_history_settings_reject_values_outside_the_supported_range() {
        for (field, value, problem) in [
            ("retention_days", 36_501, "more than the 36500 allowed"),
            ("purge_interval_seconds", 0, "nonzero"),
            ("batch_rows", 0, "nonzero"),
        ] {
            let text = format!(
                "{}\n[item_history]\n{field} = {value}\n",
                example_without_item_history()
            );
            let message = message_of(&text);
            assert!(message.contains(problem), "{message}");
        }
    }

    #[test]
    fn item_history_is_kept_30_days_unless_told_to_keep_it_forever() {
        let default = parse_text(&example_without_item_history()).expect("the example loads");
        let forever = parse_text(&example_with(
            "retention_days = 30              # keep the record",
            "retention_days = 0 # keep the record",
        ))
        .expect("zero keeps it forever");
        assert_eq!(
            default.item_history.retention_days,
            Retention::Days(ITEM_HISTORY_RETENTION_DAYS)
        );
        assert_eq!(forever.item_history.retention_days, Retention::Forever);
    }

    fn example_without_item_history() -> String {
        let text = example();
        text.split("\n[item_history]")
            .next()
            .expect("the example has the section")
            .to_owned()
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

    #[test]
    fn operators_can_choose_a_nonempty_request_history() {
        let configured = example_with("panel_request_rows = 8", "panel_request_rows = 3");
        assert_eq!(parse_text(&configured).unwrap().worlds.panel_request_rows.get(), 3);
        assert!(parse_text(&example_with("panel_request_rows = 8", "panel_request_rows = 0")).is_err());
    }
}
