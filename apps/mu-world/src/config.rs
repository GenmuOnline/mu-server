//! The configuration file: read and checked as a whole.

use std::fmt;
use std::net::SocketAddr;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use config::{ConsoleConfig, DatabaseConfig, LogConfig};
use protocol::TextEncoding;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{Hello, Login, Notice};
use protocol::profiles::custom_1_02_09::{DEFAULT_REFUSED_NAME_PARTS, MAX_CHARACTER_NAME_BYTES, NAME};
use serde::{Deserialize, Deserializer, de};
use toml::Spanned;

use crate::session::MAX_CONNECTIONS;

mod death;
mod declarations;
mod generation;
mod limits;
mod login;
mod moves;
mod presence;
mod stat_points;
mod vaults;

pub(crate) use death::DeathZenModuleConfig;
pub(crate) use generation::Content;
pub use generation::{GenerationError, ProfileProblem};
pub use limits::{LimitsConfig, MonsterExperienceLimits};
pub use login::LoginConfig;
pub use moves::{CommandsConfig, MoveConfig, StaffConfig, TravelConfig};
pub use presence::PresenceConfig;
pub(crate) use stat_points::StatPointsModuleConfig;
pub use vaults::VaultConfig;
pub(crate) use vaults::VaultFeeModuleConfig;

/// The maximum address length in the world address packet.
const HOST_BYTES: usize = 15;
const COUNTDOWN_PLACEHOLDER: &str = "{seconds}";
pub(crate) const FEE_PLACEHOLDER: &str = "{fee}";

#[cfg(test)]
mod startup_tests;

pub use declarations::RuleModule;

#[cfg(all(test, feature = "obfuscation"))]
pub(crate) use startup_tests::config_with_bundled_vault_fee;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(skip)]
    config_file: Option<PathBuf>,
    #[serde(skip)]
    declaration_lines: declarations::DeclarationLines,
    #[serde(deserialize_with = "world_table")]
    pub world: WorldConfig,
    pub client: ClientConfig,
    #[serde(default)]
    pub registry: RegistryConfig,
    #[serde(default)]
    pub shutdown: ShutdownConfig,
    #[serde(default)]
    pub supervision: crate::supervision::Supervision,
    #[serde(default)]
    pub limits: LimitsConfig,
    #[serde(default)]
    pub login: LoginConfig,
    #[serde(default)]
    pub presence: PresenceConfig,
    #[serde(default)]
    pub vaults: VaultConfig,
    #[serde(default)]
    pub(crate) death_zen_module: Option<DeathZenModuleConfig>,
    #[serde(default)]
    pub(crate) stat_points_module: Option<StatPointsModuleConfig>,
    #[serde(default)]
    pub commands: CommandsConfig,
    #[serde(default)]
    pub log: LogConfig,
    #[serde(default)]
    pub(crate) protocol_trace: Option<crate::protocol_trace::Settings>,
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
    /// Whether opposing players may fight on ordinary maps.
    pub pvp: bool,
    pub generation: PathBuf,
    pub game_profile: String,
    #[serde(deserialize_with = "staff_role_check_seconds")]
    pub staff_role_check_seconds: NonZeroU32,
    pub content_settings: Option<PathBuf>,
    pub vip_profile: Option<PathBuf>,
    pub required_vip: Option<String>,
    #[serde(default = "default_ground_item_lifetime")]
    pub ground_item_lifetime_seconds: NonZeroU64,
}

impl WorldConfig {
    pub(crate) fn game_profile_path(&self) -> PathBuf {
        self.generation
            .join("profiles")
            .join(format!("{}.toml", self.game_profile))
    }
}

fn staff_role_check_seconds<'de, D: Deserializer<'de>>(input: D) -> Result<NonZeroU32, D::Error> {
    let seconds = NonZeroU32::deserialize(input)?;
    if seconds.get() > 60 {
        return Err(de::Error::custom("must be at most 60 seconds"));
    }
    Ok(seconds)
}

fn world_table<'de, D: Deserializer<'de>>(input: D) -> Result<WorldConfig, D::Error> {
    struct WorldTable;

    impl<'de> de::Visitor<'de> for WorldTable {
        type Value = WorldConfig;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a [world] table")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<WorldConfig, A::Error> {
            WorldConfig::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }

    input.deserialize_map(WorldTable)
}

