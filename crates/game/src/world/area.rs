//! A skill that hits the monsters around a cell, chosen by the server or listed by the client.

use std::time::Duration;

use super::cast::{Charge, Projectile, Turn};
use super::combat::{Aim, Blow};
use super::{AttackJudges, AttackRefusal, CastRefusal, Caster, Map, MonsterTarget, PlayerId, SwingPace, World};
use crate::ammunition::Shot;
use crate::durability::Stroke;
use crate::recovery::Amount;
use crate::skills::{AreaLimits, SkillAction, SkillDamage, SkillKey, SkillTarget};
use crate::{AttackOutcome, Attacker, Cell, Dice, Fact, Pace, SkillForce, resolve_skill_hit};

const TENTHS_PER_CELL: u8 = 10;

/// One announcement of an area skill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AreaCast<'a> {
    /// Casting player.
    pub player: PlayerId,
    /// Skill the player asked for.
    pub skill: &'a SkillKey,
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
    /// Skill the list names.
    pub skill: &'a SkillKey,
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
    /// Defense the blow met, which the monster may not live to tell.
    pub defense: u32,
    /// What dealt the blow, for the wear of the weapon.
    pub stroke: Stroke,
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
#[derive(Clone, Debug)]
pub(super) struct AreaWindow {
    skill: SkillKey,
    center: Cell,
    radius: u8,
    opened: Duration,
    lists: u8,
}

impl AreaWindow {
    fn new(skill: SkillKey, center: Cell, radius: u8, opened: Duration) -> Self {
        Self {
            skill,
            center,
            radius,
            opened,
            lists: 0,
        }
    }
}

/// An announcement that passed every check and is paid for.
pub(super) struct Announced {
    radius: u8,
    /// The client lists the targets, instead of the server choosing them now.
    listed: bool,
    force: SkillForce,
    pub(super) charge: Charge,
}

/// Everything the blows of one announcement or list share.
struct Sweep<'a> {
    player: PlayerId,
    now: Duration,
    center: Cell,
    radius: u8,
    force: SkillForce,
    attacker: &'a Attacker,
}

enum SweepTarget {
    Chosen(MonsterTarget, Aim),
    Listed(u16),
}

impl World {
    /// Pays an area skill once and shows it; a skill the server aims also hits its monsters now.
    pub fn cast_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AreaOutcome, CastRefusal> {
        let announced = self.admit_area(cast, caster, judges.pace)?;
        self.perform_area(cast, announced, caster.attacker, (judges.dice, facts))
    }

