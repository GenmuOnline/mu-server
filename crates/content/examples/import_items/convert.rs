//! Chooses the rows worth carrying and lays them over the published definitions.

use std::collections::{BTreeMap, BTreeSet};

use super::defaults;
use super::definition::{
    Class, Client, Definition, Durability, Published, Requirements, Weapon, equip_name, option_name,
};
use super::source::Row;
use crate::importing::LineError;

const RING_WITH_SERVER_LEVEL: (u8, u8) = (13, 20);
const CONSUMABLES: u8 = 14;
const CLASS_KEYS: [&str; 3] = ["dark_wizard", "dark_knight", "fairy_elf"];
const GLADIATOR: (u8, &str) = (1, "magic_gladiator");
const LORD: (u8, &str) = (2, "dark_lord");

// The server drops these through their own lists, whatever their Drop column says.
fn listed_by_the_server(group: u8, number: u8) -> bool {
    matches!(
        (group, number),
        (12, 15) | (13, 0..=2 | 4..=7 | 14) | (14, 9 | 10 | 13 | 14 | 16..=18 | 22)
    )
}

pub(crate) struct Report {
    pub(crate) definitions: Vec<Definition>,
    pub(crate) differences: Vec<String>,
    pub(crate) kept: Vec<String>,
    pub(crate) skipped: usize,
}

pub(crate) fn merge(
    rows: &BTreeMap<(u8, u8), Row>,
    published: &Published,
    keys: &BTreeMap<(u8, u8), &str>,
) -> Result<Report, LineError> {
    let mut report = Report {
        definitions: Vec::new(),
        differences: Vec::new(),
        kept: Vec::new(),
        skipped: rows.values().filter(|row| row.drops && !row.drawn()).count(),
    };
    for definition in &published.items {
        report.add_published(definition, rows)?;
    }
    let taken: BTreeSet<_> = published.items.iter().map(|item| pair(item.client)).collect();
    for (&(group, number), row) in rows {
        let wanted = row.drawn() || listed_by_the_server(group, number);
        if wanted && !taken.contains(&(group, number)) {
            let key = keys
                .get(&(group, number))
                .ok_or_else(|| LineError::new(row.line, format!("no key for group {group} number {number}")))?;
            report
                .definitions
                .push(new_definition(row, key, &published.durability)?);
        }
    }
    report.check_keys()?;
    report
        .definitions
        .sort_by_key(|item| (item.client.group, item.client.number, item.client.level));
    Ok(report)
}

fn pair(client: Client) -> (u8, u8) {
    (client.group, client.number)
}

impl Report {
    fn add_published(&mut self, published: &Definition, rows: &BTreeMap<(u8, u8), Row>) -> Result<(), LineError> {
        let (group, number) = pair(published.client);
        let row = rows.get(&(group, number)).ok_or_else(|| {
            let message = format!("published item {} is not in the source", published.key);
            LineError::new(1, message)
        })?;
        let mut next = published.clone();
        // A fixed level above zero is a variant of ours: the row describes the plain one.
        if published.client.level.unwrap_or(0) == 0 {
            take_source_numbers(&mut next, row)?;
            self.keep_ours(published, &mut next, row);
            self.differences.extend(differences(published, &next));
        }
        self.definitions.push(next);
        Ok(())
    }

    fn keep_ours(&mut self, published: &Definition, next: &mut Definition, row: &Row) {
        if published.size != row.size {
            self.kept
                .push(format!("{} size: the source says {:?}", published.key, row.size));
        }
        // Stacks count their pieces in durability, which the source does not describe.
        if row.group == CONSUMABLES {
            next.durability = published.durability;
        }
        // MyDLL, not the table, demands the level these rings show.
        if (row.group, row.number) == RING_WITH_SERVER_LEVEL && next.requirements != published.requirements {
            self.kept.push(format!(
                "{} requirements: the source level is {}",
                published.key, next.requirements.level
            ));
            next.requirements = published.requirements;
        }
    }

    fn check_keys(&self) -> Result<(), LineError> {
        let mut seen = BTreeSet::new();
        match self.definitions.iter().find(|item| !seen.insert(&item.key)) {
            Some(item) => Err(LineError::new(1, format!("key {} appears twice", item.key))),
            None => Ok(()),
        }
    }
}

