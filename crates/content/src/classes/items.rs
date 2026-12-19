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
    slot: Option<u8>,
    count: Option<u8>,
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
    pub(super) fn load<'a>(
        &self,
        class: &ClassData,
        kits: impl Iterator<Item = &'a StarterKit> + Clone,
    ) -> Result<BTreeMap<u8, ItemInstance>, ContentError> {
        let entries = kits.flat_map(|kit| kit.records.get_ref().iter().map(move |record| (kit, record)));
        let fixed = entries.clone().filter(|(_, r)| r.get_ref().slot.is_some());
        let automatic = entries.filter(|(_, r)| r.get_ref().slot.is_none());
        let mut placed = KitPlacement::new();
        let mut worn = None;
        for (kit, record) in fixed.chain(automatic) {
            let error = |reason| kit.source.wrong(record, reason);
            let configured = record.get_ref();
            let (item, size) = self.instance(configured).map_err(error)?;
            let count = configured
                .quantity()
                .map_err(|reason| kit.source.wrong(record, reason))?;
            let Some(slot) = configured.slot else {
                placed.pack(&item, size, count).map_err(error)?;
                continue;
            };
            if let CharacterSlot::Equipment(_) = placed.at(slot, item, size).map_err(error)? {
                worn = Some(kit);
            }
        }
        if let Some(kit) = worn {
            self.check_equipment(class, kit, &placed.items)?;
        }
        Ok(placed.items)
    }

    fn check_equipment(
        &self,
        class: &ClassData,
        kit: &StarterKit,
        items: &BTreeMap<u8, ItemInstance>,
    ) -> Result<(), ContentError> {
        let equipment = std::array::from_fn(|slot| {
            let instance = items.get(&u8::try_from(slot).ok()?)?;
            let definition = self.catalog.get(&instance.definition.0)?;
            Some(EquipmentItem { definition, instance })
        });
        validate_equipment(&equipment, &wearer(class)).map_err(|error| {
            kit.source
                .wrong(&kit.records, format!("{} starter equipment: {error}", class.key.0))
        })
    }

    fn instance(&self, record: &StarterRecord) -> Result<(ItemInstance, Size), String> {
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
        let [width, height] = definition.size;
        Ok((item, Size { width, height }))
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

impl StarterRecord {
    fn quantity(&self) -> Result<u8, &'static str> {
        match (self.slot, self.count.unwrap_or(1)) {
            (_, 0) => Err("starter count cannot be zero"),
            (Some(_), 2..) => Err("omit slot when count exceeds one"),
            (_, count) => Ok(count),
        }
    }
}

struct KitPlacement {
    items: BTreeMap<u8, ItemInstance>,
    backpack: Inventory<u8>,
}

impl KitPlacement {
    fn new() -> Self {
        Self {
            items: BTreeMap::new(),
            backpack: Inventory::new(Grid::backpack()),
        }
    }

    fn at(&mut self, slot: u8, item: ItemInstance, size: Size) -> Result<CharacterSlot, String> {
        if self.items.contains_key(&slot) {
            return Err(format!("duplicate starter slot {slot}"));
        }
        let location = CharacterSlot::from_index(slot).ok_or_else(|| format!("invalid starter slot {slot}"))?;
        if let CharacterSlot::Backpack(cell) = location {
            let position = Grid::backpack().position(cell).map_err(|e| e.to_string())?;
            self.backpack
                .place(slot, position, size)
                .map_err(|e| format!("starter slot {slot}: {e}"))?;
        }
        self.items.insert(slot, item);
        Ok(location)
    }

    fn pack(&mut self, item: &ItemInstance, size: Size, mut count: u8) -> Result<(), String> {
        let grid = Grid::backpack();
        for slot in 12..=75 {
            let position = grid.position(slot - 12).map_err(|e| e.to_string())?;
            if self.backpack.place(slot, position, size).is_err() {
                continue;
            }
            self.items.insert(slot, item.clone());
            count -= 1;
            if count == 0 {
                return Ok(());
            }
        }
        Err(format!("not enough backpack space for {}", item.definition.0))
    }
}
