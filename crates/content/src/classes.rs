use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use game::items::{ItemCatalog, ItemInstance};
use game::skills::{SkillCatalog, SkillKey};
use game::{Cell, ClassCombat, ClassKey, CombatRules, MapNumber, MapRules};
use serde::Deserialize;
use toml::Spanned;

use crate::Reader;
use crate::vip::valid_key;
use crate::{ContentError, Source};

mod combat;
pub(crate) mod grants;
mod items;
use combat::CombatRecord;
use grants::{StarterAddition, StarterRecords};
use items::KitPlacement;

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
    /// Combat coefficients; a generation without them cannot calculate combat attributes.
    pub combat: Option<CombatRules>,
    /// The initial map.
    pub start_map: MapNumber,
    /// The initial cell on that map.
    pub start_cell: Cell,
    /// Minimum level of an existing character required to create this class.
    pub needs_a_character_of_level: Option<u16>,
    /// Keys of the skills a new character knows.
    pub starting_skills: Vec<SkillKey>,
    /// Name of the class this one is promoted to, as skills refer to it.
    pub(crate) evolution: Option<String>,
    /// Starting items keyed by absolute character slot, including the backpack.
    pub starter_items: BTreeMap<u8, ItemInstance>,
    starter_origins: BTreeMap<u8, (PathBuf, usize)>,
    starter_kit: Vec<StarterAddition>,
    starter_override: Option<Vec<StarterAddition>>,
    starter_grants: Vec<StarterAddition>,
    pub(crate) starter_additions: Vec<StarterAddition>,
}

impl ClassData {
    /// Data for [`game::CombatAttributes::of`], with the growth values currently in force.
    pub fn class_combat(&self) -> Option<ClassCombat> {
        Some(ClassCombat {
            rules: self.combat.clone()?,
            initial_vitality: self.vitality,
            initial_energy: self.energy,
            health: self.health,
            mana: self.mana,
            health_per_level: self.health_per_level,
            mana_per_level: self.mana_per_level,
            health_per_vitality: self.health_per_vitality,
            mana_per_energy: self.mana_per_energy,
            bp_weights: self.bp_weights,
        })
    }

    /// Source file and one-based line of the item starting at this slot.
    pub fn starter_origin(&self, slot: u8) -> Option<(&Path, usize)> {
        self.starter_origins
            .get(&slot)
            .map(|(file, line)| (file.as_path(), *line))
    }

    pub(crate) fn rebuild_starter_items(&mut self, catalog: &ItemCatalog) -> Result<(), ContentError> {
        if self.starter_override.is_some() {
            KitPlacement::build(self, catalog, self.starter_kit.iter())?;
        }
        let base = self.starter_override.as_ref().unwrap_or(&self.starter_kit);
        let entries = base.iter().chain(&self.starter_grants).chain(&self.starter_additions);
        let kit = KitPlacement::build(self, catalog, entries)?;
        self.starter_items = kit.items;
        self.starter_origins = kit.origins;
        Ok(())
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
    combat: Option<Spanned<CombatRecord>>,
    start_map: Spanned<u8>,
    start_cell: Spanned<CellRecord>,
    needs_a_character_of_level: Option<u16>,
    starter_items: Option<StarterRecords>,
    #[serde(default)]
    starting_skills: Vec<Spanned<String>>,
    evolution: Option<Spanned<String>>,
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
    source: Source,
    file: ClassFile,
}

impl ClassContent {
    pub(crate) fn load(files: &mut Reader, content: &Path) -> Result<Self, ContentError> {
        let source = files.open(content.join("classes.toml"))?;
        let file = source.parse()?;
        Ok(Self { source, file })
    }

    /// Resolves each class's starting skills once the skill catalog exists.
    pub(crate) fn assign_starting_skills(
        &self,
        classes: &mut [ClassData],
        (skills, places): (&SkillCatalog, u8),
    ) -> Result<(), ContentError> {
        for (record, class) in self.file.classes.iter().zip(classes) {
            class.starting_skills = record.starting_skills(&self.source, &class.key, skills)?;
            if class.starting_skills.len() > usize::from(places) {
                return Err(self.source.wrong(&record.key, "more starting_skills than skill places"));
            }
        }
        Ok(())
    }

    pub(crate) fn data(&self, maps: &BTreeMap<MapNumber, MapRules>) -> Result<Vec<ClassData>, ContentError> {
        self.check_evolutions()?;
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

    // A skill names a class or an evolution, so each name can mean only one.
    fn check_evolutions(&self) -> Result<(), ContentError> {
        let classes = self.file.classes.iter();
        let mut taken: BTreeSet<&str> = classes.map(|class| class.key.get_ref().as_str()).collect();
        for name in self.file.classes.iter().filter_map(|class| class.evolution.as_ref()) {
            if !valid_key(name.get_ref()) || !taken.insert(name.get_ref()) {
                let reason = format!(
                    "evolution {:?} must be a new name matching [a-z][a-z0-9_]*",
                    name.get_ref()
                );
                return Err(self.source.wrong(name, reason));
            }
        }
        Ok(())
    }
}

impl ClassRecord {
    fn starting_skills(
        &self,
        source: &Source,
        class: &ClassKey,
        skills: &SkillCatalog,
    ) -> Result<Vec<SkillKey>, ContentError> {
        let mut keys = Vec::with_capacity(self.starting_skills.len());
        for name in &self.starting_skills {
            let key = name.get_ref();
            let skill = skills
                .get(key)
                .ok_or_else(|| source.wrong(name, format!("unknown skill {key:?}")))?;
            if !skill.allows(class) {
                return Err(source.wrong(name, format!("class {} cannot start with {key:?}", class.0)));
            }
            if keys.contains(&skill.key) {
                return Err(source.wrong(name, format!("starting skill {key:?} is repeated")));
            }
            keys.push(skill.key.clone());
        }
        Ok(keys)
    }

    fn to_data(
        &self,
        source: &Source,
        maps: &BTreeMap<MapNumber, MapRules>,
        key: ClassKey,
    ) -> Result<ClassData, ContentError> {
        let health = health_value(source, &self.health)?;
        let mana = nonnegative(source, "mana", &self.mana)?;
        let (start_map, start_cell) = spawn(source, maps, &self.start_map, &self.start_cell)?;

        let starter_kit = grants::from_records(source, &key, self.starter_items.as_deref().unwrap_or_default())?;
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
            combat: self
                .combat
                .as_ref()
                .map(|table| CombatRecord::rules(source, table))
                .transpose()?,
            start_map,
            start_cell,
            needs_a_character_of_level: self.needs_a_character_of_level.filter(|&level| level != 0),
            starting_skills: Vec::new(),
            evolution: self.evolution.as_ref().map(|name| name.get_ref().clone()),
            starter_items: BTreeMap::new(),
            starter_origins: BTreeMap::new(),
            starter_kit,
            starter_additions: Vec::new(),
            starter_override: None,
            starter_grants: Vec::new(),
        })
    }
}

pub(crate) fn apply_overrides(
    source: &Source,
    classes: &mut [ClassData],
    maps: &BTreeMap<MapNumber, MapRules>,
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
            class.starter_override = Some(grants::from_records(source, &class.key, records)?);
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
