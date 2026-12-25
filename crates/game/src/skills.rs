//! What skills exist and which ones a character holds.

mod learning;

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::time::Duration;

use thiserror::Error;

use crate::inventory::equipment::EquipmentItem;
use crate::items::{ClassRequirement, OptionKind, Requirements};
use crate::{ClassKey, Support};

/// The highest level a skill can have: F3 11 packs it in five bits.
const HIGHEST_SKILL_LEVEL: u8 = 31;

/// Name a skill is saved by; it outlives any client's number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SkillKey(pub String);

impl Borrow<str> for SkillKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

pub use learning::{LearningRefusal, plan_learning};

/// How a client knows a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientSkill {
    /// Its number in that client's table.
    pub number: u8,
}

/// Whom a skill reaches, and who chooses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillTarget {
    /// The one enemy the client names.
    Enemy,
    /// The one player the client names, who may be the caster.
    Ally,
    /// Whoever casts it; nobody is chosen.
    Caster,
    /// The one cell the client names.
    Cell,
    /// Every enemy around the announced cell, chosen by the server.
    Around {
        /// How far from the announced cell each one may be.
        radius: u8,
    },
    /// The one enemy the client names, and then those it lists around it.
    EnemyThenListed {
        /// How far from that enemy a listed one may be.
        radius: u8,
    },
    /// The enemies the client lists.
    Listed {
        /// How far from the announced cell each one may be.
        radius: u8,
    },
}

/// Which resistance a hit is checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    /// Fire.
    Fire,
    /// Wind.
    Wind,
    /// Earth.
    Earth,
    /// Water.
    Water,
    /// Lightning.
    Lightning,
    /// Ice.
    Ice,
    /// Poison.
    Poison,
}

/// What a skill hits with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillDamage {
    /// The caster's magic plus the skill's own damage.
    Magic {
        /// The skill's own damage.
        base: u16,
        /// Its element, if it has one.
        element: Option<Element>,
    },
    /// The weapon, multiplied.
    Weapon {
        /// Share of the damage left after defense.
        percent: Quantity,
        /// Its element, if it has one.
        element: Option<Element>,
    },
    /// A bow or crossbow, multiplied.
    Bow {
        /// Share of the weapon's damage.
        percent: u16,
        /// Its element, if it has one.
        element: Option<Element>,
    },
}

/// What a skill does once cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillAction {
    /// Hits monsters.
    Damage(SkillDamage),
    /// Helps a player instead of hitting.
    Support(Support),
    /// Moves the caster to a cell of the same map.
    Teleport {
        /// Farthest it jumps, in cells on each axis.
        reach: u8,
    },
    /// Brings a monster to fight beside the caster.
    Summon {
        /// Stable key of the monster that answers.
        monster: String,
    },
}

/// What bounds the lists of targets that follow one announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaLimits {
    /// How long after the announcement a list still counts.
    pub window: Duration,
    /// Lists that count for one announcement.
    pub lists_per_cast: u8,
    /// Entries read from one list.
    pub targets_per_list: u8,
}

/// Final values a character needs to learn a skill; an item's are coefficients instead.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SkillRequirements {
    /// Character level.
    pub level: u16,
    /// Strength.
    pub strength: u16,
    /// Agility.
    pub agility: u16,
    /// Energy.
    pub energy: u16,
    /// Command.
    pub command: u16,
}

/// The terms a quantity adds up; an absent one adds nothing.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Terms {
    /// A fixed number.
    pub base: Option<u16>,
    /// Added once for each level of the skill.
    pub per_skill_level: Option<u16>,
    /// Strength per extra point.
    pub strength_divisor: Option<NonZeroU16>,
    /// Agility per extra point.
    pub agility_divisor: Option<NonZeroU16>,
    /// Vitality per extra point.
    pub vitality_divisor: Option<NonZeroU16>,
    /// Energy per extra point.
    pub energy_divisor: Option<NonZeroU16>,
}

