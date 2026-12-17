use game::ClassKey;
use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::game::{CharacterList, CharacterListCharacter, CreateCharacterResult};
use protocol::{Packet, TextEncoding};
use storage::CharacterSummary;
use tracing::warn;

use crate::profile::class_byte;

use super::name_fits;

const EMPTY_LIST_EQUIPMENT: [u8; 17] = [
    0xFF, 0xF0, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0xF8, 0x00, 0x00, 0xF0, 0xFF, 0xFF, 0xFF, 0xF0, 0x00,
];
const NO_GUILD: u8 = 0xFF;
const CREATION_EQUIPMENT_BYTES: usize = 24;

pub(super) fn list_packet(
    characters: Vec<CharacterSummary>,
    highest_class: u16,
    encoding: TextEncoding,
) -> Result<Packet, WriteError> {
    CharacterList {
        highest_class,
        characters: characters
            .into_iter()
            .filter_map(|character| list_entry(character, encoding))
            .collect(),
    }
    .write(encoding)
}

fn list_entry(character: CharacterSummary, encoding: TextEncoding) -> Option<CharacterListCharacter> {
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
        equipment: EMPTY_LIST_EQUIPMENT.to_vec(),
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
    Created { slot: u8, level: u16, class: u8 },
    NoFreeSlot,
}

impl CreationReply {
    pub(super) fn write(self, name: String, requested_class: u8, encoding: TextEncoding) -> Result<Packet, WriteError> {
        let (result, slot, level, class) = match self {
            Self::Refused => (0, 0, 1, requested_class),
            Self::Created { slot, level, class } => (1, slot, level, class),
            Self::NoFreeSlot => (2, 0xff, 1, requested_class),
        };
        CreateCharacterResult {
            result,
            name,
            slot,
            level,
            class,
            equipment: vec![0xff; CREATION_EQUIPMENT_BYTES],
        }
        .write(encoding)
    }
}
