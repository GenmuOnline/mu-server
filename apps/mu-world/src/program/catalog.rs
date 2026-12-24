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
    #[error(
        "skills in character_skills are unknown to the catalog, come only from equipment or do not fit the {places} places (first 20 shown): {rows}"
    )]
    Misfit { places: u8, rows: String },
}

/// A saved skill the list cannot show would vanish from its owner's.
pub(super) async fn check_saved_skills(
    database: &Database,
    (catalog, places): (&SkillCatalog, u8),
) -> Result<(), SavedSkillError> {
    let learnable: Vec<&str> = catalog
        .kinds()
        .filter(|skill| !skill.equipment_only)
        .map(|skill| skill.key.0.as_str())
        .collect();
    let misfits = database.misfit_skills(places, &learnable).await?;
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
        rows: rows.join("; "),
    })
}
