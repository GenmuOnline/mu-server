use std::time::Duration;

use game::{PlayerId, Reputation};
use protocol::profiles::custom_1_02_09::game::ReputationChanged;

use super::{Attachment, Client, Connection, Simulation};
use crate::death::DeathCause;

#[derive(Default)]
pub(super) struct RecoveryClock {
    last: Option<Duration>,
    partial: Duration,
}

impl RecoveryClock {
    pub(super) fn running_from(now: Duration) -> Self {
        Self {
            last: Some(now),
            partial: Duration::ZERO,
        }
    }

    fn sample(&mut self, now: Duration, active: bool) -> u64 {
        if !active {
            *self = Self::default();
            return 0;
        }
        let Some(last) = self.last.replace(now) else {
            return 0;
        };
        let elapsed = self.partial.saturating_add(now.saturating_sub(last));
        self.partial = Duration::from_nanos(u64::from(elapsed.subsec_nanos()));
        elapsed.as_secs()
    }
}

impl Client {
    fn reputation_ledger(&self) -> Option<&crate::reputation::ReputationLedger> {
        self.death.as_ref()?.reputation_ledger.as_deref()
    }

    fn can_earn_reputation(&self) -> bool {
        matches!(&self.attachment, Attachment::Online(connection) if !connection.outbox.is_closed())
    }
}

impl Simulation {
    pub(super) fn tick_reputation(&mut self) {
        let Some(rules) = self.reputation_recovery.filter(|rules| rules.points_per_second > 0) else {
            return;
        };
        for client in self.clients.values_mut() {
            let active =
                client.can_earn_reputation() && client.reputation_ledger().is_some_and(|ledger| ledger.is_recovering());
            let seconds = client.reputation_clock.sample(self.now, active);
            if seconds > 0
                && let Some(ledger) = client.reputation_ledger()
            {
                ledger.earn_recovery(
                    seconds.saturating_mul(u64::from(rules.points_per_second)),
                    rules.step_cost,
                );
            }
        }
    }

    pub(super) fn reward_reputation(&self, finisher: PlayerId) {
        let Some(rules) = self.reputation_recovery.filter(|rules| rules.points_per_pve_kill > 0) else {
            return;
        };
        let ledger = self
            .clients
            .get(&finisher)
            .filter(|client| client.can_earn_reputation())
            .and_then(Client::reputation_ledger);
        if let Some(ledger) = ledger {
            ledger.earn_recovery(u64::from(rules.points_per_pve_kill), rules.step_cost);
        }
    }

    pub(super) fn live_reputation(&self, player: PlayerId) -> Option<Reputation> {
        self.world.reputation(player).or_else(|| {
            let death = self.clients.get(&player)?.death.as_ref()?;
            Some(death.reputation())
        })
    }

    pub(super) fn record_player_kill(&mut self, cause: DeathCause, victim: Reputation, level: u16) {
        let DeathCause::Player(killer) = cause else {
            return;
        };
        if !self.world.pvp_enabled() {
            return;
        }
        let Some(client) = self.clients.get_mut(&killer) else {
            return;
        };
        let Some(ledger) = client.reputation_ledger() else {
            return;
        };
        let eligible = ledger.is_recovering();
        ledger.killed(victim, level);
        if !eligible && ledger.is_recovering() && client.can_earn_reputation() {
            client.reputation_clock = RecoveryClock::running_from(self.now);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_earns_only_whole_seconds_of_continuous_eligible_play() {
        let mut clock = RecoveryClock::default();
        for (time, active, seconds) in [
            (0, true, 0),
            (999, true, 0),
            (1_000, true, 1),
            (1_900, true, 0),
            (2_000, false, 0),
            (90_000, false, 0),
            (91_000, true, 0),
            (91_999, true, 0),
            (92_000, true, 1),
            (93_250, true, 1),
            (94_000, true, 1),
        ] {
            assert_eq!(clock.sample(Duration::from_millis(time), active), seconds);
        }
    }
}
