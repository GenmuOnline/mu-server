use std::collections::BTreeMap;

use content::{ClassData, Generation};
use game::Direction;
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::game::{EnterWorld, Inventory};
use storage::StoredCharacter;

use crate::world_thread::PlayerPosition;

pub(super) struct EntryPackets(BTreeMap<String, ClassStats>);

impl EntryPackets {
    pub(super) fn new(generation: &Generation) -> Self {
        Self(
            generation
                .classes
                .iter()
                .filter_map(|class| Some((class.key.0.clone(), ClassStats::new(class)?)))
                .collect(),
        )
    }

    pub(super) fn write(
        &self,
        character: &StoredCharacter,
        position: PlayerPosition,
    ) -> Option<Result<Vec<Packet>, WriteError>> {
        let class = self.0.get(&character.class)?;
        let entry = entry_packet(character, position, class);
        Some(entry.write().and_then(|entry| {
            let inventory = Inventory { items: Vec::new() }.write()?;
            Ok(vec![entry, inventory])
        }))
    }
}

struct ClassStats {
    health: f32,
    mana: f32,
    vitality: u16,
    energy: u16,
    level_health: f32,
    level_mana: f32,
    vitality_health: f32,
    energy_mana: f32,
    bp_weights: [u32; 5],
}

impl ClassStats {
    fn new(class: &ClassData) -> Option<Self> {
        let (level_health, level_mana, vitality_health, energy_mana, bp_weights) = match class.key.0.as_str() {
            "dark_wizard" => (1.0, 2.0, 2.0, 2.0, [20, 30, 30, 20, 0]),
            "dark_knight" => (2.0, 0.5, 3.0, 1.0, [15, 20, 30, 100, 0]),
            "fairy_elf" => (1.0, 1.5, 2.0, 1.5, [30, 20, 30, 20, 0]),
            "magic_gladiator" => (1.0, 1.0, 3.0, 2.0, [20, 25, 30, 15, 0]),
            "dark_lord" => (1.5, 1.0, 2.0, 1.5, [30, 20, 10, 15, 30]),
            _ => return None,
        };
        Some(Self {
            health: class.health,
            mana: class.mana,
            vitality: class.vitality,
            energy: class.energy,
            level_health,
            level_mana,
            vitality_health,
            energy_mana,
            bp_weights,
        })
    }

    fn max_bp(&self, character: &StoredCharacter) -> u16 {
        let stats = [
            character.strength,
            character.agility,
            character.vitality,
            character.energy,
            character.command,
        ];
        let total = stats
            .into_iter()
            .zip(self.bp_weights)
            .map(|(stat, weight)| u32::from(stat) * weight)
            .sum::<u32>();
        u16::try_from(total / 100).unwrap_or(u16::MAX)
    }
}

fn entry_packet(character: &StoredCharacter, position: PlayerPosition, class: &ClassStats) -> EnterWorld {
    let levels_gained = f32::from(character.level.saturating_sub(1));
    let max_life = class.health
        + levels_gained * class.level_health
        + (f32::from(character.vitality) - f32::from(class.vitality)) * class.vitality_health;
    let max_mana = class.mana
        + levels_gained * class.level_mana
        + (f32::from(character.energy) - f32::from(class.energy)) * class.energy_mana;
    let max_bp = class.max_bp(character);
    EnterWorld {
        x: position.cell.x,
        y: position.cell.y,
        map: position.map.0,
        direction: direction_byte(position.facing),
        experience: u32::try_from(character.experience).unwrap_or(u32::MAX),
        next_level_experience: next_level_experience(character.level),
        points_to_assign: character.unspent_stat_points,
        strength: character.strength,
        agility: character.agility,
        vitality: character.vitality,
        energy: character.energy,
        life: resource_word(character.current_health.max(1.0).min(max_life)),
        max_life: resource_word(max_life),
        mana: resource_word(character.current_mana.max(1.0).min(max_mana)),
        max_mana: resource_word(max_mana),
        bp: max_bp / 2,
        max_bp,
        zen: u32::try_from(character.zen).unwrap_or(u32::MAX),
        pk_level: pk_level(&character.reputation),
        control_code: 0,
        added_points: 0,
        max_added_points: 0,
        leadership: character.command,
    }
}

fn next_level_experience(level: u16) -> u32 {
    let level = u64::from(level);
    let over = level.saturating_sub(350);
    let experience = 10 * level * level * (level + 9) + 1000 * over * over * (over + 9);
    u32::try_from(experience).unwrap_or(u32::MAX)
}

fn resource_word(value: f32) -> u16 {
    if value < 1.0 || value.is_nan() {
        return 0;
    }
    if value >= f32::from(u16::MAX) {
        return u16::MAX;
    }
    // Restore the implicit significand bit to truncate the positive, in-range value.
    let bits = value.to_bits();
    let exponent = (bits >> 23) - 127;
    let significand = (bits & 0x7f_ffff) | 0x80_0000;
    u16::try_from(significand >> (23 - exponent)).unwrap_or(u16::MAX)
}

fn direction_byte(facing: Direction) -> u8 {
    match facing {
        Direction::NorthWest => 0,
        Direction::North => 1,
        Direction::NorthEast => 2,
        Direction::East => 3,
        Direction::SouthEast => 4,
        Direction::South => 5,
        Direction::SouthWest => 6,
        Direction::West => 7,
    }
}

fn pk_level(reputation: &str) -> u8 {
    match reputation {
        "great_hero" => 1,
        "warned" => 4,
        "outlaw" => 5,
        "murderer" => 6,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::{next_level_experience, resource_word};

    #[test]
    fn a_new_character_needs_one_hundred_experience_for_level_two() {
        assert_eq!(next_level_experience(1), 100);
    }

    #[test]
    fn above_level_350_the_extra_experience_matches_the_game_server() {
        assert_eq!(next_level_experience(387), 656_059_240);
    }

    #[test]
    fn fractional_resources_are_truncated_to_wire_units() {
        assert_eq!(resource_word(1_024.875), 1_024);
        assert_eq!(resource_word(65_534.75), 65_534);
        assert_eq!(resource_word(0.75), 0);
        assert_eq!(resource_word(100_000.0), 65_535);
    }
}
