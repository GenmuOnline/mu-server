//! A skill that hits the monsters around a cell, chosen by the server or listed by the client.

use std::time::Duration;

use super::cast::Turn;
use super::combat::{Aim, Blow};
use super::{AttackJudges, AttackRefusal, CastRefusal, Caster, Map, MonsterTarget, PlayerId, SwingPace, World};
use crate::ammunition::Shot;
use crate::recovery::Amount;
use crate::skills::{AreaLimits, SkillEffect, SkillKind};
use crate::{AttackOutcome, Cell, Dice, Fact, Pace, SkillForce, resolve_skill_hit};

const TENTHS_PER_CELL: u8 = 10;

/// One announcement of an area skill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AreaCast {
    /// Casting player.
    pub player: PlayerId,
    /// Skill number the client asked for.
    pub skill: u8,
    /// Cell the client announces the skill on.
    pub cell: Cell,
    /// Direction byte, shown to observers unchanged.
    pub heading: u8,
    /// Instant the announcement is resolved.
    pub now: Duration,
}

/// One list of targets the client sends after an announcement.
#[derive(Clone, Copy, Debug)]
pub struct AreaList<'a> {
    /// Casting player.
    pub player: PlayerId,
    /// Skill number the list names.
    pub skill: u8,
    /// Object numbers, in the order of the message.
    pub targets: &'a [u16],
    /// Instant the list is resolved.
    pub now: Duration,
}

/// The blow one monster took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaBlow {
    /// Object number of the monster.
    pub index: u16,
    /// Accuracy, damage, reaction and the life left, as for a basic swing.
    pub attack: AttackOutcome,
}

/// What an accepted announcement decided.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaOutcome {
    /// The timing verdict, whether anything was hit or not.
    pub pace: Pace,
    /// One blow per monster the server chose; empty when the client still has to list them.
    pub blows: Vec<AreaBlow>,
    /// Mana left once the skill is paid.
    pub mana: Amount,
    /// AG left once the skill is paid.
    pub ag: Amount,
    /// Ammunition to spend before applying any blow.
    pub shot: Option<Shot>,
}

/// The announcement the next lists of targets belong to.
#[derive(Clone, Copy, Debug)]
pub(super) struct AreaWindow {
    skill: u8,
    center: Cell,
    radius: u8,
    opened: Duration,
    lists: u8,
}

impl AreaWindow {
    fn new(skill: u8, center: Cell, radius: u8, opened: Duration) -> Self {
        Self {
            skill,
            center,
            radius,
            opened,
            lists: 0,
        }
    }
}

/// Everything the blows of one announcement or list share.
struct Sweep<'a> {
    player: PlayerId,
    now: Duration,
    center: Cell,
    radius: u8,
    force: SkillForce,
    caster: &'a Caster<'a>,
}

impl World {
    /// Pays an area skill once and shows it; a skill the server aims also hits its monsters now.
    pub fn cast_area(
        &mut self,
        cast: AreaCast,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AreaOutcome, CastRefusal> {
        let (skill, charge) = self.admit_area(cast, caster, judges.pace)?;
        self.end_guard(cast.player);
        self.show_area_cast(cast, facts);
        let blows = match skill.effect {
            SkillEffect::Around { radius } => {
                let sweep = Sweep {
                    player: cast.player,
                    now: cast.now,
                    center: cast.cell,
                    radius,
                    force: caster.force(skill),
                    caster,
                };
                let (_, map) = self.map_of_player(cast.player)?;
                let everyone: Vec<u16> = map.monsters.keys().copied().collect();
                self.sweep(&sweep, &everyone, judges.dice, facts)?
            }
            SkillEffect::Targeted
            | SkillEffect::TargetedThenListed { .. }
            | SkillEffect::Listed { .. }
            | SkillEffect::Summon { .. }
            | SkillEffect::Teleport { .. }
            | SkillEffect::Support(_) => Vec::new(),
        };
        Ok(AreaOutcome {
            pace: charge.pace,
            blows,
            mana: charge.paid.mana,
            ag: charge.paid.ag,
            shot: charge.shot,
        })
    }

    /// Hits the listed monsters of a live announcement; a list that belongs to none does nothing.
    pub fn area_hits(
        &mut self,
        list: AreaList<'_>,
        caster: &Caster<'_>,
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) -> Result<Vec<AreaBlow>, AttackRefusal> {
        if !caster.attacker.alive || list.targets.is_empty() {
            return Ok(Vec::new());
        }
        let Ok(skill) = caster.held(list.skill) else {
            return Ok(Vec::new());
        };
        let force = caster.force(skill);
        caster.attacker.check_skill(force)?;
        let Some(window) = self.count_list(&list, caster.limits) else {
            return Ok(Vec::new());
        };
        let sweep = Sweep {
            player: list.player,
            now: list.now,
            center: window.center,
            radius: window.radius,
            force,
            caster,
        };
        let read = list.targets.len().min(caster.limits.targets_per_list.into());
        self.sweep(&sweep, &list.targets[..read], dice, facts)
    }

    /// Checks skill, place, speed and resources, without using the dice.
    fn admit_area<'a>(
        &mut self,
        cast: AreaCast,
        caster: &Caster<'a>,
        pace: &mut dyn SwingPace,
    ) -> Result<(&'a SkillKind, super::cast::Charge), CastRefusal> {
        if !caster.attacker.alive {
            return Err(AttackRefusal::AttackerDead.into());
        }
        let skill = caster.held(cast.skill)?;
        let (radius, listed) = match skill.effect {
            SkillEffect::Around { radius } => (radius, false),
            SkillEffect::Listed { radius } => (radius, true),
            SkillEffect::Targeted
            | SkillEffect::TargetedThenListed { .. }
            | SkillEffect::Summon { .. }
            | SkillEffect::Teleport { .. }
            | SkillEffect::Support(_) => return Err(CastRefusal::NotArea),
        };
        let (_, map) = self.map_of_player(cast.player)?;
        map.check_class(cast.player, skill)?;
        caster
            .attacker
            .check_skill(caster.force(skill))
            .map_err(AttackRefusal::from)?;
        // A skill with no range of its own, or a short one, still reaches as far as it spreads.
        map.check_announced(cast.player, cast.cell, skill.range.max(radius))?;
        let turn = Turn {
            player: cast.player,
            now: cast.now,
            pace,
        };
        let charge = map.charge(turn, skill, caster)?;
        if let Some(player) = map.players.get_mut(cast.player) {
            player.area = listed.then(|| AreaWindow::new(skill.number, cast.cell, radius, cast.now));
        }
        Ok((skill, charge))
    }

