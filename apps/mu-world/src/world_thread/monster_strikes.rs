//! Monsters' blows: the world orders them and this thread takes them from the victim's life.

use game::{Dice, Fact, Hit, MonsterId, PlayerId, Victim, World};
use protocol::Packet;
use protocol::profiles::WriteError;

use super::Simulation;
use crate::combat::PlayerCombat;

#[cfg(test)]
mod tests;

/// Applies one ordered blow and returns the life update for the victim.
pub(super) fn strike(
    world: &mut World,
    monster: MonsterId,
    (player, combat): (PlayerId, &mut PlayerCombat),
    dice: &mut dyn Dice,
    facts: &mut Vec<Fact>,
) -> Option<Result<Packet, WriteError>> {
    let attributes = combat.attributes();
    let victim = Victim {
        evasion: attributes.dodge,
        defense: attributes.defense,
    };
    let Hit::Damaged { amount, .. } = world.monster_strike((monster, player), victim, dice, facts)? else {
        return None;
    };
    if combat.hurt(amount) {
        world.set_fallen(player, true);
    }
    Some(combat.life_packet())
}

impl Simulation {
    /// Lands the blows the world ordered and returns what each victim is told after them.
    pub(super) fn land_monster_blows(&mut self, facts: &mut Vec<Fact>) -> Vec<(PlayerId, Result<Packet, WriteError>)> {
        let ordered: Vec<_> = facts
            .iter()
            .filter_map(|fact| match *fact {
                Fact::MonsterStrike { monster, player } => Some((monster, player)),
                _ => None,
            })
            .collect();
        ordered
            .into_iter()
            .filter_map(|(monster, player)| {
                // A player kept through the grace period has no connection and is still struck.
                let combat = self.clients.get_mut(&player)?.combat.as_mut()?;
                let packet = strike(&mut self.world, monster, (player, combat), &mut self.dice, facts)?;
                Some((player, packet))
            })
            .collect()
    }
}
