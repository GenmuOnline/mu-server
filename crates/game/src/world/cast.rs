//! A skill cast on one opponent, and what any cast costs.

use std::time::Duration;

use thiserror::Error;

use super::area::stroke_of;
use super::combat::{Aim, Blow};
use super::versus::player_blow;
use super::{AttackJudges, AttackRefusal, ClassKey, Map, PlayerId, SupportRefusal, SwingPace, World};
use crate::ammunition::{NoAmmunition, Shot};
use crate::combat::resolve_player_skill_hit;
use crate::durability::Stroke;
use crate::recovery::{Amount, Shortage, Vitals};
use crate::skills::{AreaLimits, SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillTarget};
use crate::{
    AttackOutcome, Attacker, CastTarget, Dice, Fact, Hit, Pace, SkillForce, Spell, Wizardry, resolve_skill_hit,
};
use crate::{Cell, Combatants, PlayerDefense, Target};

pub(super) const TENTHS_PER_CELL: u8 = 10;

/// One request to use a skill on an opponent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cast<'a> {
    /// Casting player.
    pub player: PlayerId,
    /// Skill the player asked for.
    pub skill: &'a SkillKey,
    /// Targeted life.
    pub target: Target,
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
    /// The support cannot reach that receiver.
    #[error(transparent)]
    Support(#[from] SupportRefusal),
}

/// A cast that passed every check and is paid for.
pub(super) struct Admitted {
    pub(super) aim: CastAim,
    pub(super) force: SkillForce,
    pub(super) charge: Charge,
    /// Set for a skill whose targets the client then lists.
    radius: Option<u8>,
}

#[derive(Clone, Copy)]
pub(super) enum CastAim {
    Monster(Aim),
    Player {
        player: PlayerId,
        index: u16,
        center: Cell,
        defense: PlayerDefense,
    },
}

impl CastAim {
    pub(super) fn index(self) -> u16 {
        match self {
            Self::Monster(aim) => aim.index,
            Self::Player { index, .. } => index,
        }
    }

    pub(super) fn for_wear(self, world: &World, target: Target, force: SkillForce) -> u32 {
        match (self, target) {
            (Self::Monster(_), Target::Monster(monster)) => world.blow_defense(monster, force),
            (Self::Monster(_), Target::Summon(summon)) => world.blow_defense(summon.life, force),
            (Self::Player { defense, .. }, _) => defense.defender.defense,
            _ => 0,
        }
    }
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
    pub(super) projectile: Projectile,
}

/// What a cast sends flying.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Projectile {
    Unneeded,
    Spent(Shot),
    /// As in 1.02i, the cast is paid and does no damage.
    Missing,
}

impl Projectile {
    pub(super) fn spent(self) -> Option<Shot> {
        match self {
            Self::Spent(shot) => Some(shot),
            Self::Unneeded | Self::Missing => None,
        }
    }
}

