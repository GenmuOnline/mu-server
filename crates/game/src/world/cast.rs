//! A skill cast on one monster, and what any cast costs.

use std::time::Duration;

use thiserror::Error;

use super::combat::{Aim, Blow};
use super::{AttackJudges, AttackRefusal, Map, MonsterTarget, PlayerId, SwingPace, World};
use crate::ammunition::{NoAmmunition, Shot};
use crate::durability::Stroke;
use crate::recovery::{Amount, Shortage, Vitals};
use crate::skills::{AreaLimits, SkillBook, SkillCatalog, SkillEffect, SkillKind};
use crate::{AttackOutcome, Attacker, Fact, Hit, Pace, SkillForce, Spell, Wizardry, resolve_skill_hit};

const TENTHS_PER_CELL: u8 = 10;

/// One request to use a skill on a monster.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cast {
    /// Casting player.
    pub player: PlayerId,
    /// Skill number the client asked for.
    pub skill: u8,
    /// Targeted monster.
    pub target: MonsterTarget,
    /// Instant the skill is resolved.
    pub now: Duration,
}

/// What the player brings to a cast, read at the instant it is resolved.
#[derive(Clone, Copy, Debug)]
pub struct Caster<'a> {
    /// The same values a basic swing uses.
    pub attacker: &'a Attacker,
    /// Magic damage of a Dark Wizard or Magic Gladiator; absent, a skill hits with the hands.
    pub wizardry: Option<Wizardry>,
    /// Energy, which raises the weapon skills.
    pub energy: u16,
    /// Whether the weapon skills scale as a Magic Gladiator's.
    pub magic_gladiator: bool,
    /// What the player has to pay with.
    pub vitals: Vitals,
    /// The skills the player holds.
    pub book: &'a SkillBook,
    /// Every skill of the generation.
    pub skills: &'a SkillCatalog,
    /// What bounds the lists of targets of an area skill.
    pub limits: AreaLimits,
    /// What the equipped bow or crossbow would shoot, for the skills that take one.
    pub shot: Result<Option<Shot>, NoAmmunition>,
}

/// What an accepted cast decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastOutcome {
    /// Accuracy, damage, reaction and the life left, as for a basic swing.
    pub attack: AttackOutcome,
    /// Mana left once the skill is paid, whether it connected or not.
    pub mana: Amount,
    /// AG left once the skill is paid.
    pub ag: Amount,
    /// What struck, for the wear of the weapon.
    pub stroke: Stroke,
    /// Ammunition to spend before applying the blow.
    pub shot: Option<Shot>,
}

