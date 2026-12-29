//! A skill the world accepted that waits for its ammunition before it has any effect.

use std::time::Duration;

use super::area::Announced;
use super::cast::{Admitted, CastAim, Charge};
use super::{
    AreaBlow, AreaCast, AreaHits, AreaOutcome, AttackJudges, AttackOrder, AttackRefusal, Cast, CastRefusal, Caster,
};
use super::{PlayerId, SwingPace, Target, World};
use crate::recovery::{Amount, Vitals};
use crate::skills::SkillKey;
use crate::{Attacker, Cell, Dice, Fact, Pace, WeaponReach};
use crate::{Combatants, PlayerCombatTarget, PlayerDefense};

const TENTHS_PER_CELL: u8 = 10;

/// What a released skill did.
#[derive(Clone, Debug, PartialEq)]
pub struct Released {
    /// Mana left once the skill is paid.
    pub mana: Amount,
    /// AG left once the skill is paid.
    pub ag: Amount,
    /// One blow per resolved hit. A listed skill can still be waiting for its targets.
    pub blows: Vec<AreaBlow>,
    /// Whether releasing paid the costs of a skill.
    pub paid_skill: bool,
}

/// An admitted basic shot waiting for its arrow.
pub(super) struct HeldSwing {
    order: AttackOrder,
    attacker: Attacker,
    pace: Pace,
    weapon: WeaponReach,
}

/// An accepted skill, with the values that admitted it.
pub(super) struct Held {
    attacker: Attacker,
    cost: (u16, u16),
    /// How far the skill reaches, to judge it again once the caster may have stepped.
    range: u8,
    skill: SkillKey,
    order: Order,
}

enum Order {
    Area {
        cell: Cell,
        heading: u8,
        announced: Announced,
    },
    Target {
        target: Target,
        admitted: Admitted,
    },
}

