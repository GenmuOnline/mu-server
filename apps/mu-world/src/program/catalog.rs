use game::items::ItemCatalog;
use game::skills::SkillCatalog;
use storage::{Database, InventoryCatalogError, InventoryCatalogLayout, StorageError};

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
    #[error("characters have skills in character_skills which the skill catalog lacks: {0:?}")]
    Unknown(Vec<u8>),
    #[error(
        "skills in character_skills do not fit the {places} places or come only from equipment (first 20 shown): {rows}"
    )]
    Misfit { places: u8, rows: String },
}

/// A saved skill the list cannot show would vanish from its owner's.
pub(super) async fn check_saved_skills(
    database: &Database,
    (catalog, places): (&SkillCatalog, u8),
) -> Result<(), SavedSkillError> {
    let mut unknown = database.saved_skill_numbers().await?;
    unknown.retain(|&number| catalog.get(number).is_none());
    if !unknown.is_empty() {
        return Err(SavedSkillError::Unknown(unknown));
    }
    let equipment_only: Vec<u8> = catalog.equipment_only().into_iter().collect();
    let misfits = database.misfit_skills(places, &equipment_only).await?;
    if misfits.is_empty() {
        return Ok(());
    }
    let rows: Vec<String> = misfits
        .iter()
        .map(|(character, skill)| {
            format!(
                "character {character} holds skill {} in place {}",
                skill.number, skill.position
            )
        })
        .collect();
    Err(SavedSkillError::Misfit {
        places,
        rows: rows.join("; "),
    })
}
