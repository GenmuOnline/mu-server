use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use game::{Cell, Direction, MapNumber, MapRules, Npc, NpcKind};
use serde::Deserialize;
use toml::Spanned;

use crate::Reader;
use crate::{ContentError, FileError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "npc")]
    npcs: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    key: Spanned<String>,
    kind: Spanned<String>,
    shop: Option<Spanned<String>>,
    map: Spanned<u8>,
    cell: Spanned<Coordinates>,
    facing: Spanned<u8>,
    class: Spanned<u16>,
    interaction_range: Option<Spanned<u8>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Coordinates {
    x: u8,
    y: u8,
}

pub(crate) fn load(
    files: &mut Reader,
    content: &Path,
    maps: &BTreeMap<MapNumber, MapRules>,
) -> Result<Vec<Npc>, ContentError> {
    let source = match files.open(content.join("npcs.toml")) {
        Ok(source) => source,
        Err(ContentError(FileError::Read { source, .. })) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };
    let file: File = source.parse()?;
    if file.npcs.len() > 4799 {
        return Err(source.error_at(0, "at most 4799 NPCs are supported"));
    }
    let mut keys = BTreeSet::new();
    file.npcs
        .into_iter()
        .map(|record| {
            let key = record.key.get_ref();
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
            {
                return Err(source.wrong(&record.key, "invalid NPC key"));
            }
            if !keys.insert(key.clone()) {
                return Err(source.wrong(&record.key, format!("duplicate NPC key {key:?}")));
            }
            let map = MapNumber(*record.map.get_ref());
            let rules = maps.get(&map).ok_or_else(|| source.wrong(&record.map, "unknown map"))?;
            let cell = Cell {
                x: record.cell.get_ref().x,
                y: record.cell.get_ref().y,
            };
            if !rules.terrain.can_walk(cell) {
                return Err(source.wrong(&record.cell, "NPC cell must be walkable"));
            }
            let kind = kind(&source, &record)?;
            let facing = facing(&source, &record.facing)?;
            let interaction_range = match &record.interaction_range {
                Some(value) if *value.get_ref() == 0 => {
                    return Err(source.wrong(value, "interaction_range must be positive"));
                }
                Some(value) => *value.get_ref(),
                None => 5,
            };
            Ok(Npc {
                key: record.key.into_inner(),
                kind,
                map,
                cell,
                facing,
                class: record.class.into_inner(),
                interaction_range,
            })
        })
        .collect()
}

fn kind(source: &Source, record: &Record) -> Result<NpcKind, ContentError> {
    match record.kind.get_ref().as_str() {
        "shop" => {
            if ![251, 255, 254, 250, 248, 239, 253, 244, 245, 246, 243, 242].contains(record.class.get_ref()) {
                return Err(source.wrong(&record.class, "unsupported shop class"));
            }
            let shop = record
                .shop
                .as_ref()
                .ok_or_else(|| source.wrong(&record.kind, "shop requires a shop key"))?;
            if shop.get_ref().trim().is_empty() {
                return Err(source.wrong(shop, "shop key must not be empty"));
            }
            Ok(NpcKind::Shop(shop.get_ref().clone()))
        }
        "vault" => {
            if *record.class.get_ref() != 240 {
                return Err(source.wrong(&record.class, "unsupported vault class"));
            }
            if let Some(shop) = &record.shop {
                return Err(source.wrong(shop, "vault cannot have a shop key"));
            }
            Ok(NpcKind::Vault)
        }
        _ => Err(source.wrong(&record.kind, "unsupported NPC kind")),
    }
}

fn facing(source: &Source, value: &Spanned<u8>) -> Result<Direction, ContentError> {
    match value.get_ref() {
        0 => Ok(Direction::NorthWest),
        1 => Ok(Direction::North),
        2 => Ok(Direction::NorthEast),
        3 => Ok(Direction::East),
        4 => Ok(Direction::SouthEast),
        5 => Ok(Direction::South),
        6 => Ok(Direction::SouthWest),
        7 => Ok(Direction::West),
        _ => Err(source.wrong(value, "facing must be in 0..=7")),
    }
}
