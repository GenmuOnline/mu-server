use std::fmt;
use std::marker::PhantomData;
use std::path::PathBuf;

use game::MonsterKind;
use game::skills::SkillEffect;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{ContentError, FileError, Generation, Source, escape_controls, spawns};

// NPCs and monsters share the client's actor indices.
const ACTOR_CAPACITY: usize = 4799;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Species {
    key: String,
    number: u16,
    attribute: u8,
    level: u16,
    life: u32,
    damage: [u32; 2],
    defense: u32,
    magic_defense: u32,
    accuracy: u32,
    evasion: u32,
    move_range: u8,
    attack_type: u16,
    attack_range: u8,
    view_range: u8,
    move_milliseconds: u64,
    attack_milliseconds: u64,
    respawn_seconds: u64,
    item_rate: u32,
    money_rate: u32,
    max_item_level: u8,
    skill: u16,
    resistances: [u8; 4],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Area {
    id: String,
    monster: String,
    map: u8,
    distance: u8,
    start: [u8; 2],
    end: [u8; 2],
    facing: u8,
    count: u16,
    life: Option<u32>,
    respawn_seconds: Option<u32>,
}

#[derive(Serialize)]
struct SpeciesDocument {
    monster: Vec<Species>,
}

#[derive(Serialize)]
struct AreaDocument {
    spawn: Vec<Area>,
}

// Derived structs also accept positional arrays, which a publication must not.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

struct ObjectVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
    type Value = Object<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(Object)
    }
}

impl Generation {
    /// Replaces monsters and spawns with a published population, or changes nothing if it is invalid.
    pub fn apply_population(&mut self, monsters: &str, rows: &str) -> Result<(), ContentError> {
        let species = source("database monsters", monsters, |monster| SpeciesDocument { monster })?;
        let areas = source("database spawns", rows, |spawn| AreaDocument { spawn })?;
        let (monsters, spawns) = spawns::parse(&species, &areas, &self.maps)?;
        let actors = spawns.iter().fold(self.npcs.len(), |total, spawn| {
            total.saturating_add(spawn.count.get().into())
        });
        if actors > ACTOR_CAPACITY {
            let reason = format!("{actors} NPCs and monsters exceed the capacity of {ACTOR_CAPACITY}");
            return Err(unlocated(areas.path, reason));
        }
        self.check_summonable(species.path, &monsters)?;
        self.monsters = monsters;
        self.spawns = spawns;
        Ok(())
    }
}

impl Generation {
    /// Refuses monsters that lack a species some skill summons: an elf would pay for nothing.
    pub(crate) fn check_summonable(&self, path: PathBuf, monsters: &[MonsterKind]) -> Result<(), ContentError> {
        // A world with no monster at all is judged by whoever requires some.
        if monsters.is_empty() {
            return Ok(());
        }
        let missing = self.skills().kinds().find_map(|skill| match skill.effect {
            SkillEffect::Summon { species } if monsters.iter().all(|kind| kind.number != species) => {
                Some((&skill.key.0, species))
            }
            SkillEffect::Summon { .. }
            | SkillEffect::Targeted
            | SkillEffect::TargetedThenListed { .. }
            | SkillEffect::Around { .. }
            | SkillEffect::Listed { .. }
            | SkillEffect::Teleport { .. }
            | SkillEffect::Support(_) => None,
        });
        let Some((key, species)) = missing else {
            return Ok(());
        };
        let reason = format!("skill {key:?} summons species {species}, which no monster defines");
        Err(unlocated(path, reason))
    }
}

// The catalog validation reads TOML, so a publication goes through it as a virtual file.
fn source<T: DeserializeOwned, D: Serialize>(
    name: &str,
    json: &str,
    document: impl FnOnce(Vec<T>) -> D,
) -> Result<Source, ContentError> {
    let path = PathBuf::from(name);
    let objects: Vec<Object<T>> =
        serde_json::from_str(json).map_err(|error| unlocated(path.clone(), escape_controls(&error.to_string())))?;
    let records = objects.into_iter().map(|Object(record)| record).collect();
    let text = toml::to_string(&document(records))
        .map_err(|error| unlocated(path.clone(), escape_controls(&error.to_string())))?;
    Ok(Source { path, text })
}

fn unlocated(path: PathBuf, reason: String) -> ContentError {
    ContentError(FileError::Unlocated { path, reason })
}
