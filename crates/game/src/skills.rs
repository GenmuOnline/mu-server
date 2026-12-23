//! What skills exist and which ones a character holds.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::ClassKey;
use crate::inventory::equipment::EquipmentItem;
use crate::items::{ClassRequirement, OptionKind};

/// How a skill acts once cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillEffect {
    /// Hits the target the caster names.
    Targeted,
    /// Hits several targets around a cell.
    Area,
}

/// What a skill is, whoever holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillKind {
    /// Stable name.
    pub key: String,
    /// Number the client knows it by.
    pub number: u8,
    /// Level required to learn it.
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

    /// Finds a skill by stable name.
    pub fn find(&self, key: &str) -> Option<&SkillKind> {
        self.skills.values().find(|skill| skill.key == key)
    }

    /// Numbers of the skills a character of this class can hold.
    pub fn usable_by(&self, class: &ClassKey) -> BTreeSet<u8> {
        self.skills
            .values()
            .filter(|skill| skill.allows(class))
            .map(|skill| skill.number)
            .collect()
    }
}

/// Number and level of each skill the worn items give.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Learned,
    // Saved, but the character's class cannot use it.
    Unusable,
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
    entries: BTreeMap<u8, Entry>,
}

impl SkillBook {
    /// An empty list with this many places, for a class that can use these skills.
    pub fn new(places: u8, usable: BTreeSet<u8>) -> Self {
        Self {
            places,
            usable,
            entries: BTreeMap::new(),
        }
    }

    /// Puts a saved skill back; false when its place or number is taken or out of range.
    pub fn restore(&mut self, saved: SkillPlace) -> bool {
        if saved.position >= self.places || self.entries.contains_key(&saved.position) || self.holds(saved.number) {
            return false;
        }
        let origin = if self.usable.contains(&saved.number) {
            Origin::Learned
        } else {
            Origin::Unusable
        };
        self.entries.insert(saved.position, Entry::new(saved, origin));
        true
    }

    /// Takes the first free place for a new skill; nothing when known or full.
    pub fn learn(&mut self, number: u8, level: u8) -> Option<SkillPlace> {
        self.add(number, level, Origin::Learned)
    }

    /// Makes the equipment's skills match what is worn, given as number and level.
    pub fn equip(&mut self, worn: &[(u8, u8)]) -> Vec<SkillChange> {
        let dropped: Vec<SkillPlace> = self
            .granted()
            .into_iter()
            .filter(|held| !worn.contains(&(held.number, held.level)))
            .collect();
        for held in &dropped {
            self.entries.remove(&held.position);
        }
        let mut changes: Vec<SkillChange> = dropped.into_iter().map(SkillChange::Removed).collect();
        for &(number, level) in worn {
            if self.usable.contains(&number)
                && let Some(added) = self.add(number, level, Origin::Equipment)
            {
                changes.push(SkillChange::Added(added));
            }
        }
        changes
    }

    /// Every skill the player sees, in place order.
    pub fn listed(&self) -> Vec<SkillPlace> {
        self.places_from(|origin| origin != Origin::Unusable)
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
        self.entries.values().any(|entry| entry.number == number)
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
