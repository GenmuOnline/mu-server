//! What skills exist and which ones a character holds.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::time::Duration;

use thiserror::Error;

use crate::inventory::equipment::EquipmentItem;
use crate::items::{ClassRequirement, OptionKind};
use crate::{ClassKey, Support};

/// The highest level a skill can have: F3 11 packs it in five bits.
pub const HIGHEST_SKILL_LEVEL: u8 = 31;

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
    pub key: String,
    /// Number the client knows it by.
    pub number: u8,
    /// The skill table's level column, from which the energy requirement derives.
    pub required_level: u16,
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
    #[error("skill key {0:?} is repeated")]
    DuplicateKey(String),
    /// Another skill already uses the number.
    #[error("skill number {0} is repeated")]
    DuplicateNumber(u8),
}

/// Every skill of the generation, by number.
#[derive(Debug, Default, Clone)]
pub struct SkillCatalog {
    skills: BTreeMap<u8, SkillKind>,
}

impl SkillCatalog {
    /// Registers a skill whose key and number are both new.
    pub fn insert(&mut self, skill: SkillKind) -> Result<(), SkillCatalogError> {
        if self.find(&skill.key).is_some() {
            return Err(SkillCatalogError::DuplicateKey(skill.key));
        }
        if self.skills.contains_key(&skill.number) {
            return Err(SkillCatalogError::DuplicateNumber(skill.number));
        }
        self.skills.insert(skill.number, skill);
        Ok(())
    }

    /// Finds a skill by the client's number.
    pub fn get(&self, number: u8) -> Option<&SkillKind> {
        self.skills.get(&number)
    }

    /// Every skill, by number.
    pub fn iter(&self) -> impl Iterator<Item = &SkillKind> {
        self.skills.values()
    }

    /// Finds a skill by stable name.
    pub fn find(&self, key: &str) -> Option<&SkillKind> {
        self.skills.values().find(|skill| skill.key == key)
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

    /// Numbers of the skills a character of this class can hold.
    pub fn usable_by(&self, class: &ClassKey) -> BTreeSet<u8> {
        self.skills
            .values()
            .filter(|skill| skill.allows(class))
            .map(|skill| skill.number)
            .collect()
    }

    /// Numbers of the skills only a worn item gives.
    pub fn equipment_only(&self) -> BTreeSet<u8> {
        self.skills
            .values()
            .filter(|skill| skill.equipment_only)
            .map(|skill| skill.number)
            .collect()
    }
}

/// Number and level of each skill the worn items give; as in 1.02i, durability does not matter.
pub fn worn_skills(worn: &[Option<EquipmentItem<'_>>]) -> Vec<(u8, u8)> {
    worn.iter()
        .flatten()
        .filter(|item| item.instance.options.contains_key(&OptionKind::Skill))
        .filter_map(|item| Some((item.definition.skill?, item.instance.level)))
        .collect()
}

/// One occupied place of a character's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillPlace {
    /// Place in the list, from zero.
    pub position: u8,
    /// Skill number.
    pub number: u8,
    /// Skill level.
    pub level: u8,
}

/// A change the player has to hear about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// Its place or number is taken or out of range, so the book leaves it out.
    NoPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Learned,
    // Saved, but not shown; only another class's skill blocks its number.
    OfAnotherClass,
    Unreadable,
    Equipment,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    number: u8,
    level: u8,
    origin: Origin,
}

/// The skills of one character: what was learned and what the equipment gives.
#[derive(Debug, Clone)]
pub struct SkillBook {
    places: u8,
    // What the character's class can use.
    usable: BTreeSet<u8>,
    equipment_only: BTreeSet<u8>,
    entries: BTreeMap<u8, Entry>,
}

impl SkillBook {
    /// An empty list with this many places, for a class that can use these skills.
    pub fn new(places: u8, usable: BTreeSet<u8>) -> Self {
        Self {
            places,
            usable,
            equipment_only: BTreeSet::new(),
            entries: BTreeMap::new(),
        }
    }

    /// Names the skills only a worn item gives.
    pub fn with_equipment_only(mut self, numbers: BTreeSet<u8>) -> Self {
        self.equipment_only = numbers;
        self
    }

    /// Puts a saved skill back in its place, listed only when the character may have it.
    pub fn restore(&mut self, saved: SkillPlace) -> Restored {
        if saved.position >= self.places || self.entries.contains_key(&saved.position) || self.holds(saved.number) {
            return Restored::NoPlace;
        }
        let (restored, origin) = if saved.level > HIGHEST_SKILL_LEVEL {
            (Restored::LevelTooHigh, Origin::Unreadable)
        } else if self.equipment_only.contains(&saved.number) {
            (Restored::EquipmentOnly, Origin::Unreadable)
        } else if !self.usable.contains(&saved.number) {
            (Restored::OfAnotherClass, Origin::OfAnotherClass)
        } else {
            (Restored::Listed, Origin::Learned)
        };
        self.entries.insert(saved.position, Entry::new(saved, origin));
        restored
    }

    /// Takes the first free place for a new skill; nothing when it cannot be learned or the list is full.
    pub fn learn(&mut self, number: u8, level: u8) -> Option<SkillPlace> {
        let learnable = self.usable.contains(&number) && !self.equipment_only.contains(&number);
        if !learnable || level > HIGHEST_SKILL_LEVEL {
            return None;
        }
        self.add(number, level, Origin::Learned)
    }

    /// Makes the equipment's skills match what is worn, given as number and level.
    pub fn equip(&mut self, worn: &[(u8, u8)]) -> Vec<SkillChange> {
        // The first piece that gives a skill sets its level, whatever was worn before.
        let mut wanted: Vec<(u8, u8)> = Vec::with_capacity(worn.len());
        for &(number, level) in worn {
            if self.usable.contains(&number) && wanted.iter().all(|&(kept, _)| kept != number) {
                wanted.push((number, level));
            }
        }
        let dropped: Vec<SkillPlace> = self
            .granted()
            .into_iter()
            .filter(|held| !wanted.contains(&(held.number, held.level)))
            .collect();
        for held in &dropped {
            self.entries.remove(&held.position);
        }
        let mut changes: Vec<SkillChange> = dropped.into_iter().map(SkillChange::Removed).collect();
        for (number, level) in wanted {
            if let Some(added) = self.add(number, level, Origin::Equipment) {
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

    fn holds(&self, number: u8) -> bool {
        self.entries
            .values()
            .any(|entry| entry.number == number && entry.origin != Origin::Unreadable)
    }

    fn add(&mut self, number: u8, level: u8, origin: Origin) -> Option<SkillPlace> {
        if self.holds(number) {
            return None;
        }
        let position = (0..self.places).find(|position| !self.entries.contains_key(position))?;
        let entry = Entry { number, level, origin };
        self.entries.insert(position, entry);
        Some(entry.place(position))
    }
}

impl Entry {
    fn new(saved: SkillPlace, origin: Origin) -> Self {
        Self {
            number: saved.number,
            level: saved.level,
            origin,
        }
    }

    fn place(self, position: u8) -> SkillPlace {
        SkillPlace {
            position,
            number: self.number,
            level: self.level,
        }
    }
}
