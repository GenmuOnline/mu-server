use std::collections::BTreeMap;

use super::{CatalogError, EquipKind, ItemDefinition, ItemInstance, OptionKind};

const WEAPON: [&str; 6] = [
    "excellent_mana_per_kill",
    "excellent_life_per_kill",
    "excellent_attack_speed",
    "excellent_damage_percent",
    "excellent_damage_by_level",
    "excellent_rate",
];

const ARMOR: [&str; 6] = [
    "excellent_zen",
    "excellent_blocking",
    "excellent_reflect",
    "excellent_damage_reduction",
    "excellent_maximum_mana",
    "excellent_maximum_life",
];

const WINGS: [&str; 3] = ["wing_maximum_life", "wing_maximum_mana", "wing_ignore_defense"];
const WING_DAMAGE: u8 = 0x20;
const WING_DAMAGE_SELECTION: &str = "wing_additional_damage_selected";

/// A persisted option cannot be interpreted for its item's definition.
#[derive(Debug, thiserror::Error)]
#[error("incompatible, unknown or duplicate option {0:?}")]
pub struct NamedOptionError(String);

impl ItemDefinition {
    /// Expand an instance's options into stable names with one rank per row.
    pub fn named_options(&self, item: &ItemInstance) -> Result<Vec<(&'static str, u8)>, CatalogError> {
        self.validate_instance(item)?;
        let mut rows = Vec::new();
        let wing = item.options.get(&OptionKind::WingSpecial).copied().unwrap_or_default();
        if wing & WING_DAMAGE != 0 && !item.options.contains_key(&OptionKind::Additional) {
            rows.push((WING_DAMAGE_SELECTION, 1));
        }
        for (&kind, &rank) in &item.options {
            match kind {
                OptionKind::Skill | OptionKind::Luck => rows.push((kind.key(), rank)),
                OptionKind::Additional => rows.push((self.additional_name(wing), rank)),
                OptionKind::Excellent => rows.extend(named_flags(self.excellent_names(), rank)),
                OptionKind::WingSpecial => rows.extend(named_flags(&WINGS, rank)),
            }
        }
        Ok(rows)
    }

    /// Read stable option names into the option groups consumed by the game.
    pub fn read_named_options<'a>(
        &self,
        rows: impl IntoIterator<Item = (&'a str, u8)>,
    ) -> Result<BTreeMap<OptionKind, u8>, NamedOptionError> {
        let mut options = BTreeMap::new();
        for (name, rank) in rows {
            self.read_named_option(&mut options, name, rank)
                .ok_or_else(|| NamedOptionError(name.to_owned()))?;
        }
        Ok(options)
    }

    fn read_named_option(&self, options: &mut BTreeMap<OptionKind, u8>, name: &str, rank: u8) -> Option<()> {
        let (kind, value) = match name {
            "skill" => (OptionKind::Skill, rank),
            "luck" => (OptionKind::Luck, rank),
            "additional_damage" if self.equip == Some(EquipKind::Wings) => {
                self.add_flag(options, OptionKind::WingSpecial, WING_DAMAGE)?;
                (OptionKind::Additional, rank)
            }
            WING_DAMAGE_SELECTION if rank == 1 && !options.contains_key(&OptionKind::Additional) => {
                return self.add_flag(options, OptionKind::WingSpecial, WING_DAMAGE);
            }
            additional
                if additional == self.additional_name(0)
                    && options
                        .get(&OptionKind::WingSpecial)
                        .is_none_or(|mask| mask & WING_DAMAGE == 0) =>
            {
                (OptionKind::Additional, rank)
            }
            flag if rank == 1 => {
                if let Some(bit) = flag_mask(&WINGS, flag) {
                    return self.add_flag(options, OptionKind::WingSpecial, bit);
                }
                return self.add_flag(options, OptionKind::Excellent, flag_mask(self.excellent_names(), flag)?);
            }
            _ => return None,
        };
        (self.options.contains(&kind) && kind.valid_grade(value) && options.insert(kind, value).is_none()).then_some(())
    }

    fn add_flag(&self, options: &mut BTreeMap<OptionKind, u8>, kind: OptionKind, mask: u8) -> Option<()> {
        let incompatible = if kind == OptionKind::Excellent {
            OptionKind::WingSpecial
        } else {
            OptionKind::Excellent
        };
        if !self.options.contains(&kind) || options.contains_key(&incompatible) {
            return None;
        }
        let flags = options.entry(kind).or_default();
        if *flags & mask != 0 {
            return None;
        }
        *flags |= mask;
        Some(())
    }

    fn additional_name(&self, wing: u8) -> &'static str {
        match self.equip {
            Some(EquipKind::Shield) => "additional_blocking",
            Some(EquipKind::Wings) if wing & WING_DAMAGE == 0 => "additional_life_recovery",
            _ => "additional_damage",
        }
    }

    fn excellent_names(&self) -> &'static [&'static str] {
        match self.equip {
            Some(EquipKind::Shield) => &ARMOR,
            _ => &WEAPON,
        }
    }
}

fn named_flags(names: &[&'static str], mask: u8) -> impl Iterator<Item = (&'static str, u8)> {
    (0..)
        .zip(names.iter().copied())
        .filter_map(move |(bit, name)| (mask & (1 << bit) != 0).then_some((name, 1)))
}

fn flag_mask(names: &[&str], flag: &str) -> Option<u8> {
    names.iter().position(|name| *name == flag).map(|bit| 1 << bit)
}
