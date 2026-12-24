use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU16;
use std::path::Path;
use std::time::Duration;

use game::skills::{SkillCatalog, SkillEffect, SkillKey, SkillKind, WeaponScaling};
use game::{Barrier, ClassKey, CriticalIncrease, Fortitude, Growth, Halving, Raise, Support};
use serde::Deserialize;
use toml::Spanned;

use crate::requirements::{self, ClassRecord};
use crate::vip::valid_key;
use crate::{ClassData, ContentError, FileError, Reader, Source};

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
    #[serde(default)]
    shoots: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScalingRecord {
    percent: u16,
    energy_divisor: Option<NonZeroU16>,
    magic_gladiator_energy_divisor: Option<NonZeroU16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum EffectRecord {
    Targeted,
    Summon {
        species: u16,
    },
    TargetedThenListed {
        radius: u8,
    },
    Around {
        radius: u8,
    },
    Listed {
        radius: u8,
    },
    Teleport {
        reach: u8,
    },
    Heal {
        per_level: u16,
        energy_divisor: NonZeroU16,
    },
    DefenseRaise(RaiseRecord),
    DamageRaise(RaiseRecord),
    Fortitude(FortitudeRecord),
    Barrier(BarrierRecord),
    Halving {
        damage_percent: u16,
        seconds: NonZeroU16,
        shield_group: u8,
        lowest_shield_number: u8,
    },
    CriticalIncrease {
        left_max_percent: u16,
        seconds: NonZeroU16,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct BarrierRecord {
    base_percent: u16,
    agility_divisor: NonZeroU16,
    energy_divisor: NonZeroU16,
    base_seconds: u16,
    seconds_energy_divisor: NonZeroU16,
    mana_cost_percent: u16,
}

impl BarrierRecord {
    fn barrier(self) -> Barrier {
        Barrier {
            base_percent: self.base_percent,
            agility_divisor: self.agility_divisor,
            energy_divisor: self.energy_divisor,
            base_seconds: self.base_seconds,
            seconds_energy_divisor: self.seconds_energy_divisor,
            mana_cost_percent: self.mana_cost_percent,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct FortitudeRecord {
    base_percent: u16,
    vitality_divisor: NonZeroU16,
    energy_divisor: NonZeroU16,
    base_seconds: u16,
    seconds_energy_divisor: NonZeroU16,
}

impl FortitudeRecord {
    fn fortitude(self) -> Fortitude {
        Fortitude {
            base_percent: self.base_percent,
            vitality_divisor: self.vitality_divisor,
            energy_divisor: self.energy_divisor,
            base_seconds: self.base_seconds,
            seconds_energy_divisor: self.seconds_energy_divisor,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RaiseRecord {
    per_level: u16,
    energy_divisor: NonZeroU16,
    seconds: NonZeroU16,
    #[serde(default)]
    class_percents: BTreeMap<String, u16>,
}

impl RaiseRecord {
    fn raise(&self) -> Raise {
        Raise {
            growth: Growth {
                per_level: self.per_level,
                energy_divisor: self.energy_divisor,
            },
            lasting: Duration::from_secs(self.seconds.get().into()),
            class_percents: self
                .class_percents
                .iter()
                .map(|(class, &percent)| (ClassKey(class.clone()), percent))
                .collect(),
        }
    }

    fn classes(&self) -> impl Iterator<Item = &String> {
        self.class_percents.keys()
    }
}

impl EffectRecord {
    fn radius(&self) -> Option<u8> {
        match *self {
            Self::TargetedThenListed { radius } | Self::Around { radius } | Self::Listed { radius } => Some(radius),
            _ => None,
        }
    }

    fn named_classes(&self) -> impl Iterator<Item = &String> {
        let raise = match self {
            Self::DefenseRaise(raise) | Self::DamageRaise(raise) => Some(raise),
            _ => None,
        };
        raise.into_iter().flat_map(RaiseRecord::classes)
    }

    fn check_percents(&self) -> Result<(), String> {
        let problem = match *self {
            Self::Halving { damage_percent, .. } if damage_percent > 100 => "damage_percent must not exceed 100",
            Self::CriticalIncrease { left_max_percent, .. } if left_max_percent < 100 => {
                "left_max_percent must be at least 100"
            }
            _ => return Ok(()),
        };
        Err(problem.to_owned())
    }

    fn effect(&self) -> SkillEffect {
        match *self {
            Self::DefenseRaise(ref raise) => SkillEffect::Support(Support::RaiseDefense(raise.raise())),
            Self::DamageRaise(ref raise) => SkillEffect::Support(Support::RaiseDamage(raise.raise())),
            Self::Fortitude(record) => SkillEffect::Support(Support::Fortitude(record.fortitude())),
            Self::Barrier(record) => SkillEffect::Support(Support::Barrier(record.barrier())),
            Self::Halving {
                damage_percent,
                seconds,
                shield_group,
                lowest_shield_number,
            } => SkillEffect::Support(Support::Halving(Halving {
                damage_percent,
                lasting: Duration::from_secs(seconds.get().into()),
                shield_group,
                lowest_shield_number,
            })),
            Self::CriticalIncrease {
                left_max_percent,
                seconds,
            } => SkillEffect::Support(Support::CriticalIncrease(CriticalIncrease {
                left_max_percent,
                lasting: Duration::from_secs(seconds.get().into()),
            })),
            Self::Targeted => SkillEffect::Targeted,
            Self::Summon { species } => SkillEffect::Summon { species },
            Self::TargetedThenListed { radius } => SkillEffect::TargetedThenListed { radius },
            Self::Around { radius } => SkillEffect::Around { radius },
            Self::Listed { radius } => SkillEffect::Listed { radius },
            Self::Teleport { reach } => SkillEffect::Teleport { reach },
            Self::Heal {
                per_level,
                energy_divisor,
            } => SkillEffect::Support(Support::Heal(Growth {
                per_level,
                energy_divisor,
            })),
        }
    }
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
    for entry in &file.skills {
        entry
            .get_ref()
            .check(classes)
            .map_err(|problem| source.wrong(entry, problem))?;
        let skill = entry.get_ref().kind(&source, classes)?;
        if !valid_key(&skill.key.0) {
            let message = format!("skill key {:?} must match [a-z][a-z0-9_]*", skill.key.0);
            return Err(source.wrong(entry, message));
        }
        if skill.number == EMPTY_PLACE {
            return Err(source.wrong(entry, "skill number 0 is an empty place to the client"));
        }
        if matches!(skill.effect, SkillEffect::Teleport { .. }) && catalog.teleport().is_some() {
            return Err(source.wrong(entry, "only one skill can teleport the caster"));
        }
        if skill.range > MOST_RANGE {
            return Err(source.wrong(entry, format!("range must not exceed {MOST_RANGE} cells")));
        }
        let radius = entry.get_ref().effect.radius();
        if radius.is_some_and(|radius| !(1..=MOST_RANGE).contains(&radius)) {
            return Err(source.wrong(entry, format!("radius must be between 1 and {MOST_RANGE} cells")));
        }
        catalog
            .insert(skill)
            .map_err(|error| source.wrong(entry, error.to_string()))?;
    }
    Ok(Skills { places, catalog })
}

impl SkillRecord {
    fn check(&self, classes: &[ClassData]) -> Result<(), String> {
        let declared = |named: &String| classes.iter().any(|class| class.key.0 == *named);
        if let Some(class) = self.effect.named_classes().find(|named| !declared(named)) {
            return Err(format!("unknown class {class:?}"));
        }
        self.effect.check_percents()
    }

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
            effect: self.effect.effect(),
            shoots: self.shoots,
            weapon_scaling: self.weapon_scaling.map(|scaling| WeaponScaling {
                percent: scaling.percent,
                energy_divisor: scaling.energy_divisor,
                magic_gladiator_energy_divisor: scaling.magic_gladiator_energy_divisor,
            }),
        })
    }
}
