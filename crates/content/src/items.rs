mod published;
mod upgrades;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use game::items::{
    ClassRequirement, ClientItem, DurabilityRules, EquipKind, ItemCatalog, ItemDefinition, ItemKey, ItemProblem,
    ItemSkill, OptionKind, Requirements, Weapon,
};
use game::skills::{SkillCatalog, SkillKind};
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
    #[serde(rename = "item")]
    legacy: Option<Vec<Spanned<ItemRecord>>>,
    durability: Option<DurabilityRecord>,
    items: Option<BTreeMap<Spanned<String>, Spanned<published::PublishedItem>>>,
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
    grants_skill: Option<Spanned<String>>,
    teaches_skill: Option<Spanned<String>>,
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
    Crossbow,
    Bolt,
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

fn known<'a>(
    source: &Source,
    skills: &'a SkillCatalog,
    name: &Spanned<String>,
    item: &str,
    field: &str,
) -> Result<&'a SkillKind, ContentError> {
    let key = name.get_ref();
    skills
        .get(key)
        .ok_or_else(|| source.wrong(name, format!("item {item:?}: {field}: unknown skill {key:?}")))
}

pub(crate) fn load(
    files: &mut Reader,
    path: &Path,
    (classes, skills): (&[ClassData], &SkillCatalog),
    previous: Option<(&ItemCatalog, Option<&Source>)>,
) -> Result<(ItemCatalog, Option<Source>), ContentError> {
    let source = files.open(path.to_owned())?;
    let file: ItemFile = source.parse()?;
    match (file.items, file.legacy, file.durability) {
        (Some(items), None, None) => {
            let sibling = path.with_file_name("upgrades.toml");
            let profiles_source = match previous.and_then(|(_, profiles)| profiles) {
                Some(active) if !sibling.try_exists().unwrap_or(true) => active.clone(),
                _ => files.open(sibling)?,
            };
            let profiles = profiles_source.parse()?;
            let catalog = load_published(
                &source,
                items,
                (classes, skills),
                (&profiles, &profiles_source),
                previous.map(|(catalog, _)| catalog),
            )?;
            Ok((catalog, Some(profiles_source)))
        }
        (None, items, Some(rules)) => load_legacy(
            &source,
            items.unwrap_or_default(),
            (classes, skills),
            rules,
            previous.map(|(catalog, _)| catalog),
        )
        .map(|catalog| (catalog, None)),
        _ => Err(source.error_at(0, "expected [items] or legacy item and durability tables")),
    }
}

fn load_published(
    source: &Source,
    items: BTreeMap<Spanned<String>, Spanned<published::PublishedItem>>,
    catalogs: (&[ClassData], &SkillCatalog),
    (profiles, profiles_source): (&upgrades::UpgradeFile, &Source),
    previous: Option<&ItemCatalog>,
) -> Result<ItemCatalog, ContentError> {
    let mut catalog = ItemCatalog::new(profiles.durability());
    for (key, entry) in &items {
        let item = entry.get_ref().definition((key, source), catalogs, profiles)?;
        let excellent_bonus = if item.options.contains(&OptionKind::Excellent) {
            item.upgrade_profile
                .map_or(profiles.durability().excellent_bonus, |profile| {
                    profile.excellent_durability_bonus
                })
        } else {
            0
        };
        catalog.insert(item).map_err(|error| match error.problem {
            ItemProblem::AmbiguousClient => entry.get_ref().client_error(source, &error),
            ItemProblem::DurabilityOutOfRange(maximum) => entry.get_ref().overflow_error(
                (key, source),
                (profiles, profiles_source),
                (maximum, excellent_bonus),
                &error,
            ),
            _ => source.wrong(key, format!("{error}; field key")),
        })?;
    }
    if let Some(previous) = previous {
        catalog.check_compatible_with(previous).map_err(|error| {
            let reason = format!("{error}; item migration required");
            items.iter().find(|(key, _)| key.get_ref() == &error.key.0).map_or_else(
                || source.error_at(0, &reason),
                |(_, entry)| entry.get_ref().replacement_error(source, entry, error.problem, &reason),
            )
        })?;
    }
    Ok(catalog)
}

