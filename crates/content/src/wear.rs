use std::num::{NonZeroU8, NonZeroU16};
use std::path::Path;

use game::ClassKey;
use game::durability::{FractionalRate, RepairRules, WearRules};
use serde::Deserialize;

use crate::Reader;
use crate::{ContentError, FileError};

/// The wear and repair numbers of a generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WearSettings {
    /// How equipment loses durability.
    pub wear: WearRules,
    /// What a repair costs.
    pub repair: RepairRules,
    /// NPC classes whose open window allows repairing.
    pub repairers: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    wear: WearRecord,
    repair: RepairRecord,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WearRecord {
    normal_weapon_limit: u32,
    bow_limit: u32,
    staff_limit: u32,
    armor_limit: u32,
    periodic_limit: u32,
    periodic_points: Option<u32>,
    periodic_interval: NonZeroU8,
    shield_factor: u32,
    armor_factors: Vec<(String, u32)>,
    companion_wear: [RateRecord; 4],
    transformation_wear: RateRecord,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct RateRecord {
    multiplier: u16,
    divisors: [NonZeroU16; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepairRecord {
    price_cap: u32,
    broken_percent: u32,
    self_surcharge_percent: u32,
    self_minimum_level: u16,
    repairers: Vec<u16>,
}

// A generation without the file has no wear and no repair.
pub(crate) fn load(files: &mut Reader, content: &Path) -> Result<Option<WearSettings>, ContentError> {
    let source = match files.open(content.join("wear.toml")) {
        Ok(source) => source,
        Err(ContentError(FileError::Read { source, .. })) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let File { wear, repair } = source.parse()?;
    let rate = |record: RateRecord| FractionalRate {
        multiplier: record.multiplier,
        divisors: record.divisors,
    };
    let armor_factors = wear
        .armor_factors
        .into_iter()
        .map(|(class, factor)| (ClassKey(class), factor));
    Ok(Some(WearSettings {
        wear: WearRules {
            normal_weapon_limit: wear.normal_weapon_limit,
            bow_limit: wear.bow_limit,
            staff_limit: wear.staff_limit,
            armor_limit: wear.armor_limit,
            periodic_limit: wear.periodic_limit,
            periodic_points: wear.periodic_points.unwrap_or(1),
            periodic_interval: wear.periodic_interval,
            shield_factor: wear.shield_factor,
            armor_factors: armor_factors.collect(),
            companion_wear: wear.companion_wear.map(rate),
            transformation_wear: rate(wear.transformation_wear),
        },
        repair: RepairRules {
            price_cap: repair.price_cap,
            broken_percent: repair.broken_percent,
            self_surcharge_percent: repair.self_surcharge_percent,
            self_minimum_level: repair.self_minimum_level,
        },
        repairers: repair.repairers,
    }))
}
