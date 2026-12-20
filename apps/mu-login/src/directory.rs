//! The worlds a client can see and choose in one snapshot of the directory.

use protocol::WorldCode;
use protocol::profiles::custom_1_02_09::connect::WorldListWorld;
use tokio::time::Instant;

const FULL_LOAD: u8 = 100;
const CLOSED_LOAD: u8 = 128;
const HIGHEST_OPEN_LOAD: u8 = FULL_LOAD - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldState {
    Open { load: u8 },
    Full,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    pub code: WorldCode,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub state: WorldState,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Address { host: String, port: u16 },
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullWorlds {
    Unavailable,
    Selectable,
}

#[derive(Debug, Clone)]
pub struct Directory {
    worlds: Vec<World>,
    full_worlds: FullWorlds,
    read_at: Option<Instant>,
}

impl Directory {
    pub fn new(worlds: Vec<World>) -> Self {
        Self::with_full_world_selection(worlds, FullWorlds::Unavailable, None)
    }

    pub(crate) fn with_full_world_selection(
        mut worlds: Vec<World>,
        full_worlds: FullWorlds,
        read_at: Option<Instant>,
    ) -> Self {
        worlds.sort_by_key(|world| world.code);
        Self {
            worlds,
            full_worlds,
            read_at,
        }
    }

    pub(crate) fn age_ms(&self) -> Option<u64> {
        self.read_at
            .map(|at| u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX))
    }

    pub fn worlds(&self) -> &[World] {
        &self.worlds
    }

    pub fn entries(&self) -> Vec<WorldListWorld> {
        self.worlds
            .iter()
            .filter(|world| world.visible)
            .map(|world| WorldListWorld {
                code: world.code,
                load: listed_load(self.client_state(world)),
            })
            .collect()
    }

    pub fn select(&self, code: WorldCode) -> Selection {
        match self.worlds.iter().find(|world| world.code == code) {
            Some(world) if matches!(self.client_state(world), WorldState::Open { .. }) => Selection::Address {
                host: world.host.clone(),
                port: world.port,
            },
            _ => Selection::Unavailable,
        }
    }

    fn client_state(&self, world: &World) -> WorldState {
        match world.state {
            WorldState::Full if self.full_worlds == FullWorlds::Selectable => WorldState::Open {
                load: HIGHEST_OPEN_LOAD,
            },
            state => state,
        }
    }
}

fn listed_load(state: WorldState) -> u8 {
    match state {
        WorldState::Open { load } => load.min(HIGHEST_OPEN_LOAD),
        WorldState::Full => FULL_LOAD,
        WorldState::Closed => CLOSED_LOAD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::WorldCode;

    fn world(code: u16, state: WorldState) -> World {
        World {
            code: WorldCode::new(code),
            name: format!("World {code}"),
            host: "192.0.2.10".into(),
            port: 55901 + code,
            state,
            visible: true,
        }
    }

    fn load_of(state: WorldState) -> u8 {
        Directory::new(vec![world(0, state)]).entries()[0].load
    }

    #[test]
    fn worlds_are_listed_by_code() {
        let directory = Directory::new(vec![
            world(2, WorldState::Full),
            world(0, WorldState::Open { load: 3 }),
            world(1, WorldState::Closed),
        ]);
        let codes: Vec<u16> = directory.entries().iter().map(|entry| entry.code.number()).collect();
        assert_eq!(codes, [0, 1, 2]);
    }

    #[test]
    fn an_open_world_keeps_its_load() {
        assert_eq!(load_of(WorldState::Open { load: 40 }), 40);
    }

    #[test]
    fn an_open_world_never_looks_full() {
        assert_eq!(load_of(WorldState::Open { load: 100 }), 99);
        assert_eq!(load_of(WorldState::Open { load: 255 }), 99);
    }

    #[test]
    fn a_full_world_is_listed_as_full() {
        assert_eq!(load_of(WorldState::Full), 100);
    }

    #[test]
    fn a_closed_world_is_listed_as_closed() {
        assert_eq!(load_of(WorldState::Closed), 128);
    }

    #[test]
    fn an_open_world_gives_its_address() {
        let directory = Directory::new(vec![world(1, WorldState::Open { load: 0 })]);
        assert_eq!(
            directory.select(WorldCode::new(1)),
            Selection::Address {
                host: "192.0.2.10".into(),
                port: 55902
            }
        );
    }

    #[test]
    fn a_full_or_closed_world_gives_no_address() {
        let directory = Directory::new(vec![world(0, WorldState::Full), world(1, WorldState::Closed)]);
        assert_eq!(directory.select(WorldCode::new(0)), Selection::Unavailable);
        assert_eq!(directory.select(WorldCode::new(1)), Selection::Unavailable);
    }

    #[test]
    fn an_unknown_code_gives_no_address() {
        let directory = Directory::new(vec![world(0, WorldState::Open { load: 0 })]);
        assert_eq!(directory.select(WorldCode::new(1000)), Selection::Unavailable);
        assert_eq!(directory.select(WorldCode::new(7)), Selection::Unavailable);
    }

    #[test]
    fn a_hidden_world_is_not_listed_but_can_be_chosen() {
        let hidden = World {
            visible: false,
            ..world(5, WorldState::Open { load: 0 })
        };
        let directory = Directory::new(vec![world(0, WorldState::Open { load: 0 }), hidden]);
        assert_eq!(directory.entries().len(), 1);
        assert_eq!(
            directory.select(WorldCode::new(5)),
            Selection::Address {
                host: "192.0.2.10".into(),
                port: 55906
            }
        );
    }
}
