use std::collections::BTreeSet;

use game::items::{CatalogError, ClassRequirement, EquipKind, ItemDefinition, ItemProblem, OptionKind};
use game::skills::SkillCatalog;
use serde::Deserialize;
use toml::Spanned;

use super::upgrades::{ProfileName, UpgradeFile};
use super::{ClientRecord, ItemRecord, RequirementRecord, WeaponRecord};
use crate::{ClassData, ContentError, FileError, Source, requirements};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PublishedItem {
    client: Spanned<ClientRecord>,
    size: Spanned<[u8; 2]>,
    #[serde(default)]
    base_level: u8,
    requires: Option<Spanned<Requires>>,
    classes: Option<Spanned<Classes>>,
    equip: Option<Spanned<Slot>>,
    weapon: Option<Spanned<PublishedWeapon>>,
    armor: Option<Spanned<Armor>>,
    shield: Option<Spanned<Shield>>,
    ammunition: Option<Spanned<Ammunition>>,
    durability: Option<Spanned<u8>>,
    quantity: Option<Spanned<u8>>,
    life: Option<Spanned<u8>>,
    upgrade: Option<Spanned<Upgrade>>,
    options: Option<Spanned<Vec<Spanned<String>>>>,
    grants_skill: Option<Spanned<String>>,
    teaches_skill: Option<Spanned<String>>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Requires {
    level: u16,
    strength_factor: u16,
    agility_factor: u16,
    energy_factor: u16,
}

impl From<Requires> for RequirementRecord {
    fn from(value: Requires) -> Self {
        Self {
            level: value.level,
            strength: value.strength_factor,
            agility: value.agility_factor,
            energy: value.energy_factor,
            ..Self::default()
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Classes {
    All(AllClasses),
    Names(Vec<String>),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum AllClasses {
    All,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Slot {
    RightHand,
    LeftHand,
    Wings,
    Ring,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishedWeapon {
    family: WeaponFamily,
    #[serde(default)]
    two_handed: bool,
    damage: [u16; 2],
    attack_speed: u16,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WeaponFamily {
    Sword,
    Axe,
    Mace,
    Scepter,
    Spear,
    Bow,
    Crossbow,
    Staff,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Armor {
    defense: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shield {
    blocking: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Ammunition {
    Arrow,
    Bolt,
}

impl Ammunition {
    fn equip(&self) -> EquipKind {
        match self {
            Self::Arrow => EquipKind::Arrow,
            Self::Bolt => EquipKind::Bolt,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Upgrade {
    profile: ProfileName,
    max: u8,
}

impl PublishedItem {
    pub(super) fn definition(
        &self,
        entry: (&Spanned<String>, &Source),
        (classes, skills): (&[ClassData], &SkillCatalog),
        profiles: &UpgradeFile,
    ) -> Result<ItemDefinition, ContentError> {
        let (key, source) = entry;
        let equip = self.equipment(entry)?;
        if !super::option_supported(OptionKind::Skill, equip)
            && let Some(grants) = &self.grants_skill
        {
            return Err(invalid(
                entry,
                grants,
                "grants_skill",
                "requires equipment that grants skills",
            ));
        }
        let durability = self.condition(entry, equip)?;
        let upgrade = self.upgrade(entry, equip)?;
        if (self.weapon.is_some() || self.armor.is_some()) && self.base_level == 0 {
            return Err(invalid(
                entry,
                key,
                "base_level",
                "must be positive for weapons and armor",
            ));
        }
        if equip.is_none()
            && let Some(requires) = &self.requires
        {
            return Err(invalid(entry, requires, "requires", "requires equipment"));
        }
        let classes = self.classes(entry, classes, equip.is_some() || self.teaches_skill.is_some())?;
        let options = self.options(entry, equip)?;
        let record = ItemRecord {
            key: key.clone(),
            client: self.client.clone(),
            size: self.size.clone(),
            durability,
            base_level: u16::from(self.base_level),
            requirements: self.requires.as_ref().map(|record| (*record.get_ref()).into()),
            classes: Vec::new(),
            equip: equip.map(super::EquipRecord::from),
            weapon: self.weapon.as_ref().map(|weapon| {
                let PublishedWeapon {
                    damage, attack_speed, ..
                } = *weapon.get_ref();
                Spanned::new(weapon.span(), WeaponRecord { damage, attack_speed })
            }),
            defense: self.armor.as_ref().map(|armor| armor.get_ref().defense),
            blocking: self.shield.as_ref().map_or(0, |shield| shield.get_ref().blocking),
            max_level: upgrade.map_or(0, |upgrade| upgrade.max),
            options,
            grants_skill: self.grants_skill.clone(),
            teaches_skill: self.teaches_skill.clone(),
            resistance: [0; 4],
        };
        let mut item = record.definition(source, skills, classes)?;
        item.upgrade_profile = upgrade.map(|upgrade| profiles.profile(upgrade.profile));
        Ok(item)
    }

    pub(super) fn client_error(&self, source: &Source, error: &CatalogError) -> ContentError {
        source.wrong(&self.client, format!("{error}; field client"))
    }

    pub(super) fn overflow_error(
        &self,
        (key, source): (&Spanned<String>, &Source),
        (profiles, profile_source): (&UpgradeFile, &Source),
        (maximum, excellent_bonus): (u16, u8),
        error: &CatalogError,
    ) -> ContentError {
        let condition = self.conditions().next();
        let base = condition.map_or(1, |(_, value)| *value.get_ref());
        let normal_bonus = maximum - u16::from(base) - u16::from(excellent_bonus);
        let bonuses = profiles.durability_terms(profile_source, self.profile_name(), normal_bonus, excellent_bonus);
        match condition {
            Some((field, value)) => source.wrong(value, format!("{field} = {base}: {error}; {bonuses}")),
            None => source.wrong(key, format!("implicit condition = {base}: {error}; {bonuses}")),
        }
    }

    fn profile_name(&self) -> ProfileName {
        self.upgrade
            .as_ref()
            .map_or(ProfileName::Standard, |upgrade| upgrade.get_ref().profile)
    }

    pub(super) fn replacement_error(
        &self,
        source: &Source,
        entry: &Spanned<Self>,
        problem: ItemProblem,
        reason: &str,
    ) -> ContentError {
        match problem {
            ItemProblem::ChangedGeometry => source.wrong(&self.size, reason),
            ItemProblem::ChangedRepresentation => source.wrong(&self.client, reason),
            _ => source.wrong(entry, reason),
        }
    }

    fn equipment(&self, entry: (&Spanned<String>, &Source)) -> Result<Option<EquipKind>, ContentError> {
        let slot = self.equip.as_ref().map(|slot| *slot.get_ref());
        if let Some(weapon) = &self.weapon {
            let PublishedWeapon { family, two_handed, .. } = *weapon.get_ref();
            return match (slot, family, two_handed) {
                (Some(Slot::LeftHand), WeaponFamily::Bow, true) => Ok(Some(EquipKind::Bow)),
                (Some(Slot::RightHand), WeaponFamily::Crossbow, true) => Ok(Some(EquipKind::Crossbow)),
                (_, WeaponFamily::Bow | WeaponFamily::Crossbow, _) | (_, _, true) => Err(invalid(
                    entry,
                    weapon,
                    "weapon",
                    "unsupported family, hands or equip slot",
                )),
                (Some(Slot::RightHand), _, false) => Ok(Some(EquipKind::OneHand)),
                _ => Err(invalid(entry, weapon, "weapon", "requires a hand slot")),
            }
            .and_then(|equip| self.check_parts(entry, equip));
        }
        let ammunition = self.ammunition.as_ref().map(Spanned::get_ref);
        let equip = match (slot, ammunition) {
            (Some(Slot::Wings), _) => Some(EquipKind::Wings),
            (Some(Slot::Ring), _) => Some(EquipKind::Ring),
            (Some(Slot::RightHand), Some(Ammunition::Arrow)) => Some(EquipKind::Arrow),
            (Some(Slot::LeftHand), Some(Ammunition::Bolt)) => Some(EquipKind::Bolt),
            (Some(Slot::LeftHand), _) if self.life.is_some() => Some(EquipKind::Raven),
            (Some(Slot::LeftHand), _) if self.shield.is_some() => Some(EquipKind::Shield),
            (Some(_), _) => return Err(invalid(entry, entry.0, "equip", "hand slot needs a supported part")),
            (None, _) => None,
        };
        self.check_parts(entry, equip)
    }

    fn check_parts(
        &self,
        entry: (&Spanned<String>, &Source),
        equip: Option<EquipKind>,
    ) -> Result<Option<EquipKind>, ContentError> {
        if let Some(shield) = &self.shield
            && (equip != Some(EquipKind::Shield) || self.armor.is_none())
        {
            return Err(invalid(
                entry,
                shield,
                "shield",
                "requires left_hand and armor, without a weapon",
            ));
        }
        if let Some(armor) = &self.armor
            && !matches!(equip, Some(EquipKind::Wings | EquipKind::Shield))
        {
            return Err(invalid(entry, armor, "armor", "requires an armor slot or shield"));
        }
        if let Some(ammunition) = &self.ammunition
            && equip != Some(ammunition.get_ref().equip())
        {
            return Err(invalid(
                entry,
                ammunition,
                "ammunition",
                "requires the off hand of its weapon",
            ));
        }
        Ok(equip)
    }

    fn condition(
        &self,
        entry: (&Spanned<String>, &Source),
        equip: Option<EquipKind>,
    ) -> Result<Spanned<u8>, ContentError> {
        let mut present = self.conditions();
        let Some((field, value)) = present.next() else {
            return Ok(Spanned::new(self.client.span(), 1));
        };
        if let Some((other, duplicate)) = present.next() {
            return Err(invalid(
                entry,
                duplicate,
                other,
                "only one of durability, quantity and life is allowed",
            ));
        }
        if *value.get_ref() == 0 {
            return Err(invalid(entry, value, field, "must be positive"));
        }
        let compatible = match field {
            "quantity" => matches!(equip, None | Some(EquipKind::Arrow | EquipKind::Bolt)),
            "durability" => matches!(
                equip,
                Some(
                    EquipKind::OneHand
                        | EquipKind::Bow
                        | EquipKind::Crossbow
                        | EquipKind::Shield
                        | EquipKind::Wings
                        | EquipKind::Ring
                )
            ),
            _ => equip == Some(EquipKind::Raven),
        };
        if !compatible {
            return Err(invalid(entry, value, field, "incompatible with this equipment type"));
        }
        Ok(value.clone())
    }

    fn conditions(&self) -> impl Iterator<Item = (&'static str, &Spanned<u8>)> {
        [
            ("durability", self.durability.as_ref()),
            ("quantity", self.quantity.as_ref()),
            ("life", self.life.as_ref()),
        ]
        .into_iter()
        .filter_map(|(field, value)| Some((field, value?)))
    }

    fn upgrade(
        &self,
        entry: (&Spanned<String>, &Source),
        equip: Option<EquipKind>,
    ) -> Result<Option<&Upgrade>, ContentError> {
        let Some(upgrade) = &self.upgrade else {
            return Ok(None);
        };
        let rule = upgrade.get_ref();
        if self.client.get_ref().level.is_some()
            || !rule.profile.fits(equip, self.client.get_ref())
            || self.durability.is_none()
            || !(1..super::CLIENT_LEVELS).contains(&rule.max)
        {
            return Err(invalid(
                entry,
                upgrade,
                "upgrade",
                "needs a compatible profile, durability and an unfixed level with max 1–15",
            ));
        }
        Ok(Some(rule))
    }

    fn classes(
        &self,
        entry: (&Spanned<String>, &Source),
        classes: &[ClassData],
        needed: bool,
    ) -> Result<Vec<ClassRequirement>, ContentError> {
        match (needed, &self.classes) {
            (false, None) => Ok(Vec::new()),
            (false, Some(value)) => Err(invalid(entry, value, "classes", "requires equipment or teaches_skill")),
            (true, Some(value)) => match value.get_ref() {
                Classes::All(_) => Ok(classes
                    .iter()
                    .map(|class| ClassRequirement {
                        key: class.key.clone(),
                        promoted: false,
                    })
                    .collect()),
                Classes::Names(names) if !names.is_empty() => {
                    let names: Vec<_> = names
                        .iter()
                        .map(|name| Spanned::new(value.span(), name.clone()))
                        .collect();
                    requirements::resolve_names(entry.1, classes, &names)
                        .map_err(|error| class_error(entry.0.get_ref(), error))
                }
                Classes::Names(_) => Err(invalid(entry, value, "classes", "must name at least one class")),
            },
            (true, None) => Err(invalid(
                entry,
                entry.0,
                "classes",
                "equipment and scrolls require classes",
            )),
        }
    }

    fn options(
        &self,
        entry: (&Spanned<String>, &Source),
        equip: Option<EquipKind>,
    ) -> Result<Option<Spanned<Vec<Spanned<String>>>>, ContentError> {
        if equip.is_none()
            && let Some(record) = &self.options
        {
            return Err(invalid(entry, record, "options", "requires equipment"));
        }
        let names = self
            .options
            .as_ref()
            .map_or(&[][..], |record| record.get_ref().as_slice());
        let mut options = Vec::new();
        let mut seen = BTreeSet::new();
        for name in names {
            if !seen.insert(name.get_ref()) {
                return Err(invalid(
                    entry,
                    name,
                    "options",
                    &format!("duplicate option {:?}", name.get_ref()),
                ));
            }
            let option = named_option(name.get_ref(), equip, self.client.get_ref()).ok_or_else(|| {
                invalid(
                    entry,
                    name,
                    "options",
                    &format!("unsupported option {:?}", name.get_ref()),
                )
            })?;
            if option == OptionKind::Additional
                && options
                    .iter()
                    .any(|name: &Spanned<String>| name.get_ref() == option.key())
            {
                continue;
            }
            options.push(Spanned::new(name.span(), option.key().to_owned()));
        }
        let span = self.options.as_ref().map_or_else(|| entry.0.span(), Spanned::span);
        if let Some(grants) = &self.grants_skill
            && !options.iter().any(|name| name.get_ref() == OptionKind::Skill.key())
        {
            options.push(Spanned::new(grants.span(), OptionKind::Skill.key().to_owned()));
        }
        Ok((!options.is_empty()).then(|| Spanned::new(span, options)))
    }
}

fn class_error(key: &str, mut error: ContentError) -> ContentError {
    if let FileError::Invalid { reason, .. } = &mut error.0 {
        *reason = format!("item {key:?}: classes: {reason}");
    }
    error
}

fn named_option(name: &str, equip: Option<EquipKind>, client: &ClientRecord) -> Option<OptionKind> {
    match (name, equip) {
        (
            "luck",
            Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Crossbow | EquipKind::Shield | EquipKind::Wings),
        ) => Some(OptionKind::Luck),
        ("skill", Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Crossbow | EquipKind::Shield)) => {
            Some(OptionKind::Skill)
        }
        ("additional_damage", Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Crossbow | EquipKind::Wings))
        | ("additional_blocking", Some(EquipKind::Shield))
        | ("additional_life_recovery", Some(EquipKind::Wings)) => Some(OptionKind::Additional),
        ("excellent_weapon", Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Crossbow))
        | ("excellent_armor", Some(EquipKind::Shield)) => Some(OptionKind::Excellent),
        ("second_wings", _) if ProfileName::SecondWings.fits(equip, client) => Some(OptionKind::WingSpecial),
        _ => None,
    }
}

fn invalid<T>(
    (key, source): (&Spanned<String>, &Source),
    span: &Spanned<T>,
    field: &str,
    reason: &str,
) -> ContentError {
    source.wrong(span, format!("item {:?}: {field}: {reason}", key.get_ref()))
}
