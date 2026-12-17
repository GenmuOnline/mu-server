use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use game::{MapNumber, MapRules, Terrain, VisibilityUpdate};
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

const SIDE: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapFile {
    step_milliseconds: u64,
    view_cells: u8,
    start_tolerance_cells: u8,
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
    pub visibility_update: VisibilityUpdate,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapRecord {
    number: Spanned<u8>,
    terrain: Spanned<String>,
}

pub(crate) fn load(content: &Path) -> Result<MapContent, ContentError> {
    let source = Source::open(content.join("maps.toml"))?;
    let file: MapFile = source.parse()?;
    let directory = content.join("maps");
    let mut maps = BTreeMap::new();
    for map in file.maps {
        let number = MapNumber(*map.number.get_ref());
        if maps.contains_key(&number) {
            return Err(source.wrong(&map.number, format!("duplicate map {}", number.0)));
        }
        let filename = map.terrain.get_ref();
        if !is_terrain_filename(filename) {
            return Err(source.wrong(&map.terrain, "terrain must be a .cells filename"));
        }
        maps.insert(
            number,
            MapRules {
                terrain: load_terrain(&Source::open(directory.join(filename))?)?,
                view_cells: file.view_cells,
                step: Duration::from_millis(file.step_milliseconds),
                start_tolerance_cells: file.start_tolerance_cells,
            },
        );
    }
    Ok(MapContent {
        maps,
        visibility_update: file.visibility_update.into(),
    })
}

fn is_terrain_filename(name: &str) -> bool {
    !name.contains(['/', '\\']) && Path::new(name).extension().is_some_and(|ext| ext == "cells")
}

fn load_terrain(source: &Source) -> Result<Terrain, ContentError> {
    let mut cells: Box<[u8; SIDE * SIDE]> = Box::new([0; SIDE * SIDE]);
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
    Ok(Terrain::new(cells))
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
