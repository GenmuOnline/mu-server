use std::sync::Arc;

use crate::combat::{CURRENT, PlayerCombat, ag_word, resource_word};
use crate::profile::direction_byte;
use crate::profile::skills::SkillPacketError;
use content::{ClassData, Generation, WearSettings};
use game::recovery::RecoveryRules;
use game::skills::{SkillCatalog, SkillKey};
use game::{ClassCombat, experience_to_leave};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{EnterWorld, LevelUp, Life, Mana};
use storage::StoredCharacter;

use super::skills::SkillRules;
use crate::world_thread::PlayerPosition;

pub(super) struct EntryPackets {
    classes: Vec<ClassData>,
    wear: Option<Arc<WearSettings>>,
    /// Absent in a world that declares no recovery.
    recovery: Option<Arc<RecoveryRules>>,
    pub(super) skills: SkillRules,
}

impl EntryPackets {
    pub(super) fn new(generation: &Generation) -> Self {
        Self {
            classes: generation.classes.clone(),
            wear: generation.wear.clone().map(Arc::new),
            recovery: generation.game_rules().recovery.clone().map(Arc::new),
            skills: SkillRules {
                catalog: Arc::new(SkillCatalog::clone(generation.skills())),
                places: generation.skill_places(),
            },
        }
    }

    pub(super) fn recovery(&self) -> Option<Arc<RecoveryRules>> {
        self.recovery.clone()
    }

    pub(super) fn class_combat(&self, class: &str) -> Option<ClassCombat> {
        let data = self.classes.iter().find(|data| data.key.0 == class)?;
        data.class_combat()
    }

    pub(super) fn wear_rules(&self) -> Option<Arc<WearSettings>> {
        self.wear.clone()
    }

    pub(super) fn starting_skills(&self, class: &str) -> &[SkillKey] {
        self.classes
            .iter()
            .find(|data| data.key.0 == class)
            .map_or(&[], |data| &data.starting_skills)
    }

    pub(super) fn write(
        &self,
        (character, listed_level): (&StoredCharacter, Option<u16>),
        position: PlayerPosition,
        (inventory, zen): (Packet, u64),
        combat: &PlayerCombat,
    ) -> Result<Vec<Packet>, SkillPacketError> {
        let entry = entry_packet(character, position, zen, combat);
        // The captured order: weapon skills, the entry, the inventory and then the whole list.
        let mut packets = combat.granted_skills()?;
        packets.push(entry.write()?);
        packets.push(inventory);
        packets.push(combat.skill_list()?);
        if listed_level.is_some_and(|listed| listed < character.level) {
            packets.extend(level_told_late(character, combat)?);
        }
        Ok(packets)
    }
}

// The entry carries no level. The client refills on being told one, so the current values follow.
fn level_told_late(character: &StoredCharacter, combat: &PlayerCombat) -> Result<[Packet; 3], WriteError> {
    let attributes = combat.attributes();
    let level = LevelUp {
        level: character.level,
        points_to_assign: character.unspent_stat_points,
        max_life: resource_word(attributes.max_health),
        max_mana: resource_word(attributes.max_mana),
        max_ability_points: ag_word(attributes.max_ag),
        added_points: 0,
        max_added_points: 0,
    };
    let life = Life {
        slot: CURRENT,
        amount: resource_word(combat.life()),
    };
    let mana = Mana {
        kind: CURRENT,
        mana: resource_word(combat.mana()),
        ag: ag_word(combat.ag()),
    };
    Ok([level.write()?, life.write()?, mana.write()?])
}

fn entry_packet(character: &StoredCharacter, position: PlayerPosition, zen: u64, combat: &PlayerCombat) -> EnterWorld {
    let attributes = combat.attributes();
    EnterWorld {
        x: position.cell.x,
        y: position.cell.y,
        map: position.map.0,
        direction: direction_byte(position.facing),
        experience: u32::try_from(combat.experience().unwrap_or(character.experience)).unwrap_or(u32::MAX),
        next_level_experience: next_level_experience(character.level),
        points_to_assign: character.unspent_stat_points,
        strength: character.strength,
        agility: character.agility,
        vitality: character.vitality,
        energy: character.energy,
        life: resource_word(combat.life()),
        max_life: resource_word(attributes.max_health),
        mana: resource_word(combat.mana()),
        max_mana: resource_word(attributes.max_mana),
        bp: ag_word(combat.ag()),
        max_bp: ag_word(attributes.max_ag),
        zen: u32::try_from(zen).unwrap_or(u32::MAX),
        pk_level: pk_level(&character.reputation),
        control_code: 0,
        added_points: 0,
        max_added_points: 0,
        leadership: character.command,
    }
}

fn next_level_experience(level: u16) -> u32 {
    u32::try_from(experience_to_leave(level)).unwrap_or(u32::MAX)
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
