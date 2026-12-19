use std::collections::BTreeSet;

use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

/// VIP packages available in this world.
#[derive(Debug, Default)]
pub struct VipCatalog {
    packages: Vec<VipPackage>,
    experience_stacking: Stacking,
    item_drop_stacking: Stacking,
}

/// Effects assigned to a stable account entitlement.
#[derive(Debug)]
pub struct VipPackage {
    /// Stable entitlement key.
    pub key: String,
    /// Operator-facing package name.
    pub name: String,
    /// Additional experience as a percentage.
    pub experience_bonus_percent: u32,
    /// Additional item drop probability as a percentage.
    pub item_drop_bonus_percent: u32,
    /// Whether simultaneous grants of this package are permitted.
    pub allow_overlap: bool,
}

/// Resolved percentage bonuses from active packages.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct VipBonuses {
    /// Additional experience as a percentage.
    pub experience_bonus_percent: u32,
    /// Additional item drop probability as a percentage.
    pub item_drop_bonus_percent: u32,
}

impl VipCatalog {
    /// Finds a package by its stable entitlement key.
    pub fn package(&self, key: &str) -> Option<&VipPackage> {
        self.packages.iter().find(|package| package.key == key)
    }

    /// Resolves active entitlements using each effect rule. Each pair contains the package key
    /// and whether the grant was explicitly issued with overlap.
    pub fn bonuses<'a>(&self, active: impl IntoIterator<Item = (&'a str, bool)>) -> VipBonuses {
        let mut bonuses = VipBonuses::default();
        let mut seen = BTreeSet::new();
        for (key, explicit_overlap) in active {
            let Some(package) = self.package(key) else { continue };
            if !(explicit_overlap && package.allow_overlap) && !seen.insert(&package.key) {
                continue;
            }
            bonuses.experience_bonus_percent = self
                .experience_stacking
                .combine(bonuses.experience_bonus_percent, package.experience_bonus_percent);
            bonuses.item_drop_bonus_percent = self
                .item_drop_stacking
                .combine(bonuses.item_drop_bonus_percent, package.item_drop_bonus_percent);
        }
        bonuses
    }

    pub(crate) fn apply(&mut self, source: &Source, layer: Option<VipLayer>) -> Result<(), ContentError> {
        let Some(layer) = layer else { return Ok(()) };
        if let Some(rule) = layer.experience_stacking {
            self.experience_stacking = rule;
        }
        if let Some(rule) = layer.item_drop_stacking {
            self.item_drop_stacking = rule;
        }
        let Some(packages) = layer.packages else {
            return Ok(());
        };
        let mut keys = BTreeSet::new();
        let mut result = Vec::new();
        for package in packages {
            let key = package.key.get_ref();
            if !valid_key(key) {
                return Err(source.wrong(&package.key, "VIP package key must start with an ASCII lowercase letter and contain only lowercase letters, digits or underscores"));
            }
            if !keys.insert(key.clone()) {
                return Err(source.wrong(&package.key, format!("duplicate VIP package key {key:?}")));
            }
            if package.name.get_ref().trim().is_empty() {
                return Err(source.wrong(&package.name, "VIP package name must not be empty"));
            }
            result.push(VipPackage {
                key: package.key.into_inner(),
                name: package.name.into_inner(),
                experience_bonus_percent: package.experience_bonus_percent,
                item_drop_bonus_percent: package.item_drop_bonus_percent,
                allow_overlap: package.allow_overlap,
            });
        }
        self.packages = result;
        Ok(())
    }
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.bytes();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VipLayer {
    packages: Option<Vec<PackageFile>>,
    experience_stacking: Option<Stacking>,
    item_drop_stacking: Option<Stacking>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageFile {
    key: Spanned<String>,
    name: Spanned<String>,
    #[serde(default)]
    experience_bonus_percent: u32,
    #[serde(default)]
    item_drop_bonus_percent: u32,
    #[serde(default)]
    allow_overlap: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VipProfile {
    pub(crate) vip: Option<VipLayer>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Stacking {
    Named(MaxRule),
    Sum(SumRule),
}

impl Default for Stacking {
    fn default() -> Self {
        Self::Named(MaxRule::Max)
    }
}

impl Stacking {
    fn combine(&self, current: u32, bonus: u32) -> u32 {
        match self {
            Self::Named(MaxRule::Max) => current.max(bonus),
            Self::Sum(rule) => current.saturating_add(bonus).min(rule.sum_cap_percent),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MaxRule {
    Max,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SumRule {
    sum_cap_percent: u32,
}
