use game::ClassKey;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{CharacterList, CharacterListCharacter, CreateCharacterResult};
use protocol::{Packet, TextEncoding};
use storage::CharacterSummary;
use tracing::warn;

use super::ListedLevels;
use crate::profile::{class_byte, name_fits};

const NO_GUILD: u8 = 0xFF;
const CREATION_EQUIPMENT_BYTES: usize = 24;

pub(super) fn list_packet(
    characters: Vec<(CharacterSummary, [u8; 17])>,
    highest_class: u16,
    encoding: TextEncoding,
) -> Result<(Packet, ListedLevels), WriteError> {
    let characters: Vec<_> = characters
        .into_iter()
        .filter_map(|(character, equipment)| list_entry(character, equipment, encoding))
        .collect();
    let levels = ListedLevels(
        characters
            .iter()
            .map(|character| (character.name.clone(), character.level))
            .collect(),
    );
    let list = CharacterList {
        highest_class,
        characters,
    };
    Ok((list.write(encoding)?, levels))
}

fn list_entry(
    character: CharacterSummary,
    equipment: [u8; 17],
    encoding: TextEncoding,
) -> Option<CharacterListCharacter> {
    if !name_fits(&character.name, encoding) {
        warn!(?character.id, %encoding, "cannot list a character whose name cannot be sent");
        return None;
    }

    let class = listed_class(ClassKey(character.class))?;
    Some(CharacterListCharacter {
        slot: character.slot,
        name: character.name,
        level: character.level,
        flags: u8::from(character.is_blocked),
        class,
        equipment: equipment.to_vec(),
        guild_status: NO_GUILD,
    })
}

fn listed_class(key: ClassKey) -> Option<u8> {
    let class = class_byte(&key);
    if class.is_none() {
        warn!(class = %key.0, "cannot list an unsupported character class");
    }
    class
}

pub(super) enum CreationReply {
    Refused,
    Created {
        slot: u8,
        level: u16,
        class: u8,
        equipment: [u8; 24],
    },
    NoFreeSlot,
}

impl CreationReply {
    pub(super) fn write(self, name: String, requested_class: u8, encoding: TextEncoding) -> Result<Packet, WriteError> {
        let empty = [0xff; CREATION_EQUIPMENT_BYTES];
        let (result, slot, level, class, equipment) = match self {
            Self::Refused => (0, 0, 1, requested_class, empty),
            Self::Created {
                slot,
                level,
                class,
                equipment,
            } => (1, slot, level, class, equipment),
            Self::NoFreeSlot => (2, 0xff, 1, requested_class, empty),
        };
        CreateCharacterResult {
            result,
            name,
            slot,
            level,
            class,
            equipment: equipment.to_vec(),
        }
        .write(encoding)
    }
}