impl World {
    /// Accepts and shows a PvP shot before the ammunition is spent.
    pub fn hold_swing(
        &mut self,
        order: AttackOrder,
        (attacker, weapon): (&Attacker, WeaponReach),
        mut judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<(), AttackRefusal> {
        if !attacker.alive || !self.can_fight(order.player) {
            return Err(AttackRefusal::AttackerDead);
        }
        let pace = match order.target {
            Target::Summon(target) => {
                self.admit_summon_swing((order, target), attacker, &mut judges, facts)?
                    .pace
            }
            _ => self.admit_player_swing(order, attacker, &mut judges, facts)?.1,
        };
        let player = self.player_mut(order.player).ok_or(AttackRefusal::AttackerDead)?;
        player.held = None;
        player.held_swing = Some(HeldSwing {
            order,
            attacker: attacker.clone(),
            pace,
            weapon,
        });
        Ok(())
    }

    fn release_swing(
        &mut self,
        mut held: HeldSwing,
        (vitals, now): (Vitals, Duration),
        (dice, combatants, paid_attacker): (&mut dyn Dice, &dyn Combatants, Option<&Attacker>),
        facts: &mut Vec<Fact>,
    ) -> Result<Released, AttackRefusal> {
        held.order.now = now;
        held.attacker = paid_attacker.cloned().unwrap_or(held.attacker);
        held.attacker.life = vitals.life.to_single();
        let (index, defense, attack) = match held.order.target {
            Target::Summon(target) => {
                let mut aim = self.check_summon(held.order.player, target, held.attacker.reach, None)?;
                aim.pace = held.pace;
                let attack = self.resolve_summon_swing((held.order, target), &held.attacker, aim, (dice, facts))?;
                (aim.index, aim.defender.defense, attack)
            }
            Target::Player(target) => {
                let (index, _, defense) =
                    self.release_opponent(held.order.player, target, held.attacker.reach, combatants)?;
                let attack =
                    self.resolve_player_swing(held.order, &held.attacker, (index, defense, held.pace), (dice, facts))?;
                (index, defense.defender.defense, attack)
            }
            Target::Monster(_) => return Err(AttackRefusal::TargetDead),
        };
        Ok(Released {
            mana: vitals.mana,
            ag: vitals.ag,
            blows: vec![AreaBlow {
                index,
                attack,
                defense,
                stroke: crate::durability::Stroke::Physical,
            }],
            paid_skill: false,
        })
    }

    /// As [`World::cast_area`], but a cast that spends ammunition has no effect until it is released.
    pub fn hold_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<Option<AreaOutcome>, CastRefusal> {
        let Some((mut outcome, hits)) = self.begin_held_area(cast, caster, (judges.pace, judges.combatants), facts)?
        else {
            return Ok(None);
        };
        outcome.blows = self.finish_area_hits(hits, (judges.dice, judges.combatants), facts)?;
        Ok(Some(outcome))
    }

    /// Admits a cast and returns its pending blows only when its ammunition has been settled.
    pub fn begin_held_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        (pace, combatants): (&mut dyn SwingPace, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Option<(AreaOutcome, Option<AreaHits>)>, CastRefusal> {
        let mut announced = self.admit_area(cast, caster, pace)?;
        if !announced.charge.spends_ammunition() {
            return Ok(Some(self.start_paid_area(
                cast,
                announced,
                caster.attacker,
                (combatants, facts),
            )));
        }
        self.admit_area_summons(cast, &mut announced, caster.attacker, combatants);
        let held = Held {
            attacker: caster.attacker.clone(),
            cost: caster.cost(cast.skill)?,
            range: caster.range(cast.skill)?,
            skill: cast.skill.clone(),
            order: Order::Area {
                cell: cast.cell,
                heading: cast.heading,
                announced,
            },
        };
        self.hold(cast.player, held);
        Ok(None)
    }

    /// As [`World::cast`], but a cast that spends ammunition has no effect until it is released.
    pub fn hold_cast(
        &mut self,
        cast: Cast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<Option<super::CastOutcome>, CastRefusal> {
        let admitted = self.admit_cast(cast, caster, (judges.pace, judges.combatants), facts)?;
        if !admitted.charge.spends_ammunition() {
            let outcome = self.perform_cast(cast, admitted, caster.attacker, (judges.dice, facts))?;
            return Ok(Some(outcome));
        }
        let held = Held {
            attacker: caster.attacker.clone(),
            cost: caster.cost(cast.skill)?,
            range: caster.range(cast.skill)?,
            skill: cast.skill.clone(),
            order: Order::Target {
                target: cast.target,
                admitted,
            },
        };
        self.hold(cast.player, held);
        Ok(None)
    }

    /// Applies a held shot only if the weapon still agrees and the target still reaches.
    pub fn release(
        &mut self,
        player: PlayerId,
        (vitals, now, weapon): (Vitals, Duration, WeaponReach),
        (dice, combatants): (&mut dyn Dice, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Option<Released>, CastRefusal> {
        let Some((mut released, hits)) =
            self.begin_release(player, (vitals, now, weapon), (dice, combatants, None), facts)?
        else {
            return Ok(None);
        };
        released
            .blows
            .extend(self.finish_area_hits(hits, (dice, combatants), facts)?);
        Ok(Some(released))
    }

    /// Drops the admitted shot when the paid projectile no longer belongs to its weapon.
    pub fn cancel_held_shot(&mut self, player: PlayerId) {
        if let Some(player) = self.player_mut(player) {
            player.held = None;
            player.held_swing = None;
        }
    }

    /// Releases a paid shot, leaving any automatic area blows for the host to settle in order.
    pub fn begin_release(
        &mut self,
        player: PlayerId,
        (vitals, now, weapon): (Vitals, Duration, WeaponReach),
        (dice, combatants, paid_attacker): (&mut dyn Dice, &dyn Combatants, Option<&Attacker>),
        facts: &mut Vec<Fact>,
    ) -> Result<Option<(Released, Option<AreaHits>)>, CastRefusal> {
        if !self.can_fight(player) {
            return Ok(None);
        }
        if let Some(held) = self.player_mut(player).and_then(|player| player.held_swing.take()) {
            if held.weapon != weapon {
                return Ok(None);
            }
            return self
                .release_swing(held, (vitals, now), (dice, combatants, paid_attacker), facts)
                .map(|released| Some((released, None)))
                .map_err(Into::into);
        }
        let Some(mut held) = self.player_mut(player).and_then(|player| player.held.take()) else {
            return Ok(None);
        };
        if weapon.ammunition().is_none() {
            return Ok(None);
        }
        let paid = vitals.pay(held.cost.0, held.cost.1)?;
        held.attacker = paid_attacker.cloned().unwrap_or(held.attacker);
        held.attacker.life = paid.life.to_single();
        let (blows, hits) = match held.order {
            Order::Area {
                cell,
                heading,
                mut announced,
            } => {
                announced.charge.paid = paid;
                let (_, map) = self.map_of_player(player)?;
                map.check_announced(player, cell, held.range)?;
                let cast = AreaCast {
                    player,
                    skill: &held.skill,
                    cell,
                    heading,
                    now,
                };
                let (outcome, hits) = self.start_paid_area(cast, announced, &held.attacker, (combatants, facts));
                (outcome.blows, hits)
            }
            Order::Target { target, mut admitted } => {
                admitted.charge.paid = paid;
                let cast = Cast {
                    player,
                    skill: &held.skill,
                    target,
                    now,
                };
                let blow =
                    self.release_on_target((cast, held.range), admitted, &held.attacker, (dice, combatants, facts))?;
                (vec![blow], None)
            }
        };
        let released = Released {
            mana: paid.mana,
            ag: paid.ag,
            blows,
            paid_skill: true,
        };
        Ok(Some((released, hits)))
    }

    /// The target is read again, since it may have moved or died while the ammunition was spent.
    fn release_on_target(
        &mut self,
        (cast, range): (Cast<'_>, u8),
        mut admitted: Admitted,
        attacker: &Attacker,
        (dice, combatants, facts): (&mut dyn Dice, &dyn Combatants, &mut Vec<Fact>),
    ) -> Result<AreaBlow, CastRefusal> {
        let reach = range.saturating_mul(TENTHS_PER_CELL);
        let aim = match cast.target {
            Target::Monster(_) => self.aim_cast(cast, attacker.level, reach, combatants)?,
            Target::Summon(target) => CastAim::Monster(self.check_summon(cast.player, target, reach, None)?),
            Target::Player(target) => {
                let (index, center, defense) = self.release_opponent(cast.player, target, reach, combatants)?;
                CastAim::Player {
                    player: target.player,
                    index,
                    center,
                    defense,
                }
            }
        };
        admitted.aim = aim;
        let (index, defense) = (aim.index(), aim.for_wear(self, cast.target, admitted.force));
        let outcome = self.perform_cast(cast, admitted, attacker, (dice, facts))?;
        Ok(AreaBlow {
            index,
            attack: outcome.attack,
            defense,
            stroke: outcome.stroke,
        })
    }

    fn release_opponent(
        &self,
        player: PlayerId,
        target: PlayerCombatTarget,
        reach: u8,
        combatants: &dyn Combatants,
    ) -> Result<(u16, Cell, PlayerDefense), AttackRefusal> {
        let (_, index, center) = self.visible_opponent(player, target)?;
        let (_, from) = self.where_is(player).ok_or(AttackRefusal::AttackerDead)?;
        if !center.within_tenths(from, reach) {
            return Err(AttackRefusal::OutOfRange);
        }
        let defense = combatants.defense(target.player).ok_or(AttackRefusal::TargetDead)?;
        Ok((index, center, defense))
    }

    fn hold(&mut self, player: PlayerId, held: Held) {
        if let Some(player) = self.player_mut(player) {
            player.held_swing = None;
            player.held = Some(held);
        }
    }
}

impl Caster<'_> {
    fn cost(&self, skill: &SkillKey) -> Result<(u16, u16), CastRefusal> {
        let skill = self.held(skill)?;
        Ok((skill.mana, skill.ag))
    }

    fn range(&self, skill: &SkillKey) -> Result<u8, CastRefusal> {
        Ok(self.held(skill)?.range)
    }
}

impl Charge {
    fn spends_ammunition(&self) -> bool {
        self.projectile.spent().is_some()
    }
}
