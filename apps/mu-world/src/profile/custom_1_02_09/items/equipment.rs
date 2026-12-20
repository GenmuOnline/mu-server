use game::inventory::CharacterSlot;
use game::items::OptionKind;

use super::{Item, ItemWireError, inventory_bytes, legacy_item_bytes};

const EXCELLENT_FLAGS: [u8; 7] = [0x04, 0x02, 0x80, 0x40, 0x20, 0x10, 0x08];

/// The twelve worn slots, in client slot order.
pub type Equipment<'a> = [Option<Item<'a>>; 12];

/// Encode the twelve type and option pairs in a successful creation reply.
pub fn creation_equipment(equipment: &Equipment<'_>) -> Result<[u8; 24], ItemWireError> {
    let mut preview = [0xFF; 24];
    for (index, item) in equipment.iter().enumerate() {
        if let Some(item) = item {
            let [item_type, level_and_options, _, options] = legacy_item_bytes(*item)?;
            if options & 0x80 != 0 || item_type == 0xFF {
                return Err(ItemWireError::Creation {
                    key: item.definition.key.0.clone(),
                    slot: index,
                    group: item.definition.client.group,
                    number: item.definition.client.number,
                });
            }
            preview[index * 2] = item_type;
            preview[index * 2 + 1] = level_and_options;
        }
    }
    Ok(preview)
}

/// Encode equipment for the character list.
pub fn list_equipment(equipment: &Equipment<'_>) -> Result<[u8; 17], ItemWireError> {
    let mut preview = preview(equipment)?;
    preview[9] = u8::from(equipment[8].is_some_and(|item| item.definition.client.number & 3 != 0));
    Ok(preview)
}

/// Encode live equipment for the appearance of a neighboring player.
pub fn appearance_equipment(equipment: &Equipment<'_>) -> Result<[u8; 17], ItemWireError> {
    let mut result = preview(equipment)?;
    for (item, flag) in equipment.iter().zip(EXCELLENT_FLAGS) {
        if item.is_some_and(|item| item.instance.options.contains_key(&OptionKind::Excellent)) {
            result[9] |= flag;
        }
    }
    Ok(result)
}

/// Encode one equipment slot for the neighboring players who can see its wearer.
pub fn shown_equipment(slot: u8, item: Option<Item<'_>>) -> Result<[u8; 7], ItemWireError> {
    if !matches!(CharacterSlot::from_index(slot), Some(CharacterSlot::Equipment(_))) {
        return Err(ItemWireError::EquipmentSlot(slot));
    }
    let slot_nibble = slot << 4;
    let Some(item) = item else {
        return Ok([0xFF, slot_nibble, 0, 0xFF, 0, 0xFF, 0]);
    };
    let mut bytes = inventory_bytes(item)?;
    let level = (bytes[1] >> 3) & 0x0F;
    bytes[1] = slot_nibble | visible_level(level);
    Ok(bytes)
}

fn preview(equipment: &Equipment<'_>) -> Result<[u8; 17], ItemWireError> {
    let mut item_types = [None; 9];
    let mut levels = 0u32;
    for (slot, item) in equipment.iter().take(9).enumerate() {
        if let Some(item) = item {
            let [item_type, level_and_options, _, _] = legacy_item_bytes(*item)?;
            item_types[slot] = Some(item_type);
            if slot < 7 {
                levels |= u32::from(visible_level((level_and_options >> 3) & 0x0F)) << (slot * 3);
            }
        }
    }

    let mut result = [0; 17];
    let right_hand = item_types[0];
    let left_hand = item_types[1];
    result[0] = right_hand.map_or(0xFF, number);
    result[1] = left_hand.map_or(0xF0, number);
    result[11] = hand_group(right_hand);
    result[12] = hand_group(left_hand) | absent(item_types[2]);
    result[13] = (absent(item_types[3]) << 4) | absent(item_types[4]);
    result[14] = (absent(item_types[5]) << 4) | absent(item_types[6]);
    result[15] = absent(left_hand) << 4;
    pack_armor(&mut result, &item_types[2..7]);
    pack_wings(&mut result, item_types[7].map(number));
    result[4] |= item_types[8].map_or(3, |value| value & 3);
    result[5..8].copy_from_slice(&levels.to_be_bytes()[1..]);
    Ok(result)
}

fn number(item_type: u8) -> u8 {
    item_type & 0x1F
}

fn hand_group(hand: Option<u8>) -> u8 {
    hand.map_or(0xF0, |item_type| item_type & 0xE0)
}

fn absent(piece: Option<u8>) -> u8 {
    if piece.is_none() { 0x0F } else { 0 }
}

fn pack_armor(result: &mut [u8; 17], armor: &[Option<u8>]) {
    for (position, item) in armor.iter().enumerate() {
        let model = item.map_or(0x1F, number);
        let shift = if position % 2 == 0 { 4 } else { 0 };
        result[2 + position / 2] |= (model & 0x0F) << shift;
        result[8] |= ((model >> 4) & 1) << (7 - position);
    }
}

fn pack_wings(result: &mut [u8; 17], wings: Option<u8>) {
    match wings {
        Some(model @ 3..=6) => {
            result[4] |= 0x0C;
            result[8] |= model - 2;
        }
        Some(model) => result[4] |= (model & 3) << 2,
        None => result[4] |= 0x0C,
    }
}

fn visible_level(level: u8) -> u8 {
    match level {
        0..=2 => 0,
        3..=4 => 1,
        5..=6 => 2,
        7..=10 => level - 4,
        _ => 7,
    }
}
