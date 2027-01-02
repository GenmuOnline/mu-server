//! Item definitions, instances and compatibility checks for shared inventories.

mod attributes;
#[cfg(test)]
mod attributes_tests;
mod named_options;

pub use attributes::{ItemAttributes, ItemRequirements};
pub use named_options::NamedOptionError;
use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::ClassKey;
use crate::skills::SkillKey;

/// Stable name used by game rules and persistence.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemKey(pub String);

/// Item identity as represented by one client profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientItem {
    /// Client item group.
    pub group: u8,
    /// Item number within the group.
    pub number: u8,
    /// Fixed client level for an identity variant, irrespective of upgrades.
    pub level: Option<u8>,
}

/// The equipment rules that apply to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipKind {
    /// One-handed weapon.
    OneHand,
    /// Bow with an arrow slot in the opposite hand.
    Bow,
    /// Ammunition for a bow.
    Arrow,
    /// Crossbow with a bolt slot in the opposite hand.
    Crossbow,
    /// Ammunition for a crossbow.
    Bolt,
    /// Off-hand shield.
    Shield,
    /// Wings or a cape worn in the wing slot.
    Wings,
    /// Dark Lord's off-hand companion.
    Raven,
    /// A ring worn on either finger.
    Ring,
}

/// A character class eligible to equip an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassRequirement {
    /// Base class identity.
    pub key: ClassKey,
    /// Whether the class must have completed its advancement.
    pub promoted: bool,
}

/// Unscaled requirements from a definition.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Requirements {
    /// Required character level before upgrades.
    pub level: u16,
    /// Strength coefficient.
    pub strength: u16,
    /// Agility coefficient.
    pub agility: u16,
    /// Vitality coefficient.
    pub vitality: u16,
    /// Energy coefficient.
    pub energy: u16,
    /// Command coefficient.
    pub command: u16,
}

/// Base weapon attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weapon {
    /// Minimum and maximum damage.
    pub damage: [u16; 2],
    /// Attack speed.
    pub attack_speed: u16,
}

/// Options supported by the catalog's item rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OptionKind {
    /// An item's built-in skill.
    Skill,
    /// Luck.
    Luck,
    /// Additional attack or defense, depending on equipment.
    Additional,
    /// Excellent property flags.
    Excellent,
    /// Second-wing property flags.
    WingSpecial,
}

/// Generation bonuses applied by upgrade level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DurabilityRules {
    /// Bonus for levels 0 through 15.
    pub normal_bonus: [u8; 16],
    /// Bonus for excellent items when eligible.
    pub excellent_bonus: u8,
}

/// Attribute increments selected by an item's upgrade profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpgradeProfile {
    /// Character levels added per upgrade when the item has a level requirement.
    pub required_levels_per_upgrade: u8,
    /// Base defense added per upgrade.
    pub defense_per_upgrade: u8,
    /// Extra durability for excellent items.
    pub excellent_durability_bonus: u8,
    /// Percentage points of wing damage added per upgrade.
    pub damage_increase_percent: u8,
    /// Percentage points of wing absorption added per upgrade.
    pub damage_absorb_percent: u8,
}

/// What an item is, before applying instance values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemDefinition {
    /// Stable definition name.
    pub key: ItemKey,
    /// Representation of this identity sent to the client.
    pub client: ClientItem,
    /// Width and height of the item's footprint.
    pub size: [u8; 2],
    /// Durability before applying upgrade or excellent bonuses.
    pub durability: u8,
    /// Item level used by attribute formulas.
    pub base_level: u16,
    /// Class-independent base requirements.
    pub requirements: Requirements,
    /// Classes permitted to equip the item, or to learn from it.
    pub classes: Vec<ClassRequirement>,
    /// Equipment placement rules, if the item can be equipped.
    pub equip: Option<EquipKind>,
    /// Weapon attributes, if any.
    pub weapon: Option<Weapon>,
    /// Base defense.
    pub defense: Option<u16>,
    /// Base blocking rate.
    pub blocking: u16,
    /// Highest permitted upgrade.
    pub max_level: u8,
    /// Upgrade increments configured for this item.
    pub upgrade_profile: Option<UpgradeProfile>,
    /// Allowed options for an instance of this definition.
    pub options: BTreeSet<OptionKind>,
    /// Ice, poison, lightning and fire resistance per upgrade level.
    pub resistance: [u8; 4],
    /// What the item does with a skill, if anything.
    pub skill: Option<ItemSkill>,
}

/// An item's tie to a skill: gear gives it while worn, a scroll or orb teaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemSkill {
    /// A worn copy with the skill option gives it.
    Grants(SkillKey),
    /// Using the item teaches it and spends the item.
    Teaches(SkillKey),
}

/// Mutable attributes of an item instance, independent of ownership and placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemInstance {
    /// Stable catalog reference.
    pub definition: ItemKey,
    /// Upgrade level.
    pub level: u8,
    /// Current durability, life or quantity.
    pub durability: u8,
    /// Present item options and their grades.
    pub options: BTreeMap<OptionKind, u8>,
}

