//! Learning a skill from the item that teaches it.

use thiserror::Error;

use super::{SkillBook, SkillCatalog, SkillPlace};
use crate::inventory::equipment::{EquipmentItem, Wearer};
use crate::items::CatalogError;

/// Why an item teaches nothing to this character; the item is kept.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LearningRefusal {
    /// The item is worn, or names no skill of the catalog.
    #[error("item teaches no skill")]
    NotTeaching,
    /// The item or the skill does not admit the class.
    #[error("character class cannot learn the skill")]
    WrongClass,
    /// The character is below the level the item asks for.
    #[error("character level is below the item's")]
    LevelTooLow,
    /// The character has less energy than the skill asks for.
    #[error("character energy is below the skill's")]
    NotEnoughEnergy,
    /// The character lacks the strength or agility the item asks for.
    #[error("character does not meet the item's strength and agility")]
    NotStrongEnough,
    /// The skill is already in the list.
    #[error("skill is already known")]
    AlreadyKnown,
    /// Every place of the list is taken.
    #[error("skill list is full")]
    ListFull,
    /// The item is invalid in its catalog.
    #[error(transparent)]
    InvalidItem(#[from] CatalogError),
}

/// Where the skill would go, given a live, unreserved backpack use with no window open; `restore` it once saved.
pub fn plan_learning(
    item: EquipmentItem<'_>,
    skills: &SkillCatalog,
    book: &SkillBook,
    student: &Wearer<'_>,
) -> Result<SkillPlace, LearningRefusal> {
    let definition = item.definition;
    // A worn item gives its skill while worn and is never spent.
    let skill = definition
        .skill
        .filter(|_| definition.equip.is_none())
        .and_then(|number| skills.get(number))
        .filter(|skill| !skill.equipment_only)
        .ok_or(LearningRefusal::NotTeaching)?;
    let item_admits = definition
        .classes
        .iter()
        .any(|class| &class.key == student.class && (!class.promoted || student.promoted));
    if !item_admits || !skill.allows(student.class) {
        return Err(LearningRefusal::WrongClass);
    }
    // The client reads the level from the item's own row, before any upgrade.
    if student.stats.level < definition.requirements.level {
        return Err(LearningRefusal::LevelTooLow);
    }
    if student.stats.energy < skill.required_energy {
        return Err(LearningRefusal::NotEnoughEnergy);
    }
    // The item's scaled energy, 170 for Fire Ball, is far above what the client asks.
    let required = definition.requirements(item.instance)?;
    if u32::from(student.stats.strength) < required.strength || u32::from(student.stats.agility) < required.agility {
        return Err(LearningRefusal::NotStrongEnough);
    }
    if book.holds(skill.number) {
        return Err(LearningRefusal::AlreadyKnown);
    }
    let position = book.free_place().ok_or(LearningRefusal::ListFull)?;
    Ok(SkillPlace {
        position,
        number: skill.number,
        level: 0,
    })
}