fn load_legacy(
    source: &Source,
    items: Vec<Spanned<ItemRecord>>,
    (classes, skills): (&[ClassData], &SkillCatalog),
    rules: DurabilityRecord,
    previous: Option<&ItemCatalog>,
) -> Result<ItemCatalog, ContentError> {
    let mut catalog = ItemCatalog::new(DurabilityRules {
        normal_bonus: rules.normal_bonus,
        excellent_bonus: rules.excellent_bonus,
    });
    for entry in &items {
        let record = entry.get_ref();
        let resolved = requirements::resolve(source, classes, &record.classes)?;
        let item = record.definition(source, skills, resolved)?;
        catalog.insert(item).map_err(|error| match error.problem {
            ItemProblem::Duplicate | ItemProblem::InvalidKey => source.wrong(&record.key, error.to_string()),
            ItemProblem::AmbiguousClient => source.wrong(&record.client, error.to_string()),
            ItemProblem::DurabilityOutOfRange(_) => source.wrong(&record.durability, error.to_string()),
            _ => source.wrong(entry, error.to_string()),
        })?;
    }
    if let Some(previous) = previous {
        check_replacement(source, &items, &catalog, previous)?;
    }
    Ok(catalog)
}

fn check_replacement(
    source: &Source,
    items: &[Spanned<ItemRecord>],
    next: &ItemCatalog,
    previous: &ItemCatalog,
) -> Result<(), ContentError> {
    next.check_compatible_with(previous).map_err(|error| {
        let record = items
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
        skills: &SkillCatalog,
        classes: Vec<ClassRequirement>,
    ) -> Result<ItemDefinition, ContentError> {
        let name = self.key.get_ref();
        let size = *self.size.get_ref();
        if size.into_iter().any(|edge| edge == 0 || edge > INVENTORY_EDGE) {
            return Err(source.wrong(
                &self.size,
                format!("item {name:?}: size {size:?} cannot fit the inventory"),
            ));
        }
        let client = self.client(source)?;
        let equip = self.equip.map(EquipKind::from);
        let options = self.options(source, equip)?;
        let skill = match &self.teaches_skill {
            Some(taught) => Some(self.teaches(source, (skills, &classes), taught)?),
            None => self.grants(source, skills, &options)?,
        };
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
            upgrade_profile: None,
            options,
            resistance: self.resistance,
            skill,
        })
    }

    /// Worn gear needs both the skill and the option to give anything.
    fn grants(
        &self,
        source: &Source,
        skills: &SkillCatalog,
        options: &BTreeSet<OptionKind>,
    ) -> Result<Option<ItemSkill>, ContentError> {
        let name = self.key.get_ref();
        if let Some(granted) = self.grants_skill.as_ref().filter(|_| self.equip.is_none()) {
            let reason = format!("item {name:?}: grants_skill is only for equipment");
            return Err(source.wrong(granted, reason));
        }
        if options.contains(&OptionKind::Skill) != self.grants_skill.is_some() {
            let reason =
                format!("item {name:?}: options and grants_skill: needs both the skill option and a skill, or neither");
            return Err(source.wrong(&self.key, reason));
        }
        let granted = self
            .grants_skill
            .as_ref()
            .map(|skill| known(source, skills, skill, name, "grants_skill"));
        Ok(granted.transpose()?.map(|skill| ItemSkill::Grants(skill.key.clone())))
    }

    /// A scroll or orb must teach a skill that someone can learn, or using it would only waste the item.
    fn teaches(
        &self,
        source: &Source,
        (skills, classes): (&SkillCatalog, &[ClassRequirement]),
        taught: &Spanned<String>,
    ) -> Result<ItemSkill, ContentError> {
        let name = self.key.get_ref();
        let refused = |reason: &str| Err(source.wrong(taught, format!("item {name:?}: teaches_skill: {reason}")));
        if self.equip.is_some() {
            return refused("teaches_skill is not for equipment");
        }
        if self.grants_skill.is_some() {
            return refused("teaches_skill excludes grants_skill");
        }
        if self.requirements.is_some() {
            return refused("teaches_skill takes its requirements from the skill, so the item has none");
        }
        let skill = known(source, skills, taught, name, "teaches_skill")?;
        // An evolved skill counts for its base class, whose characters can still be promoted.
        if !classes
            .iter()
            .any(|class| skill.classes.iter().any(|admitted| admitted.key == class.key))
        {
            return refused("an item that teaches needs a class that its skill admits");
        }
        Ok(ItemSkill::Teaches(skill.key.clone()))
    }

    fn client(&self, source: &Source) -> Result<ClientItem, ContentError> {
        let ClientRecord { group, number, level } = *self.client.get_ref();
        if group >= CLIENT_GROUPS
            || number >= CLIENT_NUMBERS
            || level.unwrap_or(0) >= CLIENT_LEVELS
            || self.max_level >= CLIENT_LEVELS
        {
            return Err(source.wrong(
                &self.client,
                format!(
                    "item {:?}: client or upgrade level exceeds the client format",
                    self.key.get_ref()
                ),
            ));
        }
        Ok(ClientItem { group, number, level })
    }

    fn weapon(&self, source: &Source) -> Result<Option<Weapon>, ContentError> {
        self.weapon
            .as_ref()
            .map(|entry| {
                let WeaponRecord { damage, attack_speed } = *entry.get_ref();
                if damage[0] > damage[1] {
                    return Err(source.wrong(
                        entry,
                        format!(
                            "item {:?}: weapon.damage: minimum damage exceeds maximum damage",
                            self.key.get_ref()
                        ),
                    ));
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
            let option = OptionKind::from_key(name.get_ref()).ok_or_else(|| {
                source.wrong(
                    name,
                    format!(
                        "item {:?}: options: unknown item option {:?}",
                        self.key.get_ref(),
                        name.get_ref()
                    ),
                )
            })?;
            if !option_supported(option, equip) || !options.insert(option) {
                return Err(source.wrong(
                    entry,
                    format!(
                        "item {:?}: options: unsupported or duplicate item option {option:?}",
                        self.key.get_ref()
                    ),
                ));
            }
        }
        Ok(options)
    }
}

fn option_supported(option: OptionKind, equip: Option<EquipKind>) -> bool {
    use EquipKind::{Bow, Crossbow, OneHand, Shield, Wings};
    match option {
        OptionKind::Skill => matches!(equip, Some(OneHand | Bow | Crossbow | Shield)),
        OptionKind::Luck | OptionKind::Additional => matches!(equip, Some(OneHand | Bow | Crossbow | Shield | Wings)),
        OptionKind::Excellent => matches!(equip, Some(OneHand | Bow | Crossbow | Shield)),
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
            EquipRecord::Crossbow => Self::Crossbow,
            EquipRecord::Bolt => Self::Bolt,
            EquipRecord::Shield => Self::Shield,
            EquipRecord::Wings => Self::Wings,
            EquipRecord::Raven => Self::Raven,
            EquipRecord::Ring => Self::Ring,
        }
    }
}

impl From<EquipKind> for EquipRecord {
    fn from(value: EquipKind) -> Self {
        match value {
            EquipKind::OneHand => Self::OneHand,
            EquipKind::Bow => Self::Bow,
            EquipKind::Arrow => Self::Arrow,
            EquipKind::Crossbow => Self::Crossbow,
            EquipKind::Bolt => Self::Bolt,
            EquipKind::Shield => Self::Shield,
            EquipKind::Wings => Self::Wings,
            EquipKind::Raven => Self::Raven,
            EquipKind::Ring => Self::Ring,
        }
    }
}
