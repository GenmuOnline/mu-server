//! The hello index belongs to a connection until it leaves, including during a countdown.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use protocol::Packet;
use protocol::profiles::webzen_1_02i::game::Hello;
use runtime::{Flow, Outbox, Session};
use tracing::error;

const FIRST_PLAYER: usize = 4800;
const LAST_PLAYER: usize = 0x7fff;
pub(crate) const MAX_CONNECTIONS: usize = LAST_PLAYER - FIRST_PLAYER + 1;

struct Slots {
    available: Vec<u16>,
    connected: BTreeMap<u16, Outbox>,
}

#[derive(Clone)]
pub(super) struct Clients(Arc<Mutex<Slots>>);

impl Clients {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(Slots {
            available: (FIRST_PLAYER..=LAST_PLAYER)
                .rev()
                .filter_map(|index| u16::try_from(index).ok())
                .collect(),
            connected: BTreeMap::new(),
        })))
    }

    pub(super) fn connect(&self, outbox: Outbox, version: &str) -> GameSession {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let index = slots.available.pop();
        if let Some(index) = index {
            slots.connected.insert(index, outbox);
        } else {
            outbox.close();
        }
        GameSession {
            clients: self.clone(),
            index,
            version: version.to_owned(),
        }
    }

    fn release(&self, index: u16) {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(outbox) = slots.connected.remove(&index) {
            outbox.close();
            slots.available.push(index);
        }
    }

    pub(super) fn outboxes(&self) -> Vec<Outbox> {
        let slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        slots.connected.values().cloned().collect()
    }
}

pub(super) struct GameSession {
    clients: Clients,
    index: Option<u16>,
    version: String,
}

impl Drop for GameSession {
    fn drop(&mut self) {
        if let Some(index) = self.index {
            self.clients.release(index);
        }
    }
}

impl Session for GameSession {
    fn greeting(&mut self) -> Vec<Packet> {
        let Some(player_index) = self.index else {
            return Vec::new();
        };
        let greeting = Hello {
            result: 1,
            player_index,
            version: self.version.clone(),
        };
        match greeting.write() {
            Ok(packet) => vec![packet],
            Err(problem) => {
                error!(%problem, "cannot write the world greeting");
                Vec::new()
            }
        }
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}
