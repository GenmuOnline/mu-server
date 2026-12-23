use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use game::items::ClassRequirement;
use game::skills::{SkillCatalog, SkillEffect, SkillKind};
use serde::Deserialize;
use toml::Spanned;

use crate::{ClassData, ContentError, FileError, Source};

// Five bytes of header and count plus three per skill must fit a packet of 255 bytes.
const MOST_PLACES: u8 = 83;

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
    damage: u16,
    mana: u16,
    ag: u16,
    range: u8,
    classes: Vec<Spanned<String>>,
    effect: EffectRecord,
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
        catalog
            .insert(skill)
            .map_err(|error| source.wrong(entry, error.to_string()))?;
    }
    Ok(Skills { places, catalog })
}

impl SkillRecord {
    fn kind(&self, source: &Source, classes: &[ClassData]) -> Result<SkillKind, ContentError> {
        Ok(SkillKind {
            key: self.key.clone(),
            number: self.number,
            required_level: self.required_level,
            damage: self.damage,
            mana: self.mana,
            ag: self.ag,
            range: self.range,
            classes: self.classes(source, classes)?,
            effect: match self.effect {
                EffectRecord::Targeted => SkillEffect::Targeted,
                EffectRecord::Area => SkillEffect::Area,
            },
        })
    }

    fn classes(&self, source: &Source, classes: &[ClassData]) -> Result<Vec<ClassRequirement>, ContentError> {
        let mut seen = BTreeSet::new();
        self.classes
            .iter()
            .map(|entry| {
                let name = entry.get_ref();
                if !seen.insert(name) {
                    return Err(source.wrong(entry, format!("duplicate class {name:?}")));
                }
                let class = classes
                    .iter()
                    .find(|class| class.key.0 == *name)
                    .ok_or_else(|| source.wrong(entry, format!("unknown class {name:?}")))?;
                Ok(ClassRequirement {
                    key: class.key.clone(),
                    promoted: false,
                })
            })
            .collect()
    }
}