fn take_source_numbers(definition: &mut Definition, row: &Row) -> Result<(), LineError> {
    definition.base_level = row.level;
    definition.durability = row.durability;
    definition.requirements = Requirements {
        level: row.required_level,
        strength: row.strength,
        agility: row.agility,
        energy: row.energy,
        ..Requirements::default()
    };
    definition.classes = classes(row)?;
    definition.weapon = (row.group <= 5 && row.damage[1] > 0).then_some(Weapon {
        damage: row.damage,
        attack_speed: row.attack_speed,
    });
    definition.defense = (row.defense > 0).then_some(row.defense);
    definition.blocking = row.blocking;
    definition.resistance = row.resistance;
    definition.drops = row.drops;
    Ok(())
}

fn new_definition(row: &Row, key: &str, rules: &Durability) -> Result<Definition, LineError> {
    let mut definition = Definition {
        key: key.to_owned(),
        client: Client {
            group: row.group,
            number: row.number,
            level: None,
        },
        size: row.size,
        durability: 0,
        base_level: 0,
        requirements: Requirements::default(),
        equip: defaults::equip(row).map(|kind| equip_name(kind).to_owned()),
        classes: Vec::new(),
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: defaults::max_level(row),
        options: defaults::options(row)
            .into_iter()
            .map(|kind| option_name(kind).to_owned())
            .collect(),
        resistance: [0; 4],
        drops: false,
    };
    take_source_numbers(&mut definition, row)?;
    definition.max_level = defaults::fitting_level(&definition, rules);
    Ok(definition)
}

fn classes(row: &Row) -> Result<Vec<Class>, LineError> {
    let [wizard, knight, elf, pair] = row.classes;
    let mut found = Vec::new();
    for (key, mark) in CLASS_KEYS.into_iter().zip([wizard, knight, elf]) {
        // One lets the class wear it, two asks for its advancement.
        match mark {
            0 => {}
            1 | 2 => found.push(Class {
                key: key.to_owned(),
                promoted: mark == 2,
            }),
            _ => return Err(LineError::new(row.line, format!("unknown class mark {mark}"))),
        }
    }
    if pair > (GLADIATOR.0 | LORD.0) {
        return Err(LineError::new(row.line, format!("unknown class mark {pair}")));
    }
    for (bit, key) in [GLADIATOR, LORD] {
        if pair & bit != 0 {
            found.push(Class {
                key: key.to_owned(),
                promoted: false,
            });
        }
    }
    Ok(found)
}

fn differences(published: &Definition, next: &Definition) -> Vec<String> {
    let (old, new) = (published.requirements, next.requirements);
    let numbers = [
        (
            "base_level",
            published.base_level.to_string(),
            next.base_level.to_string(),
        ),
        (
            "durability",
            published.durability.to_string(),
            next.durability.to_string(),
        ),
        ("requirements.level", old.level.to_string(), new.level.to_string()),
        (
            "requirements.strength",
            old.strength.to_string(),
            new.strength.to_string(),
        ),
        ("requirements.agility", old.agility.to_string(), new.agility.to_string()),
        ("requirements.energy", old.energy.to_string(), new.energy.to_string()),
        ("weapon", weapon(published), weapon(next)),
        ("defense", or_none(published.defense), or_none(next.defense)),
        ("blocking", published.blocking.to_string(), next.blocking.to_string()),
        ("classes", class_list(published), class_list(next)),
        (
            "resistance",
            format!("{:?}", published.resistance),
            format!("{:?}", next.resistance),
        ),
    ];
    numbers
        .into_iter()
        .filter(|(_, ours, theirs)| ours != theirs)
        .map(|(field, ours, theirs)| format!("{} {field}: published {ours}, source {theirs}", published.key))
        .collect()
}

fn weapon(definition: &Definition) -> String {
    definition.weapon.map_or_else(
        || "none".to_owned(),
        |Weapon { damage, attack_speed }| format!("{damage:?} at speed {attack_speed}"),
    )
}

fn or_none(value: Option<u16>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}

fn class_list(definition: &Definition) -> String {
    let mut names: Vec<_> = definition
        .classes
        .iter()
        .map(|class| {
            let promoted = if class.promoted { "+" } else { "" };
            format!("{}{promoted}", class.key)
        })
        .collect();
    names.sort();
    names.join("/")
}
