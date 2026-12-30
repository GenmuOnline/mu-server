use game::{Aggression, PlayerId, Reputation};
use protocol::profiles::custom_1_02_09::game::Notice;

use super::Simulation;
use crate::death::DeathCause;

#[derive(Clone, Copy)]
enum AggressionNotice {
    Recorded,
    Ended,
}

impl AggressionNotice {
    fn text(self, private: bool, aggressor: &str, victim: &str) -> String {
        match (self, private) {
            (Self::Recorded, true) => "A self-defense mark has been recorded.".to_owned(),
            (Self::Ended, true) => "A self-defense mark has ended.".to_owned(),
            (Self::Recorded, false) => format!("{aggressor} is marked as the aggressor against {victim}."),
            (Self::Ended, false) => format!("The self-defense mark against {aggressor} has ended."),
        }
    }
}

impl Simulation {
    pub(super) fn record_aggression(&mut self, aggressor: PlayerId, victim: PlayerId) {
        let Some(marks) = &mut self.self_defense else {
            return;
        };
        let Some(death) = self.clients.get(&victim).and_then(|client| client.death.as_ref()) else {
            return;
        };
        if matches!(death.reputation(), Reputation::Outlaw | Reputation::Murderer) {
            return;
        }
        let aggression = Aggression {
            aggressor,
            victim,
            aggressor_hidden: self.world.is_hidden(aggressor),
            victim_hidden: self.world.is_hidden(victim),
        };
        if marks.record(aggression, self.now) {
            self.aggression_notice(aggression, AggressionNotice::Recorded);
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

    fn notice_ended_aggression(&self, removed: Vec<Aggression>) {
        for aggression in removed {
            self.aggression_notice(aggression, AggressionNotice::Ended);
        }
    }

    fn aggression_notice(&self, aggression: Aggression, notice: AggressionNotice) {
        let Aggression {
            aggressor,
            victim,
            aggressor_hidden,
            victim_hidden,
        } = aggression;
        let Some((aggressor_client, victim_client)) = self.clients.get(&aggressor).zip(self.clients.get(&victim))
        else {
            return;
        };
        for (recipient, counterpart, was_hidden) in [
            (aggressor_client, victim, victim_hidden),
            (victim_client, aggressor, aggressor_hidden),
        ] {
            let Some(connection) = recipient.connection() else {
                continue;
            };
            let text = notice.text(
                was_hidden || self.world.is_hidden(counterpart),
                &aggressor_client.name,
                &victim_client.name,
            );
            if let Ok(packet) = (Notice { text }).write(self.limits.text_encoding) {
                let _ = connection.outbox.push(packet);
            }
        }
    }
}
