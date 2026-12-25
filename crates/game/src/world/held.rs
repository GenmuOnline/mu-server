//! A skill the world accepted that waits for its ammunition before it has any effect.

use std::time::Duration;

use super::area::Announced;
use super::cast::{Admitted, Charge};
use super::{AreaBlow, AreaCast, AreaOutcome, AttackJudges, Cast, CastRefusal, Caster};
use super::{MonsterTarget, PlayerId, World};
use crate::recovery::{Amount, Vitals};
use crate::skills::SkillKey;
use crate::{Attacker, Cell, Dice, Fact};

const TENTHS_PER_CELL: u8 = 10;

/// What a released skill did.
#[derive(Clone, Debug, PartialEq)]
pub struct Released {
    /// Mana left once the skill is paid.
    pub mana: Amount,
    /// AG left once the skill is paid.
    pub ag: Amount,
    /// One blow per monster hit; empty when the client still has to list them.
    pub blows: Vec<AreaBlow>,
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
        target: MonsterTarget,
        admitted: Admitted,
    },
}

impl World {
    /// As [`World::cast_area`], but a cast that spends ammunition has no effect until it is released.
    pub fn hold_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<Option<AreaOutcome>, CastRefusal> {
        let announced = self.admit_area(cast, caster, judges.pace)?;
        if !announced.charge.spends_ammunition() {
            let outcome = self.perform_area(cast, announced, caster.attacker, (judges.dice, facts))?;
            return Ok(Some(outcome));
        }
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
        let admitted = self.admit_cast(cast, caster, judges.pace)?;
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

    /// Gives a held skill its effect, paid from what the player has now.
    ///
    /// Death, a map change or losing the reach drops it without charging or opening a window.
    pub fn release(
        &mut self,
        player: PlayerId,
        (vitals, now): (Vitals, Duration),
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) -> Result<Option<Released>, CastRefusal> {
        let Some(mut held) = self.player_mut(player).and_then(|player| player.held.take()) else {
            return Ok(None);
        };
        let paid = vitals.pay(held.cost.0, held.cost.1)?;
        held.attacker.life = paid.life.to_single();
        let blows = match held.order {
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
                self.perform_area(cast, announced, &held.attacker, (dice, facts))?.blows
            }
            Order::Target { target, mut admitted } => {
                admitted.charge.paid = paid;
                let cast = Cast {
                    player,
                    skill: &held.skill,
                    target,
                    now,
                };
                vec![self.release_on_target((cast, held.range), admitted, &held.attacker, (dice, facts))?]
            }
        };
        Ok(Some(Released {
            mana: paid.mana,
            ag: paid.ag,
            blows,
        }))
    }

    /// The monster is read again, since it may have moved or died while the ammunition was spent.
    fn release_on_target(
        &mut self,
        (cast, range): (Cast<'_>, u8),
        mut admitted: Admitted,
        attacker: &Attacker,
        (dice, facts): (&mut dyn Dice, &mut Vec<Fact>),
    ) -> Result<AreaBlow, CastRefusal> {
        let (at, aim) = self.aim_at(cast.target)?;
        let (number, map) = self.map_of_player(cast.player)?;
        map.check_aim(number == at, cast.player, aim, range.saturating_mul(TENTHS_PER_CELL))?;
        admitted.aim = aim;
        let (index, defense) = (aim.index, self.blow_defense(cast.target, admitted.force));
        let outcome = self.perform_cast(cast, admitted, attacker, (dice, facts))?;
        Ok(AreaBlow {
            index,
            attack: outcome.attack,
            defense,
            stroke: outcome.stroke,
        })
    }

    fn hold(&mut self, player: PlayerId, held: Held) {
        if let Some(player) = self.player_mut(player) {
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
