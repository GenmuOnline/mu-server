use std::num::NonZeroU16;

use game::{AutomaticAreaTargets, VersusRules};
use serde::Deserialize;
use toml::Spanned;

use super::missing;
use crate::{ContentError, Source};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AreaTargets {
    MonstersOnly,
    MonstersAndPlayers,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersusLayer {
    minimum_level: Option<Spanned<u16>>,
    automatic_area_targets: Option<AreaTargets>,
}

#[derive(Default)]
pub(super) struct VersusDraft {
    declared: bool,
    minimum_level: Option<NonZeroU16>,
    automatic_area_targets: Option<AutomaticAreaTargets>,
}

impl VersusDraft {
    pub(super) fn apply(&mut self, source: &Source, layer: VersusLayer) -> Result<(), ContentError> {
        self.declared = true;
        if let Some(level) = layer.minimum_level {
            self.minimum_level = Some(
                NonZeroU16::new(*level.get_ref())
                    .ok_or_else(|| source.wrong(&level, "versus.minimum_level must be positive".to_owned()))?,
            );
        }
        if let Some(targets) = layer.automatic_area_targets {
            self.automatic_area_targets = Some(match targets {
                AreaTargets::MonstersOnly => AutomaticAreaTargets::MonstersOnly,
                AreaTargets::MonstersAndPlayers => AutomaticAreaTargets::MonstersAndPlayers,
            });
        }
        Ok(())
    }

    pub(super) fn resolve(self, profile: &Source) -> Result<Option<VersusRules>, ContentError> {
        if !self.declared {
            return Ok(None);
        }
        Ok(Some(VersusRules {
            minimum_level: self
                .minimum_level
                .ok_or_else(|| missing(profile, "versus.minimum_level"))?,
            automatic_area_targets: self
                .automatic_area_targets
                .ok_or_else(|| missing(profile, "versus.automatic_area_targets"))?,
        }))
    }
}