impl Terms {
    /// These terms, with the absent ones taken from `common`.
    fn over(self, common: Self) -> Self {
        Self {
            base: self.base.or(common.base),
            per_skill_level: self.per_skill_level.or(common.per_skill_level),
            strength_divisor: self.strength_divisor.or(common.strength_divisor),
            agility_divisor: self.agility_divisor.or(common.agility_divisor),
            vitality_divisor: self.vitality_divisor.or(common.vitality_divisor),
            energy_divisor: self.energy_divisor.or(common.energy_divisor),
        }
    }

    pub(crate) fn value(self, stats: Requirements, skill_level: u8) -> u32 {
        let shares = [
            (stats.strength, self.strength_divisor),
            (stats.agility, self.agility_divisor),
            (stats.vitality, self.vitality_divisor),
            (stats.energy, self.energy_divisor),
        ];
        let grown: u32 = shares
            .into_iter()
            .filter_map(|(stat, divisor)| divisor.map(|divisor| u32::from(stat / divisor)))
            .sum();
        let levels = u32::from(self.per_skill_level.unwrap_or_default()) * u32::from(skill_level);
        u32::from(self.base.unwrap_or_default()) + levels + grown
    }
}

/// A number that grows with the caster.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Quantity {
    /// The terms of every class.
    pub terms: Terms,
    /// Terms a class changes.
    pub by_class: Vec<(ClassKey, Terms)>,
}

impl Quantity {
    /// The terms a class adds up: its own changes over the common ones.
    pub fn terms_for(&self, class: &ClassKey) -> Terms {
        let own = self
            .by_class
            .iter()
            .find(|(changed, _)| changed == class)
            .map_or_else(Terms::default, |&(_, terms)| terms);
        own.over(self.terms)
    }

    /// What a caster of this class gets; each share of a stat is truncated on its own.
    pub fn value(&self, class: &ClassKey, stats: Requirements, skill_level: u8) -> u32 {
        self.terms_for(class).value(stats, skill_level)
    }

    /// What a caster of this class and energy gets, for the terms that only ask for energy.
    pub fn of(&self, class: &ClassKey, energy: u16) -> u32 {
        let stats = Requirements {
            energy,
            ..Requirements::default()
        };
        self.value(class, stats, 0)
    }
}

/// What a skill is, whoever holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillKind {
    /// Stable name.
    pub key: SkillKey,
    /// How the client knows it.
    pub client: ClientSkill,
    /// Classes that can hold it.
    pub classes: Vec<ClassRequirement>,
    /// What learning it asks for.
    pub requires: SkillRequirements,
    /// Mana spent on each use.
    pub mana: u16,
    /// AG spent on each use.
    pub ag: u16,
    /// Reach in cells.
    pub range: u8,
    /// Whom it reaches.
    pub target: SkillTarget,
    /// What it does.
    pub action: SkillAction,
}

impl SkillKind {
    /// Whether a character of this base class can hold the skill.
    pub fn allows(&self, class: &ClassKey) -> bool {
        // No character is promoted yet, so promoted-only skills are out of reach.
        self.classes
            .iter()
            .any(|requirement| requirement.key == *class && !requirement.promoted)
    }
}

/// Why a skill cannot join the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SkillCatalogError {
    /// Another skill already uses the key.
    #[error("skill key {:?} is repeated", .0.0)]
    DuplicateKey(SkillKey),
    /// Another skill already uses the number.
    #[error("skill number {0} is repeated")]
    DuplicateNumber(u8),
}

/// Every skill of the generation, by key.
#[derive(Debug, Default, Clone)]
pub struct SkillCatalog {
    skills: BTreeMap<SkillKey, SkillKind>,
}

