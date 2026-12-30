use game::{PlayerId, Reputation};
use protocol::profiles::custom_1_02_09::game::ReputationChanged;

use super::{Client, Connection, Simulation};
use crate::death::DeathCause;

impl Simulation {
    pub(super) fn live_reputation(&self, player: PlayerId) -> Option<Reputation> {
        self.world.reputation(player).or_else(|| {
            let death = self.clients.get(&player)?.death.as_ref()?;
            Some(death.reputation())
        })
    }

    pub(super) fn record_player_kill(&self, cause: DeathCause, victim: Reputation, level: u16) {
        let DeathCause::Player(killer) = cause else {
            return;
        };
        if !self.world.pvp_enabled() {
            return;
        }
        let ledger = self
            .clients
            .get(&killer)
            .and_then(|client| client.death.as_ref())
            .and_then(|death| death.reputation_ledger.as_ref());
        if let Some(ledger) = ledger {
            ledger.killed(victim, level);
        }
    }

    pub(super) fn reputation_confirmed(&mut self, player: PlayerId, rank: Reputation) {
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        self.world.set_reputation(player, rank);
        if let Some(connection) = client.connection() {
            send_rank(connection, connection.index, rank);
        }
        for observer in self.world.player_observers(player) {
            if let Some(connection) = self.clients.get(&observer).and_then(Client::connection) {
                send_rank(connection, client.index.number(), rank);
            }
        }
    }
}

fn send_rank(connection: &Connection, key: u16, rank: Reputation) {
    let notice = ReputationChanged {
        key,
        rank: rank.grade(),
    };
    if let Ok(packet) = notice.write() {
        let _ = connection.outbox.push(packet);
    }
}
