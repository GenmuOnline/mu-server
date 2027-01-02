//! A player's basic attack, from the request the world admits to the swing it resolves.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::{
    AttackBudget, AttackJudges, AttackOrder, AttackOutcome, AttackReachRules, AttackRefusal, AttackSpeedMode,
    AttackSpeedRules, AttackVerdict, Attacker, CombatAttributes, Combatants, CountedHands, DamageRange, Dice,
    Direction, Fact, Pace, PhysicalDamage, PlayerId, ShareMode, SwingPace, Target, WeaponReach, World,
};

use game::durability::Stroke;
use game::items::ClientItem;
use game::recovery::Vitals;
use game::skills::{AreaLimits, SkillCatalog};
use storage::ItemId;
use tokio::sync::oneshot;

use super::EquipmentChange;
use crate::combat::PlayerCombat;
use crate::wear::WeaponItems;

#[cfg(test)]
mod tests;

/// What the game profile says about attacks; a world started without it resolves none.
#[derive(Clone)]
pub(crate) struct AttackRules {
    pub speed: AttackSpeedRules,
    pub reach: AttackReachRules,
    pub skills: Arc<SkillCatalog>,
    pub area_skills: AreaLimits,
}

/// A basic attack as the session sends it, naming the target by its object number.
pub struct AttackRequest {
    pub player: PlayerId,
    pub player_index: u16,
    pub target: u16,
    pub action: u8,
    pub facing: Direction,
    /// When the session received it; the pace is measured on arrivals, not on turns.
    pub received: Instant,
    /// The life already bound to a shot, or a number to bind on arrival.
    pub aimed: Option<Target>,
    /// The weapon class on admission, with its projectile spent or awaiting payment.
    pub weapon: WeaponReach,
    /// Present on a monster shot whose projectile was stored.
    pub projectile: Option<PaidProjectile>,
    /// The session waits for admission before it pays for a shot at a player.
    pub hold: Option<oneshot::Sender<()>>,
    /// The hand whose last ammunition paid for this attack; it changes even if the swing is dropped.
    pub emptied: Option<EquipmentChange>,
}

/// The weapon and projectile grade recorded by the successful inventory spend.
#[derive(Clone, Copy)]
pub struct PaidProjectile {
    pub weapon: ItemId,
    pub grade: u8,
}

/// A request waiting for its turn, already bound to the life it named.
pub(super) struct Swing {
    target: Option<Target>,
    action: u8,
    facing: Direction,
    pub(super) received: Instant,
    projectile: Option<PaidProjectile>,
    weapon: WeaponReach,
    pub(super) hold: Option<oneshot::Sender<()>>,
}

/// The equipment with loaded weapons, without supports, good until the next change of equipment.
#[derive(Clone, Copy)]
pub(super) struct Loaded {
    attributes: CombatAttributes,
    weapons: WeaponWear,
    revision: u64,
}

