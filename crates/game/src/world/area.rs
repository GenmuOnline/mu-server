//! A skill that hits opponents around a cell, chosen by the server or listed by the client.

use std::collections::BTreeMap;
use std::time::Duration;

use super::cast::{CastAim, Charge, Projectile, Turn};
use super::combat::Blow;
use super::versus::player_blow;
use super::viewport::Subject;
use super::{AttackJudges, AttackRefusal, CastRefusal, Caster, Map, MonsterTarget, PlayerId, SwingPace, World};
use crate::ammunition::Shot;
use crate::combat::resolve_player_skill_hit;
use crate::durability::Stroke;
use crate::recovery::Amount;
use crate::skills::{AreaLimits, SkillAction, SkillDamage, SkillKey, SkillTarget};
use crate::{AttackOutcome, Attacker, Cell, Dice, Fact, Pace, SkillForce, resolve_skill_hit};
use crate::{AutomaticAreaTargets, Combatants, PlayerCombatTarget, Target};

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
    /// Bound lives and empty slots, in the order of the message.
    pub targets: &'a [Option<Target>],
    /// Instant the list is resolved.
    pub now: Duration,
}

/// The blow one opponent took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaBlow {
    /// Object number of the opponent.
    pub index: u16,
    /// Accuracy, damage, reaction and the life left, as for a basic swing.
    pub attack: AttackOutcome,
    /// Defense the blow met before the target took damage.
    pub defense: u32,
    /// What dealt the blow, for the wear of the weapon.
    pub stroke: Stroke,
}

/// What an accepted announcement decided.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaOutcome {
    /// The timing verdict, whether anything was hit or not.
    pub pace: Pace,
    /// One blow per target the server chose; empty when the client still has to list them.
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
struct Sweep {
    player: PlayerId,
    now: Duration,
    center: Cell,
    radius: u8,
    force: SkillForce,
    attacker: Attacker,
}

/// An admitted list whose entries can be settled by the host one at a time.
pub struct ListedArea {
    sweep: Sweep,
    targets: std::vec::IntoIter<Target>,
}

enum SweepTarget {
    Chosen(Target, CastAim),
    Listed(Target),
}

impl SweepTarget {
    fn target(&self) -> Target {
        match *self {
            Self::Chosen(target, _) | Self::Listed(target) => target,
        }
    }
}

