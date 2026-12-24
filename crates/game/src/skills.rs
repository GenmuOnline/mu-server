//! What skills exist and which ones a character holds.

mod learning;

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::time::Duration;

use thiserror::Error;

use crate::inventory::equipment::EquipmentItem;
use crate::items::{ClassRequirement, OptionKind};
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

/// How a skill acts once cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillEffect {
    /// Hits the target the caster names.
    Targeted,
    /// Brings a monster to fight beside the caster.
    Summon {
        /// Client monster type that answers.
        species: u16,
    },
    /// Hits the target the caster names, then the targets the client lists around it.
    TargetedThenListed {
        /// How far from the target a listed monster may stand.
        radius: u8,
    },
    /// Announced on a cell; the server hits every monster around it.
    Around {
        /// How far from the announced cell a monster is hit.
        radius: u8,
    },
    /// Announced on a cell; the client then lists the targets.
    Listed {
        /// How far from the announced cell a listed monster may stand.
        radius: u8,
    },
    /// Moves the caster to a cell of the same map.
    Teleport {
        /// Farthest it jumps, in cells on each axis.
        reach: u8,
    },
    /// Helps a player instead of hitting.
    Support(Support),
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

/// How a skill that hits with the weapon scales the damage left after defense.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponScaling {
    /// Percentage before energy.
    pub percent: u16,
    /// Energy per extra point of percentage; absent, energy adds nothing.
    pub energy_divisor: Option<NonZeroU16>,
    /// The same for a Magic Gladiator.
    pub magic_gladiator_energy_divisor: Option<NonZeroU16>,
}

impl WeaponScaling {
    /// The percentage a caster with this energy deals.
    pub fn percent_for(self, energy: u16, magic_gladiator: bool) -> u32 {
        let divisor = if magic_gladiator {
            self.magic_gladiator_energy_divisor
        } else {
            self.energy_divisor
        };
        u32::from(self.percent) + divisor.map_or(0, |divisor| u32::from(energy / divisor))
    }
}

/// What a skill is, whoever holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillKind {
    /// Stable name.
    pub key: SkillKey,
    /// Number the client knows it by.
    pub number: u8,
    /// The skill table's level column, from which the energy requirement derives.
    pub required_level: u16,
    /// Energy required to learn it.
    pub required_energy: u16,
    /// Base damage.
    pub damage: u16,
    /// Mana spent on each use.
    pub mana: u16,
    /// AG spent on each use.
    pub ag: u16,
    /// Reach in cells.
    pub range: u8,
    /// Classes that can hold it.
    pub classes: Vec<ClassRequirement>,
    /// How it acts.
    pub effect: SkillEffect,
    /// Only a worn item gives it, so it is never learned.
    pub equipment_only: bool,
    /// Present when it hits with the weapon instead of using the magic count.
    pub weapon_scaling: Option<WeaponScaling>,
    /// Takes a bow or crossbow and spends one arrow or bolt on each cast.
    pub shoots: bool,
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
        if self.skills.values().any(|other| other.number == skill.number) {
            return Err(SkillCatalogError::DuplicateNumber(skill.number));
        }
        self.skills.insert(skill.key.clone(), skill);
        Ok(())
    }

    /// Finds a skill by its key.
    pub fn get(&self, key: &str) -> Option<&SkillKind> {
        self.skills.get(key)
    }

    /// Every skill, in key order.
    pub fn kinds(&self) -> impl Iterator<Item = &SkillKind> {
        self.skills.values()
    }

    /// The skill that moves its caster, with its reach.
    pub fn teleport(&self) -> Option<(&SkillKind, u8)> {
        self.skills.values().find_map(|skill| match skill.effect {
            SkillEffect::Teleport { reach } => Some((skill, reach)),
            SkillEffect::Targeted
            | SkillEffect::TargetedThenListed { .. }
            | SkillEffect::Around { .. }
            | SkillEffect::Listed { .. }
            | SkillEffect::Summon { .. }
            | SkillEffect::Support(_) => None,
        })
    }

    /// The skills a character of this class can hold.
    pub fn usable_by(&self, class: &ClassKey) -> BTreeSet<SkillKey> {
        self.keys_where(|skill| skill.allows(class))
    }

    /// The skills only a worn item gives.
    pub fn equipment_only(&self) -> BTreeSet<SkillKey> {
        self.keys_where(|skill| skill.equipment_only)
    }

    fn keys_where(&self, wanted: impl Fn(&SkillKind) -> bool) -> BTreeSet<SkillKey> {
        self.kinds()
            .filter(|skill| wanted(skill))
            .map(|skill| skill.key.clone())
            .collect()
    }
}

/// Key and level of each skill the worn items give; as in 1.02i, durability does not matter.
pub fn worn_skills(worn: &[Option<EquipmentItem<'_>>]) -> Vec<(SkillKey, u8)> {
    worn.iter()
        .flatten()
        .filter(|item| item.instance.options.contains_key(&OptionKind::Skill))
        .filter_map(|item| Some((item.definition.skill.clone()?, item.instance.level)))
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
    EquipmentOnly,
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
    equipment_only: BTreeSet<SkillKey>,
    entries: BTreeMap<u8, Entry>,
}

impl SkillBook {
    /// An empty list with this many places, for a class that can use these skills.
    pub fn new(places: u8, usable: BTreeSet<SkillKey>) -> Self {
        Self {
            places,
            usable,
            equipment_only: BTreeSet::new(),
            entries: BTreeMap::new(),
        }
    }

    /// Names the skills only a worn item gives.
    pub fn with_equipment_only(mut self, skills: BTreeSet<SkillKey>) -> Self {
        self.equipment_only = skills;
        self
    }

    /// Puts a saved skill back in its place, listed only when the character may have it.
    pub fn restore(&mut self, saved: SkillPlace) -> Restored {
        if saved.position >= self.places || self.entries.contains_key(&saved.position) || self.holds(&saved.skill) {
            return Restored::NoPlace;
        }
        let (restored, origin) = if saved.level > HIGHEST_SKILL_LEVEL {
            (Restored::LevelTooHigh, Origin::Unreadable)
        } else if self.equipment_only.contains(&saved.skill) {
            (Restored::EquipmentOnly, Origin::Unreadable)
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
        let learnable = self.usable.contains(skill) && !self.equipment_only.contains(skill);
        if !learnable || level > HIGHEST_SKILL_LEVEL {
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
