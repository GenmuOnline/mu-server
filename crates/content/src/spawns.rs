use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::time::Duration;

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
    id: Option<Spanned<String>>,
    life: Option<Spanned<u32>>,
    respawn_seconds: Option<Spanned<u32>>,
}

/// Monsters and spawns are only meaningful together; a generation may have neither.
pub(crate) fn load(
    content: &Path,
    maps: &BTreeMap<MapNumber, MapRules>,
) -> Result<(Vec<MonsterKind>, Vec<Spawn>), ContentError> {
    let species = optional_catalog(content.join("monsters.toml"))?;
    let rows = optional_catalog(content.join("spawns.toml"))?;
    let (catalog, source) = match (species, rows) {
        (None, None) => return Ok((Vec::new(), Vec::new())),
        (Some(catalog), Some(source)) => (catalog, source),
        (None, Some(source)) => return Err(source.error_at(0, "missing monsters.toml")),
        (Some(catalog), None) => return Err(catalog.error_at(0, "missing spawns.toml")),
    };
    parse(&catalog, &source, maps)
}

pub(crate) fn parse(
    catalog: &Source,
    source: &Source,
    maps: &BTreeMap<MapNumber, MapRules>,
) -> Result<(Vec<MonsterKind>, Vec<Spawn>), ContentError> {
    let kinds = monsters::load(catalog)?;
    let file: File = source.parse()?;
    let keys: BTreeSet<&str> = kinds.iter().map(|kind| kind.key.as_str()).collect();
    let mut ids = BTreeSet::new();
    let spawns = file
        .spawns
        .into_iter()
        .map(|record| {
            record.claim_id(source, &mut ids)?;
            record.into_spawn(source, &keys, maps)
        })
        .collect::<Result<_, _>>()?;
    Ok((kinds, spawns))
}

fn optional_catalog(path: std::path::PathBuf) -> Result<Option<Source>, ContentError> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Source::open(path).map(Some),
    }
}

impl Record {
    fn claim_id(&self, source: &Source, taken: &mut BTreeSet<String>) -> Result<(), ContentError> {
        let Some(id) = &self.id else {
            return Ok(());
        };
        let text = id.get_ref();
        let reason = |problem: &str| format!("spawn of {:?}: {problem} id {text:?}", self.monster.get_ref());
        if !is_id(text) {
            return Err(source.wrong(id, reason("invalid")));
        }
        if !taken.insert(text.clone()) {
            return Err(source.wrong(id, reason("duplicate")));
        }
        Ok(())
    }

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
        let positive = |value: &Option<Spanned<u32>>, field: &str| {
            let checked = value.as_ref().map(|value| {
                NonZeroU32::new(*value.get_ref())
                    .ok_or_else(|| source.wrong(value, reason(&format!("{field} must be positive"))))
            });
            checked.transpose()
        };
        let life = positive(&self.life, "life")?;
        let respawn = positive(&self.respawn_seconds, "respawn_seconds")?
            .map(|seconds| Duration::from_secs(seconds.get().into()));
        let spawn = Spawn {
            id: self.id.map(Spanned::into_inner),
            monster: monster.clone(),
            map,
            start: Cell { x: start_x, y: start_y },
            end: Cell { x: end_x, y: end_y },
            distance: self.distance,
            facing: SpawnFacing::from(self.facing),
            count,
            life,
            respawn,
        };
        if !spawn.birth_cells().any(|cell| rules.terrain.can_spawn(cell)) {
            return Err(source.wrong(&self.start, reason("the area has no cell to be born on")));
        }
        Ok(spawn)
    }
}

fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}
