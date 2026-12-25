use content::{ClassData, Generation};
use game::items::ItemCatalog;
use game::skills::SkillKey;
use storage::{CharacterSummary, ItemSlot, NewCharacter, NewItem, StoredItemOption};

use crate::character_inventory::equipment;
use crate::profile::class_byte;
use crate::profile::items::{ItemWireError, creation_equipment};

pub(super) struct Classes(Vec<CreationClass>);

impl From<&Generation> for Classes {
    fn from(generation: &Generation) -> Self {
        Self(
            generation
                .classes
                .iter()
                .filter_map(|data| {
                    Some(CreationClass {
                        appearance: class_byte(&data.key)?,
                        data: data.clone(),
                    })
                })
                .collect(),
        )
    }
}

impl Classes {
    pub(super) fn find(&self, number: u8) -> Option<&CreationClass> {
        self.0.iter().find(|class| class.number() == number)
    }

    pub(super) fn highest_available(&self, characters: &[CharacterSummary]) -> u16 {
        let highest = self
            .0
            .iter()
            .filter(|class| class.allowed_for(characters))
            .map(CreationClass::number)
            .max()
            .unwrap_or_default();
        u16::from(highest)
    }
}

pub(super) struct CreationClass {
    appearance: u8,
    data: ClassData,
}

impl CreationClass {
    fn number(&self) -> u8 {
        self.appearance >> 5
    }

    pub(super) fn appearance(&self) -> u8 {
        self.appearance
    }

    pub(super) fn requires_existing_character(&self) -> bool {
        self.data.needs_a_character_of_level.is_some()
    }

    pub(super) fn allowed_for(&self, characters: &[CharacterSummary]) -> bool {
        self.data
            .needs_a_character_of_level
            .is_none_or(|required| characters.iter().any(|character| character.level >= required))
    }

    pub(super) fn new_character(&self, name: &str) -> NewCharacter {
        let data = &self.data;
        NewCharacter {
            name: name.to_owned(),
            class: data.key.0.clone(),
            strength: data.strength,
            agility: data.agility,
            vitality: data.vitality,
            energy: data.energy,
            command: data.command,
            current_health: data.health,
            current_mana: data.mana,
            map_number: data.start_map.0,
            position_x: data.start_cell.x,
            position_y: data.start_cell.y,
        }
    }

    pub(super) fn starting_skills(&self) -> Vec<SkillKey> {
        self.data.starting_skills.clone()
    }

    pub(super) fn starter_items(&self, catalog: &ItemCatalog) -> Result<(Vec<NewItem>, [u8; 24]), ItemWireError> {
        let configured = &self.data.starter_items;
        let preview = creation_equipment(&equipment(
            catalog,
            configured.iter().map(|(&slot, item)| (slot, item)),
        )?)?;
        let items = configured
            .iter()
            .map(|(&slot, item)| {
                let slot = match slot {
                    0..=11 => ItemSlot::Equipment(slot),
                    cell => ItemSlot::Inventory(cell - 12),
                };
                let options = item
                    .options
                    .iter()
                    .map(|(kind, &rank)| StoredItemOption {
                        definition: kind.key().to_owned(),
                        rank,
                    })
                    .collect();
                NewItem {
                    slot,
                    definition: item.definition.0.clone(),
                    level: item.level,
                    durability: u16::from(item.durability),
                    options,
                }
            })
            .collect();
        Ok((items, preview))
    }
}
