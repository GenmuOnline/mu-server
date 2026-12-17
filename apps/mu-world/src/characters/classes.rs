use content::{ClassData, Generation};
use storage::{CharacterSummary, NewCharacter};

use crate::profile::class_byte;

const HIGHEST_BASE_CLASS: u8 = 2;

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
            .fold(HIGHEST_BASE_CLASS, u8::max);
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
}
