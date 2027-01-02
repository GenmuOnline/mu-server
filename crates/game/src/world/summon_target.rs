use std::time::Duration;

use super::combat::Aim;
use super::summons::percent;
use super::{AttackJudges, AttackOrder, AttackRefusal, Combatants, MonsterTarget, PlayerCombatTarget, PlayerId, World};
use crate::combat::resolve_hit;
use crate::engagement::Quarry;
use crate::{AttackOutcome, Attacker, Cell, Fact, Hit, Pace};

/// A summon life and the owner it had when it was named.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonTarget {
    /// The particular creature life.
    pub life: MonsterTarget,
    /// The player who owns that life.
    pub owner: PlayerId,
}

impl World {
    pub(super) fn visible_summon(
        &self,
        attacker: PlayerId,
        target: SummonTarget,
    ) -> Result<(Cell, Aim), AttackRefusal> {
        let monster = self.living(target.life).ok_or(AttackRefusal::TargetDead)?;
        if self.summon_of(target.owner) != Some(target.life.monster) || !self.can_fight(target.owner) {
            return Err(AttackRefusal::TargetDead);
        }
        if target.owner == attacker {
            return Err(AttackRefusal::Untargetable);
        }
        let map = self.maps.get(&monster.map).ok_or(AttackRefusal::TargetDead)?;
        if !map.players.contains_key(attacker) {
            return Err(AttackRefusal::OutOfView);
        }
        let aim = Self::monster_aim(monster);
        Ok((map.visible_target(attacker, aim)?, aim))
    }

    pub(super) fn summon_eligibility(
        &self,
        (attacker, level): (PlayerId, u16),
        target: SummonTarget,
        combatants: &dyn Combatants,
    ) -> Result<(), AttackRefusal> {
        let rules = self.versus.ok_or(AttackRefusal::PvpDisabled)?;
        let defense = combatants.defense(target.owner).ok_or(AttackRefusal::TargetDead)?;
        self.check_pvp_levels((attacker, level), (target.owner, defense.level), (rules, combatants))
    }

    /// A paid projectile retains the owner eligibility checked on admission.
    pub(super) fn check_summon(
        &self,
        attacker: PlayerId,
        target: SummonTarget,
        reach: u8,
        eligibility: Option<(u16, &dyn Combatants)>,
    ) -> Result<Aim, AttackRefusal> {
        let (cell, aim) = self.visible_summon(attacker, target)?;
        if let Some((level, combatants)) = eligibility {
            self.summon_eligibility((attacker, level), target, combatants)?;
        }
        let (_, from) = self.where_is(attacker).ok_or(AttackRefusal::AttackerDead)?;
        if !cell.within_tenths(from, reach) {
            return Err(AttackRefusal::OutOfRange);
        }
        Ok(aim)
    }

    pub(super) fn admit_summon_swing(
        &mut self,
        (order, target): (AttackOrder, SummonTarget),
        attacker: &Attacker,
        judges: &mut AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<Aim, AttackRefusal> {
        attacker.check_damage(self.hits)?;
        let aim = self.check_summon(
            order.player,
            target,
            attacker.reach,
            Some((attacker.level, judges.combatants)),
        );
        let (_, map) = self.map_of_player(order.player)?;
        let aim = aim.inspect_err(|refusal| {
            if judges.pace.shows_refused()
                && matches!(
                    refusal,
                    AttackRefusal::SafeZone
                        | AttackRefusal::OutOfRange
                        | AttackRefusal::PvpDisabled
                        | AttackRefusal::LevelTooLow
                        | AttackRefusal::SameParty
                )
            {
                map.swing(order, facts);
            }
        })?;
        let pace = judges.pace.admit(order.player, order.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast);
        }
        map.swing(order, facts);
        Ok(Aim { pace, ..aim })
    }

    pub(super) fn attack_summon(
        &mut self,
        (order, target): (AttackOrder, SummonTarget),
        attacker: &Attacker,
        mut judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AttackOutcome, AttackRefusal> {
        let aim = self.admit_summon_swing((order, target), attacker, &mut judges, facts)?;
        self.resolve_summon_swing((order, target), attacker, aim, (judges.dice, facts))
    }

    pub(super) fn resolve_summon_swing(
        &mut self,
        (order, target): (AttackOrder, SummonTarget),
        attacker: &Attacker,
        aim: Aim,
        (dice, facts): (&mut dyn crate::Dice, &mut Vec<Fact>),
    ) -> Result<AttackOutcome, AttackRefusal> {
        let mut outcome = resolve_hit(attacker, aim.defender, (self.hits, self.engagement), dice)?;
        outcome.pace = aim.pace;
        self.settle_summon((order.player, order.now), target, &outcome, facts)?;
        Ok(outcome)
    }

    pub(super) fn settle_summon(
        &mut self,
        (attacker, now): (PlayerId, Duration),
        target: SummonTarget,
        outcome: &AttackOutcome,
        facts: &mut Vec<Fact>,
    ) -> Result<(), AttackRefusal> {
        let summon = self
            .monsters
            .get_mut(target.life.monster)
            .ok_or(AttackRefusal::TargetDead)?;
        let index = summon.index;
        let amount = match outcome.hit {
            Hit::Missed => 0,
            Hit::Damaged { amount, .. } => amount,
        };
        if amount > 0 {
            facts.push(Fact::SummonAggression {
                attacker,
                owner: target.owner,
            });
            if summon.life.hurt(amount) {
                facts.push(Fact::SummonKilled {
                    attacker,
                    index,
                    level: summon.level,
                });
                facts.push(Fact::SummonLife {
                    to: target.owner,
                    percent: 0,
                });
                self.bury_summon(target.owner, target.life.monster, facts);
                return Ok(());
            }
            facts.push(Fact::SummonLife {
                to: target.owner,
                percent: percent(summon.life.left(), summon.life.max()),
            });
        }
        if matches!(outcome.hit, Hit::Damaged { .. })
            && let Some(player) = self.player_mut(attacker)
        {
            let opponent = PlayerCombatTarget {
                player: attacker,
                life: player.life,
            };
            self.queue_reaction((target.life.monster, Quarry::Opponent(opponent)), outcome.provokes, now);
        }
        facts.push(Fact::AttackResult {
            to: attacker,
            target: index,
            hit: outcome.hit,
        });
        Ok(())
    }
}
