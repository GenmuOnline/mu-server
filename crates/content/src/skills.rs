use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::path::Path;
use std::{fmt, io};

use game::ClassKey;
use game::items::ClassRequirement;
use game::skills::{
    ClientSkill, Element, Quantity, SkillAction, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillRequirements,
    SkillTarget, Terms,
};
use serde::de::value::MapAccessDeserializer;
use serde::de::{self, MapAccess, Unexpected, Visitor};
use serde::{Deserialize, Deserializer};
use toml::Spanned;

use crate::monsters::is_key;
use crate::requirements;
use crate::vip::valid_key;
use crate::{ClassData, ContentError, FileError, Reader, Source};

mod effects;

use effects::{EffectRecord, Reading};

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
    damage: Option<DamageRecord>,
    #[serde(default)]
    effects: Vec<EffectRecord>,
    summons: Option<Spanned<String>>,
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
    Ally {},
    #[serde(rename = "self")]
    Caster {},
    Cell {},
    Listed {
        radius: u8,
    },
    Around {
        radius: u8,
    },
    EnemyThenListed {
        radius: u8,
    },
}

impl TargetRecord {
    fn radius(self) -> Option<u8> {
        match self {
            Self::Listed { radius } | Self::Around { radius } | Self::EnemyThenListed { radius } => Some(radius),
            Self::Enemy {} | Self::Ally {} | Self::Caster {} | Self::Cell {} => None,
        }
    }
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

/// A quantity written as its terms, or as a loose number that is its base.
struct QuantityRecord(QuantityTerms);

impl<'de> Deserialize<'de> for QuantityRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(QuantityVisitor)
    }
}

// An untagged enum would hide which term or number is wrong.
struct QuantityVisitor;

