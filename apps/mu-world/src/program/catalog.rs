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
    #[error("characters have skills {0:?}, which the skill catalog lacks")]
    Unknown(Vec<u8>),
}

/// A saved skill the catalog no longer has would vanish from its owner's list.
pub(super) async fn check_saved_skills(database: &Database, catalog: &SkillCatalog) -> Result<(), SavedSkillError> {
    let mut unknown = database.saved_skill_numbers().await?;
    unknown.retain(|&number| catalog.get(number).is_none());
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(SavedSkillError::Unknown(unknown))
    }
}