/// Why a cast had no effect; only a shortage has already spent the attack turn.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum CastRefusal {
    /// The player does not hold the skill.
    #[error("the skill is not known")]
    UnknownSkill,
    /// The skill is not one that is cast on a single target.
    #[error("the skill takes no single target")]
    NotTargeted,
    /// The skill is not one that is announced on a cell.
    #[error("the skill covers no area")]
    NotArea,
    /// The skill shoots and there is nothing to shoot with.
    #[error(transparent)]
    NoAmmunition(#[from] NoAmmunition),
    /// The class or its evolution does not allow the skill.
    #[error("the class cannot use the skill")]
    WrongClass,
    /// The mana or the AG do not cover it.
    #[error(transparent)]
    Shortage(#[from] Shortage),
    /// What would also stop a basic swing.
    #[error(transparent)]
    Attack(#[from] AttackRefusal),
}

/// A cast that passed every check and is paid for.
struct Admitted {
    aim: Aim,
    force: SkillForce,
    charge: Charge,
}

/// The attack turn a cast asks for.
pub(super) struct Turn<'a> {
    pub(super) player: PlayerId,
    pub(super) now: Duration,
    pub(super) pace: &'a mut dyn SwingPace,
}

/// What an accepted cast cost.
pub(super) struct Charge {
    pub(super) pace: Pace,
    pub(super) paid: Vitals,
    pub(super) shot: Option<Shot>,
}

impl World {
    /// Uses a skill on a monster; an accepted cast is paid and shown even if it misses.
    pub fn cast(
        &mut self,
        cast: Cast,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<CastOutcome, CastRefusal> {
        let Admitted { aim, force, charge } = self.admit_cast(cast, caster, judges.pace)?;
        self.end_guard(cast.player);
        let mut attack =
            resolve_skill_hit(caster.attacker, force, aim.defender, judges.dice).map_err(AttackRefusal::from)?;
        attack.pace = charge.pace;
        self.point_summon(cast.player, cast.target);
        // The original reports a missed blow before it echoes the skill.
        let missed = matches!(attack.hit, Hit::Missed);
        if !missed {
            self.show_cast(cast, aim.index, &attack, facts);
        }
        let blow = Blow {
            player: cast.player,
            level: caster.attacker.level,
            share: caster.attacker.share,
            target: cast.target,
            index: aim.index,
            now: cast.now,
        };
        self.settle(blow, &attack, facts)?;
        if missed {
            self.show_cast(cast, aim.index, &attack, facts);
        }
        let stroke = match force {
            SkillForce::Magic(..) => Stroke::Magical,
            SkillForce::Hands { .. } => Stroke::Physical,
        };
        Ok(CastOutcome {
            attack,
            mana: charge.paid.mana,
            ag: charge.paid.ag,
            stroke,
            shot: charge.shot,
        })
    }

    /// Checks target, skill, speed and resources in the order of the original, without using the dice.
    fn admit_cast(
        &mut self,
        cast: Cast,
        caster: &Caster<'_>,
        pace: &mut dyn SwingPace,
    ) -> Result<Admitted, CastRefusal> {
        if !caster.attacker.alive {
            return Err(AttackRefusal::AttackerDead.into());
        }
        let (at, aim) = self.aim_at(cast.target)?;
        let skill = caster.held(cast.skill)?;
        let radius = match skill.effect {
            SkillEffect::Targeted => None,
            SkillEffect::TargetedThenListed { radius } => Some(radius),
            SkillEffect::Around { .. }
            | SkillEffect::Listed { .. }
            | SkillEffect::Summon { .. }
            | SkillEffect::Teleport { .. }
            | SkillEffect::Support(_) => return Err(CastRefusal::NotTargeted),
        };
        let (number, map) = self.map_of_player(cast.player)?;
        map.check_class(cast.player, skill)?;
        let force = caster.force(skill);
        caster.attacker.check_skill(force).map_err(AttackRefusal::from)?;
        let reach = skill.range.saturating_mul(TENTHS_PER_CELL);
        map.check_aim(number == at, cast.player, aim, reach)?;
        let turn = Turn {
            player: cast.player,
            now: cast.now,
            pace,
        };
        let charge = map.charge(turn, skill, caster)?;
        if let Some(radius) = radius {
            map.open_on_target(cast.player, aim, (skill.number, radius), cast.now);
        }
        Ok(Admitted { aim, force, charge })
    }

    /// Casting another skill drops the shield defense.
    pub(super) fn end_guard(&mut self, player: PlayerId) {
        if let Some(player) = self.player_mut(player) {
            player.buffs.end_guard();
        }
    }

    fn show_cast(&self, cast: Cast, target: u16, attack: &AttackOutcome, facts: &mut Vec<Fact>) {
        // The original shows the skill that replaced the one asked for.
        let skill = attack.spell.map_or(cast.skill, Spell::number);
        let succeeded = attack.spell.is_none() || attack.ailment.is_some();
        let observers = self.player_observers(cast.player);
        for to in std::iter::once(cast.player).chain(observers) {
            facts.push(Fact::SkillCast {
                to,
                who: cast.player,
                skill,
                target,
                succeeded,
            });
        }
    }
}

impl Map {
    pub(super) fn check_class(&self, player: PlayerId, skill: &SkillKind) -> Result<(), CastRefusal> {
        let allowed = self
            .players
            .get(player)
            .is_some_and(|player| skill.allows(&player.class));
        if allowed { Ok(()) } else { Err(CastRefusal::WrongClass) }
    }

    /// Ammunition first, then the attack turn, then the resources: only a shortage keeps the turn.
    pub(super) fn charge(
        &mut self,
        turn: Turn<'_>,
        skill: &SkillKind,
        caster: &Caster<'_>,
    ) -> Result<Charge, CastRefusal> {
        let shot = caster.projectile(skill)?;
        let pace = turn.pace.admit(turn.player, turn.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast.into());
        }
        if let Some(player) = self.players.get_mut(turn.player) {
            player.last_swing = Some(turn.now);
        }
        let paid = caster.vitals.pay(skill.mana, skill.ag)?;
        Ok(Charge { pace, paid, shot })
    }
}

impl<'a> Caster<'a> {
    /// A weapon skill hits with the hands whatever the class; any other uses the magic count if there is one.
    pub(super) fn force(&self, skill: &SkillKind) -> SkillForce {
        match (skill.weapon_scaling, self.wizardry) {
            (Some(scaling), _) => SkillForce::Hands {
                percent: scaling.percent_for(self.energy, self.magic_gladiator),
            },
            (None, Some(wizardry)) => SkillForce::Magic(wizardry.skill_damage(skill.damage), wizardry.bonus),
            (None, None) => SkillForce::Hands { percent: 100 },
        }
    }

    pub(super) fn held(&self, number: u8) -> Result<&'a SkillKind, CastRefusal> {
        self.book
            .listed()
            .iter()
            .filter_map(|place| self.skills.get(&place.skill.0))
            .find(|kind| kind.number == number)
            .ok_or(CastRefusal::UnknownSkill)
    }

    fn projectile(&self, skill: &SkillKind) -> Result<Option<Shot>, NoAmmunition> {
        if !skill.shoots {
            return Ok(None);
        }
        self.shot?.ok_or(NoAmmunition).map(Some)
    }
}
