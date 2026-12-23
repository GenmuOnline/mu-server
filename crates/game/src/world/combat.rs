use std::time::Duration;

use thiserror::Error;

use super::hunting::Message;
use super::viewport::Subject;
use super::wandering;
use super::{Map, MonsterTarget, PlayerId, Strike, World};
use crate::{
    AttackOutcome, Attacker, Cell, DamageError, Defender, Dice, Direction, Fact, Hit, Pace, Terrain, resolve_hit,
};

/// Monster species the original never lets anyone attack.
const UNTARGETABLE: std::ops::RangeInclusive<u16> = 100..=110;

/// What an admitted swing needs to know about its target.
#[derive(Clone, Copy)]
struct Aim {
    index: u16,
    species: u16,
    defender: Defender,
    pace: Pace,
}

/// One attack request of a player.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttackOrder {
    /// Attacking player.
    pub player: PlayerId,
    /// Attacked monster.
    pub target: MonsterTarget,
    /// Animation the client asked for, shown to observers unchanged.
    pub action: u8,
    /// Direction the attacker turns to.
    pub facing: Direction,
    /// Instant the swing is resolved.
    pub now: Duration,
}

/// The timing policy, which the caller owns together with its per player state.
pub trait SwingPace {
    /// Counts one swing admitted at `now` and says whether it came too fast.
    fn admit(&mut self, player: PlayerId, now: Duration) -> Pace;
}

/// What the caller supplies to judge one swing.
pub struct AttackJudges<'a> {
    /// Chance.
    pub dice: &'a mut dyn Dice,
    /// Timing policy.
    pub pace: &'a mut dyn SwingPace,
}

/// Why an attack did nothing.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum AttackRefusal {
    /// The attacker is dead or no longer in the world.
    #[error("the attacker cannot act")]
    AttackerDead,
    /// The monster died or is gone.
    #[error("the target is dead")]
    TargetDead,
    /// The monster is not admitted to the attacker's view.
    #[error("the target is out of view")]
    OutOfView,
    /// The attacker or the target stands in a safe zone.
    #[error("no attack crosses a safe zone")]
    SafeZone,
    /// The target is farther than the weapon reaches.
    #[error("the target is out of reach")]
    OutOfRange,
    /// The swing came faster than the weapon allows.
    #[error("the swing came too soon")]
    TooFast,
    /// The original never lets this species be attacked.
    #[error("the species cannot be attacked")]
    Untargetable,
    /// The attacker's damage cannot be calculated.
    #[error(transparent)]
    InvalidDamage(#[from] DamageError),
}