fn default_ground_item_lifetime() -> NonZeroU64 {
    login::nonzero_seconds(120)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub listen: SocketAddr,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default = "default_serial")]
    pub serial: String,
    #[serde(default)]
    pub obfuscation: bool,
    #[serde(default = "default_text_encoding", deserialize_with = "parse_text_encoding")]
    pub text_encoding: TextEncoding,
    #[serde(default, deserialize_with = "parse_name_parts")]
    refused_name_parts: Option<Spanned<NameParts>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum NameParts {
    Array(Vec<Option<String>>),
    WrongType,
}

fn parse_name_parts<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Spanned<NameParts>>, D::Error> {
    let value = Spanned::<toml::Value>::deserialize(deserializer)?;
    let span = value.span();
    let parts = match value.into_inner() {
        toml::Value::Array(values) => NameParts::Array(
            values
                .into_iter()
                .map(|value| match value {
                    toml::Value::String(part) => Some(part),
                    _ => None,
                })
                .collect(),
        ),
        _ => NameParts::WrongType,
    };
    Ok(Some(Spanned::new(span, parts)))
}

fn checked_protocol_name_parts(protocol: &str, parts: &[&str]) -> Result<Vec<String>, String> {
    parts
        .iter()
        .enumerate()
        .map(|(position, part)| {
            if let Some(reason) = invalid_name_part(part) {
                return Err(format!("protocol {protocol} refused_name_parts[{position}]: {reason}"));
            }
            Ok(part.to_ascii_lowercase())
        })
        .collect()
}

fn invalid_name_part(part: &str) -> Option<String> {
    if part.is_empty() {
        return Some("must not be empty".to_owned());
    }
    if part.trim_matches(' ').is_empty() {
        return Some("must not consist only of spaces".to_owned());
    }
    if !part.is_ascii() {
        return Some("must contain only ASCII".to_owned());
    }
    if part.bytes().any(|byte| byte.is_ascii_control()) {
        return Some("must not contain ASCII control bytes".to_owned());
    }
    if part.len() > MAX_CHARACTER_NAME_BYTES {
        return Some(format!("must be at most {MAX_CHARACTER_NAME_BYTES} bytes"));
    }
    None
}

fn default_version() -> String {
    "10209".to_owned()
}

fn default_serial() -> String {
    "MULORDSVERSAO102".to_owned()
}

const fn default_text_encoding() -> TextEncoding {
    TextEncoding::Windows1252
}

fn parse_text_encoding<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TextEncoding, D::Error> {
    let name = String::deserialize(deserializer)?;
    name.parse().map_err(de::Error::custom)
}

impl ClientConfig {
    fn check(&self) -> Result<(), ConfigProblem> {
        check_identifier("client.version", &self.version, Hello::VERSION_MAX_LENGTH)?;
        check_identifier("client.serial", &self.serial, Login::SERIAL_MAX_LENGTH)?;
        if self.obfuscation && !cfg!(feature = "obfuscation") {
            return Err(ConfigProblem::ObfuscationNotBuilt);
        }
        Ok(())
    }
    pub(crate) fn effective_refused_name_parts(&self, protocol: &str) -> Result<Vec<String>, String> {
        match self.refused_name_parts.as_ref().map(Spanned::get_ref) {
            Some(NameParts::Array(parts)) => Ok(parts.iter().flatten().cloned().collect()),
            Some(NameParts::WrongType) => unreachable!("world configuration was checked on load"),
            None if protocol == NAME => checked_protocol_name_parts(protocol, DEFAULT_REFUSED_NAME_PARTS),
            None => Ok(Vec::new()),
        }
    }

    fn normalize_name_parts(&mut self, text: &str) -> Result<(), ConfigProblem> {
        let Some(parts) = &mut self.refused_name_parts else {
            return Ok(());
        };
        let span = parts.span();
        let problem = |start, position, reason| {
            let line = 1 + text.get(..start).unwrap_or_default().matches('\n').count();
            ConfigProblem::InvalidClientNamePart { line, position, reason }
        };
        let NameParts::Array(values) = parts.get_mut() else {
            return Err(problem(span.start, None, "must be an array of text".to_owned()));
        };
        for (position, part) in values.iter_mut().enumerate() {
            let reason = match part {
                Some(part) => invalid_name_part(part),
                None => Some("must be text".to_owned()),
            };
            if let Some(reason) = reason {
                // Read the original array to locate the element in the world file.
                let offset = toml::de::ValueDeserializer::parse(&text[span.clone()])
                    .ok()
                    .and_then(|input| Vec::<Spanned<toml::Value>>::deserialize(input).ok())
                    .and_then(|items| items.get(position).map(|item| item.span().start))
                    .unwrap_or_default();
                return Err(problem(span.start + offset, Some(position), reason));
            }
            if let Some(part) = part {
                part.make_ascii_lowercase();
            }
        }
        Ok(())
    }
}

