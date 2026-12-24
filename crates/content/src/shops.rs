use std::collections::BTreeMap;
use std::path::Path;

use game::inventory::{Grid, Inventory, Size};
use game::items::{ItemCatalog, ItemInstance, ItemKey, OptionKind};
use game::shop::fixed_price;
use game::{Npc, NpcKind};
use serde::Deserialize;
use toml::Spanned;

use crate::Reader;
use crate::{ContentError, FileError, Source};

/// A validated shop, indexed by displayed top-left slot.
#[derive(Debug, Clone)]
pub struct ShopStock {
    /// Items offered by the shop.
    pub entries: BTreeMap<u8, ShopEntry>,
}

/// One item offered for one purchase.
#[derive(Debug, Clone)]
pub struct ShopEntry {
    /// Item attributes to create on purchase.
    pub item: ItemInstance,
    /// Configured unrounded purchase amount.
    pub raw_price: u32,
    /// Rounded purchase amount.
    pub buy_price: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "shop")]
    shops: Vec<Spanned<Record>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    key: String,
    entries: Vec<Spanned<Entry>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    slot: u8,
    item: String,
    raw_price: u32,
    #[serde(default)]
    level: u8,
    durability: Option<u8>,
    #[serde(default)]
    options: BTreeMap<String, u8>,
}

pub(crate) fn load(
    files: &mut Reader,
    content: &Path,
    catalog: &ItemCatalog,
    npcs: &[Npc],
) -> Result<BTreeMap<String, ShopStock>, ContentError> {
    let source = match files.open(content.join("shops.toml")) {
        Ok(source) => source,
        Err(ContentError(FileError::Read { source, .. })) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(error) => return Err(error),
    };
    let file: File = source.parse()?;
    let mut shops = BTreeMap::new();
    for record in file.shops {
        let key = &record.get_ref().key;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(source.wrong(&record, "invalid shop key"));
        }
        let stock = stock(&source, &record, catalog)?;
        if shops.insert(key.clone(), stock).is_some() {
            return Err(source.wrong(&record, format!("duplicate shop key {key:?}")));
        }
    }
    for npc in npcs {
        if let NpcKind::Shop(key) = &npc.kind
            && !shops.contains_key(key)
        {
            return Err(source.error_at(0, format!("NPC {:?} references unknown shop {key:?}", npc.key)));
        }
    }
    Ok(shops)
}

fn stock(source: &Source, record: &Spanned<Record>, catalog: &ItemCatalog) -> Result<ShopStock, ContentError> {
    let mut grid = Inventory::new(Grid::vault());
    let mut entries = BTreeMap::new();
    for entry in &record.get_ref().entries {
        let value = entry.get_ref();
        let item = instance(source, entry, catalog)?;
        let definition = catalog
            .validate_instance(&item)
            .map_err(|error| source.wrong(entry, error.to_string()))?;
        let position = Grid::vault()
            .position(value.slot)
            .map_err(|error| source.wrong(entry, error.to_string()))?;
        let [width, height] = definition.size;
        grid.place(value.slot, position, Size { width, height })
            .map_err(|error| source.wrong(entry, error.to_string()))?;
        let (buy_price, _) = fixed_price(value.raw_price).map_err(|error| source.wrong(entry, error.to_string()))?;
        entries.insert(
            value.slot,
            ShopEntry {
                item,
                raw_price: value.raw_price,
                buy_price,
            },
        );
    }
    Ok(ShopStock { entries })
}

fn instance(source: &Source, entry: &Spanned<Entry>, catalog: &ItemCatalog) -> Result<ItemInstance, ContentError> {
    let value = entry.get_ref();
    let options = value
        .options
        .iter()
        .map(|(key, &rank)| {
            OptionKind::from_key(key)
                .map(|kind| (kind, rank))
                .ok_or_else(|| source.wrong(entry, format!("unknown item option {key:?}")))
        })
        .collect::<Result<_, _>>()?;
    let mut item = ItemInstance {
        definition: ItemKey(value.item.clone()),
        level: value.level,
        durability: 0,
        options,
    };
    let definition = catalog
        .validate_instance(&item)
        .map_err(|error| source.wrong(entry, error.to_string()))?;
    let attributes = definition
        .attributes(&item, catalog.durability_rules())
        .map_err(|error| source.wrong(entry, error.to_string()))?;
    item.durability = match value.durability {
        Some(durability) => durability,
        None => u8::try_from(attributes.max_durability).map_err(|error| source.wrong(entry, error.to_string()))?,
    };
    catalog
        .validate_instance(&item)
        .map_err(|error| source.wrong(entry, error.to_string()))?;
    Ok(item)
}