impl World {
    /// Shows a basic swing even if out of reach, but hides invalid targets and swings denied by the timing rule.
    pub fn attack(
        &mut self,
        order: AttackOrder,
        attacker: &Attacker,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AttackOutcome, AttackRefusal> {
        let aim = self.admit_swing(order, attacker, judges.pace, facts)?;
        let mut outcome = resolve_hit(attacker, aim.defender, judges.dice)?;
        outcome.pace = aim.pace;
        match outcome.hit {
            Hit::Damaged { amount, .. } if amount > 0 => {
                let strike = Strike {
                    attacker: order.player,
                    level: attacker.level,
                    mode: attacker.share,
                    damage: amount,
                };
                self.strike_monster(order.target, strike, order.now, facts)
                    .map_err(|_| AttackRefusal::TargetDead)?;
            }
            Hit::Missed | Hit::Damaged { .. } => {}
        }
        // A killing blow is told by the death alone.
        if self.living(order.target).is_some() {
            if matches!(outcome.hit, Hit::Damaged { .. }) {
                self.queue_reaction(order, outcome.provokes);
            }
            facts.push(Fact::AttackResult {
                to: order.player,
                target: aim.index,
                hit: outcome.hit,
            });
        }
        Ok(outcome)
    }

    /// The monster answers any hit that did not miss, and a provoking one also interrupts it.
    fn queue_reaction(&mut self, order: AttackOrder, provokes: bool) {
        let Some(delay) = self.wandering.as_ref().map(wandering::Wandering::reaction) else {
            return;
        };
        if let Some(monster) = self.monsters.get_mut(order.target.monster) {
            let due = order.now.saturating_add(delay);
            monster.hunt.queue(Message::Reaction(order.player), due);
            if provokes {
                monster.hunt.queue(Message::Interruption, due);
            }
        }
    }

    /// Checks that the swing can reach and may be made, and shows it, without using the dice.
    fn admit_swing(
        &mut self,
        order: AttackOrder,
        attacker: &Attacker,
        pace: &mut dyn SwingPace,
        facts: &mut Vec<Fact>,
    ) -> Result<Aim, AttackRefusal> {
        if !attacker.alive {
            return Err(AttackRefusal::AttackerDead);
        }
        let monster = self.living(order.target).ok_or(AttackRefusal::TargetDead)?;
        let (map_of_target, aim) = (
            monster.map,
            Aim {
                index: monster.index,
                species: monster.number,
                defender: monster.defender,
                pace: Pace::default(),
            },
        );
        attacker.check_damage()?;
        let number = *self.player_maps.get(order.player).ok_or(AttackRefusal::AttackerDead)?;
        let map = self.maps.get_mut(&number).ok_or(AttackRefusal::AttackerDead)?;
        let reached = if number == map_of_target {
            map.check_reach(order.player, aim, attacker.reach)
        } else {
            Err(AttackRefusal::OutOfView)
        };
        if let Err(refusal) = reached {
            map.swing(order, facts);
            return Err(refusal);
        }
        // Asked only for a swing that can reach, so that no other refusal spends the player's credit.
        let pace = pace.admit(order.player, order.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast);
        }
        map.swing(order, facts);
        Ok(Aim { pace, ..aim })
    }

    /// Physical defense of the monster life the target names, while it lives.
    pub fn monster_defense(&self, target: MonsterTarget) -> Option<u32> {
        self.living(target).map(|monster| monster.defender.defense)
    }

    /// When the player's last swing was admitted, for whoever decides the timing policy.
    pub fn last_swing(&self, player: PlayerId) -> Option<Duration> {
        self.maps
            .get(self.player_maps.get(player)?)?
            .players
            .get(player)?
            .last_swing
    }
}

impl Map {
    fn check_reach(&self, player: PlayerId, aim: Aim, reach: u8) -> Result<(), AttackRefusal> {
        let player = self.players.get(player).ok_or(AttackRefusal::AttackerDead)?;
        if !player.view.contains(Subject::Monster(aim.index)) {
            return Err(AttackRefusal::OutOfView);
        }
        let target = self.monsters.get(&aim.index).ok_or(AttackRefusal::TargetDead)?.cell;
        if UNTARGETABLE.contains(&aim.species) {
            return Err(AttackRefusal::Untargetable);
        }
        if crosses_safe_zone(&self.rules.terrain, player.cell, target) {
            return Err(AttackRefusal::SafeZone);
        }
        if !target.within_tenths(player.cell, reach) {
            return Err(AttackRefusal::OutOfRange);
        }
        Ok(())
    }

    /// Turns the attacker, notes when, and shows it to whoever sees them.
    fn swing(&mut self, order: AttackOrder, facts: &mut Vec<Fact>) {
        let Some(player) = self.players.get_mut(order.player) else {
            return;
        };
        player.facing = order.facing;
        player.last_swing = Some(order.now);
        let cell = player.cell;
        for to in self.player_observers(order.player, cell) {
            facts.push(Fact::Attacked {
                to,
                who: order.player,
                facing: order.facing,
                action: order.action,
            });
        }
    }
}

fn crosses_safe_zone(terrain: &Terrain, from: Cell, to: Cell) -> bool {
    terrain.is_safe(from) || terrain.is_safe(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swing_into_a_safe_zone_crosses_it() {
        let mut cells = Box::new([0; 65_536]);
        cells[1] = 0x01;
        let terrain = Terrain::new(cells);
        let (open, safe) = (Cell { x: 0, y: 0 }, Cell { x: 1, y: 0 });

        assert!(crosses_safe_zone(&terrain, open, safe));
        assert!(!crosses_safe_zone(&terrain, open, open));
    }
}
