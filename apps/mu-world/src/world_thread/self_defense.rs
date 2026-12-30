use game::{PlayerId, Reputation};
use protocol::profiles::custom_1_02_09::game::Notice;

use super::{Attachment, Simulation};
use crate::death::DeathCause;

impl Simulation {
    pub(super) fn record_aggression(&mut self, aggressor: PlayerId, victim: PlayerId) {
        let Some(death) = self.clients.get(&victim).and_then(|client| client.death.as_ref()) else {
            return;
        };
        if matches!(death.reputation(), Reputation::Outlaw | Reputation::Murderer) {
            return;
        }
        if self
            .self_defense
            .as_mut()
            .is_some_and(|marks| marks.record(aggressor, victim, self.now))
            && let Some((aggressor_name, victim_name)) = self.clients.get(&aggressor).zip(self.clients.get(&victim))
        {
            self.aggression_notice(
                [aggressor, victim],
                format!(
                    "{} is marked as the aggressor against {}.",
                    aggressor_name.name, victim_name.name
                ),
            );
        }
    }

    pub(super) fn classify_death(&self, fallen: PlayerId, cause: DeathCause) -> DeathCause {
        match cause {
            DeathCause::Player(killer)
                if self
                    .self_defense
                    .as_ref()
                    .is_some_and(|marks| marks.protects(killer, fallen)) =>
            {
                DeathCause::Retaliation(killer)
            }
            _ => cause,
        }
    }

    pub(super) fn sweep_self_defense(&mut self) {
        if let Some(marks) = &mut self.self_defense {
            let removed = marks.sweep(self.now);
            self.notice_ended_aggression(removed);
        }
    }

    pub(super) fn clear_respawned_aggression(&mut self, player: PlayerId) {
        if let Some(marks) = &mut self.self_defense {
            let removed = marks.clear_outgoing(player);
            self.notice_ended_aggression(removed);
        }
    }

    pub(super) fn forget_self_defense(&mut self, player: PlayerId) {
        if let Some(marks) = &mut self.self_defense {
            let removed = marks.remove_player(player);
            self.notice_ended_aggression(removed);
        }
    }

    fn notice_ended_aggression(&self, removed: Vec<(PlayerId, PlayerId)>) {
        for (aggressor, victim) in removed {
            if let Some(client) = self.clients.get(&aggressor) {
                self.aggression_notice(
                    [aggressor, victim],
                    format!("The self-defense mark against {} has ended.", client.name),
                );
            }
        }
    }

    fn aggression_notice(&self, players: [PlayerId; 2], text: String) {
        let Ok(packet) = (Notice { text }).write(self.limits.text_encoding) else {
            return;
        };
        for player in players {
            if let Some(Attachment::Online(connection)) = self.clients.get(&player).map(|client| &client.attachment) {
                let _ = connection.outbox.push(packet.clone());
            }
        }
    }
}