impl Loaded {
    pub(super) fn worn(combat: &PlayerCombat) -> Self {
        Self {
            attributes: combat.gear(),
            weapons: WeaponWear::of(combat),
            revision: combat.revision(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }

    pub(super) fn or_worn(loaded: Option<Self>, combat: &PlayerCombat) -> CombatAttributes {
        match loaded {
            Some(loaded) if loaded.revision == combat.revision() => combat.under_aid(loaded.attributes),
            _ => *combat.attributes(),
        }
    }

    fn projectile_weapon(self) -> Option<(ItemId, ClientItem)> {
        let hand = match self.attributes.reach {
            WeaponReach::Bow => 1,
            WeaponReach::Crossbow => 0,
            _ => return None,
        };
        self.weapons.items[hand]
    }
}

impl Swing {
    fn gear(&self, combat: &PlayerCombat) -> Option<(CombatAttributes, WeaponWear)> {
        let worn = Loaded::worn(combat);
        if worn.attributes.reach != self.weapon {
            return None;
        }
        let attributes = match self.projectile {
            Some(paid) if worn.projectile_weapon().is_some_and(|(id, _)| id == paid.weapon) => {
                combat.under_aid(worn.attributes.with_paid_ammunition_grade(paid.grade))
            }
            Some(_) => return None,
            None if self.weapon.ammunition().is_some() && self.hold.is_none() => return None,
            None => *combat.attributes(),
        };
        Some((attributes, worn.weapons))
    }

    /// Binds the object number before another life can take its place.
    pub(super) fn admit(world: &World, request: &AttackRequest) -> Self {
        Self {
            target: request
                .aimed
                .or_else(|| world.target_at(request.player, request.target)),
            action: request.action,
            facing: request.facing,
            received: request.received,
            projectile: request.projectile,
            weapon: request.weapon,
            hold: None,
        }
    }
}

/// The swing credit of one player, kept from their entry until they leave the world.
#[derive(Default)]
struct AttackPace {
    budget: AttackBudget,
    /// Swings beyond the allowed pace, whether they landed or were dropped.
    excess: u64,
    /// The speed the credit is earned at; absent until a swing asks for some.
    speed: Option<u32>,
    /// Changes of speed that no swing has reached yet, oldest first.
    changes: VecDeque<SpeedChange>,
}

#[derive(Clone, Copy)]
struct SpeedChange {
    at: Duration,
    speed: u32,
}

impl AttackPace {
    /// The speed after every change so far.
    fn latest_speed(&self) -> Option<u32> {
        self.changes.back().map(|change| change.speed).or(self.speed)
    }

    /// Applies the changes made up to `until`, so that no wait after it earns any credit yet.
    fn catch_up(&mut self, rules: &AttackSpeedRules, until: Duration) {
        while let Some(&change) = self.changes.front().filter(|change| change.at <= until) {
            self.changes.pop_front();
            self.budget.retime(rules, change.speed, change.at);
            self.speed = Some(change.speed);
        }
    }

    /// Keep changes only while a swing can still need the previous speed.
    fn change_speed(&mut self, change: SpeedChange) {
        if self.latest_speed().is_none_or(|latest| latest == change.speed) {
            return;
        }
        self.changes.push_back(change);
    }

    /// A swing that arrived before a change still runs at the speed from before it.
    fn speed_for(&self, worn: u32) -> u32 {
        match self.speed {
            Some(earlier) if !self.changes.is_empty() => earlier,
            _ => worn,
        }
    }
}

/// A paid last projectile lives with its announcement until its bow is lost.
#[derive(Clone, Copy)]
pub(super) enum Quiver {
    Loaded(Loaded),
    Invalid,
}

impl Quiver {
    pub(super) fn confirmed(paid: PaidProjectile, held: Loaded, mut worn: Loaded) -> Option<Loaded> {
        if held.attributes.reach != worn.attributes.reach
            || worn.projectile_weapon().is_none_or(|(id, _)| id != paid.weapon)
        {
            return None;
        }
        worn.attributes = worn.attributes.with_paid_ammunition_grade(paid.grade);
        Some(worn)
    }

    pub(super) fn worn(paid: Loaded, mut worn: Loaded) -> Self {
        if paid.attributes.reach.ammunition().is_none() {
            return Self::Loaded(paid);
        }
        let weapon = paid.projectile_weapon();
        if paid.attributes.reach != worn.attributes.reach || weapon.is_none() || weapon != worn.projectile_weapon() {
            return Self::Invalid;
        }
        worn.attributes = worn.attributes.with_paid_ammunition(&paid.attributes);
        Self::Loaded(worn)
    }

    pub(super) fn attributes(self, combat: &PlayerCombat) -> Option<CombatAttributes> {
        match self {
            Self::Loaded(loaded) => Some(Loaded::or_worn(Some(loaded), combat)),
            Self::Invalid => None,
        }
    }
}

/// The attack rules and what each player has spent of them.
pub(super) struct Attacks {
    pub(super) rules: Option<AttackRules>,
    /// Zero of the clock the swings are timed on.
    epoch: Instant,
    paces: BTreeMap<PlayerId, AttackPace>,
    /// What each emptied quiver was worth, for the lists it already paid.
    quivers: BTreeMap<PlayerId, (u64, Quiver)>,
    held: BTreeMap<PlayerId, Loaded>,
}

impl Attacks {
    pub(super) fn new(rules: Option<AttackRules>) -> Self {
        Self {
            rules,
            epoch: Instant::now(),
            paces: BTreeMap::new(),
            quivers: BTreeMap::new(),
            held: BTreeMap::new(),
        }
    }

    /// Keep only the speed changes that the oldest swing in the inbox has not reached.
    pub(super) fn before_refit(&mut self, player: PlayerId, speed: u32, oldest: Option<Instant>) {
        let Some(rules) = &self.rules else { return };
        let pace = self.paces.entry(player).or_default();
        pace.speed.get_or_insert(speed);
        let until = oldest.map_or(Duration::MAX, |time| time.saturating_duration_since(self.epoch));
        pace.catch_up(&rules.speed, until);
    }

    /// Remaining movements of this turn still have their original arrival times.
    pub(super) fn before_weapon_wear(&mut self, player: PlayerId, speed: u32) {
        self.before_refit(player, speed, Some(self.epoch));
    }

    pub(super) fn retime(&mut self, player: PlayerId, attributes: &CombatAttributes, at: Instant) {
        if let Some(pace) = self.paces.get_mut(&player) {
            pace.change_speed(SpeedChange {
                at: at.saturating_duration_since(self.epoch),
                speed: attributes.attack_interval_speed,
            });
        }
    }

    pub(super) fn forget(&mut self, player: PlayerId) {
        let excess = self.excess(player);
        if excess > 0 {
            tracing::info!(?player, excess, "attacks faster than the weapon, in total");
        }
        self.paces.remove(&player);
        self.quivers.remove(&player);
        self.held.remove(&player);
    }

    pub(super) fn keep_loaded(&mut self, player: PlayerId, window: u64, quiver: Quiver) {
        self.quivers.insert(player, (window, quiver));
    }

    pub(super) fn refit_loaded(&mut self, player: PlayerId, worn: Loaded) {
        if let Some((_, quiver)) = self.quivers.get_mut(&player)
            && let Quiver::Loaded(loaded) = *quiver
        {
            *quiver = Quiver::worn(loaded, worn);
        }
    }

    pub(super) fn keep_held(&mut self, player: PlayerId, loaded: Loaded) {
        self.held.insert(player, loaded);
    }

    pub(super) fn released_gear(&mut self, player: PlayerId) -> Option<Loaded> {
        self.held.remove(&player)
    }

    /// A list uses the projectile paid for the current cast's window.
    pub(super) fn loaded(
        &self,
        player: PlayerId,
        window: Option<u64>,
        combat: &PlayerCombat,
    ) -> Option<CombatAttributes> {
        match self.quivers.get(&player).filter(|(paid, _)| Some(*paid) == window) {
            Some((_, quiver)) => quiver.attributes(combat),
            None => Some(*combat.attributes()),
        }
    }

    fn excess(&self, player: PlayerId) -> u64 {
        self.paces.get(&player).map_or(0, |pace| pace.excess)
    }
}

/// The pace of one swing, asked by the game once the swing can reach.
pub(super) struct Paced<'a> {
    pace: &'a mut AttackPace,
    rules: AttackSpeedRules,
    speed: u32,
    received: Duration,
}

impl SwingPace for Paced<'_> {
    fn shows_refused(&self) -> bool {
        self.rules.mode() == AttackSpeedMode::Observe
    }