impl World {
    /// Uses a skill on an opponent; an accepted cast is paid and shown even if it misses.
    pub fn cast(
        &mut self,
        cast: Cast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<CastOutcome, CastRefusal> {
        let admitted = self.admit_cast(cast, caster, (judges.pace, judges.combatants), facts)?;
        self.perform_cast(cast, admitted, caster.attacker, (judges.dice, facts))
    }

    /// Gives a paid cast its effect: the window of its lists, the blow and what is shown.
    pub(super) fn perform_cast(
        &mut self,
        cast: Cast<'_>,
        admitted: Admitted,
        attacker: &Attacker,
        (dice, facts): (&mut dyn Dice, &mut Vec<Fact>),
    ) -> Result<CastOutcome, CastRefusal> {
        let Admitted {
            aim,
            force,
            charge,
            radius,
        } = admitted;
        let window = self.target_window(cast, aim, radius, charge.projectile)?;
        self.end_guard(cast.player);
        self.point_summon(cast.player, cast.target);
        let stroke = stroke_of(force);
        let outcome = |attack| CastOutcome {
            attack,
            mana: charge.paid.mana,
            ag: charge.paid.ag,
            stroke,
            shot: charge.projectile.spent(),
        };
        if charge.projectile == Projectile::Missing {
            let attack = AttackOutcome {
                pace: charge.pace,
                ..AttackOutcome::missed(attacker)
            };
            self.commit_target_window(cast.player, window);
            self.show_cast(cast, aim.index(), Some(&attack), facts);
            return Ok(outcome(attack));
        }
        let mut attack = match aim {
            CastAim::Monster(aim) => {
                resolve_skill_hit(attacker, force, aim.defender, (self.hits, self.engagement), dice)
            }
            CastAim::Player { player, defense, .. } => {
                resolve_player_skill_hit(attacker, force, (defense, self.buffs(player)), self.hits, dice)
            }
        }
        .map_err(AttackRefusal::from)?;
        attack.pace = charge.pace;
        // The original reports a missed blow before it echoes the skill.
        let missed = matches!(attack.hit, Hit::Missed);
        if !missed {
            self.show_cast(cast, aim.index(), Some(&attack), facts);
        }
        self.settle_cast(cast, aim, (attacker, &attack), facts)?;
        self.commit_target_window(cast.player, window);
        if missed {
            self.show_cast(cast, aim.index(), Some(&attack), facts);
        }
        Ok(outcome(attack))
    }

    // The outer option distinguishes a targeted cast that leaves the current window alone.
    fn target_window(
        &mut self,
        cast: Cast<'_>,
        aim: CastAim,
        radius: Option<u8>,
        projectile: Projectile,
    ) -> Result<Option<Option<super::area::AreaWindow>>, AttackRefusal> {
        let Some(radius) = radius else {
            return Ok(None);
        };
        if projectile == Projectile::Missing {
            return Ok(Some(None));
        }
        let (_, map) = self.map_of_player(cast.player)?;
        let center = match aim {
            CastAim::Monster(aim) => map.monsters.get(&aim.index).map(|monster| monster.cell),
            CastAim::Player { center, .. } => Some(center),
        };
        Ok(Some(center.map(|cell| {
            super::area::AreaWindow::new(cast.skill.clone(), cell, radius, cast.now)
        })))
    }

    fn commit_target_window(&mut self, player: PlayerId, window: Option<Option<super::area::AreaWindow>>) {
        if let Some(window) = window
            && let Some(player) = self.player_mut(player)
        {
            player.set_area(window);
        }
    }

    fn settle_cast(
        &mut self,
        cast: Cast<'_>,
        aim: CastAim,
        (attacker, attack): (&Attacker, &AttackOutcome),
        facts: &mut Vec<Fact>,
    ) -> Result<(), AttackRefusal> {
        let index = aim.index();
        let target = match cast.target {
            Target::Monster(target) => target,
            Target::Summon(target) => return self.settle_summon((cast.player, cast.now), target, attack, facts),
            Target::Player(target) => {
                player_blow(
                    (cast.player, attacker.damage.minimum()),
                    target,
                    index,
                    attack.hit,
                    facts,
                );
                return Ok(());
            }
        };
        let blow = Blow {
            player: cast.player,
            level: attacker.level,
            share: attacker.share,
            target,
            index,
            now: cast.now,
            zen_bonus_percent: attacker.zen_bonus_percent,
        };
        self.settle(blow, attack, facts)
    }

    pub(super) fn aim_cast(
        &mut self,
        cast: Cast<'_>,
        level: u16,
        reach: u8,
        combatants: &dyn Combatants,
    ) -> Result<CastAim, AttackRefusal> {
        match cast.target {
            Target::Monster(target) => {
                let (at, aim) = self.aim_at(target)?;
                let (number, map) = self.map_of_player(cast.player)?;
                map.check_aim(number == at, cast.player, aim, reach)?;
                Ok(CastAim::Monster(aim))
            }
            Target::Summon(target) => self
                .check_summon(cast.player, target, reach, Some((level, combatants)))
                .map(CastAim::Monster),
            Target::Player(target) => {
                let (index, defense) = self.check_opponent((cast.player, level), target, reach, combatants)?;
                let (_, center) = self.where_is(target.player).ok_or(AttackRefusal::TargetDead)?;
                Ok(CastAim::Player {
                    player: target.player,
                    index,
                    center,
                    defense,
                })
            }
        }
    }

    /// Checks target, skill, speed and resources in the order of the original, without using the dice.
    pub(super) fn admit_cast(
        &mut self,
        cast: Cast<'_>,
        caster: &Caster<'_>,
        (pace, combatants): (&mut dyn SwingPace, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Admitted, CastRefusal> {
        if !caster.attacker.alive || !self.can_fight(cast.player) {
            return Err(AttackRefusal::AttackerDead.into());
        }
        if let Target::Monster(target) = cast.target {
            self.aim_at(target)?;
        }
        let skill = caster.held(cast.skill)?;
        let (damage, radius) = match (skill.target, &skill.action) {
            (SkillTarget::Enemy, SkillAction::Damage(damage)) => (damage, None),
            (SkillTarget::EnemyThenListed { radius }, SkillAction::Damage(damage)) => (damage, Some(radius)),
            _ => return Err(CastRefusal::NotTargeted),
        };
        let reach = skill.range.saturating_mul(TENTHS_PER_CELL);
        let aim = self
            .aim_cast(cast, caster.attacker.level, reach, combatants)
            .inspect_err(|refusal| {
                if pace.shows_refused()
                    && matches!(
                        refusal,
                        AttackRefusal::PvpDisabled | AttackRefusal::LevelTooLow | AttackRefusal::SameParty
                    )
                {
                    let index = match cast.target {
                        Target::Summon(target) => self.monster_index(target.life).unwrap_or_default(),
                        _ => 0,
                    };
                    self.show_cast(cast, index, None, facts);
                }
            })?;
        let rules = self.hits;
        let (_, map) = self.map_of_player(cast.player)?;
        let force = caster.force(damage, map.class_for(cast.player, skill)?);
        caster.attacker.check_skill(force, rules).map_err(AttackRefusal::from)?;
        let turn = Turn {
            player: cast.player,
            now: cast.now,
            pace,
        };
        let charge = map.charge(turn, skill, caster)?;
        Ok(Admitted {
            aim,
            force,
            charge,
            radius,
        })
    }

    /// Casting another skill drops the shield defense.
    pub(super) fn end_guard(&mut self, player: PlayerId) {
        if let Some(player) = self.player_mut(player) {
            player.buffs.end_guard();
        }
    }

    fn show_cast(&self, cast: Cast<'_>, target: u16, attack: Option<&AttackOutcome>, facts: &mut Vec<Fact>) {
        // The original shows the skill that replaced the one asked for.
        let skill = attack
            .and_then(|attack| attack.spell)
            .map_or_else(|| cast.skill.clone(), Spell::key);
        let succeeded = attack.is_some_and(|attack| attack.spell.is_none() || attack.ailment.is_some());
        let observers = self.player_observers(cast.player);
        for to in std::iter::once(cast.player).chain(observers) {
            facts.push(Fact::SkillCast {
                to,
                who: cast.player,
                skill: skill.clone(),
                target: match cast.target {
                    Target::Monster(_) | Target::Summon(_) => CastTarget::Monster(target),
                    Target::Player(player) => CastTarget::Player(player.player),
                },
                succeeded,
            });
        }
    }
}

impl Map {
    /// The player's class, when it may use the skill.
    pub(super) fn class_for(&self, player: PlayerId, skill: &SkillKind) -> Result<&ClassKey, CastRefusal> {
        self.players
            .get(player)
            .map(|player| &player.class)
            .filter(|class| skill.allows(class))
            .ok_or(CastRefusal::WrongClass)
    }

    /// Ammunition first, then the attack turn, then the resources: only a shortage keeps the turn.
    pub(super) fn charge(
        &mut self,
        turn: Turn<'_>,
        skill: &SkillKind,
        caster: &Caster<'_>,
    ) -> Result<Charge, CastRefusal> {
        let projectile = caster.projectile(skill)?;
        let pace = turn.pace.admit(turn.player, turn.now);
        if pace == Pace::Refused {
            return Err(AttackRefusal::TooFast.into());
        }
        if let Some(player) = self.players.get_mut(turn.player) {
            player.last_swing = Some(turn.now);
        }
        let paid = caster.vitals.pay(skill.mana, skill.ag)?;
        Ok(Charge { pace, paid, projectile })
    }
}

impl<'a> Caster<'a> {
    /// A weapon or bow skill hits with the hands; a magic one uses the magic count if there is one.
    pub(super) fn force(&self, damage: &SkillDamage, class: &ClassKey) -> SkillForce {
        match damage {
            SkillDamage::Weapon { percent, .. } => SkillForce::Hands {
                percent: percent.of(class, self.energy),
            },
            &SkillDamage::Bow { percent, .. } => SkillForce::Hands {
                percent: percent.into(),
            },
            &SkillDamage::Magic { base, .. } => self.wizardry.map_or(SkillForce::Hands { percent: 100 }, |wizardry| {
                SkillForce::Magic(wizardry.skill_damage(base), wizardry.bonus)
            }),
        }
    }

    pub(super) fn held(&self, key: &SkillKey) -> Result<&'a SkillKind, CastRefusal> {
        self.book
            .listed()
            .iter()
            .any(|place| place.skill == *key)
            .then(|| self.skills.get(&key.0))
            .flatten()
            .ok_or(CastRefusal::UnknownSkill)
    }

    /// The level of a held skill.
    pub(super) fn level_of(&self, key: &SkillKey) -> u8 {
        let listed = self.book.listed();
        listed
            .iter()
            .find(|place| place.skill == *key)
            .map_or(0, |place| place.level)
    }

    /// A bow skill needs the bow; with its quiver empty the cast still counts.
    fn projectile(&self, skill: &SkillKind) -> Result<Projectile, NoAmmunition> {
        if !matches!(skill.action, SkillAction::Damage(SkillDamage::Bow { .. })) {
            return Ok(Projectile::Unneeded);
        }
        match self.shot {
            Ok(Some(shot)) => Ok(Projectile::Spent(shot)),
            Ok(None) => Err(NoAmmunition),
            Err(NoAmmunition) => Ok(Projectile::Missing),
        }
    }
}
