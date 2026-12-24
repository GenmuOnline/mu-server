use std::io;
use std::num::NonZeroU16;
use std::path::Path;

use game::skills::{SkillCatalog, SkillEffect, SkillKey, SkillKind, WeaponScaling};
use serde::Deserialize;
use toml::Spanned;

use crate::requirements::{self, ClassRecord};
use crate::vip::valid_key;
use crate::{ClassData, ContentError, FileError, Source};

// 1.02i keeps 20 places (F86); the client counts 64 and the message could carry 83.
const MOST_PLACES: u8 = 20;
// The client reads number 0 as an empty place.
const EMPTY_PLACE: u8 = 0;
// Reach is measured in a byte of tenths of a cell.
const MOST_RANGE: u8 = u8::MAX / 10;

/// The skills of a generation and how many a character can hold.
#[derive(Debug, Default)]
pub(crate) struct Skills {
    pub(crate) places: u8,
    pub(crate) catalog: SkillCatalog,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillFile {
    places: Spanned<u8>,
    #[serde(default, rename = "skill")]
    skills: Vec<Spanned<SkillRecord>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillRecord {
    key: String,
    number: u8,
    required_level: u16,
    required_energy: u16,
    damage: u16,
    mana: u16,
    ag: u16,
    range: u8,
    classes: Vec<Spanned<ClassRecord>>,
    effect: EffectRecord,
    #[serde(default)]
    equipment_only: bool,
    weapon_scaling: Option<ScalingRecord>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScalingRecord {
    percent: u16,
    energy_divisor: NonZeroU16,
    magic_gladiator_energy_divisor: NonZeroU16,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EffectRecord {
    Targeted,
    Area,
}

// A generation without the file has no skills.
pub(crate) fn load(content: &Path, classes: &[ClassData]) -> Result<Skills, ContentError> {
    let source = match Source::open(content.join("skills.toml")) {
        Ok(source) => source,
        Err(ContentError(FileError::Read { source, .. })) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(Skills::default());
        }
        Err(error) => return Err(error),
    };
    let file: SkillFile = source.parse()?;
    let places = *file.places.get_ref();
    if places > MOST_PLACES {
        return Err(source.wrong(&file.places, format!("places must not exceed {MOST_PLACES}")));
    }
    let mut catalog = SkillCatalog::default();
    for entry in &file.skills {
        let skill = entry.get_ref().kind(&source, classes)?;
        if !valid_key(&skill.key.0) {
            let message = format!("skill key {:?} must match [a-z][a-z0-9_]*", skill.key.0);
            return Err(source.wrong(entry, message));
        }
        if skill.number == EMPTY_PLACE {
            return Err(source.wrong(entry, "skill number 0 is an empty place to the client"));
        }
        if skill.range > MOST_RANGE {
            return Err(source.wrong(entry, format!("range must not exceed {MOST_RANGE} cells")));
        }
        catalog
            .insert(skill)
            .map_err(|error| source.wrong(entry, error.to_string()))?;
    }
    Ok(Skills { places, catalog })
}

impl SkillRecord {
    fn kind(&self, source: &Source, classes: &[ClassData]) -> Result<SkillKind, ContentError> {
        Ok(SkillKind {
            key: SkillKey(self.key.clone()),
            number: self.number,
            required_level: self.required_level,
            required_energy: self.required_energy,
            damage: self.damage,
            mana: self.mana,
            ag: self.ag,
            range: self.range,
            classes: requirements::resolve(source, classes, &self.classes)?,
            equipment_only: self.equipment_only,
            effect: match self.effect {
                EffectRecord::Targeted => SkillEffect::Targeted,
                EffectRecord::Area => SkillEffect::Area,
            },
            weapon_scaling: self.weapon_scaling.map(|scaling| WeaponScaling {
                percent: scaling.percent,
                energy_divisor: scaling.energy_divisor,
                magic_gladiator_energy_divisor: scaling.magic_gladiator_energy_divisor,
            }),
        })
    }
}