    /// Gives a paid announcement its effect: the window, what is shown and the blows the server chooses.
    pub(super) fn perform_area(
        &mut self,
        cast: AreaCast<'_>,
        announced: Announced,
        attacker: &Attacker,
        (dice, facts): (&mut dyn Dice, &mut Vec<Fact>),
    ) -> Result<AreaOutcome, CastRefusal> {
        let Announced {
            radius,
            listed,
            force,
            charge,
        } = announced;
        let loaded = charge.projectile != Projectile::Missing;
        if let Some(player) = self.player_mut(cast.player) {
            player.area = (listed && loaded).then(|| AreaWindow::new(cast.skill.clone(), cast.cell, radius, cast.now));
        }
        self.end_guard(cast.player);
        self.show_area_cast(cast, facts);
        let blows = if !listed && loaded {
            let sweep = Sweep {
                player: cast.player,
                now: cast.now,
                center: cast.cell,
                radius,
                force,
                attacker,
            };
            let targets: Vec<_> = self
                .monster_sightings(cast.player)
                .into_iter()
                .filter_map(|monster| self.area_target(&sweep, monster.index))
                .map(|(target, aim)| SweepTarget::Chosen(target, aim))
                .collect();
            self.sweep(&sweep, targets, dice, facts)?
        } else {
            Vec::new()
        };
        Ok(AreaOutcome {
            pace: charge.pace,
            blows,
            mana: charge.paid.mana,
            ag: charge.paid.ag,
            shot: charge.projectile.spent(),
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
        let Some(force) = self.listed_force(&list, caster) else {
            return Ok(Vec::new());
        };
        caster.attacker.check_skill(force)?;
        let Some((center, radius)) = self.count_list(&list, caster.limits) else {
            return Ok(Vec::new());
        };
        let sweep = Sweep {
            player: list.player,
            now: list.now,
            center,
            radius,
            force,
            attacker: caster.attacker,
        };
        let read = list.targets.len().min(caster.limits.targets_per_list.into());
        let targets = list.targets[..read].iter().copied().map(SweepTarget::Listed);
        self.sweep(&sweep, targets, dice, facts)
    }

    /// Checks skill, place, speed and resources, without using the dice.
    pub(super) fn admit_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        pace: &mut dyn SwingPace,
    ) -> Result<Announced, CastRefusal> {
        if !caster.attacker.alive {
            return Err(AttackRefusal::AttackerDead.into());
        }
        let skill = caster.held(cast.skill)?;
        let (damage, radius, listed) = match (skill.target, &skill.action) {
            (SkillTarget::Around { radius }, SkillAction::Damage(damage)) => (damage, radius, false),
            (SkillTarget::Listed { radius }, SkillAction::Damage(damage)) => (damage, radius, true),
            _ => return Err(CastRefusal::NotArea),
        };
        let (_, map) = self.map_of_player(cast.player)?;
        let force = caster.force(damage, map.class_for(cast.player, skill)?);
        caster.attacker.check_skill(force).map_err(AttackRefusal::from)?;
        map.check_announced(cast.player, cast.cell, skill.range)?;
        let turn = Turn {
            player: cast.player,
            now: cast.now,
            pace,
        };
        let charge = map.charge(turn, skill, caster)?;
        Ok(Announced {
            radius,
            listed,
            force,
            charge,
        })
    }

    /// How the blows of a list hit, when the caster still holds a skill that can deal them.
    fn listed_force(&self, list: &AreaList<'_>, caster: &Caster<'_>) -> Option<SkillForce> {
        let skill = caster.held(list.skill).ok()?;
        let SkillAction::Damage(damage) = &skill.action else {
            return None;
        };
        // An emptied quiver keeps the paid lists; a bow taken off does not.
        if matches!(damage, SkillDamage::Bow { .. }) && matches!(caster.shot, Ok(None)) {
            return None;
        }
        Some(caster.force(damage, self.class_of(list.player)?))
    }

    fn show_area_cast(&self, cast: AreaCast<'_>, facts: &mut Vec<Fact>) {
        let observers = self.player_observers(cast.player);
        for to in std::iter::once(cast.player).chain(observers) {
            facts.push(Fact::AreaSkillCast {
                to,
                who: cast.player,
                skill: cast.skill.clone(),
                cell: cast.cell,
                heading: cast.heading,
            });
        }
    }

    /// Uses up one list of the announcement it belongs to, while that one still counts.
    fn count_list(&mut self, list: &AreaList<'_>, limits: AreaLimits) -> Option<(Cell, u8)> {
        let (_, map) = self.map_of_player(list.player).ok()?;
        let window = map.players.get_mut(list.player)?.area.as_mut()?;
        // A list older than the announcement belongs to one already replaced.
        let age = list.now.checked_sub(window.opened)?;
        let expired = age > limits.window;
        if window.skill != *list.skill || expired || window.lists >= limits.lists_per_cast {
            return None;
        }
        window.lists += 1;
        Some((window.center, window.radius))
    }

    /// One blow on each named monster that can be hit, in order, each paid from what the previous one left.
    fn sweep(
        &mut self,
        sweep: &Sweep<'_>,
        targets: impl IntoIterator<Item = SweepTarget>,
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) -> Result<Vec<AreaBlow>, AttackRefusal> {
        let mut attacker = sweep.attacker.clone();
        let mut blows = Vec::new();
        for target in targets {
            let aimed = match target {
                SweepTarget::Chosen(target, aim) => Some((target, aim)),
                SweepTarget::Listed(index) => self.area_target(sweep, index),
            };
            let Some((target, aim)) = aimed else {
                continue;
            };
            let index = aim.index;
            self.point_summon(sweep.player, target);
            let defense = self.blow_defense(target, sweep.force);
            let attack = resolve_skill_hit(&attacker, sweep.force, aim.defender, dice)?;
            attacker.life = attack.life_left;
            let blow = Blow {
                player: sweep.player,
                level: attacker.level,
                share: attacker.share,
                target,
                index,
                now: sweep.now,
                zen_bonus_percent: attacker.zen_bonus_percent,
            };
            self.settle(blow, &attack, facts)?;
            blows.push(AreaBlow {
                index,
                attack,
                defense,
                stroke: stroke_of(sweep.force),
            });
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

impl World {
    /// What the blow meets, read while the monster is sure to live.
    pub(super) fn blow_defense(&self, target: MonsterTarget, force: SkillForce) -> u32 {
        let defense = match stroke_of(force) {
            Stroke::Magical => self.monster_magic_defense(target),
            Stroke::Physical => self.monster_defense(target),
        };
        defense.unwrap_or_default()
    }
}

/// Magic wears as a staff does, everything else as a weapon.
pub(super) fn stroke_of(force: SkillForce) -> Stroke {
    match force {
        SkillForce::Magic(..) => Stroke::Magical,
        SkillForce::Hands { .. } => Stroke::Physical,
    }
}

impl Map {
    /// A skill cast on a monster centres its lists on that monster; without a radius it takes none.
    pub(super) fn open_on_target(
        &mut self,
        player: PlayerId,
        aim: Aim,
        (skill, radius): (&SkillKey, Option<u8>),
        now: Duration,
    ) {
        let window = radius.zip(self.monsters.get(&aim.index));
        let window = window.map(|(radius, monster)| AreaWindow::new(skill.clone(), monster.cell, radius, now));
        if let Some(player) = self.players.get_mut(player) {
            player.area = window;
        }
    }

    /// Nobody announces from a safe zone, nor on a cell farther than the skill gets.
    pub(super) fn check_announced(&self, player: PlayerId, cell: Cell, reach: u8) -> Result<(), AttackRefusal> {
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