impl SkillCatalog {
    /// Registers a skill whose key and number are both new.
    pub fn insert(&mut self, skill: SkillKind) -> Result<(), SkillCatalogError> {
        if self.skills.contains_key(&skill.key) {
            return Err(SkillCatalogError::DuplicateKey(skill.key));
        }
        if self
            .skills
            .values()
            .any(|other| other.client.number == skill.client.number)
        {
            return Err(SkillCatalogError::DuplicateNumber(skill.client.number));
        }
        self.skills.insert(skill.key.clone(), skill);
        Ok(())
    }

    /// Finds a skill by its key.
    pub fn get(&self, key: &str) -> Option<&SkillKind> {
        self.skills.get(key)
    }

    /// Finds the skill a client means by one of its numbers.
    pub fn by_client_number(&self, number: u8) -> Option<&SkillKind> {
        self.skills.values().find(|skill| skill.client.number == number)
    }

    /// Every skill, in key order.
    pub fn kinds(&self) -> impl Iterator<Item = &SkillKind> {
        self.skills.values()
    }

    /// The skill that moves its caster, with its reach.
    pub fn teleport(&self) -> Option<(&SkillKind, u8)> {
        self.skills.values().find_map(|skill| match skill.action {
            SkillAction::Teleport { reach } => Some((skill, reach)),
            SkillAction::Damage(_) | SkillAction::Support(_) | SkillAction::Summon { .. } => None,
        })
    }

    /// The skills a character of this class can hold.
    pub fn usable_by(&self, class: &ClassKey) -> BTreeSet<SkillKey> {
        self.kinds()
            .filter(|skill| skill.allows(class))
            .map(|skill| skill.key.clone())
            .collect()
    }
}

/// Key and level of each skill the worn items give; as in 1.02i, durability does not matter.
pub fn worn_skills(worn: &[Option<EquipmentItem<'_>>]) -> Vec<(SkillKey, u8)> {
    worn.iter()
        .flatten()
        .filter(|item| item.instance.options.contains_key(&OptionKind::Skill))
        .filter_map(|item| Some((item.definition.granted_skill()?.clone(), item.instance.level)))
        .collect()
}

/// One occupied place of a character's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillPlace {
    /// Place in the list, from zero.
    pub position: u8,
    /// Which skill.
    pub skill: SkillKey,
    /// Skill level.
    pub level: u8,
}

/// A change the player has to hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillChange {
    /// A skill took a free place.
    Added(SkillPlace),
    /// A skill left its place.
    Removed(SkillPlace),
}

/// What became of a saved skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restored {
    /// The character sees it.
    Listed,
    /// Kept in its place and hidden.
    OfAnotherClass,
    /// Kept in its place and hidden.
    LevelTooHigh,
    /// Its place or skill is taken or out of range, so the book leaves it out.
    NoPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Learned,
    // Saved, but not shown; only another class's skill blocks its key.
    OfAnotherClass,
    Unreadable,
    Equipment,
}

#[derive(Debug, Clone)]
struct Entry {
    skill: SkillKey,
    level: u8,
    origin: Origin,
}

/// The skills of one character: what was learned and what the equipment gives.
#[derive(Debug, Clone)]
pub struct SkillBook {
    places: u8,
    // What the character's class can use.
    usable: BTreeSet<SkillKey>,
    entries: BTreeMap<u8, Entry>,
}

impl SkillBook {
    /// An empty list with this many places, for a class that can use these skills.
    pub fn new(places: u8, usable: BTreeSet<SkillKey>) -> Self {
        Self {
            places,
            usable,
            entries: BTreeMap::new(),
        }
    }

    /// Puts a saved skill back in its place, listed only when the character may have it.
    pub fn restore(&mut self, saved: SkillPlace) -> Restored {
        if saved.position >= self.places || self.entries.contains_key(&saved.position) || self.holds(&saved.skill) {
            return Restored::NoPlace;
        }
        let (restored, origin) = if saved.level > HIGHEST_SKILL_LEVEL {
            (Restored::LevelTooHigh, Origin::Unreadable)
        } else if !self.usable.contains(&saved.skill) {
            (Restored::OfAnotherClass, Origin::OfAnotherClass)
        } else {
            (Restored::Listed, Origin::Learned)
        };
        self.entries
            .insert(saved.position, Entry::new(saved.skill, saved.level, origin));
        restored
    }