/// Validated item definitions and their client representations.
#[derive(Debug, Clone)]
pub struct ItemCatalog {
    durability: DurabilityRules,
    definitions: BTreeMap<String, ItemDefinition>,
    client: BTreeMap<[u8; 3], ItemKey>,
}

/// An item cannot be described or used by a catalog.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("item {key:?}: {problem}")]
pub struct CatalogError {
    /// Affected definition.
    pub key: ItemKey,
    /// Reason for the rejection.
    pub problem: ItemProblem,
}

/// Reason an item was rejected in a catalog operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ItemProblem {
    /// A key cannot be stored as an item definition name.
    #[error("invalid item key")]
    InvalidKey,
    /// A definition name was repeated.
    #[error("duplicate item")]
    Duplicate,
    /// Two item definitions map to the same client identity.
    #[error("ambiguous client representation")]
    AmbiguousClient,
    /// A definition is absent from this catalog.
    #[error("unknown definition")]
    UnknownDefinition,
    /// The upgrade level is invalid for the definition.
    #[error("invalid upgrade level")]
    InvalidLevel,
    /// The current condition of equipment exceeds its fully repaired condition.
    #[error("current durability {current} exceeds maximum {maximum}")]
    InvalidDurability {
        /// Persisted condition.
        current: u8,
        /// Fully repaired condition under the catalog rules.
        maximum: u16,
    },
    /// An allowed level or option can produce a maximum beyond the client byte.
    #[error("maximum durability {0} exceeds the client limit 255")]
    DurabilityOutOfRange(u16),
    /// A previously accepted durability no longer fits the replacement definition or rules.
    #[error("maximum durability at level {level} with excellent={excellent} fell from {previous} to {maximum}")]
    ChangedDurability {
        /// Affected upgrade level.
        level: u8,
        /// Whether an excellent option is present.
        excellent: bool,
        /// Former maximum.
        previous: u16,
        /// Replacement maximum.
        maximum: u16,
    },
    /// The option or its grade is invalid for the definition.
    #[error("invalid option {0:?}")]
    InvalidOption(OptionKind),
    /// An item's footprint has changed.
    #[error("size changed")]
    ChangedGeometry,
    /// An item's representation has changed.
    #[error("client representation changed")]
    ChangedRepresentation,
    /// The catalog can no longer describe previously accepted instances.
    #[error("previous instance rules are no longer supported")]
    ChangedInstanceRules,
}

impl ItemDefinition {
    /// The skill using this item teaches.
    pub fn taught_skill(&self) -> Option<&SkillKey> {
        match &self.skill {
            Some(ItemSkill::Teaches(key)) => Some(key),
            _ => None,
        }
    }

    /// The skill a worn copy gives.
    pub fn granted_skill(&self) -> Option<&SkillKey> {
        match &self.skill {
            Some(ItemSkill::Grants(key)) => Some(key),
            _ => None,
        }
    }

    /// Checks that an instance refers to this definition and uses its allowed levels and options.
    pub fn validate_instance(&self, item: &ItemInstance) -> Result<(), CatalogError> {
        if self.key != item.definition {
            return Err(self.error(ItemProblem::UnknownDefinition));
        }
        if item.level > self.max_level {
            return Err(self.error(ItemProblem::InvalidLevel));
        }
        if item.options.contains_key(&OptionKind::Excellent) && item.options.contains_key(&OptionKind::WingSpecial) {
            return Err(self.error(ItemProblem::InvalidOption(OptionKind::WingSpecial)));
        }
        for (&option, &grade) in &item.options {
            if !self.options.contains(&option) || !option.valid_grade(grade) {
                return Err(self.error(ItemProblem::InvalidOption(option)));
            }
        }
        Ok(())
    }

    fn error(&self, problem: ItemProblem) -> CatalogError {
        CatalogError {
            key: self.key.clone(),
            problem,
        }
    }

    fn check_geometry(&self, previous: &Self) -> Result<(), CatalogError> {
        if self.size != previous.size {
            return Err(self.error(ItemProblem::ChangedGeometry));
        }
        if self.client != previous.client {
            return Err(self.error(ItemProblem::ChangedRepresentation));
        }
        Ok(())
    }
}

impl OptionKind {
    /// Stable option name used by content and persistence.
    pub fn key(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::Luck => "luck",
            Self::Additional => "additional",
            Self::Excellent => "excellent",
            Self::WingSpecial => "wing_special",
        }
    }

    /// Looks up an option by its stable name.
    pub fn from_key(key: &str) -> Option<Self> {
        [
            Self::Skill,
            Self::Luck,
            Self::Additional,
            Self::Excellent,
            Self::WingSpecial,
        ]
        .into_iter()
        .find(|option| option.key() == key)
    }

    fn valid_grade(self, grade: u8) -> bool {
        grade != 0
            && match self {
                Self::Skill | Self::Luck => grade == 1,
                Self::Additional => grade <= 7,
                Self::Excellent => grade <= 0x3f,
                Self::WingSpecial => grade & !0x27 == 0,
            }
    }
}

