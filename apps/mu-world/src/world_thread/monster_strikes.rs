//! Each monster blow is shown before the life or death it causes.

use game::{Fact, Hit, MonsterId, PlayerId, Victim};
use protocol::profiles::custom_1_02_09::game::Life;

use super::death::DamageOutcome;
use super::{Attachment, Deliveries, Simulation};
use crate::death::DeathCause;

impl Simulation {
    pub(super) fn land_monster_blows(&mut self, facts: Vec<Fact>) {
        let orders: Vec<_> = facts
            .iter()
            .filter_map(|fact| match *fact {
                Fact::MonsterStrike { monster, player } => Some((monster, player)),
                _ => None,
            })
            .collect();
        self.send_facts(facts, None);
        for (monster, player) in orders {
            let mut results = Vec::new();
            let outcome = self.roll_blow(monster, player, &mut results);
            self.show_softened(&mut results);
            self.send_facts(results, None);
            let Some(Hit::Damaged { amount, .. }) = outcome else {
                continue;
            };
            self.take_blow(player, amount);
            if amount > 0
                && let Some(minimum) = self.world.monster_min_damage(monster)
            {
                self.wear_received_hit(player, minimum);
            }
        }
    }

    // The number shown is what the supports let through.
    fn show_softened(&self, facts: &mut [Fact]) {
        for fact in facts {
            if let Fact::PlayerDamaged {
                to,
                hit: Hit::Damaged { amount, .. },
            } = fact
                && let Some((left, _)) = self.softened(*to, *amount)
            {
                *amount = left;
            }
        }
    }

    fn roll_blow(&mut self, monster: MonsterId, player: PlayerId, facts: &mut Vec<Fact>) -> Option<Hit> {
        let client = self.clients.get(&player)?;
        // A disconnected player in grace remains vulnerable until the final save.
        if client.fallen.is_some() || client.death.is_none() || matches!(client.attachment, Attachment::Leaving(_)) {
            return None;
        }
        let attributes = client.combat.as_ref()?.attributes();
        let victim = Victim {
            evasion: attributes.dodge,
            defense: attributes.defense,
        };
        self.world
            .monster_strike((monster, player), victim, &mut self.dice, facts)
    }

    fn take_blow(&mut self, player: PlayerId, amount: u32) {
        if let DamageOutcome::Hurt { life } = self.damage_player(player, amount, DeathCause::Monster) {
            let packet = Life {
                slot: 0xff,
                amount: life,
            }
            .write();
            Deliveries::new(
                &self.clients,
                &self.ground_items,
                self.limits.text_encoding,
                self.skills(),
            )
            .push(player, packet);
        }
    }
}
