use std::collections::BTreeSet;
use std::path::Path;

use game::items::{
    ClassRequirement, ClientItem, DurabilityRules, EquipKind, ItemCatalog, ItemDefinition, ItemKey, ItemProblem,
    OptionKind, Requirements, Weapon,
};
use serde::Deserialize;
use toml::Spanned;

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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClassRecord {
    key: String,
    #[serde(default)]
    promoted: bool,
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
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct WeaponRecord {
    damage: [u16; 2],
    attack_speed: u16,
}

pub(crate) fn load(
    path: &Path,
    classes: &[ClassData],
    previous: Option<&ItemCatalog>,
) -> Result<(ItemCatalog, DurabilityRules), ContentError> {
    let source = Source::open(path.to_owned())?;
    let file: ItemFile = source.parse()?;
    let mut catalog = ItemCatalog::default();
    for entry in &file.items {
        let record = entry.get_ref();
        let item = record.definition(&source, classes)?;
        check_durability(&source, record, &item, &file.durability)?;
        catalog.insert(item).map_err(|error| match error.problem {
            ItemProblem::Duplicate => source.wrong(&record.key, error.to_string()),
            ItemProblem::AmbiguousClient => source.wrong(&record.client, error.to_string()),
            _ => source.wrong(entry, error.to_string()),
        })?;
    }
    if let Some(previous) = previous {
        check_replacement(&source, &file, &catalog, previous)?;
    }
    Ok((
        catalog,
        DurabilityRules {
            normal_bonus: file.durability.normal_bonus,
            excellent_bonus: file.durability.excellent_bonus,
        },
    ))
}

fn check_durability(
    source: &Source,
    record: &ItemRecord,
    item: &ItemDefinition,
    rules: &DurabilityRecord,
) -> Result<(), ContentError> {
    if item.durability == 0 {
        return Ok(());
    }

    let maximum_bonus = rules
        .normal_bonus
        .iter()
        .take(usize::from(item.max_level) + 1)
        .copied()
        .max()
        .unwrap_or_default();
    let excellent_bonus = if item.options.contains(&OptionKind::Excellent) {
        rules.excellent_bonus
    } else {
        0
    };
    let maximum = u16::from(item.durability) + u16::from(maximum_bonus) + u16::from(excellent_bonus);
    if maximum > u16::from(u8::MAX) {
        return Err(source.wrong(
            &record.durability,
            format!(
                "item {:?} can exceed the client durability limit {}",
                item.key.0,
                u8::MAX
            ),
        ));
    }
    Ok(())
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
    fn definition(&self, source: &Source, classes: &[ClassData]) -> Result<ItemDefinition, ContentError> {
        let name = self.key.get_ref();
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(source.wrong(&self.key, format!("invalid item key {name:?}")));
        }
        let size = *self.size.get_ref();
        if size.into_iter().any(|edge| edge == 0 || edge > INVENTORY_EDGE) {
            return Err(source.wrong(&self.size, format!("item size {size:?} cannot fit the inventory")));
        }
        let client = self.client(source)?;
        let equip = self.equip.map(EquipKind::from);
        Ok(ItemDefinition {
            key: ItemKey(name.clone()),
            client,
            size,
            durability: *self.durability.get_ref(),
            base_level: self.base_level,
            requirements: self.requirements.unwrap_or_default().into(),
            classes: self.classes(source, classes)?,
            equip,
            weapon: self.weapon(source)?,
            defense: self.defense,
            blocking: self.blocking,
            max_level: self.max_level,
            options: self.options(source, equip)?,
        })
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

    fn classes(&self, source: &Source, classes: &[ClassData]) -> Result<Vec<ClassRequirement>, ContentError> {
        let mut seen = BTreeSet::new();
        self.classes
            .iter()
            .map(|entry| {
                let ClassRecord { key, promoted } = entry.get_ref();
                if !seen.insert(key) {
                    return Err(source.wrong(entry, format!("duplicate class {key:?}")));
                }
                let class = classes
                    .iter()
                    .find(|class| class.key.0 == *key)
                    .ok_or_else(|| source.wrong(entry, format!("unknown class {key:?}")))?;
                Ok(ClassRequirement {
                    key: class.key.clone(),
                    promoted: *promoted,
                })
            })
            .collect()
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
        }
    }
}