    /// The instant of the turn is ignored: several arrivals share it.
    fn admit(&mut self, player: PlayerId, _turn: Duration) -> Pace {
        self.pace.speed = Some(self.speed);
        let verdict = self.pace.budget.swing(&self.rules, self.speed, self.received);
        let pace = match verdict {
            AttackVerdict::Paid => return Pace::OnTime,
            AttackVerdict::ExcessAllowed => Pace::Excess,
            AttackVerdict::Refused => Pace::Refused,
        };
        self.pace.excess = self.pace.excess.saturating_add(1);
        // Each doubling is logged, so that a flood of swings writes only a few lines.
        if self.pace.excess.is_power_of_two() {
            tracing::info!(?player, excess = self.pace.excess, "attacks faster than the weapon");
        }
        pace
    }
}

impl Attacks {
    /// The clock that swings and skills share, ready to judge one of them.
    pub(super) fn paced(
        &mut self,
        player: PlayerId,
        rules: AttackSpeedRules,
        worn: u32,
        received: Instant,
    ) -> Paced<'_> {
        let received = received.saturating_duration_since(self.epoch);
        let pace = self.paces.entry(player).or_default();
        pace.catch_up(&rules, received);
        Paced {
            received,
            speed: pace.speed_for(worn),
            pace,
            rules,
        }
    }
}

/// What a blow that wears the weapon leaves to be worn.
#[derive(Clone, Copy)]
pub(super) struct Struck {
    pub defense: u32,
    pub stroke: Stroke,
    pub weapons: WeaponWear,
}

/// The identities of the hands that supplied the attacker's equipment values.
#[derive(Clone, Copy, Default)]
pub(super) struct WeaponWear {
    pub items: WeaponItems,
    pub both_hands: bool,
}

impl WeaponWear {
    pub(super) fn of(combat: &PlayerCombat) -> Self {
        Self {
            items: combat.weapon_items(),
            both_hands: combat.attributes().counted_hands == CountedHands::Both,
        }
    }
}

