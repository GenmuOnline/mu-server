use std::collections::BTreeSet;
use std::path::Path;

use game::items::{
    ClassRequirement, ClientItem, DurabilityRules, EquipKind, ItemCatalog, ItemDefinition, ItemKey, ItemProblem,
    OptionKind, Requirements, Weapon,
};
use game::skills::{SkillCatalog, SkillKey};
use serde::Deserialize;
use toml::Spanned;

use crate::Reader;
use crate::requirements::{self, ClassRecord};
use crate::{ClassData, ContentError, Source};

const INVENTORY_EDGE: u8 = 8;
const CLIENT_GROUPS: u8 = 16;
const CLIENT_NUMBERS: u8 = 32;
const CLIENT_LEVELS: u8 = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemFile {
    #[serde(default, rename = "item")]
    items: Vec<Spanned<ItemRecord>>,
    durability: DurabilityRecord,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DurabilityRecord {
    normal_bonus: [u8; 16],
    excellent_bonus: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemRecord {
    key: Spanned<String>,
    client: Spanned<ClientRecord>,
    size: Spanned<[u8; 2]>,
    durability: Spanned<u8>,
    base_level: u16,
    requirements: Option<RequirementRecord>,
    #[serde(default)]
    classes: Vec<Spanned<ClassRecord>>,
    equip: Option<EquipRecord>,
    weapon: Option<Spanned<WeaponRecord>>,
    defense: Option<u16>,
    #[serde(default)]
    blocking: u16,
    #[serde(default)]
    max_level: u8,
    options: Option<Spanned<Vec<Spanned<String>>>>,
    skill: Option<Spanned<String>>,
    /// Ice, poison, lightning and fire resistance per upgrade level.
    #[serde(default)]
    resistance: [u8; 4],
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientRecord {
    group: u8,
    number: u8,
    level: Option<u8>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RequirementRecord {
    level: u16,
    strength: u16,
    agility: u16,
    vitality: u16,
    energy: u16,
    command: u16,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EquipRecord {
    OneHand,
    Bow,
    Arrow,
    Shield,
    Wings,
    Raven,
    Ring,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct WeaponRecord {
    damage: [u16; 2],
    attack_speed: u16,
}

pub(crate) fn load(
    files: &mut Reader,
    path: &Path,
    (classes, skills): (&[ClassData], &SkillCatalog),
    previous: Option<&ItemCatalog>,
) -> Result<ItemCatalog, ContentError> {
    let source = files.open(path.to_owned())?;
    let file: ItemFile = source.parse()?;
    let mut catalog = ItemCatalog::new(DurabilityRules {
        normal_bonus: file.durability.normal_bonus,
        excellent_bonus: file.durability.excellent_bonus,
    });
    for entry in &file.items {
        let record = entry.get_ref();
        let item = record.definition(&source, (classes, skills))?;
        catalog.insert(item).map_err(|error| match error.problem {
            ItemProblem::Duplicate | ItemProblem::InvalidKey => source.wrong(&record.key, error.to_string()),
            ItemProblem::AmbiguousClient => source.wrong(&record.client, error.to_string()),
            ItemProblem::DurabilityOutOfRange(_) => source.wrong(&record.durability, error.to_string()),
            _ => source.wrong(entry, error.to_string()),
        })?;
    }
    if let Some(previous) = previous {
        check_replacement(&source, &file, &catalog, previous)?;
    }
    Ok(catalog)
}

fn check_replacement(
    source: &Source,
    file: &ItemFile,
    next: &ItemCatalog,
    previous: &ItemCatalog,
) -> Result<(), ContentError> {
    next.check_compatible_with(previous).map_err(|error| {
        let record = file
            .items
            .iter()
            .map(Spanned::get_ref)
            .find(|item| item.key.get_ref() == &error.key.0);
        let reason = format!("{error}; item migration required");
        match (record, error.problem) {
            (Some(item), ItemProblem::ChangedGeometry) => source.wrong(&item.size, reason),
            (Some(item), ItemProblem::ChangedRepresentation) => source.wrong(&item.client, reason),
            (Some(item), _) => source.wrong(&item.key, reason),
            (None, _) => source.error_at(0, reason),
        }
    })
}

impl ItemRecord {
    fn definition(
        &self,
        source: &Source,
        (classes, skills): (&[ClassData], &SkillCatalog),
    ) -> Result<ItemDefinition, ContentError> {
        let name = self.key.get_ref();
        let size = *self.size.get_ref();
        if size.into_iter().any(|edge| edge == 0 || edge > INVENTORY_EDGE) {
            return Err(source.wrong(&self.size, format!("item size {size:?} cannot fit the inventory")));
        }
        let client = self.client(source)?;
        let equip = self.equip.map(EquipKind::from);
        let options = self.options(source, equip)?;
        let skill = self.skill(source, skills)?;
        // Worn gear needs both to give anything, and a scroll or orb teaches without the option.
        let teaches = equip.is_none() && skill.is_some();
        if !teaches && options.contains(&OptionKind::Skill) != skill.is_some() {
            let reason = format!("item {name:?} needs both the skill option and a skill, or neither");
            return Err(source.wrong(&self.key, reason));
        }
        let classes = requirements::resolve(source, classes, &self.classes)?;
        if teaches {
            self.check_teaching(source, skills, &classes)?;
        }
        Ok(ItemDefinition {
            key: ItemKey(name.clone()),
            client,
            size,
            durability: *self.durability.get_ref(),
            base_level: self.base_level,
            requirements: self.requirements.unwrap_or_default().into(),
            classes,
            equip,
            weapon: self.weapon(source)?,
            defense: self.defense,
            blocking: self.blocking,
            max_level: self.max_level,
            options,
            resistance: self.resistance,
            skill,
        })
    }

    /// A scroll or orb must teach a skill that someone can learn, or using it would only waste the item.
    fn check_teaching(
        &self,
        source: &Source,
        skills: &SkillCatalog,
        classes: &[ClassRequirement],
    ) -> Result<(), ContentError> {
        let Some(name) = &self.skill else {
            return Ok(());
        };
        let Some(skill) = skills.get(name.get_ref()) else {
            return Ok(());
        };
        if skill.equipment_only {
            return Err(source.wrong(name, "an item that teaches cannot name a skill only equipment gives"));
        }
        if !classes.iter().any(|class| skill.allows(&class.key)) {
            return Err(source.wrong(name, "an item that teaches needs a class that its skill admits"));
        }
        Ok(())
    }

    fn skill(&self, source: &Source, skills: &SkillCatalog) -> Result<Option<SkillKey>, ContentError> {
        self.skill
            .as_ref()
            .map(|name| {
                let key = name.get_ref();
                skills
                    .get(key)
                    .map(|skill| skill.key.clone())
                    .ok_or_else(|| source.wrong(name, format!("unknown skill {key:?}")))
            })
            .transpose()
    }

    fn client(&self, source: &Source) -> Result<ClientItem, ContentError> {
        let ClientRecord { group, number, level } = *self.client.get_ref();
        if group >= CLIENT_GROUPS
            || number >= CLIENT_NUMBERS
            || level.unwrap_or(0) >= CLIENT_LEVELS
            || self.max_level >= CLIENT_LEVELS
        {
            return Err(source.wrong(&self.client, "item identity or upgrade level exceeds the client format"));
        }
        Ok(ClientItem { group, number, level })
    }

    fn weapon(&self, source: &Source) -> Result<Option<Weapon>, ContentError> {
        self.weapon
            .as_ref()
            .map(|entry| {
                let WeaponRecord { damage, attack_speed } = *entry.get_ref();
                if damage[0] > damage[1] {
                    return Err(source.wrong(entry, "minimum damage exceeds maximum damage"));
                }
                Ok(Weapon { damage, attack_speed })
            })
            .transpose()
    }

    fn options(&self, source: &Source, equip: Option<EquipKind>) -> Result<BTreeSet<OptionKind>, ContentError> {
        let mut options = BTreeSet::new();
        let Some(entry) = &self.options else {
            return Ok(options);
        };
        for name in entry.get_ref() {
            let option = OptionKind::from_key(name.get_ref())
                .ok_or_else(|| source.wrong(name, format!("unknown item option {:?}", name.get_ref())))?;
            if !option_supported(option, equip) || !options.insert(option) {
                return Err(source.wrong(entry, format!("unsupported or duplicate item option {option:?}")));
            }
        }
        Ok(options)
    }
}

fn option_supported(option: OptionKind, equip: Option<EquipKind>) -> bool {
    use EquipKind::{Bow, OneHand, Shield, Wings};
    match option {
        OptionKind::Skill => matches!(equip, Some(OneHand | Bow | Shield)),
        OptionKind::Luck | OptionKind::Additional => matches!(equip, Some(OneHand | Bow | Shield | Wings)),
        OptionKind::Excellent => matches!(equip, Some(OneHand | Bow | Shield)),
        OptionKind::WingSpecial => equip == Some(Wings),
    }
}

impl From<RequirementRecord> for Requirements {
    fn from(value: RequirementRecord) -> Self {
        let RequirementRecord {
            level,
            strength,
            agility,
            vitality,
            energy,
            command,
        } = value;
        Self {
            level,
            strength,
            agility,
            vitality,
            energy,
            command,
        }
    }
}

impl From<EquipRecord> for EquipKind {
    fn from(value: EquipRecord) -> Self {
        match value {
            EquipRecord::OneHand => Self::OneHand,
            EquipRecord::Bow => Self::Bow,
            EquipRecord::Arrow => Self::Arrow,
            EquipRecord::Shield => Self::Shield,
            EquipRecord::Wings => Self::Wings,
            EquipRecord::Raven => Self::Raven,
            EquipRecord::Ring => Self::Ring,
        }
    }
}
