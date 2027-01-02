use std::time::Duration;

use thiserror::Error;

use super::hunting::Message;
use super::versus::{Combatants, PlayerCombatTarget, Target, player_blow};
use super::viewport::Subject;
use super::wandering;
use super::{Map, MapNumber, MonsterId, MonsterTarget, PlayerId, Strike, World};
use crate::combat::{resolve_hit, resolve_player_hit};
use crate::engagement::Quarry;
use crate::{
    AttackOutcome, Attacker, Cell, DamageError, Defender, Dice, Direction, Fact, Hit, Pace, ShareMode, Terrain,
};

use crate::PlayerDefense;

/// Monster species the original never lets anyone attack.
pub(super) const UNTARGETABLE: std::ops::RangeInclusive<u16> = 100..=110;

/// What an admitted swing needs to know about its target.
#[derive(Clone, Copy)]
pub(super) struct Aim {
    pub(super) index: u16,
    pub(super) species: u16,
    pub(super) defender: Defender,
    pub(super) pace: Pace,
}

/// Who struck which monster, for applying what the dice decided.
#[derive(Clone, Copy)]
pub(super) struct Blow {
    pub(super) player: PlayerId,
    pub(super) level: u16,
    pub(super) share: ShareMode,
    pub(super) target: MonsterTarget,
    pub(super) index: u16,
    pub(super) now: Duration,
    pub(super) zen_bonus_percent: u32,
}

/// One attack request of a player.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttackOrder {
    /// Attacking player.
    pub player: PlayerId,
    /// Attacked life.
    pub target: Target,
    /// Animation the client asked for, shown to observers unchanged.
    pub action: u8,
    /// Direction the attacker turns to.
    pub facing: Direction,
    /// Instant the swing is resolved.
    pub now: Duration,
}

/// The timing policy, which the caller owns together with its per player state.
pub trait SwingPace {
    /// Whether an otherwise refused action still plays the legacy observer animation.
    fn shows_refused(&self) -> bool {
        true
    }

    /// Counts one swing admitted at `now` and says whether it came too fast.
    fn admit(&mut self, player: PlayerId, now: Duration) -> Pace;
}

