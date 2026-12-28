use std::collections::BTreeSet;
use std::num::NonZeroU16;

use content::Generation;
use game::items::ItemCatalog;
use game::skills::{SkillCatalog, SkillKind};
use storage::{Database, InventoryCatalogError, InventoryCatalogLayout, StorageError};
use tracing::warn;

pub(super) async fn register(database: &Database, catalog: &ItemCatalog) -> Result<(), InventoryCatalogError> {
    let layouts: Vec<_> = catalog
        .definitions()
        .map(|item| InventoryCatalogLayout {
            definition: &item.key.0,
            size: item.size,
            client_group: item.client.group,
            client_number: item.client.number,
            client_level: item.client.level,
        })
        .collect();
    database.register_inventory_catalog(&layouts).await
}

#[derive(Debug, thiserror::Error)]
pub enum SavedSkillError {
    #[error("cannot read the saved skills: {0}")]
    Read(#[from] StorageError),
    #[error(
        "skills in character_skills are unknown to the catalog or do not fit the {places} places (first {max_rows} shown): {rows}"
    )]
    Misfit {
        places: u8,
        max_rows: NonZeroU16,
        rows: String,
    },
}

/// A saved skill the list cannot show would vanish from its owner's.
pub(super) async fn check_saved_skills(
    database: &Database,
    (catalog, places): (&SkillCatalog, u8),
    max_rows: NonZeroU16,
) -> Result<(), SavedSkillError> {
    let known: Vec<&str> = catalog.kinds().map(|skill| skill.key.0.as_str()).collect();
    let misfits = database.misfit_skills(places, &known, max_rows).await?;
    if misfits.is_empty() {
        return Ok(());
    }
    let rows: Vec<String> = misfits
        .iter()
        .map(|(character, skill)| {
            format!(
                "character {character} holds skill {} in place {}",
                skill.key, skill.position
            )
        })
        .collect();
    Err(SavedSkillError::Misfit {
        places,
        max_rows,
        rows: rows.join("; "),
    })
}

/// Data may arrive before the item that gives or teaches its skill, so this never stops a start.
pub(super) fn warn_unobtainable_skills(generation: &Generation) {
    let born_with: BTreeSet<_> = generation
        .classes
        .iter()
        .flat_map(|class| &class.starting_skills)
        .collect();
    let unobtainable = generation
        .skills()
        .kinds()
        .filter(|skill| !born_with.contains(&skill.key) && !item_provides(generation.items(), skill));
    for skill in unobtainable {
        warn!(skill = %skill.key.0, "no item and no class gives this skill, so nothing gives it to a player");
    }
}

// A class that may wear or use the item must be able to hold the skill, now or once promoted.
fn item_provides(items: &ItemCatalog, skill: &SkillKind) -> bool {
    items
        .definitions()
        .filter(|item| item.granted_skill().or(item.taught_skill()) == Some(&skill.key))
        .flat_map(|item| &item.classes)
        .any(|user| skill.classes.iter().any(|class| class.key == user.key))
}
