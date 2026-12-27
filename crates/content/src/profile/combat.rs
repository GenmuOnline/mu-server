use game::HitRules;
use serde::Deserialize;
use toml::Spanned;

use super::{RuleLocation, Table};
use crate::{ContentError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CombatLayer {
    lucky_hit_percent: Option<Spanned<u8>>,
    lucky_damage_percent: Option<Spanned<u8>>,
    excellent_extra_percent: Option<Spanned<u8>>,
}

#[derive(Default)]
pub(super) struct CombatDraft {
    location: Option<RuleLocation>,
    lucky_hit_percent: Option<u8>,
    lucky_damage_percent: Option<u8>,
    excellent_extra_percent: Option<u8>,
}

impl CombatDraft {
    pub(super) fn apply(&mut self, source: &Source, layer: Spanned<Table<CombatLayer>>) -> Result<(), ContentError> {
        self.location = Some(RuleLocation::of(source, &layer));
        let Table(layer) = layer.into_inner();
        for (key, value, field) in [
            (
                "lucky_hit_percent",
                layer.lucky_hit_percent,
                &mut self.lucky_hit_percent,
            ),
            (
                "lucky_damage_percent",
                layer.lucky_damage_percent,
                &mut self.lucky_damage_percent,
            ),
            (
                "excellent_extra_percent",
                layer.excellent_extra_percent,
                &mut self.excellent_extra_percent,
            ),
        ] {
            let Some(value) = value else {
                continue;
            };
            let percent = *value.get_ref();
            if percent > 100 {
                return Err(source.wrong(&value, format!("combat.{key} must be between 0 and 100, got {percent}")));
            }
            *field = Some(percent);
        }
        Ok(())
    }

    pub(super) fn resolve(self, generation: &Source) -> Result<HitRules, ContentError> {
        let required = |value: Option<u8>, key| {
            value.ok_or_else(|| RuleLocation::missing(self.location.as_ref(), generation, key))
        };
        Ok(HitRules {
            lucky_hit_percent: required(self.lucky_hit_percent, "combat.lucky_hit_percent")?,
            lucky_damage_percent: required(self.lucky_damage_percent, "combat.lucky_damage_percent")?,
            excellent_extra_percent: required(self.excellent_extra_percent, "combat.excellent_extra_percent")?,
        })
    }
}