/// Who acts in a turn and what the world thread lends to resolve it.
pub(super) struct Actor<'a> {
    pub player: PlayerId,
    pub now: Duration,
    /// Absent for a player who entered without a character session.
    pub combat: Option<&'a PlayerCombat>,
    pub dice: &'a mut dyn Dice,
    pub combatants: &'a dyn Combatants,
    pub attacks: &'a mut Attacks,
    /// Filled when a blow beat the target's defense, which wears the weapon.
    pub struck: &'a mut Vec<Struck>,
    /// What earlier casts of this turn left, not yet kept.
    pub purse: Option<Vitals>,
    /// Filled with what is left when a skill is paid.
    pub paid: &'a mut Option<Vitals>,
}

/// The world decides whether the swing lands; a refusal tells the client nothing more.
pub(super) fn resolve(world: &mut World, actor: Actor<'_>, swing: Swing, facts: &mut Vec<Fact>) {
    let (Some(target), Some(combat), Some(rules)) = (swing.target, actor.combat, &actor.attacks.rules) else {
        return;
    };
    let (speed, reach) = (rules.speed, rules.reach);
    let order = AttackOrder {
        player: actor.player,
        target,
        action: swing.action,
        facing: swing.facing,
        now: actor.now,
    };
    let Some((attributes, weapons)) = swing.gear(combat) else {
        return;
    };

    let worn = attributes.attack_interval_speed;
    let mut paced = actor.attacks.paced(actor.player, speed, worn, swing.received);
    let judges = AttackJudges {
        combatants: actor.combatants,
        dice: actor.dice,
        pace: &mut paced,
    };
    // Read first: a killing blow removes the monster.
    let defense = match target {
        Target::Monster(monster) => world.monster_defense(monster),
        Target::Summon(target) => world.monster_defense(target.life),
        Target::Player(player) => actor
            .combatants
            .defense(player.player)
            .map(|defense| defense.defender.defense),
    };
    let attacker = attacker(combat.life(), &attributes, reach);
    if let Some(hold) = swing.hold {
        match world.hold_swing(order, (&attacker, swing.weapon), judges, facts) {
            Ok(()) => {
                actor.attacks.keep_held(
                    actor.player,
                    Loaded {
                        weapons,
                        ..Loaded::worn(combat)
                    },
                );
                let _ = hold.send(());
            }
            Err(refusal) => report(&refusal),
        }
        return;
    }
    let result = world.attack(order, &attacker, judges, facts);
    actor.struck.extend(judged(result).and(defense).map(|defense| Struck {
        defense,
        stroke: Stroke::Physical,
        weapons,
    }));
}

/// Logs a refusal and keeps only the swings that wear the weapon.
fn judged(result: Result<AttackOutcome, AttackRefusal>) -> Option<()> {
    result.inspect_err(report).ok().and_then(wearing_blow)
}

pub(super) fn report(refusal: &AttackRefusal) {
    if matches!(refusal, AttackRefusal::InvalidDamage(_)) {
        return report_invalid(refusal);
    }
    tracing::debug!(%refusal, "attack refused");
}

fn report_invalid(refusal: &AttackRefusal) {
    tracing::warn!(%refusal, "attack refused");
}

// Only a physical blow that beat the defense wears; a swing replaced by a skill wears no melee weapon.
pub(super) fn wearing_blow(outcome: AttackOutcome) -> Option<()> {
    (outcome.base_damaged && outcome.spell.is_none()).then_some(())
}

/// Life is always the current one; `attributes` are those that paid for the swing.
pub(super) fn attacker(life: f32, attributes: &CombatAttributes, reach: AttackReachRules) -> Attacker {
    let range = |[min, max]: [u32; 2]| DamageRange { min, max };
    let chance = |percent: u32| u8::try_from(percent).unwrap_or(u8::MAX);
    Attacker {
        zen_bonus_percent: attributes.zen_bonus_percent,
        alive: life > 0.0,
        life,
        level: attributes.level,
        attack_rating: attributes.attack_rating,
        reach: reach.of(attributes.reach),
        // Provisional: the division is decided when the death is confirmed.
        share: ShareMode::Individual,
        spellcasting: None,
        substitutions: attributes.substitutions,
        damage: PhysicalDamage {
            right: range(attributes.right_hand),
            left: range(attributes.left_hand),
            counted: attributes.counted_hands,
            bonus: attributes.damage_bonus,
            boosts: Vec::new(),
            ignore_defense_rate: 0,
            critical_rate: chance(attributes.critical_rate),
            excellent_rate: chance(attributes.excellent_rate),
        },
    }
}
