use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use serde::Deserialize;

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
        }
    }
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
