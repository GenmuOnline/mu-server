use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::path::Path;

use game::{Cell, MapNumber, MapRules, MonsterKind, Spawn, SpawnFacing};
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source, monsters};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "spawn")]
    spawns: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    monster: Spanned<String>,
    map: Spanned<u8>,
    distance: u8,
    start: Spanned<[u8; 2]>,
    end: [u8; 2],
    facing: u8,
    count: Spanned<u16>,
}

/// Monsters and spawns are only meaningful together; a generation may have neither.
pub(crate) fn load(
    content: &Path,
    maps: &BTreeMap<MapNumber, MapRules>,
) -> Result<(Vec<MonsterKind>, Vec<Spawn>), ContentError> {
    let path = content.join("spawns.toml");
    let absent = |path: &Path| matches!(path.try_exists(), Ok(false));
    if absent(&path) && absent(&content.join("monsters.toml")) {
        return Ok((Vec::new(), Vec::new()));
    }
    let kinds = monsters::load(content)?;
    let source = Source::open(path)?;
    let file: File = source.parse()?;
    let keys: BTreeSet<&str> = kinds.iter().map(|kind| kind.key.as_str()).collect();
    let spawns = file
        .spawns
        .into_iter()
        .map(|record| record.into_spawn(&source, &keys, maps))
        .collect::<Result<_, _>>()?;
    Ok((kinds, spawns))
}

impl Record {
    fn into_spawn(
        self,
        source: &Source,
        monsters: &BTreeSet<&str>,
        maps: &BTreeMap<MapNumber, MapRules>,
    ) -> Result<Spawn, ContentError> {
        let monster = self.monster.get_ref();
        let reason = |text: &str| format!("spawn of {monster:?}: {text}");
        if !monsters.contains(monster.as_str()) {
            return Err(source.wrong(&self.monster, reason("unknown monster")));
        }
        let map = MapNumber(*self.map.get_ref());
        let rules = maps
            .get(&map)
            .ok_or_else(|| source.wrong(&self.map, reason(&format!("unknown map {}", map.0))))?;
        let count = NonZeroU16::new(*self.count.get_ref())
            .ok_or_else(|| source.wrong(&self.count, reason("count must be positive")))?;
        let [start_x, start_y] = *self.start.get_ref();
        let [end_x, end_y] = self.end;
        let spawn = Spawn {
            monster: monster.clone(),
            map,
            start: Cell { x: start_x, y: start_y },
            end: Cell { x: end_x, y: end_y },
            distance: self.distance,
            facing: SpawnFacing::from(self.facing),
            count,
        };
        if !spawn.birth_cells().any(|cell| rules.terrain.can_spawn(cell)) {
            return Err(source.wrong(&self.start, reason("the area has no cell to be born on")));
        }
        Ok(spawn)
    }
}
