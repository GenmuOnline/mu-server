use super::{CatalogError, DurabilityRules, EquipKind, ItemDefinition, ItemInstance, ItemProblem, OptionKind};

/// Requirements calculated for an individual item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemRequirements {
    /// Minimum character level.
    pub level: u32,
    /// Minimum strength.
    pub strength: u32,
    /// Minimum agility.
    pub agility: u32,
    /// Minimum vitality.
    pub vitality: u32,
    /// Minimum energy.
    pub energy: u32,
    /// Minimum command.
    pub command: u32,
}

/// Values derived from an instance and its current generation definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemAttributes {
    /// Requirements to equip the item.
    pub requirements: ItemRequirements,
    /// Durability of the item when fully repaired.
    pub max_durability: u16,
    /// Calculated minimum and maximum weapon damage, if applicable.
    pub damage: Option<[u32; 2]>,
    /// Calculated physical defense, if applicable.
    pub defense: Option<u32>,
    /// Calculated shield blocking.
    pub blocking: u32,
    /// Base weapon attack speed, if applicable.
    pub attack_speed: Option<u16>,
}

impl ItemDefinition {
    /// Recompute the item's attributes using the supplied generation rules.
    pub fn attributes(
        &self,
        instance: &ItemInstance,
        durability: &DurabilityRules,
    ) -> Result<ItemAttributes, CatalogError> {
        self.validate_instance(instance)?;
        let excellent = instance.options.contains_key(&OptionKind::Excellent);
        let upgrade = u32::from(instance.level);
        let base_level = u32::from(self.base_level);
        let max_durability = self.maximum_durability(durability, instance.level, excellent)?;
        Ok(ItemAttributes {
            requirements: self.requirements_at_level(instance, excellent),
            max_durability,
            damage: self.weapon.as_ref().map(|weapon| {
                let [min, max] = weapon.damage.map(u32::from);
                let excellent_bonus = stat_bonus(min, base_level, excellent);
                [min, max].map(|value| upgraded_stat(value, upgrade, excellent_bonus))
            }),
            defense: self
                .defense
                .map(|defense| defense_at_level(u32::from(defense), self, upgrade, excellent)),
            blocking: upgraded_stat(
                u32::from(self.blocking),
                upgrade,
                stat_bonus(u32::from(self.blocking), base_level, excellent),
            ),
            attack_speed: self.weapon.as_ref().map(|weapon| weapon.attack_speed),
        })
    }

    pub(super) fn maximum_durability(
        &self,
        rules: &DurabilityRules,
        level: u8,
        excellent: bool,
    ) -> Result<u16, CatalogError> {
        if self.durability == 0 {
            return Ok(0);
        }
        let bonus = self.upgrade_profile.map_or_else(
            || {
                if self.equip == Some(EquipKind::Wings) {
                    0
                } else {
                    rules.excellent_bonus
                }
            },
            |profile| profile.excellent_durability_bonus,
        );
        let excellent_bonus = if excellent { bonus } else { 0 };
        durability_with_bonus(rules, self.durability, level, excellent_bonus)
            .ok_or_else(|| self.error(ItemProblem::InvalidLevel))
    }

    pub(super) fn durability_limit(
        &self,
        rules: &DurabilityRules,
        level: u8,
        excellent: bool,
    ) -> Result<u16, CatalogError> {
        if self.durability == 0
            || matches!(
                self.equip,
                None | Some(EquipKind::Arrow | EquipKind::Bolt | EquipKind::Raven)
            )
        {
            return Ok(u16::from(u8::MAX));
        }
        self.maximum_durability(rules, level, excellent)
    }

    /// Calculate only the current equip requirements.
    pub fn requirements(&self, instance: &ItemInstance) -> Result<ItemRequirements, CatalogError> {
        self.validate_instance(instance)?;
        Ok(self.requirements_at_level(instance, instance.options.contains_key(&OptionKind::Excellent)))
    }

    fn requirements_at_level(&self, instance: &ItemInstance, excellent: bool) -> ItemRequirements {
        let base = &self.requirements;
        let upgrade = u32::from(instance.level);
        let level_per_upgrade = self.upgrade_profile.map_or_else(
            || if self.equip == Some(EquipKind::Wings) { 5 } else { 4 },
            |profile| u32::from(profile.required_levels_per_upgrade),
        );
        let effective_level = u64::from(self.base_level) + 25 * u64::from(excellent);
        let physical_level = effective_level + u64::from(upgrade * 3);
        let level = if base.level == 0 {
            0
        } else {
            u32::from(base.level) + upgrade * level_per_upgrade + 20 * u32::from(excellent)
        };
        let energy = if base.energy == 0 {
            0
        } else {
            let energy_level = effective_level + u64::from(upgrade * 4);
            narrow_requirement(u64::from(base.energy) * energy_level * 3 / 10 + 20)
        };
        let strength_option = u32::from(instance.options.get(&OptionKind::Additional).copied().unwrap_or(0)) * 4;
        ItemRequirements {
            level,
            strength: scaled_requirement(base.strength, physical_level) + strength_option,
            agility: scaled_requirement(base.agility, physical_level),
            vitality: u32::from(base.vitality),
            energy,
            command: u32::from(base.command),
        }
    }
}

pub(super) fn durability_with_bonus(rules: &DurabilityRules, base: u8, level: u8, excellent_bonus: u8) -> Option<u16> {
    let normal_bonus = *rules.normal_bonus.get(usize::from(level))?;
    Some(u16::from(base) + u16::from(normal_bonus) + u16::from(excellent_bonus))
}

pub(super) fn scaled_requirement(coefficient: u16, effective_level: u64) -> u32 {
    if coefficient == 0 {
        return 0;
    }
    narrow_requirement(u64::from(coefficient) * effective_level / 100 * 3 + 20)
}

fn narrow_requirement(requirement: u64) -> u32 {
    u32::try_from(requirement).unwrap_or(u32::MAX)
}

fn defense_at_level(base: u32, definition: &ItemDefinition, upgrade: u32, excellent: bool) -> u32 {
    if base == 0 {
        return 0;
    }
    let base_level = u32::from(definition.base_level);
    let excellent_bonus = if excellent && base_level > 0 && definition.equip != Some(EquipKind::Wings) {
        base * 12 / base_level + base_level / 5 + 4
    } else {
        0
    };
    match definition.equip {
        Some(EquipKind::Shield) => base + upgrade,
        equip => {
            let defense_per_upgrade = definition.upgrade_profile.map_or_else(
                || if equip == Some(EquipKind::Wings) { 2 } else { 3 },
                |profile| u32::from(profile.defense_per_upgrade),
            );
            base + upgrade * defense_per_upgrade + high_level_bonus(upgrade) + excellent_bonus
        }
    }
}

fn stat_bonus(base: u32, base_level: u32, excellent: bool) -> u32 {
    if excellent && base_level > 0 {
        base * 25 / base_level + 5
    } else {
        0
    }
}

fn upgraded_stat(base: u32, upgrade: u32, excellent_bonus: u32) -> u32 {
    if base == 0 {
        0
    } else {
        base + upgrade * 3 + high_level_bonus(upgrade) + excellent_bonus
    }
}

fn high_level_bonus(upgrade: u32) -> u32 {
    (upgrade * 2).saturating_sub(19)
}
