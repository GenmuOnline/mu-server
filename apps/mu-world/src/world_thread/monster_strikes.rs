//! Each monster blow is shown before the life or death it causes.

use game::{Fact, Hit, MonsterId, PlayerId, ShareMode, Strike, Victim};
use protocol::profiles::custom_1_02_09::game::Life;

use super::combat::Softened;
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
            let Some((Hit::Damaged { amount, .. }, reflect, level)) = self.roll_blow(monster, player, &mut results)
            else {
                self.send_facts(results, None);
                continue;
            };
            let blow = self.soften(player, amount);
            show_amount(&mut results, blow.amount);
            self.send_facts(results, None);
            let reflected = u64::from(blow.amount) * u64::from(reflect) / 100;
            if reflected != 0 {
                let strike = Strike {
                    attacker: player,
                    level,
                    // The final party division is captured when the reflection kills.
                    mode: ShareMode::Individual,
                    damage: u32::try_from(reflected).unwrap_or(u32::MAX),
                };
                self.world.queue_monster_reflection(monster, strike, self.now);
            }
            self.take_blow(player, blow, DeathCause::Monster);
            if amount > 0
                && let Some(minimum) = self.world.monster_min_damage(monster)
            {
                self.wear_received_hit(player, minimum);
            }
        }
    }

    fn roll_blow(&mut self, monster: MonsterId, player: PlayerId, facts: &mut Vec<Fact>) -> Option<(Hit, u32, u16)> {
        let client = self.clients.get(&player)?;
        // A disconnected player in grace remains vulnerable until the final save.
        if client.fallen.is_some() || client.death.is_none() || matches!(client.attachment, Attachment::Leaving(_)) {
            return None;
        }
        let attributes = client.combat.as_ref()?.attributes();
        let victim = Victim {
            evasion: attributes.dodge,
            defense: attributes.defense,
            reduction: attributes.damage_reduction,
        };
        let hit = self
            .world
            .monster_strike((monster, player), victim, &mut self.dice, facts)?;
        Some((hit, attributes.damage_reflect, attributes.level))
    }

    pub(super) fn take_blow(&mut self, player: PlayerId, blow: Softened, cause: DeathCause) {
        let outcome = self.damage_softened(player, blow, cause);
        self.tell_blows_life(player, outcome);
    }

    pub(super) fn tell_blows_life(&self, player: PlayerId, outcome: DamageOutcome) {
        if let DamageOutcome::Hurt { life } = outcome {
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

// The number shown is what the supports let through.
fn show_amount(facts: &mut [Fact], left: u32) {
    for fact in facts {
        if let Fact::PlayerDamaged {
            hit: Hit::Damaged { amount, .. },
            ..
        } = fact
        {
            *amount = left;
        }
    }
}
