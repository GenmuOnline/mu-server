use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

use game::items::{ItemCatalog, ItemDefinition, ItemKey};
use game::recovery::{Potion, RecoveryRules, ResourceRules, RestRules};
use serde::Deserialize;
use toml::Spanned;

use super::{Table, missing};
use crate::{ContentError, Source};

/// One layer of `[recovery]`; later layers replace single fields.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryLayer {
    pulse_milliseconds: Option<Spanned<u64>>,
    equipment_every_pulses: Option<Spanned<u32>>,
    kill_delay_milliseconds: Option<Spanned<u32>>,
    kill_bonus_divisor: Option<Spanned<u32>>,
    kill_queue_capacity: Option<Spanned<usize>>,
    potion_pulse_percent: Option<Spanned<u32>>,
    refuse_full: Option<bool>,
    resources: Option<Table<ResourceLayer>>,
    rest: Option<Table<RestLayer>>,
    #[serde(default)]
    potions: BTreeMap<String, Spanned<Table<PotionLayer>>>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceLayer {
    every_pulses: Option<Spanned<u32>>,
    mana_per_mille: Option<u32>,
    ag_safe_base: Option<u32>,
    ag_open_base: Option<u32>,
    ag_knight_percent: Option<u32>,
    ag_other_percent: Option<u32>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RestLayer {
    every_pulses: Option<Spanned<u32>>,
    percent: Option<u32>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Resource {
    Life,
    Mana,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PotionLayer {
    resource: Option<Resource>,
    flat: Option<u32>,
    per_level: Option<u32>,
    percent: Option<u32>,
}

#[derive(Default)]
pub(super) struct RecoveryDraft {
    declared: bool,
    pulse: Option<u64>,
    equipment_every: Option<u32>,
    kill_delay: Option<u32>,
    kill_bonus_divisor: Option<NonZeroU32>,
    kill_queue_capacity: Option<NonZeroUsize>,
    potion_pulse_percent: Option<u32>,
    refuse_full: Option<bool>,
    resources: ResourceLayer,
    rest: RestLayer,
    potions: BTreeMap<ItemKey, PotionLayer>,
}

fn replace<T>(current: &mut Option<T>, next: Option<T>) {
    if next.is_some() {
        *current = next;
    }
}

fn positive<T: Copy + Default + PartialEq>(
    source: &Source,
    value: Option<Spanned<T>>,
    field: &str,
) -> Result<Option<T>, ContentError> {
    match value {
        Some(value) if *value.get_ref() == T::default() => {
            Err(source.wrong(&value, format!("{field} must be positive")))
        }
        value => Ok(value.map(Spanned::into_inner)),
    }
}

fn need<T>(profile: &Source, value: Option<T>, field: &'static str) -> Result<T, ContentError> {
    value.ok_or_else(|| missing(profile, field))
}

impl RecoveryDraft {
    pub(super) fn apply(
        &mut self,
        source: &Source,
        layer: RecoveryLayer,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        self.declared = true;
        let pulse = positive(source, layer.pulse_milliseconds, "recovery.pulse_milliseconds")?;
        replace(&mut self.pulse, pulse);
        let every = positive(source, layer.equipment_every_pulses, "recovery.equipment_every_pulses")?;
        replace(&mut self.equipment_every, every);
        let kill_delay = positive(
            source,
            layer.kill_delay_milliseconds,
            "recovery.kill_delay_milliseconds",
        )?;
        replace(&mut self.kill_delay, kill_delay);
        let kill_bonus_divisor = positive(source, layer.kill_bonus_divisor, "recovery.kill_bonus_divisor")?;
        replace(
            &mut self.kill_bonus_divisor,
            kill_bonus_divisor.and_then(NonZeroU32::new),
        );
        let kill_queue_capacity = positive(source, layer.kill_queue_capacity, "recovery.kill_queue_capacity")?;
        replace(
            &mut self.kill_queue_capacity,
            kill_queue_capacity.and_then(NonZeroUsize::new),
        );
        let percent = positive(source, layer.potion_pulse_percent, "recovery.potion_pulse_percent")?;
        replace(&mut self.potion_pulse_percent, percent);
        replace(&mut self.refuse_full, layer.refuse_full);
        if let Some(Table(resources)) = layer.resources {
            self.apply_resources(source, resources)?;
        }
        if let Some(Table(rest)) = layer.rest {
            let every = positive(source, rest.every_pulses.clone(), "recovery.rest.every_pulses")?;
            if every.is_some() {
                self.rest.every_pulses = rest.every_pulses;
            }
            replace(&mut self.rest.percent, rest.percent);
        }
        self.apply_potions(source, layer.potions, catalog)
    }

    fn apply_resources(&mut self, source: &Source, layer: ResourceLayer) -> Result<(), ContentError> {
        let every = positive(source, layer.every_pulses.clone(), "recovery.resources.every_pulses")?;
        let current = &mut self.resources;
        if every.is_some() {
            current.every_pulses = layer.every_pulses;
        }
        replace(&mut current.mana_per_mille, layer.mana_per_mille);
        replace(&mut current.ag_safe_base, layer.ag_safe_base);
        replace(&mut current.ag_open_base, layer.ag_open_base);
        replace(&mut current.ag_knight_percent, layer.ag_knight_percent);
        replace(&mut current.ag_other_percent, layer.ag_other_percent);
        Ok(())
    }

    fn apply_potions(
        &mut self,
        source: &Source,
        potions: BTreeMap<String, Spanned<Table<PotionLayer>>>,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        for (key, potion) in potions {
            let shown = crate::escape_controls(&key);
            let item = catalog.get(&key).ok_or_else(|| {
                source.wrong(
                    &potion,
                    format!("recovery.potions.{shown}: unknown catalog key \"{shown}\""),
                )
            })?;
            check_potion(item).map_err(|reason| source.wrong(&potion, reason))?;
            let Table(layer) = potion.into_inner();
            let current = self.potions.entry(item.key.clone()).or_default();
            replace(&mut current.resource, layer.resource);
            replace(&mut current.flat, layer.flat);
            replace(&mut current.per_level, layer.per_level);
            replace(&mut current.percent, layer.percent);
        }
        Ok(())
    }

    /// A world without `[recovery]` has none; a partial section is an error.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<RecoveryRules>, ContentError> {
        if !self.declared {
            return Ok(None);
        }
        let resources = ResourceRules {
            every_pulses: need(
                profile,
                self.resources.every_pulses.map(Spanned::into_inner),
                "recovery.resources.every_pulses",
            )?,
            mana_per_mille: need(
                profile,
                self.resources.mana_per_mille,
                "recovery.resources.mana_per_mille",
            )?,
            ag_safe_base: need(profile, self.resources.ag_safe_base, "recovery.resources.ag_safe_base")?,
            ag_open_base: need(profile, self.resources.ag_open_base, "recovery.resources.ag_open_base")?,
            ag_knight_percent: need(
                profile,
                self.resources.ag_knight_percent,
                "recovery.resources.ag_knight_percent",
            )?,
            ag_other_percent: need(
                profile,
                self.resources.ag_other_percent,
                "recovery.resources.ag_other_percent",
            )?,
        };
        let rest = RestRules {
            every_pulses: need(
                profile,
                self.rest.every_pulses.map(Spanned::into_inner),
                "recovery.rest.every_pulses",
            )?,
            percent: need(profile, self.rest.percent, "recovery.rest.percent")?,
        };
        let pulse = need(profile, self.pulse, "recovery.pulse_milliseconds")?;
        let kill_delay = need(profile, self.kill_delay, "recovery.kill_delay_milliseconds")?;
        Ok(Some(RecoveryRules {
            pulse: Duration::from_millis(pulse),
            resources,
            rest,
            equipment_every_pulses: need(profile, self.equipment_every, "recovery.equipment_every_pulses")?,
            kill_delay: Duration::from_millis(u64::from(kill_delay)),
            kill_bonus_divisor: need(profile, self.kill_bonus_divisor, "recovery.kill_bonus_divisor")?,
            kill_queue_capacity: need(profile, self.kill_queue_capacity, "recovery.kill_queue_capacity")?,
            potion_pulse_percent: need(profile, self.potion_pulse_percent, "recovery.potion_pulse_percent")?,
            refuse_full: need(profile, self.refuse_full, "recovery.refuse_full")?,
            potions: potions(profile, self.potions)?,
        }))
    }
}

/// Using an item does one thing, so a potion cannot also teach.
pub(super) fn check_potion(item: &ItemDefinition) -> Result<(), String> {
    match item.taught_skill() {
        Some(_) => Err(format!(
            "recovery.potions.{}: an item that teaches a skill cannot also restore",
            crate::escape_controls(&item.key.0)
        )),
        None => Ok(()),
    }
}

fn potions(
    profile: &Source,
    drafts: BTreeMap<ItemKey, PotionLayer>,
) -> Result<BTreeMap<ItemKey, Potion>, ContentError> {
    drafts
        .into_iter()
        .map(|(key, draft)| {
            let (Some(resource), Some(flat), Some(per_level), Some(percent)) =
                (draft.resource, draft.flat, draft.per_level, draft.percent)
            else {
                return Err(ContentError::new(
                    &profile.path,
                    1,
                    format!("recovery.potions.{} needs resource, flat, per_level and percent", key.0),
                ));
            };
            let potion = match resource {
                Resource::Life => Potion::Life {
                    flat,
                    per_level,
                    percent,
                },
                Resource::Mana => Potion::Mana {
                    flat,
                    per_level,
                    percent,
                },
            };
            Ok((key, potion))
        })
        .collect()
}