/// What the caller supplies to judge one swing.
pub struct AttackJudges<'a> {
    /// Chance.
    pub dice: &'a mut dyn Dice,
    /// Timing policy.
    pub pace: &'a mut dyn SwingPace,
    /// Current player defenses and party membership.
    pub combatants: &'a dyn Combatants,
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
    /// The world forbids combat between players.
    #[error("player combat is disabled")]
    PvpDisabled,
    /// At least one player is below the minimum level.
    #[error("a player is below the minimum combat level")]
    LevelTooLow,
    /// An area list that includes players needs settlement after each hit.
    #[error("settle player area hits one at a time")]
    PlayerAreaNeedsSettlement,
    /// The target belongs to the attacker's party.
    #[error("party members cannot attack each other")]
    SameParty,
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
    /// Judges a basic swing, then publishes the animation allowed by the timing policy.
    pub fn attack(
        &mut self,
        order: AttackOrder,
        attacker: &Attacker,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AttackOutcome, AttackRefusal> {
        if !attacker.alive || !self.can_fight(order.player) {
            return Err(AttackRefusal::AttackerDead);
        }
        let target = match order.target {
            Target::Monster(target) => target,
            Target::Player(_) => return self.attack_opponent(order, attacker, judges, facts),
            Target::Summon(target) => return self.attack_summon((order, target), attacker, judges, facts),
        };
        let aim = self.admit_swing((order, target), attacker, judges.pace, facts)?;
        self.point_summon(order.player, order.target);
        let mut outcome = resolve_hit(attacker, aim.defender, (self.hits, self.engagement), judges.dice)?;
        outcome.pace = aim.pace;
        let blow = Blow {
            player: order.player,
            level: attacker.level,
            share: attacker.share,
            target,
            index: aim.index,
            now: order.now,
            zen_bonus_percent: attacker.zen_bonus_percent,
        };
        self.settle(blow, &outcome, facts)?;
        Ok(outcome)
    }

    fn attack_opponent(
        &mut self,
        order: AttackOrder,
        attacker: &Attacker,
        mut judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AttackOutcome, AttackRefusal> {
        let ((index, defense), pace) = self.admit_player_swing(order, attacker, &mut judges, facts)?;
        self.resolve_player_swing(order, attacker, (index, defense, pace), (judges.dice, facts))
    }

    pub(super) fn admit_player_swing(
        &mut self,
        order: AttackOrder,
        attacker: &Attacker,
        judges: &mut AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<((u16, PlayerDefense), Pace), AttackRefusal> {
        let Target::Player(target) = order.target else {
            return Err(AttackRefusal::TargetDead);
        };
        attacker.check_damage(self.hits)?;
        let aim = self.check_opponent(
            (order.player, attacker.level),
            target,
            attacker.reach,
            judges.combatants,
        );
        let (_, map) = self.map_of_player(order.player)?;
        let aim = aim.inspect_err(|refusal| {
            if judges.pace.shows_refused() && *refusal != AttackRefusal::TargetDead {
                map.swing(order, facts);
            }
        })?;
        let pace = judges.pace.admit(order.player, order.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast);
        }
        map.swing(order, facts);
        Ok((aim, pace))
    }

    pub(super) fn resolve_player_swing(
        &mut self,
        order: AttackOrder,
        attacker: &Attacker,
        (index, defense, pace): (u16, PlayerDefense, Pace),
        (dice, facts): (&mut dyn Dice, &mut Vec<Fact>),
    ) -> Result<AttackOutcome, AttackRefusal> {
        let Target::Player(target) = order.target else {
            return Err(AttackRefusal::TargetDead);
        };
        self.point_summon(order.player, order.target);
        let mut outcome = resolve_player_hit(attacker, (defense, self.buffs(target.player)), self.hits, dice)?;
        outcome.pace = pace;
        player_blow(
            (order.player, attacker.damage.minimum()),
            target,
            index,
            outcome.hit,
            facts,
        );
        Ok(outcome)
    }

    pub(super) fn check_opponent(
        &self,
        (player, level): (PlayerId, u16),
        target: PlayerCombatTarget,
        reach: u8,
        combatants: &dyn Combatants,
    ) -> Result<(u16, PlayerDefense), AttackRefusal> {
        let (_, index, cell) = self.visible_opponent(player, target)?;
        let defense = self.opponent_defense((player, level), target, combatants)?;
        let (_, from) = self.where_is(player).ok_or(AttackRefusal::AttackerDead)?;
        if !cell.within_tenths(from, reach) {
            return Err(AttackRefusal::OutOfRange);
        }
        Ok((index, defense))
    }

    /// Takes the damage from the monster and tells the attacker, unless the blow killed it.
    pub(super) fn settle(
        &mut self,
        blow: Blow,
        outcome: &AttackOutcome,
        facts: &mut Vec<Fact>,
    ) -> Result<(), AttackRefusal> {
        match outcome.hit {
            Hit::Damaged { amount, .. } if amount > 0 => {
                let strike = Strike {
                    attacker: blow.player,
                    level: blow.level,
                    mode: blow.share,
                    damage: amount,
                };
                self.strike_by_hand(blow.target, (strike, blow.zen_bonus_percent), blow.now, facts)
                    .map_err(|_| AttackRefusal::TargetDead)?;
            }
            Hit::Missed | Hit::Damaged { .. } => {}
        }
        // A killing blow is told by the death alone.
        if self.living(blow.target).is_some() {
            if matches!(outcome.hit, Hit::Damaged { .. }) {
                let struck = (blow.target.monster, Quarry::Player(blow.player));
                self.queue_reaction(struck, outcome.provokes, blow.now);
            }
            facts.push(Fact::AttackResult {
                to: blow.player,
                target: blow.index,
                hit: outcome.hit,
            });
        }
        Ok(())
    }

    /// The monster answers any hit that did not miss, and a provoking one also interrupts it.
    pub(super) fn queue_reaction(&mut self, (struck, by): (MonsterId, Quarry), provokes: bool, now: Duration) {
        let Some(limits) = self.monster_limits else {
            debug_assert!(
                !self.monsters.contains_key(struck),
                "a monster reaction requires limits"
            );
            return;
        };
        let Some(delay) = self.wandering.as_ref().map(wandering::Wandering::reaction) else {
            return;
        };
        let summoned = matches!(by, Quarry::Monster(attacker) if self.summoner(attacker).is_some());
        let can_be_chosen = match by {
            Quarry::Player(player) => !self.is_hidden(player),
            Quarry::Opponent(target) => !self.is_hidden(target.player),
            Quarry::Monster(_) => true,
        };
        if let Some(monster) = self.monsters.get_mut(struck) {
            let due = now.saturating_add(delay);
            let capacity = limits.pending_messages;
            let guard = self
                .maps
                .get(&monster.map)
                .is_some_and(|map| map.guard(monster.index, monster.hunt.kind()).is_some());
            if can_be_chosen && !guard {
                monster
                    .hunt
                    .queue(Message::Reaction { attacker: by, summoned }, due, capacity);
            }
            if provokes {
                monster.hunt.queue(Message::Interruption, due, capacity);
            }
        }
    }

    /// Checks that the swing can reach and may be made, and shows it, without using the dice.
    fn admit_swing(
        &mut self,
        (order, target): (AttackOrder, MonsterTarget),
        attacker: &Attacker,
        pace: &mut dyn SwingPace,
        facts: &mut Vec<Fact>,
    ) -> Result<Aim, AttackRefusal> {
        let (at, aim) = self.aim_at(target)?;
        attacker.check_damage(self.hits)?;
        let (number, map) = self.map_of_player(order.player)?;
        let reached = map.check_aim(number == at, order.player, aim, attacker.reach);
        if let Err(refusal) = reached {
            if pace.shows_refused() {
                map.swing(order, facts);
            }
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

    /// The map and the defense of the monster life the target names.
    pub(super) fn aim_at(&self, target: MonsterTarget) -> Result<(MapNumber, Aim), AttackRefusal> {
        let monster = self.living(target).ok_or(AttackRefusal::TargetDead)?;
        if self.summoner(target.monster).is_some() {
            return Err(AttackRefusal::Untargetable);
        }
        Ok((monster.map, Self::monster_aim(monster)))
    }

    pub(super) fn monster_aim(monster: &super::monsters::Monster) -> Aim {
        Aim {
            index: monster.index,
            species: monster.number,
            defender: monster.defender,
            pace: Pace::default(),
        }
    }

    pub(super) fn map_of_player(&mut self, player: PlayerId) -> Result<(MapNumber, &mut Map), AttackRefusal> {
        let number = *self.player_maps.get(player).ok_or(AttackRefusal::AttackerDead)?;
        let map = self.maps.get_mut(&number).ok_or(AttackRefusal::AttackerDead)?;
        Ok((number, map))
    }

    /// Physical defense of the monster life the target names, while it lives.
    pub fn monster_defense(&self, target: MonsterTarget) -> Option<u32> {
        self.living(target).map(|monster| monster.defender.defense)
    }

    /// Magic defense of the monster life the target names, while it lives.
    pub fn monster_magic_defense(&self, target: MonsterTarget) -> Option<u32> {
        self.living(target).map(|monster| monster.magic_defense)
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
    /// The monster has to stand on this map, be in view and be within reach.
    pub(super) fn check_aim(&self, same_map: bool, player: PlayerId, aim: Aim, reach: u8) -> Result<(), AttackRefusal> {
        if !same_map {
            return Err(AttackRefusal::OutOfView);
        }
        self.check_reach(player, aim, reach)
    }

    fn check_reach(&self, player: PlayerId, aim: Aim, reach: u8) -> Result<(), AttackRefusal> {
        let target = self.visible_target(player, aim)?;
        let player = self.players.get(player).ok_or(AttackRefusal::AttackerDead)?;
        if !target.within_tenths(player.cell, reach) {
            return Err(AttackRefusal::OutOfRange);
        }
        Ok(())
    }

    /// Where the monster stands, if the player sees it and may attack it at any distance.
    pub(super) fn visible_target(&self, player: PlayerId, aim: Aim) -> Result<Cell, AttackRefusal> {
        let player = self.players.get(player).ok_or(AttackRefusal::AttackerDead)?;
        if !player.view.contains(Subject::Monster(aim.index)) {
            return Err(AttackRefusal::OutOfView);
        }
        let target = self.monsters.get(&aim.index).ok_or(AttackRefusal::TargetDead)?.cell;
        if UNTARGETABLE.contains(&aim.species) && !self.summons.contains_key(&aim.index) {
            return Err(AttackRefusal::Untargetable);
        }
        if crosses_safe_zone(&self.rules.terrain, player.cell, target) {
            return Err(AttackRefusal::SafeZone);
        }
        Ok(target)
    }

    /// Turns the attacker, notes when, and shows it to whoever sees them.
    pub(super) fn swing(&mut self, order: AttackOrder, facts: &mut Vec<Fact>) {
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
