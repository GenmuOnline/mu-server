use game::HitRules;
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CombatLayer {
    lucky_hit_percent: Option<Spanned<u8>>,
    lucky_damage_percent: Option<Spanned<u8>>,
    excellent_extra_percent: Option<Spanned<u8>>,
}

impl CombatLayer {
    pub(super) fn apply(self, source: &Source, rules: &mut HitRules) -> Result<(), ContentError> {
        for (key, value, field) in [
            (
                "lucky_hit_percent",
                self.lucky_hit_percent,
                &mut rules.lucky_hit_percent,
            ),
            (
                "lucky_damage_percent",
                self.lucky_damage_percent,
                &mut rules.lucky_damage_percent,
            ),
            (
                "excellent_extra_percent",
                self.excellent_extra_percent,
                &mut rules.excellent_extra_percent,
            ),
        ] {
            let Some(value) = value else {
                continue;
            };
            let percent = *value.get_ref();
            if percent > 100 {
                return Err(source.wrong(&value, format!("combat.{key} must be between 0 and 100, got {percent}")));
            }
            *field = percent;
        }
        Ok(())
    }
}