    fn show_area_cast(&self, cast: AreaCast, facts: &mut Vec<Fact>) {
        let observers = self.player_observers(cast.player);
        for to in std::iter::once(cast.player).chain(observers) {
            facts.push(Fact::AreaSkillCast {
                to,
                who: cast.player,
                skill: cast.skill,
                cell: cast.cell,
                heading: cast.heading,
            });
        }
    }

    /// Uses up one list of the announcement it belongs to, while that one still counts.
    fn count_list(&mut self, list: &AreaList<'_>, limits: AreaLimits) -> Option<AreaWindow> {
        let (_, map) = self.map_of_player(list.player).ok()?;
        let window = map.players.get_mut(list.player)?.area.as_mut()?;
        let expired = list.now.saturating_sub(window.opened) > limits.window;
        if window.skill != list.skill || expired || window.lists >= limits.lists_per_cast {
            return None;
        }
        window.lists += 1;
        Some(*window)
    }

    /// One blow on each named monster that can be hit, in order, each paid from what the previous one left.
    fn sweep(
        &mut self,
        sweep: &Sweep<'_>,
        indexes: &[u16],
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) -> Result<Vec<AreaBlow>, AttackRefusal> {
        let mut attacker = sweep.caster.attacker.clone();
        let mut blows = Vec::new();
        for &index in indexes {
            let Some((target, aim)) = self.area_target(sweep, index) else {
                continue;
            };
            let attack = resolve_skill_hit(&attacker, sweep.force, aim.defender, dice)?;
            attacker.life = attack.life_left;
            let blow = Blow {
                player: sweep.player,
                level: attacker.level,
                share: attacker.share,
                target,
                index,
                now: sweep.now,
            };
            self.settle(blow, &attack, facts)?;
            blows.push(AreaBlow { index, attack });
        }
        Ok(blows)
    }

    /// The living monster with this number that the caster sees inside the area.
    fn area_target(&mut self, sweep: &Sweep<'_>, index: u16) -> Option<(MonsterTarget, Aim)> {
        let target = self.monster_at(sweep.player, index)?;
        let (_, aim) = self.aim_at(target).ok()?;
        let (_, map) = self.map_of_player(sweep.player).ok()?;
        let cell = map.visible_target(sweep.player, aim).ok()?;
        let reach = sweep.radius.saturating_mul(TENTHS_PER_CELL);
        cell.within_tenths(sweep.center, reach).then_some((target, aim))
    }
}

impl Map {
    /// A skill cast on a monster centres its lists on that monster.
    pub(super) fn open_on_target(&mut self, player: PlayerId, aim: Aim, (skill, radius): (u8, u8), now: Duration) {
        let window = self
            .monsters
            .get(&aim.index)
            .map(|monster| AreaWindow::new(skill, monster.cell, radius, now));
        if let Some(player) = self.players.get_mut(player) {
            player.area = window;
        }
    }

    /// Nobody announces from a safe zone, nor on a cell farther than the skill gets.
    fn check_announced(&self, player: PlayerId, cell: Cell, reach: u8) -> Result<(), AttackRefusal> {
        let player = self.players.get(player).ok_or(AttackRefusal::AttackerDead)?;
        if self.rules.terrain.is_safe(player.cell) {
            return Err(AttackRefusal::SafeZone);
        }
        if !cell.within_tenths(player.cell, reach.saturating_mul(TENTHS_PER_CELL)) {
            return Err(AttackRefusal::OutOfRange);
        }
        Ok(())
    }
}
