//! What the console prints about the world.

use std::net::SocketAddr;
use std::time::Duration;

use crate::config::WorldConfig;
use crate::registry::{Presence, Registration};

pub struct WorldState<'a> {
    pub world: &'a WorldConfig,
    pub listen: SocketAddr,
    pub registration: Registration,
    pub presence: Presence,
    pub stopping_in: Option<Duration>,
    pub lost_log_lines: usize,
}

pub fn describe_status(state: &WorldState<'_>) -> String {
    let world = state.world;
    let accepting = if state.presence.is_accepting_players {
        "accepting players"
    } else {
        "not accepting players"
    };
    let mut lines = vec![
        format!(
            "world {} \"{}\" at {}:{}{}",
            world.id,
            world.name,
            world.host,
            state.listen.port(),
            if world.listed { "" } else { " (hidden)" }
        ),
        format!("registration: {}", state.registration.describe()),
        format!(
            "players: {} of {}, {accepting}",
            state.presence.player_count, world.max_players
        ),
    ];
    if let Some(left) = state.stopping_in {
        lines.push(format!("stopping in {} s", left.as_secs()));
    }
    lines.push(format!("log lines lost: {}", state.lost_log_lines));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU32;

    fn world(listed: bool) -> WorldConfig {
        WorldConfig {
            id: 3,
            generation: "generations/season-1".into(),
            game_profile: "repack-1.02i".into(),
            staff_role_check_seconds: NonZeroU32::MIN,
            content_settings: None,
            vip_profile: None,
            required_vip: None,
            ground_item_lifetime_seconds: std::num::NonZeroU64::new(120).expect("not zero"),
            name: "Main".into(),
            host: "192.0.2.10".into(),
            max_players: NonZeroU32::new(1000).expect("not zero"),
            listed,
            pvp: false,
        }
    }

    fn state(world: &WorldConfig) -> WorldState<'_> {
        WorldState {
            world,
            listen: "0.0.0.0:55901".parse().expect("address"),
            registration: Registration::Registered,
            presence: Presence::CLOSED,
            stopping_in: None,
            lost_log_lines: 2,
        }
    }

    #[test]
    fn says_where_the_world_is_and_that_it_takes_nobody_yet() {
        let world = world(true);
        assert_eq!(
            describe_status(&state(&world)),
            "world 3 \"Main\" at 192.0.2.10:55901\nregistration: registered\n\
             players: 0 of 1000, not accepting players\nlog lines lost: 2"
        );
    }

    #[test]
    fn says_when_the_world_is_hidden_and_when_it_is_stopping() {
        let world = world(false);
        let state = WorldState {
            stopping_in: Some(Duration::from_secs(12)),
            ..state(&world)
        };
        let text = describe_status(&state);
        assert!(text.contains("(hidden)") && text.contains("stopping in 12 s"), "{text}");
    }
}
