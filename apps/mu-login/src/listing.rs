//! Turns what the database says about the worlds into what a client sees: open, full or closed, with its load.

use std::time::Duration;

use protocol::WorldCode;
use storage::ListedWorld;
use tokio::time::Instant;

use crate::directory::{Directory, FullWorlds, World, WorldState};

const FULL_PERCENT: u64 = 100;
const HIGHEST_OPEN_LOAD: u8 = 99;

#[derive(Debug, Clone, Copy)]
pub struct ListingRules {
    pub seen_within: Duration,
    /// A world above it cannot be shown to this client.
    pub highest_code: WorldCode,
    pub full_worlds: FullWorlds,
}

pub struct Listing {
    pub directory: Directory,
    /// Worlds with a code this client cannot choose.
    pub skipped: Vec<i16>,
    /// Worlds whose address cannot be sent to the client.
    pub skipped_for_address: Vec<i16>,
    /// The last age of this read at which all selectable worlds still have a current heartbeat.
    pub(crate) valid_through: Option<Duration>,
}

/// The age includes the time spent waiting for the database to answer.
pub fn listing_of(worlds: &[ListedWorld], read_at: Instant, now: Instant, rules: &ListingRules) -> Listing {
    let extra_age = now.duration_since(read_at);
    let mut shown = Vec::new();
    let mut skipped = Vec::new();
    let mut skipped_for_address = Vec::new();
    let mut valid_through: Option<Duration> = None;
    for world in worlds {
        let Some(code) = code_of(world, rules) else {
            skipped.push(world.id.number());
            continue;
        };
        if !world.address.bytes().all(|byte| byte.is_ascii_graphic()) {
            skipped_for_address.push(world.id.number());
            continue;
        }
        let state = match current_through(world, rules.seen_within).filter(|age| *age >= extra_age) {
            Some(age) => {
                valid_through = Some(valid_through.unwrap_or(age).min(age));
                load_state(world)
            }
            None => WorldState::Closed,
        };
        shown.push(world_of(world, code, state));
    }
    Listing {
        directory: Directory::with_full_world_selection(shown, rules.full_worlds, Some(read_at)),
        skipped,
        skipped_for_address,
        valid_through,
    }
}

fn code_of(world: &ListedWorld, rules: &ListingRules) -> Option<WorldCode> {
    let code = WorldCode::new(u16::try_from(world.id.number()).ok()?);
    (code <= rules.highest_code).then_some(code)
}

fn world_of(world: &ListedWorld, code: WorldCode, state: WorldState) -> World {
    World {
        code,
        name: world.name.clone(),
        host: world.address.clone(),
        port: world.port,
        state,
        visible: world.is_listed,
    }
}

fn current_through(world: &ListedWorld, seen_within: Duration) -> Option<Duration> {
    if !world.is_accepting_players {
        return None;
    }
    seen_within.checked_sub(Duration::from_secs(u64::from(world.seconds_since_seen?)))
}

fn load_state(world: &ListedWorld) -> WorldState {
    if world.player_count >= world.max_players {
        WorldState::Full
    } else {
        WorldState::Open { load: load_of(world) }
    }
}

/// Keep open worlds selectable even when the load is near the client limit.
fn load_of(world: &ListedWorld) -> u8 {
    let share = u64::from(world.player_count) * FULL_PERCENT / u64::from(world.max_players.max(1));
    u8::try_from(share).unwrap_or(HIGHEST_OPEN_LOAD).min(HIGHEST_OPEN_LOAD)
}

#[cfg(test)]
mod tests {
    use storage::WorldId;

    use super::*;

    const RULES: ListingRules = ListingRules {
        seen_within: Duration::from_secs(30),
        highest_code: WorldCode::new(20),
        full_worlds: FullWorlds::Unavailable,
    };

    fn listing_after(worlds: &[ListedWorld], age: Duration, rules: &ListingRules) -> Listing {
        let read_at = Instant::now();
        listing_of(worlds, read_at, read_at + age, rules)
    }