impl ItemCatalog {
    /// Creates an empty catalog with the generation's durability rules.
    pub fn new(durability: DurabilityRules) -> Self {
        Self {
            durability,
            definitions: BTreeMap::new(),
            client: BTreeMap::new(),
        }
    }

    /// Returns the bonuses used to validate and calculate instance durability.
    pub fn durability_rules(&self) -> &DurabilityRules {
        &self.durability
    }

    /// Registers an item if its key can be persisted and its identity is unambiguous.
    pub fn insert(&mut self, item: ItemDefinition) -> Result<(), CatalogError> {
        let mut key = item.key.0.bytes();
        if !key.next().is_some_and(|first| first.is_ascii_lowercase())
            || !key.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(item.error(ItemProblem::InvalidKey));
        }
        if self.definitions.contains_key(&item.key.0) {
            return Err(item.error(ItemProblem::Duplicate));
        }
        if item.client.level.is_some() && item.max_level != 0 {
            return Err(item.error(ItemProblem::InvalidLevel));
        }
        let excellent = item.options.contains(&OptionKind::Excellent);
        for level in 0..=item.max_level {
            let maximum = item.maximum_durability(&self.durability, level, excellent)?;
            if maximum > u16::from(u8::MAX) {
                return Err(item.error(ItemProblem::DurabilityOutOfRange(maximum)));
            }
        }
        let levels = item.client.level.map_or(0..=item.max_level, |fixed| fixed..=fixed);
        let keys = levels.map(|level| [item.client.group, item.client.number, level]);
        if keys.clone().any(|key| self.client.contains_key(&key)) {
            return Err(item.error(ItemProblem::AmbiguousClient));
        }
        for key in keys {
            self.client.insert(key, item.key.clone());
        }
        self.definitions.insert(item.key.0.clone(), item);
        Ok(())
    }

    /// Iterates over the definitions in stable key order.
    pub fn definitions(&self) -> impl Iterator<Item = &ItemDefinition> {
        self.definitions.values()
    }

    /// Finds a definition by stable name.
    pub fn get(&self, name: &str) -> Option<&ItemDefinition> {
        self.definitions.get(name)
    }

    /// Finds the definition identified by the client's group, number and level.
    pub fn from_client(&self, group: u8, number: u8, level: u8) -> Option<&ItemDefinition> {
        let key = self.client.get(&[group, number, level])?;
        self.get(&key.0)
    }

    /// Looks up and validates an instance's definition, upgrade, options and repair durability.
    pub fn validate_instance(&self, item: &ItemInstance) -> Result<&ItemDefinition, CatalogError> {
        let definition = self.require(&item.definition)?;
        definition.validate_instance(item)?;
        let excellent = item.options.contains_key(&OptionKind::Excellent);
        let maximum = definition.durability_limit(&self.durability, item.level, excellent)?;
        if u16::from(item.durability) > maximum {
            return Err(definition.error(ItemProblem::InvalidDurability {
                current: item.durability,
                maximum,
            }));
        }
        Ok(definition)
    }

    /// Checks that this catalog supports every existing item shape and instance accepted by another.
    pub fn check_compatible_with(&self, previous: &Self) -> Result<(), CatalogError> {
        for old in previous.definitions.values() {
            let new = self.require(&old.key)?;
            new.check_geometry(old)?;
            if new.max_level < old.max_level || !new.options.is_superset(&old.options) {
                return Err(new.error(ItemProblem::ChangedInstanceRules));
            }
            self.check_durability_compatibility(new, previous, old)?;
        }
        Ok(())
    }

    /// Checks authoritative items against both catalogs before opening or replacing a shared container.
    pub fn validate_shared_container<'a>(
        &self,
        previous: &Self,
        items: impl IntoIterator<Item = &'a ItemInstance>,
    ) -> Result<(), CatalogError> {
        for item in items {
            let old = previous.validate_instance(item)?;
            let current = self.validate_instance(item)?;
            current.check_geometry(old)?;
        }
        Ok(())
    }

    fn check_durability_compatibility(
        &self,
        new: &ItemDefinition,
        previous: &Self,
        old: &ItemDefinition,
    ) -> Result<(), CatalogError> {
        let excellent_allowed = old.options.contains(&OptionKind::Excellent);
        for (level, excellent) in (0..=old.max_level)
            .flat_map(|level| std::iter::once((level, false)).chain(excellent_allowed.then_some((level, true))))
        {
            let previous_limit = old.durability_limit(&previous.durability, level, excellent)?;
            let maximum = new.durability_limit(&self.durability, level, excellent)?;
            if maximum < previous_limit {
                return Err(new.error(ItemProblem::ChangedDurability {
                    level,
                    excellent,
                    previous: previous_limit,
                    maximum,
                }));
            }
        }
        Ok(())
    }

    fn require(&self, key: &ItemKey) -> Result<&ItemDefinition, CatalogError> {
        self.get(&key.0).ok_or_else(|| CatalogError {
            key: key.clone(),
            problem: ItemProblem::UnknownDefinition,
        })
    }
}