fn check_identifier(field: &'static str, identifier: &str, bytes: usize) -> Result<(), ConfigProblem> {
    if identifier.len() != bytes || !identifier.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        return Err(ConfigProblem::InvalidIdentifier { field, bytes });
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RegistryConfig {
    /// How often the world says in the database that it is alive.
    pub renew_seconds: NonZeroU64,
    /// Pause admissions after this long without a confirmed renewal.
    #[serde(default)]
    pub close_after_seconds: Option<NonZeroU64>,
    /// Another `mu-world` with the same number waits while this one renewed within this time.
    pub takeover_seconds: NonZeroU64,
}

const RENEW_SECONDS: NonZeroU64 = match NonZeroU64::new(10) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

const CLOSE_AFTER_SECONDS: NonZeroU64 = match NonZeroU64::new(30) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl RegistryConfig {
    pub(crate) fn close_after(self) -> Duration {
        // Older files can renew less often than the new default permits.
        let fallback = if self.renew_seconds >= CLOSE_AFTER_SECONDS {
            self.takeover_seconds
        } else {
            CLOSE_AFTER_SECONDS
        };
        Duration::from_secs(self.close_after_seconds.unwrap_or(fallback).get())
    }
}

const TAKEOVER_SECONDS: NonZeroU64 = match NonZeroU64::new(30) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl Default for RegistryConfig {
    fn default() -> Self {
        Self {
            renew_seconds: RENEW_SECONDS,
            close_after_seconds: Some(CLOSE_AFTER_SECONDS),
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
pub struct ShutdownConfig {
    /// `shutdown N` refuses a longer N.
    pub longest_countdown_seconds: NonZeroU64,
    pub timeout_seconds: NonZeroU64,
    pub notice: String,
    pub notice_last_seconds: u64,
}

const LONGEST_COUNTDOWN_SECONDS: NonZeroU64 = match NonZeroU64::new(3600) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

const SHUTDOWN_TIMEOUT_SECONDS: NonZeroU64 = match NonZeroU64::new(60) {
    Some(seconds) => seconds,
    None => panic!("checked when compiling"),
};

impl Default for ShutdownConfig {
    fn default() -> Self {
        Self {
            longest_countdown_seconds: LONGEST_COUNTDOWN_SECONDS,
            timeout_seconds: SHUTDOWN_TIMEOUT_SECONDS,
            notice: "Server shutdown in {seconds} s".to_owned(),
            notice_last_seconds: 10,
        }
    }
}

impl ShutdownConfig {
    pub fn longest_countdown(&self) -> Duration {
        Duration::from_secs(self.longest_countdown_seconds.get())
    }
}

pub(crate) fn countdown_notice(template: &str, seconds: u64) -> Notice {
    Notice {
        text: render_notice(template, COUNTDOWN_PLACEHOLDER, seconds),
    }
}

pub(crate) fn render_notice(template: &str, placeholder: &str, value: u64) -> String {
    template.replace(placeholder, &value.to_string())
}

fn check_notice_template(
    field: &'static str,
    template: &str,
    placeholder: &'static str,
    sample: u64,
    encoding: TextEncoding,
) -> Result<(), ConfigProblem> {
    if template.matches(placeholder).count() != 1 {
        return Err(ConfigProblem::NoticePlaceholder { field, placeholder });
    }
    check_notice(field, render_notice(template, placeholder, sample), encoding)
}

fn check_notice(field: &'static str, text: String, encoding: TextEncoding) -> Result<(), ConfigProblem> {
    if text.trim().is_empty() {
        return Err(ConfigProblem::EmptyNotice(field));
    }
    Notice { text }
        .write(encoding)
        .map_err(|source| ConfigProblem::InvalidNotice { field, source })?;
    Ok(())
}

/// What is wrong with the configuration, and in which file.
#[derive(thiserror::Error)]
#[error("{0}")]
pub struct ConfigError(String);

impl ConfigError {
    fn new(path: &Path, problem: impl fmt::Display) -> Self {
        Self(format!("{}: {problem}", content::diagnostic_path(path)))
    }
}

impl fmt::Debug for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

#[derive(thiserror::Error)]
pub enum ConfigProblem {
    #[error("cannot read it: {0}")]
    Read(#[source] std::io::Error),
    #[error("{}", content::diagnostic_toml(.0))]
    Parse(toml::de::Error),
    #[error("world.id is {0}: a world number is 0 or more")]
    NegativeWorldId(i16),
    #[error("world.name is empty")]
    EmptyName,
    #[error("world.game_profile: {0}")]
    InvalidGameProfile(#[source] content::ContentError),
    #[error("world.host {host:?} is {bytes} bytes: the client reads 1 to {HOST_BYTES}")]
    HostLength { host: String, bytes: usize },
    #[error("world.host {0:?} must contain only graphic ASCII characters")]
    InvalidHostCharacters(String),
    #[error(
        "registry.takeover_seconds ({takeover}) must be longer than registry.renew_seconds ({renew}), \
         or a world that is alive could be taken between two renewals"
    )]
    TakeoverTooShort { takeover: u64, renew: u64 },
    #[error("registry.close_after_seconds must be longer than registry.renew_seconds")]
    AdmissionTooShort,
    #[error("{field} must be exactly {bytes} printable ASCII bytes")]
    InvalidIdentifier { field: &'static str, bytes: usize },
    #[error("client.obfuscation is on but this build has no obfuscation")]
    ObfuscationNotBuilt,
    #[error("client.refused_name_parts{index}: {reason}",
        index = .position.map(|position| format!("[{position}]")).unwrap_or_default()
    )]
    InvalidClientNamePart {
        line: usize,
        position: Option<usize>,
        reason: String,
    },
    #[error("{field} must contain exactly one {placeholder} placeholder")]
    NoticePlaceholder {
        field: &'static str,
        placeholder: &'static str,
    },
    #[error("{0} is empty")]
    EmptyNotice(&'static str),
    #[error("{field}: {source}")]
    InvalidNotice {
        field: &'static str,
        #[source]
        source: WriteError,
    },
    #[error("limits.listen_backlog is {0}: listen accepts at most {max} pending connections", max = i32::MAX)]
    ListenBacklogTooLarge(u32),
    #[error("limits.connections is {0}: the profile supports at most {MAX_CONNECTIONS} connections")]
    TooManyConnections(usize),
    #[error("{reason}")]
    ReceiptBudget { line: usize, reason: String },
    #[error("vaults.extra_count is {0}: PostgreSQL supports positions only through {max}", max = i16::MAX)]
    TooManyVaults(u16),
    #[error("vaults.fee_module and vaults.withdrawal_fee_zen cannot both be set")]
    ConflictingVaultFees,
    #[error("vaults.withdrawal_fee_zen is {fee}: maximum is {maximum}")]
    VaultFeeTooLarge { fee: u32, maximum: u32 },
    #[error("login.concurrent_password_checks is {0}: it exceeds the supported limit")]
    TooManyPasswordChecks(usize),
    #[error("login.database_notice is empty")]
    EmptyDatabaseNotice,
    #[error("login.database_notice: {0}")]
    InvalidDatabaseNotice(#[source] WriteError),
    #[error("presence.duplicate_notice: {0}")]
    InvalidDuplicateNotice(#[source] WriteError),
    #[error("presence.duplicate_notice is empty")]
    EmptyDuplicateNotice,
    #[error("{field} exceeds the clock's supported duration")]
    ClockDuration { field: &'static str },
}

// TOML's Debug includes the entire document, even comments.
impl fmt::Debug for ConfigProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

// Keep the original span without exposing the unsanitized excerpt as an error source.
impl From<toml::de::Error> for ConfigProblem {
    fn from(error: toml::de::Error) -> Self {
        Self::Parse(error)
    }
}

impl Config {
    /// Where it was read from, to read it again while the world runs.
    pub(crate) fn file(&self) -> Option<&Path> {
        self.config_file.as_deref()
    }
}

pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|error| ConfigError::new(path, ConfigProblem::Read(error)))?;
    let mut config = parse(&text).map_err(|problem| match problem {
        ConfigProblem::Parse(error) => ConfigError::new(path, content::diagnostic_toml_in(&error, &text)),
        ConfigProblem::ReceiptBudget { line, reason } => {
            ConfigError(format!("{}:{line}: {reason}", content::diagnostic_path(path)))
        }
        ConfigProblem::InvalidClientNamePart { line, .. } => {
            ConfigError(format!("{}:{line}: {problem}", content::diagnostic_path(path)))
        }
        other => ConfigError::new(path, other),
    })?;
    config.config_file = Some(path.to_owned());
    config.declaration_lines = declarations::DeclarationLines::read(&text);
    if let Some(directory) = path.parent() {
        config.world.generation = directory.join(config.world.generation);
        config.world.content_settings = config.world.content_settings.map(|settings| directory.join(settings));
        config.world.vip_profile = config.world.vip_profile.map(|profile| directory.join(profile));
        config.commands.resolve_paths(directory);
        if let Some(trace) = &mut config.protocol_trace {
            trace.directory = directory.join(&trace.directory);
        }
        config.vaults.resolve_paths(directory);
        if let Some(rule) = &mut config.death_zen_module {
            rule.path = directory.join(&rule.path);
        }
        if let Some(rule) = &mut config.stat_points_module {
            rule.path = directory.join(&rule.path);
        }
    }
    Ok(config)
}

fn parse(text: &str) -> Result<Config, ConfigProblem> {
    let mut config: Config = toml::from_str(text)?;
    config.client.normalize_name_parts(text)?;
    check(&config, text)?;
    Ok(config)
}

fn check(config: &Config, text: &str) -> Result<(), ConfigProblem> {
    check_world(&config.world)?;
    check_vaults(config)?;
    check_registry(&config.registry)?;
    presence::check_receipts(config, text)?;
    config.client.check()?;
    config.login.check(config.client.text_encoding)?;
    if config.presence.duplicate_notice.trim().is_empty() {
        return Err(ConfigProblem::EmptyDuplicateNotice);
    }
    Notice {
        text: config.presence.duplicate_notice.clone(),
    }
    .write(config.client.text_encoding)
    .map_err(ConfigProblem::InvalidDuplicateNotice)?;
    check_notice_template(
        "shutdown.notice",
        &config.shutdown.notice,
        COUNTDOWN_PLACEHOLDER,
        config.shutdown.longest_countdown_seconds.get(),
        config.client.text_encoding,
    )?;
    check_notice_template(
        "presence.leave_notice",
        &config.presence.leave_notice,
        COUNTDOWN_PLACEHOLDER,
        config.presence.leave_seconds.get(),
        config.client.text_encoding,
    )?;
    let backlog = config.limits.listen_backlog.get();
    if i32::try_from(backlog).is_err() {
        return Err(ConfigProblem::ListenBacklogTooLarge(backlog));
    }
    let connections = config.limits.connections.get();
    if connections > MAX_CONNECTIONS {
        return Err(ConfigProblem::TooManyConnections(connections));
    }
    check_clock_durations(config)?;
    Ok(())
}

fn check_vaults(config: &Config) -> Result<(), ConfigProblem> {
    if i16::try_from(config.vaults.extra_count).is_err() {
        return Err(ConfigProblem::TooManyVaults(config.vaults.extra_count));
    }
    if config.vaults.fee_module.is_some() && config.vaults.withdrawal_fee_zen.is_some() {
        return Err(ConfigProblem::ConflictingVaultFees);
    }
    if let Some(fee) = config.vaults.withdrawal_fee_zen
        && fee > game::MAX_CARRIED_ZEN
    {
        return Err(ConfigProblem::VaultFeeTooLarge {
            fee,
            maximum: game::MAX_CARRIED_ZEN,
        });
    }
    check_notice_template(
        "vaults.fee_notice",
        &config.vaults.fee_notice,
        FEE_PLACEHOLDER,
        u64::from(u32::MAX),
        config.client.text_encoding,
    )?;
    check_notice(
        "vaults.locked_notice",
        config.vaults.locked_notice.clone(),
        config.client.text_encoding,
    )?;
    Ok(())
}

fn check_clock_durations(config: &Config) -> Result<(), ConfigProblem> {
    let now = Instant::now();
    let presence = crate::presence::PresenceLimits::from(config);
    for (field, duration) in [
        (
            "world.ground_item_lifetime_seconds",
            Duration::from_secs(config.world.ground_item_lifetime_seconds.get()),
        ),
        (
            "supervision.watchdog_seconds",
            Duration::from_secs(config.supervision.watchdog_seconds.get()),
        ),
        (
            "supervision.crash_drain_seconds",
            Duration::from_secs(config.supervision.crash_drain_seconds.get()),
        ),
        (
            "registry.renew_seconds",
            Duration::from_secs(config.registry.renew_seconds.get()),
        ),
        ("registry.close_after_seconds", config.registry.close_after()),
        (
            "shutdown.timeout_seconds",
            Duration::from_secs(config.shutdown.timeout_seconds.get()),
        ),
        (
            "limits.turn_milliseconds",
            Duration::from_millis(config.limits.turn_milliseconds.get()),
        ),
        (
            "limits.first_request_seconds",
            Duration::from_secs(config.limits.first_request_seconds),
        ),
        ("presence.ping_wait_seconds", presence.ping_wait),
        ("presence.world_stale_seconds", presence.world_stale_after),
        ("presence.reconnect_seconds", presence.reconnect_grace),
        (
            "presence.leave_seconds",
            Duration::from_secs(config.presence.leave_seconds.get()),
        ),
        ("presence.safe_zone_seconds", presence.safe_zone_grace),
        ("presence.save_interval_seconds", presence.save_interval),
        ("login.timeout_seconds", config.login.timeout()),
        ("login.failure_window_seconds", config.login.failure_window()),
        (
            "database.acquire_seconds",
            Duration::from_secs(config.database.acquire_seconds.get()),
        ),
        ("limits.idle_seconds", Duration::from_secs(config.limits.idle_seconds)),
        ("limits.write_seconds", Duration::from_secs(config.limits.write_seconds)),
    ] {
        // Interval scheduling also needs room for the next tick.
        if now.checked_add(duration.saturating_mul(2)).is_none() {
            return Err(ConfigProblem::ClockDuration { field });
        }
    }
    Ok(())
}

fn check_world(world: &WorldConfig) -> Result<(), ConfigProblem> {
    if world.id < 0 {
        return Err(ConfigProblem::NegativeWorldId(world.id));
    }
    if world.name.trim().is_empty() {
        return Err(ConfigProblem::EmptyName);
    }
    content::validate_game_profile_name(&world.game_profile).map_err(ConfigProblem::InvalidGameProfile)?;
    if world.host.is_empty() || world.host.len() > HOST_BYTES {
        return Err(ConfigProblem::HostLength {
            host: world.host.clone(),
            bytes: world.host.len(),
        });
    }
    if !world.host.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(ConfigProblem::InvalidHostCharacters(world.host.clone()));
    }
    Ok(())
}

fn check_registry(registry: &RegistryConfig) -> Result<(), ConfigProblem> {
    if registry.takeover_seconds <= registry.renew_seconds {
        return Err(ConfigProblem::TakeoverTooShort {
            takeover: registry.takeover_seconds.get(),
            renew: registry.renew_seconds.get(),
        });
    }
    if registry.close_after().as_secs() <= registry.renew_seconds.get() {
        return Err(ConfigProblem::AdmissionTooShort);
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

    fn parse_example(text: &str) -> Result<Config, ConfigProblem> {
        if cfg!(feature = "obfuscation") {
            parse(text)
        } else {
            parse(&text.replace("obfuscation = true", "obfuscation = false"))
        }
    }

    fn message_of(text: &str) -> String {
        parse_example(text).expect_err("the file must be rejected").to_string()
    }

    #[test]
    fn admission_waits_longer_than_the_renewal_interval() {
        let short = example_with("close_after_seconds = 30", "close_after_seconds = 10");
        let rejected = message_of(&short);
        assert!(
            rejected.contains("registry.close_after_seconds") && rejected.contains("registry.renew_seconds"),
            "{rejected}"
        );
    }

    #[test]
    fn the_example_and_older_files_close_after_thirty_seconds() {
        for settings in [EXAMPLE.to_owned(), example_with("close_after_seconds = 30", "")] {
            assert_eq!(
                parse_example(&settings).unwrap().registry.close_after(),
                Duration::from_secs(30)
            );
        }
    }

    #[test]
    fn an_old_world_with_slow_renewals_does_not_close_between_heartbeats() {
        let settings = example_with("close_after_seconds = 30", "")
            .replace("renew_seconds = 10", "renew_seconds = 60")
            .replace("takeover_seconds = 30", "takeover_seconds = 120");
        assert_eq!(
            parse_example(&settings).unwrap().registry.close_after(),
            Duration::from_secs(120)
        );
    }

    #[test]
    fn ground_item_lifetime_defaults_for_older_files_and_can_be_configured() {
        for settings in [
            EXAMPLE.to_owned(),
            example_with("ground_item_lifetime_seconds = 120", ""),
        ] {
            assert_eq!(
                parse_example(&settings)
                    .unwrap()
                    .world
                    .ground_item_lifetime_seconds
                    .get(),
                120
            );
        }
        let settings = example_with(
            "ground_item_lifetime_seconds = 120",
            "ground_item_lifetime_seconds = 45",
        );
        assert_eq!(
            parse_example(&settings)
                .unwrap()
                .world
                .ground_item_lifetime_seconds
                .get(),
            45
        );
        let settings = example_with("ground_item_lifetime_seconds = 120", "ground_item_lifetime_seconds = 0");
        assert!(parse_example(&settings).is_err());
    }

    fn receipt_example_lines() -> impl Iterator<Item = &'static str> {
        EXAMPLE.lines().filter(|line| {
            !line.trim_start_matches("# ").starts_with("receipt_") && !line.starts_with("saved_skill_diagnostic_rows")
        })
    }

    fn receipt_file(floor: Option<&str>, resend: Option<&str>) -> Result<Config, ConfigError> {
        let folder = crate::measurement::new_folder(&std::env::temp_dir(), "mu-receipt-config").expect("test folder");
        let path = folder.join("world.toml");
        let settings = receipt_example_lines().collect::<Vec<_>>().join("\n");
        let floor = floor.map_or_else(String::new, |seconds| {
            format!("receipt_retention_floor_seconds = {seconds}\n")
        });
        let resend = resend.map_or_else(String::new, |seconds| format!("receipt_resend_seconds = {seconds}\n"));
        let settings = settings.replace("[presence]", &format!("[presence]\n{floor}{resend}"));
        let settings = if cfg!(feature = "obfuscation") {
            settings
        } else {
            settings.replace("obfuscation = true", "obfuscation = false")
        };
        std::fs::write(&path, settings).expect("write receipt settings");
        let config = load(&path);
        std::fs::remove_dir_all(folder).expect("remove receipt settings");
        config
    }

    fn receipt_problem(floor: &str, resend: Option<&str>, key: &str, keys: &[&str]) {
        let Err(error) = receipt_file(Some(floor), resend) else {
            panic!("loaded receipt floor {floor} with resend {resend:?}");
        };
        let message = error.to_string();
        let section = receipt_example_lines()
            .enumerate()
            .find(|(_, line)| *line == "[presence]")
            .expect("presence section")
            .0;
        let line = if key == "receipt_resend_seconds" {
            section + 3
        } else {
            section + 2
        };
        assert!(message.contains(&format!("world.toml:{line}: ")), "{message}");
        for full_key in keys {
            assert!(message.contains(full_key), "{message}");
        }
    }

    const FLOOR: &str = "presence.receipt_retention_floor_seconds";
    const RESEND: &str = "presence.receipt_resend_seconds";
    const ACQUIRE: &str = "database.acquire_seconds";

    #[test]
    fn a_resend_near_receipt_expiration_is_refused_at_its_declaration() {
        receipt_problem(
            "86400",
            Some("86399"),
            "receipt_resend_seconds",
            &[FLOOR, RESEND, ACQUIRE],
        );
    }

    #[test]
    fn a_receipt_floor_shorter_than_a_write_is_refused_at_its_declaration() {
        receipt_problem("2", Some("1"), "receipt_retention_floor_seconds", &[FLOOR, ACQUIRE]);
    }

    #[test]
    fn a_shorter_floor_alone_names_the_inherited_resend_that_does_not_fit() {
        receipt_problem(
            "600",
            None,
            "receipt_retention_floor_seconds",
            &[FLOOR, RESEND, ACQUIRE],
        );
    }

    #[test]
    fn the_location_of_an_unsupported_floor_survives_config_validation() {
        receipt_problem("86401", None, "receipt_retention_floor_seconds", &[FLOOR]);
    }

    #[test]
    fn the_default_receipt_budget_reserves_time_for_the_final_write() {
        let config = receipt_file(None, None).expect("the operational defaults are safe");
        let limits = crate::presence::PresenceLimits::from(&config);
        assert_eq!(limits.receipt_retention_floor.as_secs(), 86_400);
        assert_eq!(limits.receipt_resend.as_secs(), 43_195);
        assert_eq!(config.limits.saved_skill_diagnostic_rows.get(), 20);
    }

    #[test]
    fn a_resend_and_its_database_timeout_can_use_exactly_half_the_floor() {
        let config = receipt_file(Some("600"), Some("295")).expect("295 seconds plus 5 fits a 600-second floor");
        assert_eq!(
            crate::presence::PresenceLimits::from(&config).receipt_resend.as_secs(),
            295
        );
        receipt_problem("600", Some("296"), "receipt_resend_seconds", &[FLOOR, RESEND, ACQUIRE]);
    }

    #[test]
    fn accepts_receipt_windows_and_the_saved_skill_diagnostic_limit() {
        let text = EXAMPLE
            .replacen(
                "receipt_retention_floor_seconds = 86400",
                "receipt_retention_floor_seconds = 600",
                1,
            )
            .replacen("# receipt_resend_seconds = 43195", "receipt_resend_seconds = 240", 1)
            .replacen("saved_skill_diagnostic_rows = 20", "saved_skill_diagnostic_rows = 2", 1);
        let config = parse_example(&text).expect("a world may set shorter receipt windows and limit skill diagnostics");
        assert_eq!(config.presence.receipt_retention_floor_seconds.get(), 600);
        assert_eq!(config.presence.receipt_resend_seconds.map(NonZeroU64::get), Some(240));
        assert_eq!(config.limits.saved_skill_diagnostic_rows.get(), 2);

        let too_long = message_of(&text.replace(
            "receipt_retention_floor_seconds = 600",
            "receipt_retention_floor_seconds = 86401",
        ));
        assert!(
            too_long.contains("presence.receipt_retention_floor_seconds"),
            "{too_long}"
        );
        let equal = message_of(&text.replace("receipt_resend_seconds = 240", "receipt_resend_seconds = 600"));
        assert!(equal.contains("presence.receipt_resend_seconds"), "{equal}");
        let no_rows = message_of(&text.replace("saved_skill_diagnostic_rows = 2", "saved_skill_diagnostic_rows = 0"));
        assert!(no_rows.contains("saved_skill_diagnostic_rows"), "{no_rows}");
    }

    #[test]
    fn reads_the_example() {
        let config = parse_example(EXAMPLE).expect("the example loads");
        assert_eq!(config.world.id, 0);
        assert_eq!(config.world.host, "192.0.2.10");
        assert_eq!(config.client.listen.port(), 55901);
        assert_eq!(config.login, LoginConfig::default());
        assert_eq!(config.registry, RegistryConfig::default());
        assert_eq!(config.registry.renew_seconds.get(), 10);
        assert_eq!(config.registry.takeover_seconds.get(), 30);
        assert_eq!(config.shutdown, ShutdownConfig::default());
        assert_eq!(config.shutdown.longest_countdown(), Duration::from_secs(3600));
    }

    #[test]
    fn announces_what_the_file_says() {
        let announced = storage::WorldAnnouncement::from(&parse_example(EXAMPLE).expect("the example loads"));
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
        assert!(parse_example(&example_with("192.0.2.10", "255.255.255.255")).is_ok());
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
    fn rejects_a_non_ascii_world_host() {
        let message = message_of(&example_with("192.0.2.10", "mú.example"));
        assert!(message.contains("world.host") && message.contains("ASCII"), "{message}");
    }

    #[test]
    fn rejects_world_hosts_with_spaces_or_control_characters() {
        for host in ["192.0.2.10 ", "192.0.2.\\t10", "192.0.2.\\u007F10"] {
            let message = message_of(&example_with("192.0.2.10", host));
            assert!(
                message.contains("world.host") && message.contains("graphic ASCII"),
                "{message}"
            );
        }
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
        let minimal = "[world]\nid = 1\nname = \"Two\"\nhost = \"192.0.2.10\"\nmax_players = 10\nlisted = false\npvp = false\n\
                       generation = \"../generations/season-1\"\ngame_profile = \"repack-1.02i\"\nstaff_role_check_seconds = 10\n\n\
                       [client]\nlisten = \"127.0.0.1:55902\"\n";
        let config = parse(minimal).expect("minimal file");
        assert_eq!(config.login, LoginConfig::default());
        assert_eq!(config.registry, RegistryConfig::default());
        assert_eq!(config.shutdown, ShutdownConfig::default());
        assert_eq!(config.log, LogConfig::default());
        assert_eq!(config.console, ConsoleConfig::default());
        assert_eq!(config.database, DatabaseConfig::default());
    }

    #[test]
    fn rejects_a_login_notice_the_client_cannot_read() {
        let ascii = example_with("text_encoding = \"windows-1252\"", "text_encoding = \"ascii\"");
        let text = ascii.replace(
            "The database cannot check your account right now",
            "Sesión no disponible",
        );
        let message = message_of(&text);
        assert!(
            message.contains("login.database_notice") && message.contains("ascii"),
            "{message}"
        );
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
