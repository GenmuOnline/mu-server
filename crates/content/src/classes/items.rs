use std::collections::BTreeMap;
use std::path::PathBuf;

use game::inventory::equipment::{EquipmentError, EquipmentItem, Wearer, validate_equipment};
use game::inventory::{CharacterSlot, Grid, Inventory, Size};
use game::items::{ItemCatalog, ItemInstance, Requirements};

use super::ClassData;
use crate::{ContentError, StarterAddition, diagnostic_path, escape_controls};

impl StarterAddition {
    fn error(&self, reason: impl std::fmt::Display) -> ContentError {
        ContentError::new(
            &self.file,
            self.line,
            format!(
                "{} starter item {}: {reason}",
                self.class.0,
                escape_controls(&self.item.0)
            ),
        )
    }

    fn instance(&self, catalog: &ItemCatalog) -> Result<(ItemInstance, Size), ContentError> {
        let mut item = ItemInstance {
            definition: self.item.clone(),
            level: self.level,
            durability: self.durability.unwrap_or_default(),
            options: self.options.clone(),
        };
        let definition = catalog
            .validate_instance(&item)
            .map_err(|error| self.error(error.problem))?;
        let attributes = definition
            .attributes(&item, catalog.durability_rules())
            .map_err(|e| self.error(e))?;
        if let Some(durability) = self.durability {
            if u16::from(durability) > attributes.max_durability {
                return Err(self.error(format!(
                    "durability {durability} exceeds the maximum for {}",
                    self.item.0
                )));
            }
        } else {
            item.durability = u8::try_from(attributes.max_durability).map_err(|_| {
                self.error(format!(
                    "maximum durability of {} exceeds the client range",
                    self.item.0
                ))
            })?;
        }
        let [width, height] = definition.size;
        Ok((item, Size { width, height }))
    }
}

pub(super) struct KitPlacement {
    pub(super) items: BTreeMap<u8, ItemInstance>,
    pub(super) origins: BTreeMap<u8, (PathBuf, usize)>,
    backpack: Inventory<u8>,
}

impl KitPlacement {
    pub(super) fn build<'a>(
        class: &ClassData,
        catalog: &ItemCatalog,
        entries: impl Iterator<Item = &'a StarterAddition> + Clone,
    ) -> Result<Self, ContentError> {
        let mut placed = Self {
            items: BTreeMap::new(),
            origins: BTreeMap::new(),
            backpack: Inventory::new(Grid::backpack()),
        };
        let fixed = entries.clone().filter_map(|entry| entry.slot.map(|slot| (entry, slot)));
        for (entry, slot) in fixed.clone() {
            let (item, size) = entry.instance(catalog)?;
            placed.reserve(entry, slot, size)?;
            placed.insert(slot, item, entry);
        }
        for entry in entries.filter(|entry| entry.slot.is_none()) {
            let (item, size) = entry.instance(catalog)?;
            placed.pack(entry, item, size, fixed.clone())?;
        }
        placed.check_equipment(class, catalog)?;
        Ok(placed)
    }

    fn insert(&mut self, slot: u8, item: ItemInstance, entry: &StarterAddition) {
        self.items.insert(slot, item);
        self.origins.insert(slot, (entry.file.clone(), entry.line));
    }

    fn reserve(&mut self, entry: &StarterAddition, slot: u8, size: Size) -> Result<(), ContentError> {
        if entry.count.get() > 1 {
            return Err(entry.error("omit slot when count exceeds one"));
        }
        if let Some((file, line)) = self.origins.get(&slot) {
            return Err(entry.error(format!(
                "duplicate starter slot {slot}, first set at {}:{line}",
                diagnostic_path(file)
            )));
        }
        let location =
            CharacterSlot::from_index(slot).ok_or_else(|| entry.error(format!("invalid starter slot {slot}")))?;
        if let CharacterSlot::Backpack(cell) = location {
            let position = Grid::backpack().position(cell).map_err(|e| entry.error(e))?;
            let error = |e| entry.error(format!("starter slot {slot}: {e}"));
            let blocked = self.backpack.overlapping(position, size).map_err(error)?.min();
            if let Some((file, line)) = blocked.and_then(|id| self.origins.get(&id)) {
                return Err(entry.error(format!(
                    "starter slot {slot} overlaps item at {}:{line}",
                    diagnostic_path(file)
                )));
            }
            self.backpack.place(slot, position, size).map_err(error)?;
        }
        Ok(())
    }

    fn pack<'a>(
        &mut self,
        entry: &StarterAddition,
        item: ItemInstance,
        size: Size,
        fixed: impl Iterator<Item = (&'a StarterAddition, u8)>,
    ) -> Result<(), ContentError> {
        let grid = Grid::backpack();
        let mut count = entry.count.get();
        for slot in 12..=75 {
            let position = grid.position(slot - 12).map_err(|e| entry.error(e))?;
            if self.backpack.place(slot, position, size).is_err() {
                continue;
            }
            self.insert(slot, item.clone(), entry);
            count -= 1;
            if count == 0 {
                return Ok(());
            }
        }
        let reservations = fixed
            .filter(|(_, slot)| matches!(CharacterSlot::from_index(*slot), Some(CharacterSlot::Backpack(_))))
            .map(|(source, slot)| format!("{slot} at {}:{}", diagnostic_path(&source.file), source.line))
            .collect::<Vec<_>>();
        if reservations.is_empty() {
            return Err(entry.error("not enough backpack space"));
        }
        Err(entry.error(format!(
            "not enough backpack space, fixed slots: {}",
            reservations.join(", ")
        )))
    }

    fn check_equipment(&self, class: &ClassData, catalog: &ItemCatalog) -> Result<(), ContentError> {
        let Some((_, first)) = self.origins.first_key_value() else {
            return Ok(());
        };
        let equipment = std::array::from_fn(|slot| {
            let instance = self.items.get(&u8::try_from(slot).ok()?)?;
            let definition = catalog.get(&instance.definition.0)?;
            Some(EquipmentItem { definition, instance })
        });
        validate_equipment(&equipment, &wearer(class)).map_err(|error| {
            let slot = match &error {
                EquipmentError::WrongSlot(slot)
                | EquipmentError::UnmetRequirements(slot)
                | EquipmentError::CompanionWithoutLife(slot)
                | EquipmentError::WrongClass(slot) => *slot,
                EquipmentError::IncompatibleHands => 1,
                EquipmentError::IncompatibleCrossbowHands => 0,
                EquipmentError::InvalidItem(cause) => self
                    .items
                    .iter()
                    .find(|(_, item)| item.definition == cause.key)
                    .map_or(0, |(&index, _)| index),
            };
            let (file, line) = self.origins.get(&slot).unwrap_or(first);
            let mut message = format!("{} starter equipment: {error}", class.key.0);
            if matches!(
                error,
                EquipmentError::IncompatibleHands | EquipmentError::IncompatibleCrossbowHands
            ) && let Some((other, row)) = self.origins.get(&(slot ^ 1))
            {
                message.push_str(&format!(" (other hand at {}:{row})", diagnostic_path(other)));
            }
            ContentError::new(file, *line, message)
        })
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
