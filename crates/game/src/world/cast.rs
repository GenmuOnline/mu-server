//! A skill cast on one monster.

use std::time::Duration;

use thiserror::Error;

use super::combat::{Aim, Blow};
use super::{AttackJudges, AttackRefusal, ClassKey, MonsterTarget, PlayerId, World};
use crate::durability::Stroke;
use crate::recovery::{Amount, Shortage, Vitals};
use crate::skills::{SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillTarget};
use crate::{AttackOutcome, Attacker, Fact, Hit, Pace, SkillForce, Spell, Wizardry, resolve_skill_hit};

const TENTHS_PER_CELL: u8 = 10;

/// One request to use a skill on a monster.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cast<'a> {
    /// Casting player.
    pub player: PlayerId,
    /// Skill the player asked for.
    pub skill: &'a SkillKey,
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
    /// Accuracy, damage, reaction and the life left, as for a basic swing.
    pub attack: AttackOutcome,
    /// Mana left once the skill is paid, whether it connected or not.
    pub mana: Amount,
    /// AG left once the skill is paid.
    pub ag: Amount,
    /// What struck, for the wear of the weapon.
    pub stroke: Stroke,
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
    paid: Vitals,
}

impl World {
    /// Uses a skill on a monster; an accepted cast is paid and shown even if it misses.
    pub fn cast(
        &mut self,
        cast: Cast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<CastOutcome, CastRefusal> {
        let Admitted { aim, force, paid } = self.admit_cast(cast, caster, judges.pace)?;
        if let Some(player) = self.player_mut(cast.player) {
            player.buffs.end_guard();
        }
        let mut attack =
            resolve_skill_hit(caster.attacker, force, aim.defender, judges.dice).map_err(AttackRefusal::from)?;
        attack.pace = aim.pace;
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
            mana: paid.mana,
            ag: paid.ag,
            stroke,
        })
    }

    /// Checks target, skill, speed and resources in the order of the original, without using the dice.
    fn admit_cast(
        &mut self,
        cast: Cast<'_>,
        caster: &Caster<'_>,
        pace: &mut dyn super::SwingPace,
    ) -> Result<Admitted, CastRefusal> {
        if !caster.attacker.alive {
            return Err(AttackRefusal::AttackerDead.into());
        }
        let (at, aim) = self.aim_at(cast.target)?;
        let (skill, damage) = caster.targeted(cast.skill)?;
        let (number, map) = self.map_of_player(cast.player)?;
        let class = map
            .players
            .get(cast.player)
            .map(|player| &player.class)
            .filter(|class| skill.allows(class))
            .ok_or(CastRefusal::WrongClass)?;
        let force = caster.force(damage, class)?;
        caster.attacker.check_skill(force).map_err(AttackRefusal::from)?;
        let reach = skill.range.saturating_mul(TENTHS_PER_CELL);
        map.check_aim(number == at, cast.player, aim, reach)?;
        let pace = pace.admit(cast.player, cast.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast.into());
        }
        if let Some(player) = map.players.get_mut(cast.player) {
            player.last_swing = Some(cast.now);
        }
        let paid = caster.vitals.pay(skill.mana, skill.ag)?;
        let aim = Aim { pace, ..aim };
        Ok(Admitted { aim, force, paid })
    }

    fn show_cast(&self, cast: Cast<'_>, target: u16, attack: &AttackOutcome, facts: &mut Vec<Fact>) {
        // The original shows the skill that replaced the one asked for.
        let skill = attack.spell.map_or_else(|| cast.skill.clone(), Spell::key);
        let succeeded = attack.spell.is_none() || attack.ailment.is_some();
        let observers = self.player_observers(cast.player);
        for to in std::iter::once(cast.player).chain(observers) {
            facts.push(Fact::SkillCast {
                to,
                who: cast.player,
                skill: skill.clone(),
                target,
                succeeded,
            });
        }
    }
}

impl<'a> Caster<'a> {
    /// A weapon skill hits with the hands whatever the class; a magic one uses the magic count if there is one.
    fn force(&self, damage: &SkillDamage, class: &ClassKey) -> Result<SkillForce, CastRefusal> {
        Ok(match damage {
            SkillDamage::Weapon { percent, .. } => SkillForce::Hands {
                percent: percent.of(class, self.energy),
            },
            // No cast spends an arrow yet.
            SkillDamage::Bow { .. } => return Err(CastRefusal::NotTargeted),
            &SkillDamage::Magic { base, .. } => self.wizardry.map_or(SkillForce::Hands { percent: 100 }, |wizardry| {
                SkillForce::Magic(wizardry.skill_damage(base), wizardry.bonus)
            }),
        })
    }

    fn targeted(&self, key: &SkillKey) -> Result<(&'a SkillKind, &'a SkillDamage), CastRefusal> {
        let skill = self
            .book
            .listed()
            .iter()
            .any(|place| place.skill == *key)
            .then(|| self.skills.get(&key.0))
            .flatten()
            .ok_or(CastRefusal::UnknownSkill)?;
        match (skill.target, &skill.action) {
            (SkillTarget::Enemy, SkillAction::Damage(damage)) => Ok((skill, damage)),
            _ => Err(CastRefusal::NotTargeted),
        }
    }
}
