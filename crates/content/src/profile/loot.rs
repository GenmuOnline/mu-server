use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use game::items::{ItemCatalog, ItemInstance, ItemKey, OptionKind};
use serde::Deserialize;
use toml::Spanned;

use super::missing;
use crate::{ContentError, Source, line_at};

/// Who may pick up a monster drop during its priority period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootAccess {
    /// The character awarded the drop.
    Individual,
    /// The awarded character and members of their party.
    Group,
    /// Any eligible character from the moment the drop appears.
    Public,
}

/// Pickup policy for one monster drop.
#[derive(Debug, Clone, Copy)]
pub struct LootRule {
    /// Pickup access during priority.
    pub access: LootAccess,
    /// Time since appearance before access opens to others.
    pub priority: Duration,
    /// Time since appearance before the drop expires.
    pub lifetime: Duration,
}

/// Resolved pickup policies for ordinary, Excellent and catalog-specific monster drops.
#[derive(Debug)]
pub struct LootRules {
    general: LootVariants,
    items: BTreeMap<ItemKey, LootVariants>,
}

impl LootRules {
    /// Selects the effective policy using the item's catalog key and Excellent option.
    pub fn for_item(&self, item: &ItemInstance) -> LootRule {
        let rules = self.items.get(&item.definition).unwrap_or(&self.general);
        if item.options.contains_key(&OptionKind::Excellent) {
            rules.excellent
        } else {
            rules.ordinary
        }
    }
}

#[derive(Debug)]
struct LootVariants {
    ordinary: LootRule,
    excellent: LootRule,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LootLayer {
    access: Option<Spanned<LootAccess>>,
    priority_seconds: Option<Spanned<u64>>,
    lifetime_seconds: Option<Spanned<u64>>,
    excellent: Option<PeriodLayer>,
    #[serde(default)]
    items: BTreeMap<String, Spanned<PeriodLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PeriodLayer {
    priority_seconds: Option<Spanned<u64>>,
    lifetime_seconds: Option<Spanned<u64>>,
}

#[derive(Default)]
pub(super) struct LootDraft {
    access: Option<Setting<LootAccess>>,
    general: PeriodDraft,
    excellent: PeriodDraft,
    items: BTreeMap<ItemKey, ItemDraft>,
}

#[derive(Default)]
struct PeriodDraft {
    priority: Option<Setting<u64>>,
    lifetime: Option<Setting<u64>>,
}

struct ItemDraft {
    periods: PeriodDraft,
    excellent_allowed: bool,
}

struct Setting<T> {
    value: T,
    path: PathBuf,
    line: usize,
    field: String,
}

impl<T> Setting<T> {
    fn new(source: &Source, value: Spanned<T>, field: String) -> Self {
        Self {
            path: source.path.clone(),
            line: line_at(source.text.as_bytes(), value.span().start),
            value: value.into_inner(),
            field,
        }
    }

    fn error(&self, reason: &str) -> ContentError {
        ContentError::new(&self.path, self.line, format!("{} {reason}", self.field))
    }

    fn origin(&self) -> String {
        format!("{}:{} {}", self.path.display(), self.line, self.field)
    }
}

impl LootDraft {
    pub(super) fn apply(
        &mut self,
        source: &Source,
        layer: LootLayer,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        if let Some(access) = layer.access {
            self.access = Some(Setting::new(source, access, "loot.access".to_owned()));
        }
        self.general.apply(
            source,
            "loot",
            PeriodLayer {
                priority_seconds: layer.priority_seconds,
                lifetime_seconds: layer.lifetime_seconds,
            },
        )?;
        if let Some(excellent) = layer.excellent {
            self.excellent.apply(source, "loot.excellent", excellent)?;
        }
        for (key, periods) in layer.items {
            let field = format!("loot.items.{key}");
            let item = catalog
                .get(&key)
                .ok_or_else(|| source.wrong(&periods, format!("{field}: unknown catalog key {key:?}")))?;
            self.items
                .entry(item.key.clone())
                .or_insert_with(|| ItemDraft {
                    periods: PeriodDraft::default(),
                    excellent_allowed: item.options.contains(&OptionKind::Excellent),
                })
                .periods
                .apply(source, &field, periods.into_inner())?;
        }
        Ok(())
    }

    pub(super) fn resolve(self, profile: &Source) -> Result<LootRules, ContentError> {
        let access = self.access.ok_or_else(|| missing(profile, "loot.access"))?;
        let priority = self
            .general
            .priority
            .as_ref()
            .ok_or_else(|| missing(profile, "loot.priority_seconds"))?;
        let lifetime = self
            .general
            .lifetime
            .as_ref()
            .ok_or_else(|| missing(profile, "loot.lifetime_seconds"))?;
        let ordinary = Periods { priority, lifetime };
        let excellent = ordinary.with(&self.excellent);
        let general = LootVariants {
            ordinary: ordinary.with_access(&access)?,
            excellent: excellent.with_access(&access)?,
        };
        let mut items = BTreeMap::new();
        for (key, rule) in self.items {
            let ordinary = ordinary.with(&rule.periods).with_access(&access)?;
            let excellent = if rule.excellent_allowed {
                excellent.with(&rule.periods).with_access(&access)?
            } else {
                ordinary
            };
            items.insert(key, LootVariants { ordinary, excellent });
        }
        Ok(LootRules { general, items })
    }
}

impl PeriodDraft {
    fn apply(&mut self, source: &Source, field: &str, layer: PeriodLayer) -> Result<(), ContentError> {
        if let Some(priority) = layer.priority_seconds {
            self.priority = Some(Setting::new(source, priority, format!("{field}.priority_seconds")));
        }
        if let Some(lifetime) = layer.lifetime_seconds {
            let setting = Setting::new(source, lifetime, format!("{field}.lifetime_seconds"));
            if setting.value == 0 {
                return Err(setting.error("must be positive, got 0"));
            }
            self.lifetime = Some(setting);
        }
        Ok(())
    }
}

struct Periods<'a> {
    priority: &'a Setting<u64>,
    lifetime: &'a Setting<u64>,
}

impl<'a> Periods<'a> {
    fn with(&self, overrides: &'a PeriodDraft) -> Self {
        Self {
            priority: overrides.priority.as_ref().unwrap_or(self.priority),
            lifetime: overrides.lifetime.as_ref().unwrap_or(self.lifetime),
        }
    }

    fn with_access(&self, access: &Setting<LootAccess>) -> Result<LootRule, ContentError> {
        let priority = self.priority.value;
        let lifetime = self.lifetime.value;
        if priority > lifetime {
            return Err(self
                .priority
                .error(&format!("({priority}) exceeds {} ({lifetime})", self.lifetime.origin())));
        }
        if access.value == LootAccess::Public && priority != 0 {
            return Err(access.error(&format!(
                "is public and requires zero priority, but {} is {priority}",
                self.priority.origin()
            )));
        }
        Ok(LootRule {
            access: access.value,
            priority: Duration::from_secs(priority),
            lifetime: Duration::from_secs(lifetime),
        })
    }
}
