use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use game::items::ItemInstance;
use game::{Cell, ClassKey, MapNumber, MapRules};
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

pub(crate) mod items;
use items::{StarterItems, StarterKit, StarterRecords};

/// Starting character data, resource growth and creation requirements for a class.
#[derive(Debug, Clone)]
pub struct ClassData {
    /// Class identifier.
    pub key: ClassKey,
    /// Starting strength.
    pub strength: u16,
    /// Starting agility.
    pub agility: u16,
    /// Starting vitality.
    pub vitality: u16,
    /// Starting energy.
    pub energy: u16,
    /// Starting command.
    pub command: u16,
    /// Starting health.
    pub health: f32,
    /// Starting mana.
    pub mana: f32,
    /// Maximum health gained per level.
    pub health_per_level: f32,
    /// Maximum mana gained per level.
    pub mana_per_level: f32,
    /// Maximum health gained per extra point of vitality.
    pub health_per_vitality: f32,
    /// Maximum mana gained per extra point of energy.
    pub mana_per_energy: f32,
    /// BP percentages for strength, agility, vitality, energy and command, in that order.
    pub bp_weights: [u32; 5],
    /// The initial map.
    pub start_map: MapNumber,
    /// The initial cell on that map.
    pub start_cell: Cell,
    /// Minimum level of an existing character required to create this class.
    pub needs_a_character_of_level: Option<u16>,
    /// Starting items keyed by absolute character slot, including the backpack.
    pub starter_items: BTreeMap<u8, ItemInstance>,
    starter_kit: Option<StarterKit>,
    starter_override: Option<StarterKit>,
}