impl<'de> Visitor<'de> for QuantityVisitor {
    type Value = QuantityRecord;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a u16 or a table of terms")
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        let base = u16::try_from(value).map_err(|_| E::invalid_value(Unexpected::Signed(value), &self))?;
        Ok(QuantityRecord(QuantityTerms {
            base: Some(base),
            ..QuantityTerms::default()
        }))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        QuantityTerms::deserialize(MapAccessDeserializer::new(map)).map(QuantityRecord)
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct QuantityTerms {
    base: Option<u16>,
    per_skill_level: Option<u16>,
    strength_divisor: Option<NonZeroU16>,
    agility_divisor: Option<NonZeroU16>,
    vitality_divisor: Option<NonZeroU16>,
    energy_divisor: Option<NonZeroU16>,
    #[serde(default)]
    by_class: BTreeMap<String, TermsRecord>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct TermsRecord {
    base: Option<u16>,
    per_skill_level: Option<u16>,
    strength_divisor: Option<NonZeroU16>,
    agility_divisor: Option<NonZeroU16>,
    vitality_divisor: Option<NonZeroU16>,
    energy_divisor: Option<NonZeroU16>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ElementRecord {
    Fire,
    Wind,
    Earth,
    Water,
    Lightning,
    Ice,
    Poison,
}

// A generation without the file has no skills.
pub(crate) fn load(files: &mut Reader, content: &Path, classes: &[ClassData]) -> Result<Skills, ContentError> {
    let source = match files.open(content.join("skills.toml")) {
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
        if let Some(reason) = unsupported(&skill, classes) {
            return Err(source.wrong(key, format!("skill {:?}: {reason}", key.get_ref())));
        }
        if matches!(skill.action, SkillAction::Teleport { .. }) && catalog.teleport().is_some() {
            return Err(source.wrong(key, "only one skill can teleport the caster"));
        }
        if skill.range > MOST_RANGE {
            return Err(source.wrong(key, format!("range must not exceed {MOST_RANGE} cells")));
        }
        let radius = record.target.radius();
        if radius.is_some_and(|radius| !(1..=MOST_RANGE).contains(&radius)) {
            return Err(source.wrong(key, format!("radius must be between 1 and {MOST_RANGE} cells")));
        }
        catalog
            .insert(skill)
            .map_err(|error| source.wrong(&record.client, error.to_string()))?;
    }
    Ok(Skills { places, catalog })
}

/// Why the server cannot use a skill that reads well.
fn unsupported(skill: &SkillKind, classes: &[ClassData]) -> Option<String> {
    let SkillAction::Damage(damage) = &skill.action else {
        return None;
    };
    if matches!(skill.target, SkillTarget::Ally | SkillTarget::Caster) {
        return Some("damage cannot take a player as its target".to_owned());
    }
    if skill.target == SkillTarget::Cell {
        return Some("damage cannot take a cell as its target".to_owned());
    }
    match damage {
        SkillDamage::Bow { .. } if skill.target == SkillTarget::Enemy => {
            Some("a bow skill cannot take a single enemy target, because a cast spends no arrow yet".to_owned())
        }
        SkillDamage::Weapon { percent, .. } => unusable_percent(percent, &skill.classes, classes),
        SkillDamage::Magic { .. } | SkillDamage::Bow { .. } => None,
    }
}

/// Only the classes of the skill change the terms, and each one hits with the energy it starts with.
fn unusable_percent(percent: &Quantity, admitted: &[ClassRequirement], classes: &[ClassData]) -> Option<String> {
    if let Some(problem) = unusable_terms("percent", percent, admitted) {
        return Some(problem);
    }
    // A cast of a weapon skill only brings the energy of the caster.
    let energy_only = |terms: Terms| {
        let Terms {
            base, energy_divisor, ..
        } = terms;
        terms
            == Terms {
                base,
                energy_divisor,
                ..Terms::default()
            }
    };
    let changed = percent.by_class.iter().map(|&(_, terms)| terms);
    if !std::iter::once(percent.terms).chain(changed).all(energy_only) {
        return Some("percent only takes base and energy_divisor".to_owned());
    }
    // A requirement is only checked on learning, so it guarantees no energy to whoever casts.
    let admits = |class: &ClassKey| admitted.iter().any(|admitted| admitted.key == *class);
    let empty = classes
        .iter()
        .find(|class| admits(&class.key) && percent.of(&class.key, class.energy) == 0)?;
    Some(format!("percent adds nothing for {:?}", empty.key.0))
}

/// A change per class has to name a class of the skill and change something.
fn unusable_terms(field: &str, quantity: &Quantity, admitted: &[ClassRequirement]) -> Option<String> {
    let admits = |changed: &ClassKey| admitted.iter().any(|class| class.key == *changed);
    if let Some((stranger, _)) = quantity.by_class.iter().find(|(changed, _)| !admits(changed)) {
        return Some(format!(
            "{field} changes for {:?}, which cannot use the skill",
            stranger.0
        ));
    }
    let (idle, _) = quantity.by_class.iter().find(|(_, terms)| *terms == Terms::default())?;
    Some(format!("{field} changes no term for {:?}", idle.0))
}

impl SkillRecord {
    fn kind(&self, source: &Source, classes: &[ClassData], key: &str) -> Result<SkillKind, ContentError> {
        let admitted = requirements::resolve_names(source, classes, &self.classes)?;
        let action = self.action(source, classes, &admitted, key)?;
        Ok(SkillKind {
            key: SkillKey(key.to_owned()),
            client: ClientSkill {
                number: self.client.get_ref().number,
            },
            classes: admitted,
            requires: self.requires.into(),
            mana: self.cost.mana,
            ag: self.cost.ag,
            range: self.range,
            target: self.target.into(),
            action,
        })
    }

    /// A skill either hits, has one effect or summons.
    fn action(
        &self,
        source: &Source,
        classes: &[ClassData],
        admitted: &[ClassRequirement],
        key: &str,
    ) -> Result<SkillAction, ContentError> {
        let wrong = |problem: String| source.wrong(&self.client, format!("skill {key:?}: {problem}"));
        match (&self.damage, self.effects.as_slice(), &self.summons) {
            (Some(damage), [], None) => Ok(SkillAction::Damage(self.damage(damage, source, classes)?)),
            (None, [effect], None) => Reading { classes, admitted }
                .action(effect, self.target.into())
                .map_err(wrong),
            (None, [], Some(monster)) if matches!(self.target, TargetRecord::Caster {}) => summon(monster, source, key),
            (None, [], Some(_)) => Err(wrong("a summon needs target kind \"self\"".to_owned())),
            _ => Err(wrong(
                "needs either damage, one effect or a monster to summon".to_owned(),
            )),
        }
    }

    fn damage(
        &self,
        damage: &DamageRecord,
        source: &Source,
        classes: &[ClassData],
    ) -> Result<SkillDamage, ContentError> {
        Ok(match damage {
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
                    .0
                    .quantity(classes)
                    .map_err(|class| source.wrong(&self.client, format!("unknown class {class:?}")))?,
                element: element.map(Element::from),
            },
        })
    }
}

/// Whether some monster has the key is only known once the population arrives.
fn summon(monster: &Spanned<String>, source: &Source, key: &str) -> Result<SkillAction, ContentError> {
    let name = monster.get_ref();
    if !is_key(name) {
        let problem = format!("skill {key:?}: summons = {name:?} is not a monster key");
        return Err(source.wrong(monster, problem));
    }
    Ok(SkillAction::Summon { monster: name.clone() })
}

impl QuantityTerms {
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
        let terms = Terms::from(TermsRecord {
            base: self.base,
            per_skill_level: self.per_skill_level,
            strength_divisor: self.strength_divisor,
            agility_divisor: self.agility_divisor,
            vitality_divisor: self.vitality_divisor,
            energy_divisor: self.energy_divisor,
        });
        Ok(Quantity { terms, by_class })
    }
}

impl From<TermsRecord> for Terms {
    fn from(value: TermsRecord) -> Self {
        let TermsRecord {
            base,
            per_skill_level,
            strength_divisor,
            agility_divisor,
            vitality_divisor,
            energy_divisor,
        } = value;
        Self {
            base,
            per_skill_level,
            strength_divisor,
            agility_divisor,
            vitality_divisor,
            energy_divisor,
        }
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
            TargetRecord::Ally {} => Self::Ally,
            TargetRecord::Caster {} => Self::Caster,
            TargetRecord::Cell {} => Self::Cell,
            TargetRecord::Listed { radius } => Self::Listed { radius },
            TargetRecord::Around { radius } => Self::Around { radius },
            TargetRecord::EnemyThenListed { radius } => Self::EnemyThenListed { radius },
        }
    }
}

impl From<ElementRecord> for Element {
    fn from(value: ElementRecord) -> Self {
        match value {
            ElementRecord::Fire => Self::Fire,
            ElementRecord::Wind => Self::Wind,
            ElementRecord::Earth => Self::Earth,
            ElementRecord::Water => Self::Water,
            ElementRecord::Lightning => Self::Lightning,
            ElementRecord::Ice => Self::Ice,
            ElementRecord::Poison => Self::Poison,
        }
    }
}