impl World {
    /// Pays an area skill once and shows it; a skill the server aims also hits the chosen targets now.
    pub fn cast_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        judges: AttackJudges<'_>,
        facts: &mut Vec<Fact>,
    ) -> Result<AreaOutcome, CastRefusal> {
        let announced = self.admit_area(cast, caster, judges.pace)?;
        self.perform_area(
            cast,
            announced,
            caster.attacker,
            (judges.dice, judges.combatants, facts),
        )
    }

    /// Gives a paid announcement its effect: the window, what is shown and the blows the server chooses.
    pub(super) fn perform_area(
        &mut self,
        cast: AreaCast<'_>,
        announced: Announced,
        attacker: &Attacker,
        (dice, combatants, facts): (&mut dyn Dice, &dyn Combatants, &mut Vec<Fact>),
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
                attacker: attacker.clone(),
            };
            let targets = self
                .automatic_targets(cast.player)
                .into_iter()
                .flatten()
                .filter_map(|target| {
                    self.area_target(&sweep, target, combatants)
                        .map(|aim| SweepTarget::Chosen(target, aim))
                })
                .collect::<Vec<_>>();
            self.sweep(sweep, targets, (dice, combatants), facts)?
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

    /// Hits the listed targets of a live announcement; a list that belongs to none does nothing.
    pub fn area_hits(
        &mut self,
        list: AreaList<'_>,
        caster: &Caster<'_>,
        (dice, combatants): (&mut dyn Dice, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Vec<AreaBlow>, AttackRefusal> {
        let Some(area) = self.begin_area_hits(list, caster)? else {
            return Ok(Vec::new());
        };
        self.sweep(
            area.sweep,
            area.targets.map(SweepTarget::Listed),
            (dice, combatants),
            facts,
        )
    }

    /// Checks and counts one list, keeping its targets in order for immediate settlement.
    pub fn begin_area_hits(
        &mut self,
        list: AreaList<'_>,
        caster: &Caster<'_>,
    ) -> Result<Option<ListedArea>, AttackRefusal> {
        if !caster.attacker.alive || !self.can_fight(list.player) || list.targets.is_empty() {
            return Ok(None);
        }
        let Some(force) = self.listed_force(&list, caster) else {
            return Ok(None);
        };
        caster.attacker.check_skill(force)?;
        let Some((center, radius)) = self.count_list(&list, caster.limits) else {
            return Ok(None);
        };
        let sweep = Sweep {
            player: list.player,
            now: list.now,
            center,
            radius,
            force,
            attacker: caster.attacker.clone(),
        };
        let read = list.targets.len().min(caster.limits.targets_per_list.into());
        let targets = list.targets[..read].iter().copied().flatten().collect::<Vec<_>>();
        Ok(Some(ListedArea {
            sweep,
            targets: targets.into_iter(),
        }))
    }

    /// Resolves one listed hit. Settle the facts before reading the next hit.
    pub fn next_area_hit(
        &mut self,
        area: &mut ListedArea,
        (dice, combatants): (&mut dyn Dice, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Option<AreaBlow>, AttackRefusal> {
        for target in area.targets.by_ref() {
            if let Some(blow) =
                self.sweep_entry(&mut area.sweep, SweepTarget::Listed(target), (dice, combatants), facts)?
            {
                return Ok(Some(blow));
            }
        }
        Ok(None)
    }

    /// Checks skill, place, speed and resources, without using the dice.
    pub(super) fn admit_area(
        &mut self,
        cast: AreaCast<'_>,
        caster: &Caster<'_>,
        pace: &mut dyn SwingPace,
    ) -> Result<Announced, CastRefusal> {
        if !caster.attacker.alive || !self.can_fight(cast.player) {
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

    fn automatic_targets(&self, player: PlayerId) -> Vec<Option<Target>> {
        let Some(map) = self.player_maps.get(player).and_then(|number| self.maps.get(number)) else {
            return Vec::new();
        };
        let Some(caster) = map.players.get(player) else {
            return Vec::new();
        };
        let include_players = self
            .versus
            .is_some_and(|rules| rules.automatic_area_targets == AutomaticAreaTargets::MonstersAndPlayers);
        let mut monsters = Vec::new();
        let mut players = Vec::new();
        for subject in caster.view.entries() {
            match subject {
                Subject::Monster(index) => monsters.push(index),
                Subject::Player(player) if include_players => players.push(player),
                _ => {}
            }
        }
        monsters.sort_unstable();
        monsters
            .into_iter()
            .map(|index| self.monster_at(player, index).map(Target::Monster))
            .chain(players.into_iter().map(|player| {
                let record = map.players.get(player)?;
                (!record.fallen).then_some(Target::Player(PlayerCombatTarget {
                    player,
                    life: record.life,
                }))
            }))
            .collect()
    }

    /// One blow on each eligible life, in the order the targets were named.
    fn sweep(
        &mut self,
        mut sweep: Sweep,
        targets: impl IntoIterator<Item = SweepTarget>,
        (dice, combatants): (&mut dyn Dice, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Vec<AreaBlow>, AttackRefusal> {
        let mut blows = Vec::new();
        let mut victims = BTreeMap::new();
        for entry in targets {
            let target = entry.target();
            if let Target::Player(target) = target
                && victims
                    .get(&target.player)
                    .is_some_and(|vitals: &crate::recovery::Vitals| vitals.life == Default::default())
            {
                continue;
            }
            let Some(blow) = self.sweep_entry(&mut sweep, entry, (dice, combatants), facts)? else {
                continue;
            };
            if let (Target::Player(target), crate::Hit::Damaged { amount, .. }) = (target, blow.attack.hit)
                && let Some(vitals) = projected_vitals(victims.entry(target.player), combatants)
            {
                let (amount, mana) = self
                    .buffs(target.player)
                    .map_or((amount, vitals.mana), |buffs| buffs.barrier(amount, vitals.mana));
                vitals.mana = mana;
                vitals.take_damage(amount);
            }
            blows.push(blow);
        }
        Ok(blows)
    }

    fn sweep_entry(
        &mut self,
        sweep: &mut Sweep,
        entry: SweepTarget,
        (dice, combatants): (&mut dyn Dice, &dyn Combatants),
        facts: &mut Vec<Fact>,
    ) -> Result<Option<AreaBlow>, AttackRefusal> {
        let target = entry.target();
        let aim = match entry {
            SweepTarget::Chosen(_, aim) => Some(aim),
            SweepTarget::Listed(_) => self.area_target(sweep, target, combatants),
        };
        let Some(aim) = aim else {
            return Ok(None);
        };
        let defense = aim.for_wear(self, target, sweep.force);
        let index = aim.index();
        let attacker = &mut sweep.attacker;
        let attack = match aim {
            CastAim::Monster(aim) => resolve_skill_hit(attacker, sweep.force, aim.defender, dice)?,
            CastAim::Player { player, defense, .. } => {
                resolve_player_skill_hit(attacker, sweep.force, (defense, self.buffs(player)), dice)?
            }
        };
        attacker.life = attack.life_left;
        self.settle_area(sweep, (target, index), &attack, facts)?;
        Ok(Some(AreaBlow {
            index,
            attack,
            defense,
            stroke: stroke_of(sweep.force),
        }))
    }

    fn settle_area(
        &mut self,
        sweep: &Sweep,
        (target, index): (Target, u16),
        attack: &AttackOutcome,
        facts: &mut Vec<Fact>,
    ) -> Result<(), AttackRefusal> {
        let attacker = &sweep.attacker;
        self.point_summon(sweep.player, target);
        match target {
            Target::Monster(target) => {
                let blow = Blow {
                    player: sweep.player,
                    level: attacker.level,
                    share: attacker.share,
                    target,
                    index,
                    now: sweep.now,
                    zen_bonus_percent: attacker.zen_bonus_percent,
                };
                self.settle(blow, attack, facts)
            }
            Target::Player(target) => {
                player_blow(
                    (sweep.player, attacker.damage.minimum()),
                    target,
                    index,
                    attack.hit,
                    facts,
                );
                Ok(())
            }
        }
    }

    fn area_target(&mut self, sweep: &Sweep, target: Target, combatants: &dyn Combatants) -> Option<CastAim> {
        let (cell, aim) = match target {
            Target::Monster(target) => {
                let (at, aim) = self.aim_at(target).ok()?;
                let (number, map) = self.map_of_player(sweep.player).ok()?;
                if number != at {
                    return None;
                }
                let cell = map.visible_target(sweep.player, aim).ok()?;
                (cell, CastAim::Monster(aim))
            }
            Target::Player(target) => {
                let (_, index, center) = self.visible_opponent(sweep.player, target).ok()?;
                let defense = self
                    .opponent_defense((sweep.player, sweep.attacker.level), target, combatants)
                    .ok()?;
                (
                    center,
                    CastAim::Player {
                        player: target.player,
                        index,
                        center,
                        defense,
                    },
                )
            }
        };
        let reach = sweep.radius.saturating_mul(TENTHS_PER_CELL);
        cell.within_tenths(sweep.center, reach).then_some(aim)
    }
}

fn projected_vitals<'a>(
    entry: std::collections::btree_map::Entry<'a, PlayerId, crate::recovery::Vitals>,
    combatants: &dyn Combatants,
) -> Option<&'a mut crate::recovery::Vitals> {
    use std::collections::btree_map::Entry;
    match entry {
        Entry::Occupied(entry) => Some(entry.into_mut()),
        Entry::Vacant(entry) => {
            let vitals = combatants.vitals(*entry.key())?;
            Some(entry.insert(vitals))
        }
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
    /// A skill cast on an opponent centres its lists on that target; without a radius it takes none.
    pub(super) fn open_on_target(
        &mut self,
        player: PlayerId,
        center: Option<Cell>,
        (skill, radius): (&SkillKey, Option<u8>),
        now: Duration,
    ) {
        let window = radius.zip(center);
        let window = window.map(|(radius, center)| AreaWindow::new(skill.clone(), center, radius, now));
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
