//! The game's definitions as MUna lends them to a module.

use game::items::{ItemCatalog, ItemDefinition, ItemInstance};
use muna::ItemDefinition as Lent;

pub(super) struct Item<'a>(&'a ItemDefinition);

pub(super) fn items(catalog: &ItemCatalog) -> Vec<Item<'_>> {
    catalog.definitions().map(Item).collect()
}

impl Lent for Item<'_> {
    fn key(&self) -> &str {
        &self.0.key.0
    }

    fn durability(&self) -> u8 {
        self.0.durability
    }

    fn required_strength(&self, level: u8) -> Result<u32, String> {
        // Only the level matters here, so the probe carries no options.
        let probe = ItemInstance {
            definition: self.0.key.clone(),
            level,
            durability: self.0.durability,
            options: Default::default(),
        };
        let requirements = self.0.requirements(&probe).map_err(|error| error.to_string())?;
        Ok(requirements.strength)
    }
}
