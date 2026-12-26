use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use game::items::{ItemCatalog, ItemInstance, ItemKey, OptionKind};
use game::loot::MonsterDropRules;
use serde::{Deserialize, Deserializer, de};
use toml::Spanned;

use super::monster_drops::{MonsterDropDraft, MonsterDropLayer};
use super::{Table, missing};
use crate::{ContentError, Source, line_at};

/// Who may pick up a monster drop during its priority period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootAccess {
    /// Only the awarded character may collect the drop until priority expires.
    Individual,
    /// Party membership at pickup extends the awarded character's priority.
    Group,
    /// Anyone eligible can collect the drop immediately, so priority must be zero.
    Public,
}

impl<'de> Deserialize<'de> for LootAccess {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let value = String::deserialize(input)?;
        // Keep the escaped name distinct from Serde's verbatim unknown variant.
        Self::parse(&value).map_err(|error| de::Error::custom(format_args!("loot access: {error}")))
    }
}

impl LootAccess {
    fn parse(value: &str) -> Result<Self, de::value::Error> {
        match value {
            "individual" => Ok(Self::Individual),
            "group" => Ok(Self::Group),
            "public" => Ok(Self::Public),
            _ => Err(de::Error::unknown_variant(
                &crate::escape_controls(value),
                &["individual", "group", "public"],
            )),
        }
    }
}

/// Priority may last until expiration, but public drops must be available immediately.
#[doc = "\n```compile_fail,E0616\nfn invalidate(mut rule: content::LootRule) { rule.lifetime = std::time::Duration::ZERO; }\n```"]
#[derive(Debug, Clone, Copy)]
pub struct LootRule {
    access: LootAccess,
    priority: Duration,
    lifetime: Duration,
    drop_delay: Duration,
}

impl LootRule {
    /// All variants inherit the same pickup policy.
    pub fn access(self) -> LootAccess {
        self.access
    }

    /// Priority starts at appearance and can last until expiration.
    pub fn priority(self) -> Duration {
        self.priority
    }

    /// Expiration includes the time spent under priority.
    pub fn lifetime(self) -> Duration {
        self.lifetime
    }

    /// The earliest time this loot can appear, measured from the monster's death.
    pub fn drop_delay(self) -> Duration {
        self.drop_delay
    }
}

/// A catalog reload replaces the per-item periods only after all newly available variants pass validation.
#[derive(Debug, Clone)]
pub struct LootRules {
    policy: LootPolicy,
    general: LootVariants,
    items: BTreeMap<ItemKey, LootVariants>,
    zen: LootRule,
    monsters: Option<MonsterDropRules>,
}

impl LootRules {
    pub(crate) fn reload_items(&mut self, catalog: &ItemCatalog) -> Result<(), ContentError> {
        self.items = self.policy.item_variants(catalog)?;
        Ok(())
    }

    /// Absent when no layer declares `[loot.monsters]`, and then monsters leave nothing.
    pub fn for_monsters(&self) -> Option<MonsterDropRules> {
        self.monsters
    }

    /// Zen piles share the general access but never the equipment periods.
    pub fn for_zen(&self) -> LootRule {
        self.zen
    }

    /// Validate the instance against this generation's catalog first; item periods override Excellent, then general.
    pub fn for_item(&self, item: &ItemInstance) -> LootRule {
        let rules = self.items.get(&item.definition).unwrap_or(&self.general);
        if item.options.contains_key(&OptionKind::Excellent) {
            rules.excellent
        } else {
            rules.ordinary
        }
    }
}

