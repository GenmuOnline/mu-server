use game::items::{DurabilityRules, EquipKind, UpgradeProfile};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpgradeFile {
    normal_bonus: [u8; 16],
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
    excellent_durability_bonus: u8,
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
            normal_bonus: self.normal_bonus,
            excellent_bonus: self.profiles.standard.excellent_durability_bonus,
        }
    }

    pub(super) fn profile(&self, name: ProfileName) -> UpgradeProfile {
        let profile = match name {
            ProfileName::Standard => &self.profiles.standard,
            ProfileName::FirstWings => &self.profiles.first_wings,
            ProfileName::SecondWings => &self.profiles.second_wings,
            ProfileName::Cape => &self.profiles.cape,
        };
        UpgradeProfile {
            required_levels_per_upgrade: profile.required_levels_per_upgrade,
            defense_per_upgrade: profile.defense_per_upgrade,
            excellent_durability_bonus: profile.excellent_durability_bonus,
            damage_increase_percent: profile.damage_increase_percent.unwrap_or_default(),
            damage_absorb_percent: profile.damage_absorb_percent.unwrap_or_default(),
        }
    }
}

impl ProfileName {
    pub(super) fn fits(self, equip: Option<EquipKind>) -> bool {
        match self {
            Self::Standard => matches!(equip, Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Shield)),
            Self::FirstWings | Self::SecondWings | Self::Cape => equip == Some(EquipKind::Wings),
        }
    }
}
