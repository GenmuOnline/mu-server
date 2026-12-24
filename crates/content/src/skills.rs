use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU16;
use std::path::Path;

use game::ClassKey;
use game::skills::{
    ClientSkill, Element, Quantity, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillRequirements, SkillTarget,
    Terms,
};
use serde::Deserialize;
use toml::Spanned;

use crate::requirements;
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
    #[serde(default)]
    skills: BTreeMap<Spanned<String>, SkillRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillRecord {
    client: Spanned<ClientRecord>,
    classes: Vec<Spanned<String>>,
    #[serde(default)]
    requires: RequiresRecord,
    #[serde(default)]
    cost: CostRecord,
    #[serde(default)]
    range: u8,
    target: TargetRecord,
    damage: DamageRecord,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientRecord {
    number: u8,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RequiresRecord {
    level: u16,
    strength: u16,
    agility: u16,
    energy: u16,
    command: u16,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CostRecord {
    mana: u16,
    ag: u16,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum TargetRecord {
    Enemy {},
    Listed { radius: u8 },
}

#[derive(Deserialize)]
#[serde(tag = "school", rename_all = "snake_case", deny_unknown_fields)]
enum DamageRecord {
    Magic {
        base: u16,
        element: Option<ElementRecord>,
    },
    Weapon {
        percent: QuantityRecord,
        element: Option<ElementRecord>,
    },
    Bow {
        percent: u16,
        element: Option<ElementRecord>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuantityRecord {
    base: Option<u16>,
    energy_divisor: Option<NonZeroU16>,
    #[serde(default)]
    by_class: BTreeMap<String, TermsRecord>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct TermsRecord {
    base: Option<u16>,
    energy_divisor: Option<NonZeroU16>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ElementRecord {
    Fire,
    Wind,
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
    for (key, record) in &file.skills {
        let skill = record.kind(&source, classes, key.get_ref())?;
        if !valid_key(key.get_ref()) {
            let message = format!("skill key {:?} must match [a-z][a-z0-9_]*", key.get_ref());
            return Err(source.wrong(key, message));
        }
        if skill.client.number == EMPTY_PLACE {
            return Err(source.wrong(&record.client, "skill number 0 is an empty place to the client"));
        }
        if skill.range > MOST_RANGE {
            return Err(source.wrong(key, format!("range must not exceed {MOST_RANGE} cells")));
        }
        catalog
            .insert(skill)
            .map_err(|error| source.wrong(&record.client, error.to_string()))?;
    }
    Ok(Skills { places, catalog })
}

impl SkillRecord {
    fn kind(&self, source: &Source, classes: &[ClassData], key: &str) -> Result<SkillKind, ContentError> {
        Ok(SkillKind {
            key: SkillKey(key.to_owned()),
            client: ClientSkill {
                number: self.client.get_ref().number,
            },
            classes: requirements::resolve_names(source, classes, &self.classes)?,
            requires: self.requires.into(),
            mana: self.cost.mana,
            ag: self.cost.ag,
            range: self.range,
            target: self.target.into(),
            damage: self.damage(source, classes)?,
        })
    }

    fn damage(&self, source: &Source, classes: &[ClassData]) -> Result<SkillDamage, ContentError> {
        Ok(match &self.damage {
            &DamageRecord::Magic { base, element } => SkillDamage::Magic {
                base,
                element: element.map(Element::from),
            },
            &DamageRecord::Bow { percent, element } => SkillDamage::Bow {
                percent,
                element: element.map(Element::from),
            },
            DamageRecord::Weapon { percent, element } => SkillDamage::Weapon {
                percent: percent
                    .quantity(classes)
                    .map_err(|class| source.wrong(&self.client, format!("unknown class {class:?}")))?,
                element: element.map(Element::from),
            },
        })
    }
}

impl QuantityRecord {
    /// The class that a change names and the generation lacks is the error.
    fn quantity<'a>(&'a self, classes: &[ClassData]) -> Result<Quantity, &'a str> {
        let by_class = self
            .by_class
            .iter()
            .map(|(name, terms)| {
                let class = classes.iter().find(|class| class.key.0 == *name).ok_or(name.as_str())?;
                Ok((class.key.clone(), Terms::from(*terms)))
            })
            .collect::<Result<Vec<(ClassKey, Terms)>, &str>>()?;
        let terms = Terms {
            base: self.base,
            energy_divisor: self.energy_divisor,
        };
        Ok(Quantity { terms, by_class })
    }
}

impl From<TermsRecord> for Terms {
    fn from(value: TermsRecord) -> Self {
        let TermsRecord { base, energy_divisor } = value;
        Self { base, energy_divisor }
    }
}

impl From<RequiresRecord> for SkillRequirements {
    fn from(value: RequiresRecord) -> Self {
        let RequiresRecord {
            level,
            strength,
            agility,
            energy,
            command,
        } = value;
        Self {
            level,
            strength,
            agility,
            energy,
            command,
        }
    }
}

impl From<TargetRecord> for SkillTarget {
    fn from(value: TargetRecord) -> Self {
        match value {
            TargetRecord::Enemy {} => Self::Enemy,
            TargetRecord::Listed { radius } => Self::Listed { radius },
        }
    }
}

impl From<ElementRecord> for Element {
    fn from(value: ElementRecord) -> Self {
        match value {
            ElementRecord::Fire => Self::Fire,
            ElementRecord::Wind => Self::Wind,
        }
    }
}