#[derive(Debug, Clone)]
struct LootVariants {
    ordinary: LootRule,
    excellent: LootRule,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LootLayer {
    access: Option<Spanned<String>>,
    priority_seconds: Option<Spanned<u64>>,
    lifetime_seconds: Option<Spanned<u64>>,
    excellent: Option<Table<PeriodLayer>>,
    zen: Option<Table<ZenLayer>>,
    monsters: Option<Spanned<Table<MonsterDropLayer>>>,
    #[serde(default)]
    items: BTreeMap<String, Spanned<Table<PeriodLayer>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PeriodLayer {
    priority_seconds: Option<Spanned<u64>>,
    lifetime_seconds: Option<Spanned<u64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ZenLayer {
    priority_seconds: Option<Spanned<u64>>,
    lifetime_seconds: Option<Spanned<u64>>,
    drop_delay_milliseconds: Option<u64>,
}

pub(super) struct LootDraft {
    now: Instant,
    access: Option<Setting<LootAccess>>,
    general: PeriodDraft,
    excellent: PeriodDraft,
    items: BTreeMap<ItemKey, PeriodDraft>,
    zen: PeriodDraft,
    zen_delay: Duration,
    monsters: MonsterDropDraft,
}

impl Default for LootDraft {
    fn default() -> Self {
        Self {
            now: Instant::now(),
            access: None,
            general: PeriodDraft::default(),
            excellent: PeriodDraft::default(),
            items: BTreeMap::new(),
            zen: PeriodDraft::default(),
            zen_delay: Duration::ZERO,
            monsters: MonsterDropDraft::default(),
        }
    }
}

#[derive(Debug, Default, Clone)]
struct PeriodDraft {
    priority: Option<Setting<u64>>,
    lifetime: Option<Setting<u64>>,
}

#[derive(Debug, Clone)]
struct LootPolicy {
    access: Setting<LootAccess>,
    priority: Setting<u64>,
    lifetime: Setting<u64>,
    excellent: PeriodDraft,
    items: BTreeMap<ItemKey, PeriodDraft>,
}

#[derive(Debug, Clone)]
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
        format!("{}:{} {}", crate::diagnostic_path(&self.path), self.line, self.field)
    }
}

impl LootDraft {
    pub(super) fn apply(
        &mut self,
        source: &Source,
        layer: LootLayer,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        if let Some(name) = layer.access {
            // Report the escaped variant once, outside the TOML reader's own escaping.
            let access = LootAccess::parse(name.get_ref())
                .map_err(|error| source.wrong(&name, format!("{error} in `loot.access`")))?;
            self.access = Some(Setting::new(
                source,
                Spanned::new(name.span(), access),
                "loot.access".to_owned(),
            ));
        }
        self.general.apply(
            self.now,
            source,
            "loot",
            PeriodLayer {
                priority_seconds: layer.priority_seconds,
                lifetime_seconds: layer.lifetime_seconds,
            },
        )?;
        if let Some(Table(excellent)) = layer.excellent {
            self.excellent.apply(self.now, source, "loot.excellent", excellent)?;
        }
        if let Some(Table(zen)) = layer.zen {
            let periods = PeriodLayer {
                priority_seconds: zen.priority_seconds,
                lifetime_seconds: zen.lifetime_seconds,
            };
            self.zen.apply(self.now, source, "loot.zen", periods)?;
            if let Some(delay) = zen.drop_delay_milliseconds {
                self.zen_delay = Duration::from_millis(delay);
            }
        }
        if let Some(monsters) = layer.monsters {
            self.monsters.apply(source, monsters)?;
        }
        for (key, periods) in layer.items {
            let shown = crate::escape_controls(&key);
            let field = format!("loot.items.{shown}");
            let item = catalog
                .get(&key)
                .ok_or_else(|| source.wrong(&periods, format!("{field}: unknown catalog key \"{shown}\"")))?;
            self.items
                .entry(item.key.clone())
                .or_default()
                .apply(self.now, source, &field, periods.into_inner().0)?;
        }
        Ok(())
    }

