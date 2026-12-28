use std::num::{NonZeroU16, NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use serde::{Deserialize, Deserializer, de};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    pub listen_backlog: NonZeroU32,
    pub connections: NonZeroUsize,
    pub connections_per_address: usize,
    pub request_bytes: usize,
    pub outbox_bytes: usize,
    pub requests_per_second: u32,
    pub first_request_seconds: u64,
    pub idle_seconds: u64,
    pub write_seconds: u64,
    pub pending_messages_per_player: NonZeroUsize,
    pub messages_per_player_per_turn: NonZeroUsize,
    pub turn_milliseconds: NonZeroU64,
    pub trade_invite_seconds: NonZeroU64,
    pub trade_offer_zen_max: u32,
    #[serde(deserialize_with = "trade_balance")]
    pub trade_balance_max: u32,
    #[serde(deserialize_with = "ground_capacity")]
    pub ground_items_per_map: u16,
    pub saved_skill_diagnostic_rows: NonZeroU16,
    pub monster_experience: MonsterExperienceLimits,
}

/// Budget of the world's experience rule.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MonsterExperienceLimits {
    pub source_bytes: NonZeroUsize,
    pub memory_bytes: NonZeroUsize,
    /// One deadline to compile and register, and another for each evaluation.
    pub execution_milliseconds: NonZeroU64,
    /// Kills that may wait for the worker.
    pub queue_capacity: NonZeroUsize,
    /// From the death until it is closed without experience, queue included.
    pub proposal_milliseconds: NonZeroU64,
    /// Deaths the world awaits at once; a further one gets no experience.
    pub pending_capacity: NonZeroUsize,
}

impl Default for MonsterExperienceLimits {
    fn default() -> Self {
        Self {
            source_bytes: NonZeroUsize::new(64 * 1024).unwrap_or(NonZeroUsize::MIN),
            memory_bytes: NonZeroUsize::new(4 * 1024 * 1024).unwrap_or(NonZeroUsize::MIN),
            execution_milliseconds: NonZeroU64::new(200).unwrap_or(NonZeroU64::MIN),
            queue_capacity: NonZeroUsize::new(256).unwrap_or(NonZeroUsize::MIN),
            proposal_milliseconds: NonZeroU64::new(200).unwrap_or(NonZeroU64::MIN),
            pending_capacity: NonZeroUsize::new(1024).unwrap_or(NonZeroUsize::MIN),
        }
    }
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            listen_backlog: const {
                match NonZeroU32::new(1024) {
                    Some(value) => value,
                    None => panic!("checked when compiling"),
                }
            },
            connections: const {
                match NonZeroUsize::new(10_000) {
                    Some(value) => value,
                    None => panic!("checked when compiling"),
                }
            },
            connections_per_address: 30,
            request_bytes: 8_192,
            outbox_bytes: 64 * 1024,
            requests_per_second: 50,
            first_request_seconds: 30,
            idle_seconds: 60,
            write_seconds: 10,
            pending_messages_per_player: const {
                match NonZeroUsize::new(50) {
                    Some(value) => value,
                    None => panic!("checked when compiling"),
                }
            },
            messages_per_player_per_turn: const {
                match NonZeroUsize::new(20) {
                    Some(value) => value,
                    None => panic!("checked when compiling"),
                }
            },
            turn_milliseconds: const {
                match NonZeroU64::new(50) {
                    Some(value) => value,
                    None => panic!("checked when compiling"),
                }
            },
            trade_invite_seconds: NonZeroU64::new(5).unwrap_or(NonZeroU64::MIN),
            trade_offer_zen_max: 100_000_000,
            trade_balance_max: game::MAX_CARRIED_ZEN,
            ground_items_per_map: 300,
            saved_skill_diagnostic_rows: NonZeroU16::MIN.saturating_add(19),
            monster_experience: MonsterExperienceLimits::default(),
        }
    }
}

fn trade_balance<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let balance = u32::deserialize(deserializer)?;
    if balance > game::MAX_CARRIED_ZEN {
        return Err(de::Error::custom(format!(
            "trade_balance_max cannot exceed {}",
            game::MAX_CARRIED_ZEN
        )));
    }
    Ok(balance)
}

fn ground_capacity<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    let capacity = u16::deserialize(deserializer)?;
    if !(1..=1000).contains(&capacity) {
        return Err(de::Error::custom("ground_items_per_map must be between 1 and 1000"));
    }
    Ok(capacity)
}

impl From<&LimitsConfig> for runtime::Limits {
    fn from(config: &LimitsConfig) -> Self {
        Self {
            connections: config.connections.get(),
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

#[cfg(test)]
mod tests {
    use super::LimitsConfig;

    #[test]
    fn trade_balance_cannot_exceed_the_carried_zen_limit() {
        let maximum = game::MAX_CARRIED_ZEN;
        assert_eq!(LimitsConfig::default().trade_balance_max, maximum);
        let at_maximum = format!("trade_balance_max = {maximum}");
        assert_eq!(
            toml::from_str::<LimitsConfig>(&at_maximum).unwrap().trade_balance_max,
            maximum
        );
        let above_maximum = format!("trade_balance_max = {}", maximum + 1);
        assert!(toml::from_str::<LimitsConfig>(&above_maximum).is_err());
    }

    #[test]
    fn ground_capacity_stays_within_the_client_key_range() {
        assert_eq!(toml::from_str::<LimitsConfig>("").unwrap().ground_items_per_map, 300);
        assert_eq!(
            toml::from_str::<LimitsConfig>("ground_items_per_map = 1000")
                .unwrap()
                .ground_items_per_map,
            1000
        );
        assert!(toml::from_str::<LimitsConfig>("ground_items_per_map = 1001").is_err());
        assert!(toml::from_str::<LimitsConfig>("ground_items_per_map = 0").is_err());
    }
}