impl ClassData {
    pub(crate) fn build_starter_items(
        &self,
        items: &StarterItems<'_>,
    ) -> Result<BTreeMap<u8, ItemInstance>, ContentError> {
        let base = self
            .starter_kit
            .as_ref()
            .map(|kit| items.load(self, kit))
            .transpose()?
            .unwrap_or_default();
        match &self.starter_override {
            Some(kit) => items.load(self, kit),
            None => Ok(base),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClassFile {
    #[serde(rename = "class")]
    classes: Vec<ClassRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClassRecord {
    key: Spanned<String>,
    strength: u16,
    agility: u16,
    vitality: u16,
    energy: u16,
    command: u16,
    health: Spanned<f32>,
    mana: Spanned<f32>,
    health_per_level: Spanned<f32>,
    mana_per_level: Spanned<f32>,
    health_per_vitality: Spanned<f32>,
    mana_per_energy: Spanned<f32>,
    bp_weights: [u32; 5],
    start_map: Spanned<u8>,
    start_cell: Spanned<CellRecord>,
    needs_a_character_of_level: Option<u16>,
    starter_items: Option<StarterRecords>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct CellRecord {
    x: u8,
    y: u8,
}

impl From<CellRecord> for Cell {
    fn from(cell: CellRecord) -> Self {
        Self { x: cell.x, y: cell.y }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassOverride {
    key: Spanned<String>,
    health: Option<Spanned<f32>>,
    mana: Option<Spanned<f32>>,
    needs_a_character_of_level: Option<u16>,
    start_map: Option<Spanned<u8>>,
    start_cell: Option<Spanned<CellRecord>>,
    starter_items: Option<StarterRecords>,
}

pub(crate) struct ClassContent {
    source: Arc<Source>,
    file: ClassFile,
}

impl ClassContent {
    pub(crate) fn load(content: &Path) -> Result<Self, ContentError> {
        let source = Arc::new(Source::open(content.join("classes.toml"))?);
        let file = source.parse()?;
        Ok(Self { source, file })
    }

    pub(crate) fn data(&self, maps: &BTreeMap<MapNumber, MapRules>) -> Result<Vec<ClassData>, ContentError> {
        let mut seen = BTreeSet::new();
        self.file
            .classes
            .iter()
            .map(|class| {
                let key = check_key(&self.source, &class.key, &mut seen)?;
                class.to_data(&self.source, maps, key)
            })
            .collect()
    }
}

impl ClassRecord {
    fn to_data(
        &self,
        source: &Arc<Source>,
        maps: &BTreeMap<MapNumber, MapRules>,
        key: ClassKey,
    ) -> Result<ClassData, ContentError> {
        let health = health_value(source, &self.health)?;
        let mana = nonnegative(source, "mana", &self.mana)?;
        let (start_map, start_cell) = spawn(source, maps, &self.start_map, &self.start_cell)?;

        Ok(ClassData {
            key,
            strength: self.strength,
            agility: self.agility,
            vitality: self.vitality,
            energy: self.energy,
            command: self.command,
            health,
            mana,
            health_per_level: nonnegative(source, "health_per_level", &self.health_per_level)?,
            mana_per_level: nonnegative(source, "mana_per_level", &self.mana_per_level)?,
            health_per_vitality: nonnegative(source, "health_per_vitality", &self.health_per_vitality)?,
            mana_per_energy: nonnegative(source, "mana_per_energy", &self.mana_per_energy)?,
            bp_weights: self.bp_weights,
            start_map,
            start_cell,
            needs_a_character_of_level: self.needs_a_character_of_level.filter(|&level| level != 0),
            starter_items: BTreeMap::new(),
            starter_kit: self
                .starter_items
                .as_ref()
                .map(|records| StarterKit::new(source, records)),
            starter_override: None,
        })
    }
}

pub(crate) fn apply_overrides(
    source: &Arc<Source>,
    classes: &mut [ClassData],
    maps: &BTreeMap<MapNumber, MapRules>,
    items: StarterItems<'_>,
    overrides: Vec<ClassOverride>,
) -> Result<(), ContentError> {
    let mut seen = BTreeSet::new();
    for record in &overrides {
        let key = check_key(source, &record.key, &mut seen)?;
        let class = classes
            .iter_mut()
            .find(|class| class.key == key)
            .ok_or_else(|| source.wrong(&record.key, format!("class {} is absent from this generation", key.0)))?;
        record.apply(source, maps, class)?;
        if let Some(records) = &record.starter_items {
            let kit = StarterKit::new(source, records);
            class.starter_items = items.load(class, &kit)?;
            class.starter_override = Some(kit);
        }
    }
    Ok(())
}

impl ClassOverride {
    fn apply(
        &self,
        source: &Source,
        maps: &BTreeMap<MapNumber, MapRules>,
        class: &mut ClassData,
    ) -> Result<(), ContentError> {
        match (&self.start_map, &self.start_cell) {
            (Some(map), Some(cell)) => {
                (class.start_map, class.start_cell) = spawn(source, maps, map, cell)?;
            }
            (Some(map), None) => return Err(source.wrong(map, "start_map requires start_cell")),
            (None, Some(cell)) => return Err(source.wrong(cell, "start_cell requires start_map")),
            (None, None) => {}
        }
        if let Some(level) = self.needs_a_character_of_level {
            class.needs_a_character_of_level = (level != 0).then_some(level);
        }
        if let Some(health) = &self.health {
            class.health = health_value(source, health)?;
        }
        if let Some(mana) = &self.mana {
            class.mana = nonnegative(source, "mana", mana)?;
        }
        Ok(())
    }
}

fn health_value(source: &Source, health: &Spanned<f32>) -> Result<f32, ContentError> {
    let value = *health.get_ref();
    if value.is_finite() && value > 0.0 {
        return Ok(value);
    }
    Err(source.wrong(health, "health must be finite and positive"))
}

fn nonnegative(source: &Source, field: &str, number: &Spanned<f32>) -> Result<f32, ContentError> {
    let value = *number.get_ref();
    if value.is_finite() && value >= 0.0 {
        return Ok(value);
    }
    Err(source.wrong(number, format!("{field} must be finite and nonnegative")))
}

fn check_key<'a>(
    source: &Source,
    key: &'a Spanned<String>,
    seen: &mut BTreeSet<&'a str>,
) -> Result<ClassKey, ContentError> {
    let name = key.get_ref().as_str();
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(source.wrong(key, format!("invalid class key {name:?}")));
    }
    if !seen.insert(name) {
        return Err(source.wrong(key, format!("duplicate class {name}")));
    }
    Ok(ClassKey(name.to_owned()))
}

fn spawn(
    source: &Source,
    maps: &BTreeMap<MapNumber, MapRules>,
    start_map: &Spanned<u8>,
    start_cell: &Spanned<CellRecord>,
) -> Result<(MapNumber, Cell), ContentError> {
    let map = MapNumber(*start_map.get_ref());
    let cell = Cell::from(*start_cell.get_ref());
    let rules = maps
        .get(&map)
        .ok_or_else(|| source.wrong(start_map, format!("unknown start_map {}", map.0)))?;
    if !rules.terrain.can_walk(cell) {
        return Err(source.wrong(
            start_cell,
            format!("blocked start_cell ({}, {}) on map {}", cell.x, cell.y, map.0),
        ));
    }
    Ok((map, cell))
}