    pub(super) fn resolve(self, profile: &Source, catalog: &ItemCatalog) -> Result<LootRules, ContentError> {
        let policy = LootPolicy {
            access: self.access.ok_or_else(|| missing(profile, "loot.access"))?,
            priority: self
                .general
                .priority
                .ok_or_else(|| missing(profile, "loot.priority_seconds"))?,
            lifetime: self
                .general
                .lifetime
                .ok_or_else(|| missing(profile, "loot.lifetime_seconds"))?,
            excellent: self.excellent,
            items: self.items,
        };
        let ordinary = policy.ordinary();
        let general = LootVariants {
            ordinary: ordinary.with_access(&policy.access)?,
            excellent: ordinary.with(&policy.excellent).with_access(&policy.access)?,
        };
        let items = policy.item_variants(catalog)?;
        let mut zen = resolve_zen(self.zen, profile, &policy.access)?;
        zen.drop_delay = self.zen_delay;
        let monsters = self.monsters.resolve(profile)?;
        Ok(LootRules {
            policy,
            general,
            items,
            zen,
            monsters,
        })
    }
}

// A Zen pile must declare both periods, so it cannot silently last as long as equipment.
fn resolve_zen(draft: PeriodDraft, profile: &Source, access: &Setting<LootAccess>) -> Result<LootRule, ContentError> {
    let priority = draft
        .priority
        .ok_or_else(|| missing(profile, "loot.zen.priority_seconds"))?;
    let lifetime = draft
        .lifetime
        .ok_or_else(|| missing(profile, "loot.zen.lifetime_seconds"))?;
    Periods {
        priority: &priority,
        lifetime: &lifetime,
    }
    .with_access(access)
}

impl LootPolicy {
    fn ordinary(&self) -> Periods<'_> {
        Periods {
            priority: &self.priority,
            lifetime: &self.lifetime,
        }
    }

    fn item_variants(&self, catalog: &ItemCatalog) -> Result<BTreeMap<ItemKey, LootVariants>, ContentError> {
        let ordinary = self.ordinary();
        let excellent = ordinary.with(&self.excellent);
        let mut items = BTreeMap::new();
        for (key, periods) in &self.items {
            let ordinary = ordinary.with(periods).with_access(&self.access)?;
            let excellent = if catalog
                .get(&key.0)
                .is_some_and(|item| item.options.contains(&OptionKind::Excellent))
            {
                excellent.with(periods).with_access(&self.access)?
            } else {
                ordinary
            };
            items.insert(key.clone(), LootVariants { ordinary, excellent });
        }
        Ok(items)
    }
}

impl PeriodDraft {
    fn apply(&mut self, now: Instant, source: &Source, field: &str, layer: PeriodLayer) -> Result<(), ContentError> {
        if let Some(priority) = layer.priority_seconds {
            self.priority = Some(checked_period(
                now,
                source,
                priority,
                format!("{field}.priority_seconds"),
            )?);
        }
        if let Some(lifetime) = layer.lifetime_seconds {
            let setting = checked_period(now, source, lifetime, format!("{field}.lifetime_seconds"))?;
            if setting.value == 0 {
                return Err(setting.error("must be positive, got 0"));
            }
            self.lifetime = Some(setting);
        }
        Ok(())
    }
}

fn checked_period(
    now: Instant,
    source: &Source,
    seconds: Spanned<u64>,
    field: String,
) -> Result<Setting<u64>, ContentError> {
    let setting = Setting::new(source, seconds, field);
    let duration = Duration::from_secs(setting.value);
    if now.checked_add(duration.saturating_mul(2)).is_none() {
        return Err(setting.error(&format!(
            "exceeds the clock's supported duration, got {}",
            setting.value
        )));
    }
    Ok(setting)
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
            drop_delay: Duration::ZERO,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lifetime_must_fit_twice_from_the_load_instant() {
        check_boundary("lifetime_seconds");
    }

    #[test]
    fn a_priority_must_fit_twice_from_the_load_instant() {
        check_boundary("priority_seconds");
    }

    fn check_boundary(field: &str) {
        let mut last = Instant::now();
        for bit in (0..u64::BITS).rev() {
            if let Some(later) = last.checked_add(Duration::from_secs(1 << bit)) {
                last = later;
            }
        }
        let now = last - Duration::from_secs(60);
        assert!(now.checked_add(Duration::from_secs(31)).is_some());
        let check = |seconds| {
            let source = Source {
                path: "profile.toml".into(),
                text: format!("{field} = {seconds}"),
            };
            let layer = source.parse().expect("valid period");
            PeriodDraft::default().apply(now, &source, "loot", layer)
        };
        check(30).expect("two 30-second periods fit");
        let error = check(31).expect_err("31 seconds fit once but not twice");
        assert_eq!(
            error.to_string(),
            format!("profile.toml:1: loot.{field} exceeds the clock's supported duration, got 31")
        );
    }
}
