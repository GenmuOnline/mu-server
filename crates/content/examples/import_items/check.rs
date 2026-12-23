//! Refuses, with the source line, a definition the world would not load.

use std::collections::BTreeMap;

use game::ClassKey;
use game::items::{
    ClassRequirement, ClientItem, DurabilityRules, EquipKind, ItemCatalog, ItemDefinition, ItemKey, OptionKind,
    Requirements, Weapon,
};

use super::definition::{Definition, Durability, equip_name};
use super::source::Row;
use crate::importing::LineError;

// The loader keeps every footprint inside the eight cells of an inventory edge.
const INVENTORY_EDGE: u8 = 8;

pub(crate) fn check(
    definitions: &[Definition],
    rows: &BTreeMap<(u8, u8), Row>,
    rules: &Durability,
) -> Result<(), LineError> {
    let mut catalog = ItemCatalog::new(DurabilityRules {
        normal_bonus: rules.normal_bonus,
        excellent_bonus: rules.excellent_bonus,
    });
    for definition in definitions {
        let (group, number) = (definition.client.group, definition.client.number);
        let line = rows.get(&(group, number)).map_or(1, |row| row.line);
        loadable(definition)
            .and_then(|item| catalog.insert(item).map_err(|error| error.to_string()))
            .map_err(|reason| LineError::new(line, format!("group {group} number {number}: {reason}")))?;
    }
    Ok(())
}

fn loadable(definition: &Definition) -> Result<ItemDefinition, String> {
    let size = definition.size;
    if size.into_iter().any(|edge| edge == 0 || edge > INVENTORY_EDGE) {
        return Err(format!("size {size:?} cannot fit the inventory"));
    }
    if let Some(weapon) = definition.weapon
        && weapon.damage[0] > weapon.damage[1]
    {
        return Err(format!("damage {:?} has its minimum above its maximum", weapon.damage));
    }
    let durability = definition.durability;
    let durability =
        u8::try_from(durability).map_err(|error| format!("durability {durability} is not a byte: {error}"))?;
    let client = definition.client;
    Ok(ItemDefinition {
        key: ItemKey(definition.key.clone()),
        client: ClientItem {
            group: client.group,
            number: client.number,
            level: client.level,
        },
        size,
        durability,
        base_level: definition.base_level,
        requirements: requirements(definition),
        classes: classes(definition),
        equip: equip(definition.equip.as_deref())?,
        weapon: definition.weapon.map(|weapon| Weapon {
            damage: weapon.damage,
            attack_speed: weapon.attack_speed,
        }),
        defense: definition.defense,
        blocking: definition.blocking,
        max_level: definition.max_level,
        options: definition
            .options
            .iter()
            .map(|name| OptionKind::from_key(name).ok_or_else(|| format!("unknown option {name}")))
            .collect::<Result<_, _>>()?,
        resistance: definition.resistance,
        drops: definition.drops,
    })
}

fn requirements(definition: &Definition) -> Requirements {
    let found = definition.requirements;
    Requirements {
        level: found.level,
        strength: found.strength,
        agility: found.agility,
        vitality: found.vitality,
        energy: found.energy,
        command: found.command,
    }
}

fn classes(definition: &Definition) -> Vec<ClassRequirement> {
    definition
        .classes
        .iter()
        .map(|class| ClassRequirement {
            key: ClassKey(class.key.clone()),
            promoted: class.promoted,
        })
        .collect()
}

fn equip(name: Option<&str>) -> Result<Option<EquipKind>, String> {
    use EquipKind::{Arrow, Bow, OneHand, Raven, Ring, Shield, Wings};
    let Some(name) = name else {
        return Ok(None);
    };
    [OneHand, Bow, Arrow, Shield, Wings, Raven, Ring]
        .into_iter()
        .find(|kind| equip_name(*kind) == name)
        .map(Some)
        .ok_or_else(|| format!("unknown equipment type {name}"))
}
