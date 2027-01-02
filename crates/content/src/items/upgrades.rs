use game::items::{DurabilityRules, EquipKind, UpgradeProfile};
use serde::Deserialize;
use toml::Spanned;

use super::ClientRecord;
use crate::{Source, diagnostic_path, line_at};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpgradeFile {
    normal_bonus: Spanned<[Spanned<u8>; 16]>,
    profiles: Profiles,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profiles {
    standard: Profile,
    first_wings: Profile,
    second_wings: Profile,
    cape: Profile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    required_levels_per_upgrade: u8,
    defense_per_upgrade: u8,
    excellent_durability_bonus: Spanned<u8>,
    damage_increase_percent: Option<u8>,
    damage_absorb_percent: Option<u8>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ProfileName {
    Standard,
    FirstWings,
    SecondWings,
    Cape,
}

impl UpgradeFile {
    pub(super) fn durability(&self) -> DurabilityRules {
        DurabilityRules {
            normal_bonus: self.normal_bonus.get_ref().each_ref().map(|value| *value.get_ref()),
            excellent_bonus: *self.profiles.standard.excellent_durability_bonus.get_ref(),
        }
    }

    pub(super) fn profile(&self, name: ProfileName) -> UpgradeProfile {
        let profile = self.record(name);
        UpgradeProfile {
            required_levels_per_upgrade: profile.required_levels_per_upgrade,
            defense_per_upgrade: profile.defense_per_upgrade,
            excellent_durability_bonus: *profile.excellent_durability_bonus.get_ref(),
            damage_increase_percent: profile.damage_increase_percent.unwrap_or_default(),
            damage_absorb_percent: profile.damage_absorb_percent.unwrap_or_default(),
        }
    }

    pub(super) fn durability_terms(
        &self,
        source: &Source,
        name: ProfileName,
        normal_bonus: u16,
        excellent_bonus: u8,
    ) -> String {
        let path = diagnostic_path(&source.path);
        let line = |offset| line_at(source.text.as_bytes(), offset);
        // Insertion stops at the first level whose bonus produces the reported maximum.
        let entry = self
            .normal_bonus
            .get_ref()
            .iter()
            .enumerate()
            .find(|(_, value)| u16::from(*value.get_ref()) == normal_bonus);
        let normal = match entry {
            Some((level, value)) => format!(
                "{path}:{}: normal_bonus[{level}] = {normal_bonus}",
                line(value.span().start)
            ),
            None => format!(
                "{path}:{}: normal_bonus = {normal_bonus}",
                line(self.normal_bonus.span().start)
            ),
        };
        if excellent_bonus == 0 {
            return normal;
        }
        let excellent = &self.record(name).excellent_durability_bonus;
        format!(
            "{normal}; {path}:{}: excellent_durability_bonus = {excellent_bonus}",
            line(excellent.span().start)
        )
    }

    fn record(&self, name: ProfileName) -> &Profile {
        match name {
            ProfileName::Standard => &self.profiles.standard,
            ProfileName::FirstWings => &self.profiles.first_wings,
            ProfileName::SecondWings => &self.profiles.second_wings,
            ProfileName::Cape => &self.profiles.cape,
        }
    }
}

impl ProfileName {
    pub(super) fn fits(self, equip: Option<EquipKind>, client: &ClientRecord) -> bool {
        match self {
            Self::Standard => matches!(
                equip,
                Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Crossbow | EquipKind::Shield)
            ),
            Self::FirstWings => equip == Some(EquipKind::Wings) && matches!((client.group, client.number), (12, 0..=2)),
            Self::SecondWings => {
                equip == Some(EquipKind::Wings) && matches!((client.group, client.number), (12, 3..=6))
            }
            Self::Cape => equip == Some(EquipKind::Wings) && (client.group, client.number) == (13, 30),
        }
    }
}