    /// Replaces the learned skills with the saved ones; what the equipment gives takes the free places.
    pub fn reload(&mut self, saved: impl IntoIterator<Item = SkillPlace>) {
        let worn: Vec<(SkillKey, u8)> = self
            .granted()
            .into_iter()
            .map(|held| (held.skill, held.level))
            .collect();
        self.entries.clear();
        for place in saved {
            self.restore(place);
        }
        self.equip(&worn);
    }

    /// Takes the first free place for a new skill; nothing when it cannot be learned or the list is full.
    pub fn learn(&mut self, skill: &SkillKey, level: u8) -> Option<SkillPlace> {
        if !self.usable.contains(skill) || level > HIGHEST_SKILL_LEVEL {
            return None;
        }
        self.add(skill, level, Origin::Learned)
    }

    /// Makes the equipment's skills match what is worn, given as key and level.
    pub fn equip(&mut self, worn: &[(SkillKey, u8)]) -> Vec<SkillChange> {
        // The first piece that gives a skill sets its level, whatever was worn before.
        let mut wanted: Vec<(&SkillKey, u8)> = Vec::with_capacity(worn.len());
        for (skill, level) in worn {
            if self.usable.contains(skill) && wanted.iter().all(|&(kept, _)| kept != skill) {
                wanted.push((skill, *level));
            }
        }
        let dropped: Vec<SkillPlace> = self
            .granted()
            .into_iter()
            .filter(|held| !wanted.contains(&(&held.skill, held.level)))
            .collect();
        for held in &dropped {
            self.entries.remove(&held.position);
        }
        let mut changes: Vec<SkillChange> = dropped.into_iter().map(SkillChange::Removed).collect();
        for (skill, level) in wanted {
            if let Some(added) = self.add(skill, level, Origin::Equipment) {
                changes.push(SkillChange::Added(added));
            }
        }
        changes
    }

    /// Every skill the player sees, in place order.
    pub fn listed(&self) -> Vec<SkillPlace> {
        self.places_from(|origin| matches!(origin, Origin::Learned | Origin::Equipment))
    }

    /// The skills the equipment gives, in place order.
    pub fn granted(&self) -> Vec<SkillPlace> {
        self.places_from(|origin| origin == Origin::Equipment)
    }

    fn places_from(&self, wanted: impl Fn(Origin) -> bool) -> Vec<SkillPlace> {
        self.entries
            .iter()
            .filter(|(_, entry)| wanted(entry.origin))
            .map(|(&position, entry)| entry.place(position))
            .collect()
    }

    fn holds(&self, skill: &SkillKey) -> bool {
        self.entries
            .values()
            .any(|entry| entry.skill == *skill && entry.origin != Origin::Unreadable)
    }

    fn free_place(&self) -> Option<u8> {
        (0..self.places).find(|position| !self.entries.contains_key(position))
    }

    fn add(&mut self, skill: &SkillKey, level: u8, origin: Origin) -> Option<SkillPlace> {
        if self.holds(skill) {
            return None;
        }
        let position = self.free_place()?;
        let entry = Entry::new(skill.clone(), level, origin);
        let placed = entry.place(position);
        self.entries.insert(position, entry);
        Some(placed)
    }
}

impl Entry {
    fn new(skill: SkillKey, level: u8, origin: Origin) -> Self {
        Self { skill, level, origin }
    }

    fn place(&self, position: u8) -> SkillPlace {
        SkillPlace {
            position,
            skill: self.skill.clone(),
            level: self.level,
        }
    }
}