    fn listed(number: i16, player_count: u32, max_players: u32, seconds: Option<u32>) -> ListedWorld {
        ListedWorld {
            run: None,
            id: WorldId::new(number),
            name: format!("World {number}"),
            address: "192.0.2.10".to_owned(),
            port: 55901,
            player_count,
            max_players,
            is_listed: true,
            is_accepting_players: true,
            seconds_since_seen: seconds,
        }
    }

    fn state_after(world: ListedWorld, extra_age: Duration) -> WorldState {
        let listing = listing_after(&[world], extra_age, &RULES);
        listing.directory.worlds()[0].state
    }

    fn state(world: ListedWorld) -> WorldState {
        state_after(world, Duration::ZERO)
    }

    #[test]
    fn a_world_seen_30_seconds_ago_is_open_and_at_31_closed() {
        assert!(matches!(state(listed(0, 0, 100, Some(30))), WorldState::Open { .. }));
        assert_eq!(state(listed(0, 0, 100, Some(31))), WorldState::Closed);
    }

    #[test]
    fn a_world_that_never_renewed_is_closed() {
        assert_eq!(state(listed(0, 0, 100, None)), WorldState::Closed);
    }

    #[test]
    fn a_world_that_does_not_accept_players_is_closed() {
        let world = ListedWorld {
            is_accepting_players: false,
            ..listed(0, 0, 100, Some(1))
        };
        assert_eq!(state(world), WorldState::Closed);
    }

    #[test]
    fn a_world_with_no_place_left_is_full() {
        assert_eq!(state(listed(0, 200, 200, Some(1))), WorldState::Full);
    }

    const ALLOW_FULL: ListingRules = ListingRules {
        full_worlds: FullWorlds::Selectable,
        ..RULES
    };

    #[test]
    fn each_heartbeat_stays_valid_through_its_own_deadline() {
        let worlds = [listed(0, 10, 10, Some(27)), listed(1, 5, 20, Some(25))];
        let first = Duration::from_secs(3);
        let second = Duration::from_secs(5);
        let step = Duration::from_nanos(1);
        for (age, valid_through, loads) in [
            (first, Some(first), [99, 25]),
            (first + step, Some(second), [128, 25]),
            (second + step, None, [128, 128]),
        ] {
            let listing = listing_after(&worlds, age, &ALLOW_FULL);
            assert_eq!(listing.valid_through, valid_through);
            let entries = listing.directory.entries();
            assert_eq!(entries.iter().map(|entry| entry.load).collect::<Vec<_>>(), loads);
        }
    }

    #[test]
    fn full_world_selection_only_changes_the_full_worlds_in_a_mixed_list() {
        use crate::directory::Selection::{Address, Unavailable};

        let mut worlds = [
            listed(0, 10, 10, Some(1)),
            listed(1, 5, 20, Some(1)),
            listed(2, 30, 30, Some(1)),
            listed(3, 40, 40, Some(1)),
        ];
        worlds[3].is_accepting_players = false;
        for (world, port) in worlds.iter_mut().zip(55901..) {
            world.port = port;
        }
        let address = |port| Address {
            host: "192.0.2.10".into(),
            port,
        };
        let default = [Unavailable, address(55902), Unavailable, Unavailable];
        let enabled = [address(55901), address(55902), address(55903), Unavailable];
        for (rules, loads, addresses) in [
            (RULES, [100, 25, 100, 128], default),
            (ALLOW_FULL, [99, 25, 99, 128], enabled),
        ] {
            let directory = listing_after(&worlds, Duration::ZERO, &rules).directory;
            let entries = directory.entries();
            assert_eq!(entries.iter().map(|entry| entry.load).collect::<Vec<_>>(), loads);
            assert_eq!(
                [0, 1, 2, 3].map(|code| directory.select(WorldCode::new(code))),
                addresses
            );
        }
    }

