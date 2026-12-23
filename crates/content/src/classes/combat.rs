use std::num::NonZeroU16;

use game::CombatRules;
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

/// The `[class.combat]` table.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CombatRecord {
    damage_uses_agility: bool,
    damage_divisors: [NonZeroU16; 2],
    defense_agility_divisor: NonZeroU16,
    dodge_agility_divisor: NonZeroU16,
    attack_speed_agility_divisor: NonZeroU16,
    magic_speed_agility_divisor: NonZeroU16,
    #[serde(default)]
    interval_uses_magic_speed: bool,
    dual_wield_percent: Option<u16>,
    #[serde(default = "helm_slot")]
    set_first_slot: u8,
    #[serde(default)]
    set_numbers: Vec<u8>,
}

fn helm_slot() -> u8 {
    2
}

impl CombatRecord {
    /// Rejects coefficients the calculation cannot give a meaning to.
    pub(super) fn rules(source: &Source, table: &Spanned<Self>) -> Result<CombatRules, ContentError> {
        let record = table.get_ref().clone();
        if record.damage_divisors[0] < record.damage_divisors[1] {
            return Err(source.wrong(table, "damage_divisors would put the minimum damage above the maximum"));
        }
        if record
            .dual_wield_percent
            .is_some_and(|share| !(1..=100).contains(&share))
        {
            return Err(source.wrong(table, "dual_wield_percent must be from 1 to 100"));
        }
        if !matches!(record.set_first_slot, 2 | 3) {
            return Err(source.wrong(table, "set_first_slot must be 2 (helm) or 3 (armor)"));
        }
        Ok(record.into())
    }
}

impl From<CombatRecord> for CombatRules {
    fn from(record: CombatRecord) -> Self {
        Self {
            damage_uses_agility: record.damage_uses_agility,
            damage_divisors: record.damage_divisors,
            defense_agility_divisor: record.defense_agility_divisor,
            dodge_agility_divisor: record.dodge_agility_divisor,
            attack_speed_agility_divisor: record.attack_speed_agility_divisor,
            magic_speed_agility_divisor: record.magic_speed_agility_divisor,
            interval_uses_magic_speed: record.interval_uses_magic_speed,
            dual_wield_percent: record.dual_wield_percent,
            set_first_slot: record.set_first_slot,
            set_numbers: record.set_numbers,
        }
    }
}
