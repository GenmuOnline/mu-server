use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use game::{MapNumber, MapRules, Terrain, VisibilityUpdate};
use serde::Deserialize;
use toml::Spanned;

use crate::Reader;
use crate::{ContentError, Source};

const SIDE: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapFile {
    step_milliseconds: Spanned<u64>,
    walk_receive_milliseconds: u64,
    max_step_milliseconds: u64,
    view_cells: u8,
    start_tolerance_cells: u8,
    longest_path_steps: u8,
    #[serde(default)]
    visibility_update: VisibilitySetting,
    #[serde(rename = "map")]
    maps: Vec<MapRecord>,
}

#[derive(Default, Deserialize)]
#[serde(try_from = "String")]
pub(crate) enum VisibilitySetting {
    #[default]
    Simultaneous,
    Sequential,
}

impl TryFrom<String> for VisibilitySetting {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "simultaneous" => Ok(Self::Simultaneous),
            "sequential" => Ok(Self::Sequential),
            _ => Err(format!(
                "unknown visibility_update {value:?}, expected simultaneous or sequential"
            )),
        }
    }
}

impl From<VisibilitySetting> for VisibilityUpdate {
    fn from(setting: VisibilitySetting) -> Self {
        match setting {
            VisibilitySetting::Simultaneous => Self::Simultaneous,
            VisibilitySetting::Sequential => Self::Sequential,
        }
    }
}

pub(crate) struct MapContent {
    pub maps: BTreeMap<MapNumber, MapRules>,
    pub map_keys: BTreeMap<String, MapNumber>,
    pub visibility_update: VisibilityUpdate,
    pub max_step_milliseconds: u64,
    pub walk_receive_interval: Duration,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapRecord {
    number: Spanned<u8>,
    terrain: Spanned<String>,
    key: Option<Spanned<String>>,
}

pub(crate) fn load(files: &mut Reader, content: &Path) -> Result<MapContent, ContentError> {
    let source = files.open(content.join("maps.toml"))?;
    let file: MapFile = source.parse()?;
    let step = step_time(&source, &file.step_milliseconds, file.max_step_milliseconds)?;
    let directory = content.join("maps");
    let mut maps = BTreeMap::new();
    let mut map_keys = BTreeMap::new();
    for map in file.maps {
        let number = MapNumber(*map.number.get_ref());
        if maps.contains_key(&number) {
            return Err(source.wrong(&map.number, format!("duplicate map {}", number.0)));
        }
        if let Some(key) = map.key {
            register_key(&source, &mut map_keys, &key, number)?;
        }
        let filename = map.terrain.get_ref();
        if !is_terrain_filename(filename) {
            return Err(source.wrong(&map.terrain, "terrain must be a .cells filename"));
        }
        maps.insert(
            number,
            MapRules {
                terrain: load_terrain(&files.open(directory.join(filename))?)?,
                view_cells: file.view_cells,
                step,
                start_tolerance_cells: file.start_tolerance_cells,
                longest_path_steps: file.longest_path_steps,
            },
        );
    }
    Ok(MapContent {
        maps,
        map_keys,
        visibility_update: file.visibility_update.into(),
        max_step_milliseconds: file.max_step_milliseconds,
        walk_receive_interval: Duration::from_millis(file.walk_receive_milliseconds),
    })
}

fn register_key(
    source: &Source,
    keys: &mut BTreeMap<String, MapNumber>,
    key: &Spanned<String>,
    number: MapNumber,
) -> Result<(), ContentError> {
    let name = key.get_ref();
    let mut bytes = name.bytes();
    if !bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        || !bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-'))
    {
        return Err(source.wrong(key, "expected a lowercase map key starting with a letter"));
    }
    if keys.insert(name.clone(), number).is_some() {
        return Err(source.wrong(key, format!("duplicate map key {name:?}")));
    }
    Ok(())
}

pub(crate) fn step_time(source: &Source, value: &Spanned<u64>, maximum: u64) -> Result<Duration, ContentError> {
    let milliseconds = *value.get_ref();
    if milliseconds > maximum {
        return Err(source.wrong(
            value,
            format!("step_milliseconds is {milliseconds}, above max_step_milliseconds of {maximum}"),
        ));
    }
    Ok(Duration::from_millis(milliseconds))
}

fn is_terrain_filename(name: &str) -> bool {
    !name.contains(['/', '\\']) && Path::new(name).extension().is_some_and(|ext| ext == "cells")
}

fn load_terrain(source: &Source) -> Result<Terrain, ContentError> {
    let mut cells = vec![0; SIDE * SIDE].into_boxed_slice();
    let mut rows = source.text.lines();
    for (y, cells) in cells.chunks_exact_mut(SIDE).enumerate() {
        let line = y + 1;
        let row = rows
            .next()
            .ok_or_else(|| ContentError::new(&source.path, line, format!("expected {SIDE} rows")))?;
        read_row(&source.path, line, row, cells)?;
    }
    if rows.next().is_some() {
        return Err(ContentError::new(
            &source.path,
            SIDE + 1,
            format!("expected {SIDE} rows"),
        ));
    }
    cells
        .try_into()
        .map(Terrain::new)
        .map_err(|_| source.error_at(0, format!("expected {} terrain cells", SIDE * SIDE)))
}

fn read_row(path: &Path, line: usize, row: &str, cells: &mut [u8]) -> Result<(), ContentError> {
    if row.len() != SIDE {
        return Err(ContentError::new(
            path,
            line,
            format!("expected {SIDE} hexadecimal digits"),
        ));
    }
    for (column, (cell, digit)) in cells.iter_mut().zip(row.bytes()).enumerate() {
        *cell = match digit {
            b'0'..=b'9' => digit - b'0',
            b'a'..=b'f' => digit - b'a' + 10,
            b'A'..=b'F' => digit - b'A' + 10,
            _ => {
                return Err(ContentError::new(
                    path,
                    line,
                    format!("invalid hexadecimal digit at column {}", column + 1),
                ));
            }
        };
    }
    Ok(())
}
