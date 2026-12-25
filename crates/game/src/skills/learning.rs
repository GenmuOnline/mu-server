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
    /// The character is below the level the skill asks for.
    #[error("character level is below the skill's")]
    LevelTooLow,
    /// The character has less energy than the skill asks for.
    #[error("character energy is below the skill's")]
    NotEnoughEnergy,
    /// The character lacks the strength or agility the skill asks for.
    #[error("character does not meet the skill's strength and agility")]
    NotStrongEnough,
    /// The character has less command than the skill asks for.
    #[error("character command is below the skill's")]
    NotEnoughCommand,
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

/// Where the skill would go, given a live, unreserved backpack use with no incompatible interface open; `restore` it once saved.
pub fn plan_learning(
    item: EquipmentItem<'_>,
    skills: &SkillCatalog,
    book: &SkillBook,
    student: &Wearer<'_>,
) -> Result<SkillPlace, LearningRefusal> {
    let definition = item.definition;
    let skill = definition
        .taught_skill()
        .and_then(|key| skills.get(&key.0))
        .ok_or(LearningRefusal::NotTeaching)?;
    definition.validate_instance(item.instance)?;
    let required = skill.requires;
    // The original checks the body before the class.
    if student.stats.strength < required.strength || student.stats.agility < required.agility {
        return Err(LearningRefusal::NotStrongEnough);
    }
    let item_admits = definition
        .classes
        .iter()
        .any(|class| &class.key == student.class && (!class.promoted || student.promoted));
    if !item_admits || !skill.allows(student.class) {
        return Err(LearningRefusal::WrongClass);
    }
    if student.stats.level < required.level {
        return Err(LearningRefusal::LevelTooLow);
    }
    if student.stats.energy < required.energy {
        return Err(LearningRefusal::NotEnoughEnergy);
    }
    if student.stats.command < required.command {
        return Err(LearningRefusal::NotEnoughCommand);
    }
    if book.holds(&skill.key) {
        return Err(LearningRefusal::AlreadyKnown);
    }
    let position = book.free_place().ok_or(LearningRefusal::ListFull)?;
    Ok(SkillPlace {
        position,
        skill: skill.key.clone(),
        level: 0,
    })
}
