//! A skill cast on one monster.

use std::time::Duration;

use thiserror::Error;

use super::combat::{Aim, Blow};
use super::{AttackJudges, AttackRefusal, MonsterTarget, PlayerId, World};
use crate::recovery::{Shortage, Vitals};
use crate::skills::{SkillBook, SkillCatalog, SkillEffect, SkillKind};
use crate::{AttackOutcome, Attacker, Fact, Hit, Pace, Wizardry, resolve_skill_hit};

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
    /// What the player has to pay with.
    pub vitals: Vitals,
    /// The skills the player holds.
    pub book: &'a SkillBook,
    /// Every skill of the generation.
    pub skills: &'a SkillCatalog,
}

/// What an accepted cast decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastOutcome {
    /// Accuracy, damage and reaction, as for a basic swing.
    pub attack: AttackOutcome,
    /// What is left once the skill is paid, whether it connected or not.
    pub paid: Vitals,
}

/// Why a cast did nothing and cost nothing.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum CastRefusal {
    /// The player does not hold the skill.
    #[error("the skill is not known")]
    UnknownSkill,
    /// The skill is not one that is cast on a single target.
    #[error("the skill takes no single target")]
    NotTargeted,
    /// The mana or the AG do not cover it.
    #[error(transparent)]
    Shortage(#[from] Shortage),
    /// What would also stop a basic swing.
    #[error(transparent)]
    Attack(#[from] AttackRefusal),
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
        let skill = caster.targeted(cast.skill)?;
        let (aim, paid) = self.admit_cast(cast, caster, skill, judges.pace)?;
        let magic = caster.wizardry.map(|wizardry| wizardry.skill_damage(skill.damage));
        let mut attack =
            resolve_skill_hit(caster.attacker, magic, aim.defender, judges.dice).map_err(AttackRefusal::from)?;
        attack.pace = aim.pace;
        self.show_cast(cast, aim.index, attack.hit, facts);
        let blow = Blow {
            player: cast.player,
            level: caster.attacker.level,
            share: caster.attacker.share,
            target: cast.target,
            index: aim.index,
            now: cast.now,
        };
        self.settle(blow, &attack, facts)?;
        Ok(CastOutcome { attack, paid })
    }

    /// Checks target, speed and resources in the order of the original, without using the dice.
    fn admit_cast(
        &mut self,
        cast: Cast,
        caster: &Caster<'_>,
        skill: &SkillKind,
        pace: &mut dyn super::SwingPace,
    ) -> Result<(Aim, Vitals), CastRefusal> {
        if !caster.attacker.alive {
            return Err(AttackRefusal::AttackerDead.into());
        }
        let (at, aim) = self.aim_at(cast.target)?;
        let reach = skill.range.saturating_mul(TENTHS_PER_CELL);
        let (number, map) = self.map_of_player(cast.player)?;
        map.check_aim(number == at, cast.player, aim, reach)?;
        let pace = pace.admit(cast.player, cast.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast.into());
        }
        if let Some(player) = map.players.get_mut(cast.player) {
            player.last_swing = Some(cast.now);
        }
        let paid = caster.vitals.pay(skill.mana, skill.ag)?;
        Ok((Aim { pace, ..aim }, paid))
    }

    fn show_cast(&self, cast: Cast, target: u16, hit: Hit, facts: &mut Vec<Fact>) {
        let observers = self.player_observers(cast.player);
        for to in std::iter::once(cast.player).chain(observers) {
            facts.push(Fact::SkillCast {
                to,
                who: cast.player,
                skill: cast.skill,
                target,
                landed: matches!(hit, Hit::Damaged { .. }),
            });
        }
    }
}

impl<'a> Caster<'a> {
    fn targeted(&self, number: u8) -> Result<&'a SkillKind, CastRefusal> {
        let held = self.book.listed().iter().any(|place| place.number == number);
        let skill = self
            .skills
            .get(number)
            .filter(|_| held)
            .ok_or(CastRefusal::UnknownSkill)?;
        match skill.effect {
            SkillEffect::Targeted => Ok(skill),
            SkillEffect::Area => Err(CastRefusal::NotTargeted),
        }
    }
}
