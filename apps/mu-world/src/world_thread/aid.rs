//! A support skill a player casts on themselves or another, from its turn to what it leaves.

use game::items::Requirements;
use game::recovery::Vitals;
use game::skills::SkillAction;
use game::{Aid, Aided, Bearer, CastRefusal, Fact, PlayerId, Support, SupportOrder, SupportRefusal};
use protocol::profiles::custom_1_02_09::game::Notice;

use super::Simulation;
use super::attack::AttackRules;
use super::attack::attacker;
use super::cast::{QueuedCast, caster, report_cast};

#[cfg(test)]
mod tests;

fn support_of<'a>(rules: &'a AttackRules, queued: &QueuedCast) -> Option<&'a Support> {
    match &rules.skills.get(&queued.skill.as_ref()?.0)?.action {
        SkillAction::Support(support) => Some(support),
        _ => None,
    }
}

impl Simulation {
    /// Whether the queued skill helps a player instead of hitting a monster.
    pub(super) fn is_aid(&self, queued: &QueuedCast) -> bool {
        let rules = self.attacks.rules.as_ref();
        rules.and_then(|rules| support_of(rules, queued)).is_some()
    }

    /// Resolves a support at once, for the rest of the turn to count it, and returns what is left to tell.
    pub(super) fn cast_aid(&mut self, player: PlayerId, queued: &QueuedCast) -> (Vec<Fact>, Option<Vitals>) {
        let mut facts = Vec::new();
        let Some((receiver, aided)) = self.judge_aid(player, queued, &mut facts) else {
            return (facts, None);
        };
        if let Some(combat) = self.clients.get_mut(&player).and_then(|client| client.combat.as_mut()) {
            combat.spend(aided.paid);
        }
        // What the receiver gets is told before the skill, and what it cost after.
        match aided.aid {
            Aid::Heal(points) => self.heal_player(receiver, points),
            Aid::Buffed => self.refresh_aid(receiver),
        }
        (facts, Some(aided.paid))
    }

    /// A hidden caster is told why a benefit targeting another player was refused.
    fn judge_aid(&mut self, player: PlayerId, queued: &QueuedCast, facts: &mut Vec<Fact>) -> Option<(PlayerId, Aided)> {
        let (receiver, skill) = (queued.receiver?, queued.skill.as_ref()?);
        let rules = self.attacks.rules.clone()?;
        let stats = self.world.stats(player)?;
        // Only the shield defense looks at the hand, so only it takes the inventory.
        let gear = matches!(support_of(&rules, queued)?, Support::Halving(_))
            .then(|| self.gear.get(&player))
            .flatten();
        let inventory = gear.and_then(|gear| gear.inventory.state.lock().ok());
        let worn = inventory.as_ref().and_then(|state| state.equipment_items().ok());
        let combat = self.clients.get(&player)?.combat.as_ref()?;
        let attributes = *combat.attributes();
        let bearer = Bearer {
            stats: Requirements {
                level: attributes.level,
                strength: stats.strength,
                agility: stats.agility,
                vitality: stats.vitality,
                energy: stats.energy,
                command: stats.command.unwrap_or_default(),
            },
            receiver_base_health: self
                .clients
                .get(&receiver.player)?
                .combat
                .as_ref()?
                .support_base_health(),
            left_hand: worn.and_then(|worn| worn[1]),
        };
        let attacker = attacker(combat.life(), &attributes, rules.reach);
        let caster = caster((combat, combat.vitals()), &attacker, &rules, Ok(None));
        let speed = attributes.attack_interval_speed;
        let mut paced = self.attacks.paced(player, rules.speed, speed, queued.received);
        let order = SupportOrder {
            player,
            skill,
            receiver,
            now: self.now,
        };
        let outcome = self.world.cast_support(order, (&caster, bearer), (&mut paced, facts));
        let aided = match outcome {
            Ok(aided) => aided,
            Err(CastRefusal::Support(SupportRefusal::HiddenCaster)) => {
                let notice = Notice {
                    text: "You cannot cast on another player while hidden.".to_owned(),
                };
                self.send_values(
                    player,
                    notice.write(self.limits.text_encoding).map(|packet| vec![packet]),
                );
                return None;
            }
            Err(refusal) => {
                report_cast(&refusal);
                return None;
            }
        };
        Some((receiver.player, aided))
    }

    fn heal_player(&mut self, player: PlayerId, points: u32) {
        let Some(combat) = self.clients.get_mut(&player).and_then(|client| client.combat.as_mut()) else {
            return;
        };
        let packet = combat.heal(points);
        self.send_values(player, packet.map(|packet| vec![packet]));
    }
}
