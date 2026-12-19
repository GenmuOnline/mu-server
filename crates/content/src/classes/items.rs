use std::collections::BTreeMap;
use std::sync::Arc;

use game::inventory::equipment::{EquipmentItem, Wearer, validate_equipment};
use game::inventory::{CharacterSlot, Grid, Inventory, Size};
use game::items::{DurabilityRules, ItemCatalog, ItemInstance, ItemKey, OptionKind, Requirements};
use serde::Deserialize;
use toml::Spanned;

use super::ClassData;
use crate::{ContentError, Source};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StarterRecord {
    slot: u8,
    item: String,
    #[serde(default)]
    level: u8,
    durability: Option<u8>,
    #[serde(default)]
    options: BTreeMap<String, u8>,
}

pub(super) type StarterRecords = Spanned<Vec<Spanned<StarterRecord>>>;

#[derive(Debug, Clone)]
pub(super) struct StarterKit {
    source: Arc<Source>,
    records: StarterRecords,
}

impl StarterKit {
    pub(super) fn new(source: &Arc<Source>, records: &StarterRecords) -> Self {
        Self {
            source: source.clone(),
            records: records.clone(),
        }
    }
}

pub(crate) struct StarterItems<'a> {
    pub(crate) catalog: &'a ItemCatalog,
    pub(crate) durability: &'a DurabilityRules,
}

impl StarterItems<'_> {
    pub(super) fn load(&self, class: &ClassData, kit: &StarterKit) -> Result<BTreeMap<u8, ItemInstance>, ContentError> {
        let StarterKit { source, records } = kit;
        let mut items = BTreeMap::new();
        let grid = Grid::backpack();
        let mut backpack = Inventory::new(grid);
        for record in records.get_ref() {
            let configured = record.get_ref();
            let error = |reason| source.wrong(record, reason);
            let slot = CharacterSlot::from_index(configured.slot)
                .ok_or_else(|| error(format!("invalid starter slot {}", configured.slot)))?;
            let item = self.instance(configured).map_err(error)?;
            if let CharacterSlot::Backpack(cell) = slot {
                let definition = self
                    .catalog
                    .validate_instance(&item)
                    .map_err(|error| source.wrong(record, error.to_string()))?;
                let position = grid
                    .position(cell)
                    .map_err(|error| source.wrong(record, error.to_string()))?;
                let [width, height] = definition.size;
                backpack
                    .place(configured.slot, position, Size { width, height })
                    .map_err(|error| source.wrong(record, format!("starter slot {}: {error}", configured.slot)))?;
            }
            if items.insert(configured.slot, item).is_some() {
                return Err(error(format!("duplicate starter slot {}", configured.slot)));
            }
        }
        let equipment = std::array::from_fn(|slot| {
            let instance = items.get(&u8::try_from(slot).ok()?)?;
            let definition = self.catalog.get(&instance.definition.0)?;
            Some(EquipmentItem { definition, instance })
        });
        validate_equipment(&equipment, &wearer(class))
            .map_err(|error| source.wrong(records, format!("{} starter equipment: {error}", class.key.0)))?;
        Ok(items)
    }

    fn instance(&self, record: &StarterRecord) -> Result<ItemInstance, String> {
        let options = record
            .options
            .iter()
            .map(|(key, &rank)| {
                let kind = OptionKind::from_key(key).ok_or_else(|| format!("unknown item option {key:?}"))?;
                Ok::<_, String>((kind, rank))
            })
            .collect::<Result<_, _>>()?;
        let mut item = ItemInstance {
            definition: ItemKey(record.item.clone()),
            level: record.level,
            durability: record.durability.unwrap_or_default(),
            options,
        };
        let definition = self
            .catalog
            .validate_instance(&item)
            .map_err(|error| error.to_string())?;
        let attributes = definition
            .attributes(&item, self.durability)
            .map_err(|error| error.to_string())?;
        if let Some(durability) = record.durability {
            if u16::from(durability) > attributes.max_durability {
                return Err(format!(
                    "durability {durability} exceeds the maximum for {}",
                    record.item
                ));
            }
        } else {
            item.durability = u8::try_from(attributes.max_durability)
                .map_err(|_| format!("maximum durability of {} exceeds the client range", record.item))?;
        }
        Ok(item)
    }
}

fn wearer(class: &ClassData) -> Wearer<'_> {
    Wearer {
        class: &class.key,
        promoted: false,
        stats: Requirements {
            level: 1,
            strength: class.strength,
            agility: class.agility,
            vitality: class.vitality,
            energy: class.energy,
            command: class.command,
        },
    }
}
