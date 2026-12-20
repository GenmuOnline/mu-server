use game::items::ItemCatalog;
use storage::{Database, InventoryCatalogError, InventoryCatalogLayout};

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