    #[test]
    fn allowing_full_world_selection_keeps_hidden_worlds_off_the_list() {
        let hidden = ListedWorld {
            is_listed: false,
            ..listed(5, 10, 10, Some(1))
        };
        let listing = listing_after(&[hidden], Duration::ZERO, &ALLOW_FULL);
        assert!(listing.directory.entries().is_empty());
        assert!(matches!(
            listing.directory.select(WorldCode::new(5)),
            crate::directory::Selection::Address { .. }
        ));
    }

    #[test]
    fn allowing_full_world_selection_never_opens_a_closed_or_stale_world() {
        let closed = ListedWorld {
            is_accepting_players: false,
            ..listed(0, 10, 10, Some(1))
        };
        let stale = listed(1, 10, 10, Some(30));
        let listing = listing_after(&[closed, stale], Duration::from_secs(1), &ALLOW_FULL);
        let entries = listing.directory.entries();
        assert_eq!(entries.len(), 2);
        for entry in entries {
            assert_eq!(entry.load, 128);
            assert_eq!(
                listing.directory.select(entry.code),
                crate::directory::Selection::Unavailable
            );
        }
    }

    #[test]
    fn the_load_is_the_share_of_places_taken() {
        assert_eq!(state(listed(0, 50, 200, Some(1))), WorldState::Open { load: 25 });
        assert_eq!(state(listed(0, 199, 200, Some(1))), WorldState::Open { load: 99 });
        assert_eq!(state(listed(0, 1, 100, Some(1))), WorldState::Open { load: 1 });
    }

    #[test]
    fn a_list_kept_while_the_database_does_not_answer_grows_older() {
        let world = listed(0, 0, 100, Some(10));
        assert!(matches!(
            state_after(world.clone(), Duration::from_secs(20)),
            WorldState::Open { .. }
        ));
        assert_eq!(state_after(world, Duration::from_secs(21)), WorldState::Closed);
    }

    #[test]
    fn a_world_the_client_cannot_choose_is_left_out_and_named() {
        let listing = listing_after(
            &[listed(0, 0, 10, Some(1)), listed(21, 0, 10, Some(1))],
            Duration::ZERO,
            &RULES,
        );
        assert_eq!(listing.directory.worlds().len(), 1);
        assert_eq!(listing.skipped, [21]);
    }

    #[test]
    fn a_non_ascii_world_address_keeps_the_world_out_of_the_directory() {
        let world = ListedWorld {
            address: "mú.example".to_owned(),
            ..listed(5, 0, 10, Some(1))
        };
        let listing = listing_after(&[listed(0, 0, 10, Some(1)), world], Duration::ZERO, &RULES);
        assert_eq!(listing.directory.entries().len(), 1);
        assert_eq!(listing.skipped_for_address, [5]);
        assert_eq!(
            listing.directory.select(WorldCode::new(5)),
            crate::directory::Selection::Unavailable
        );
    }

    #[test]
    fn a_world_with_space_or_control_in_its_address_is_omitted() {
        let worlds = ["192.0.2.10 ", "192.0.2.\t10", "192.0.2.\x7f10"]
            .into_iter()
            .zip(1..)
            .map(|(address, id)| ListedWorld {
                address: address.to_owned(),
                ..listed(id, 0, 10, Some(1))
            })
            .collect::<Vec<_>>();
        let listing = listing_after(&worlds, Duration::ZERO, &RULES);

        assert!(listing.directory.entries().is_empty());
        assert_eq!(listing.skipped_for_address, [1, 2, 3]);
    }

    #[test]
    fn a_world_that_is_not_listed_can_still_be_chosen() {
        let world = ListedWorld {
            is_listed: false,
            ..listed(5, 0, 10, Some(1))
        };
        let listing = listing_after(&[world], Duration::ZERO, &RULES);
        assert!(listing.directory.entries().is_empty());
        assert!(matches!(
            listing.directory.select(WorldCode::new(5)),
            crate::directory::Selection::Address { .. }
        ));
    }
}
