use game::items::{CatalogError, DurabilityRules, EquipKind, UpgradeProfile};
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpgradeFile {
    normal_bonus: Spanned<[u8; 16]>,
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
            normal_bonus: *self.normal_bonus.get_ref(),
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

    pub(super) fn overflow_error(
        &self,
        source: &Source,
        name: ProfileName,
        maximum_without_excellent: u16,
        error: &CatalogError,
    ) -> ContentError {
        if maximum_without_excellent > u16::from(u8::MAX) {
            source.wrong(&self.normal_bonus, format!("normal_bonus: {error}"))
        } else {
            let profile = self.record(name);
            source.wrong(
                &profile.excellent_durability_bonus,
                format!("excellent_durability_bonus with normal_bonus: {error}"),
            )
        }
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
    pub(super) fn fits(self, equip: Option<EquipKind>) -> bool {
        match self {
            Self::Standard => matches!(equip, Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Shield)),
            Self::FirstWings | Self::SecondWings | Self::Cape => equip == Some(EquipKind::Wings),
        }
    }
}
