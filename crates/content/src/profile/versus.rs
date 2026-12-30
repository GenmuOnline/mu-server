use std::num::{NonZeroU16, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use game::{AutomaticAreaTargets, SelfDefenseRules, VersusRules};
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
    self_defense: Option<super::Table<SelfDefenseLayer>>,
}

#[derive(Default)]
pub(super) struct VersusDraft {
    declared: bool,
    minimum_level: Option<NonZeroU16>,
    automatic_area_targets: Option<AutomaticAreaTargets>,
    self_defense: Option<SelfDefenseLayer>,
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
        if let Some(super::Table(layer)) = layer.self_defense {
            let current = self.self_defense.get_or_insert_with(SelfDefenseLayer::default);
            current.duration_milliseconds = layer.duration_milliseconds.or(current.duration_milliseconds);
            current.sweep_milliseconds = layer.sweep_milliseconds.or(current.sweep_milliseconds);
            current.capacity = layer.capacity.or(current.capacity);
        }
        Ok(())
    }

    pub(super) fn resolve(&self, profile: &Source) -> Result<Option<VersusRules>, ContentError> {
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

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelfDefenseLayer {
    duration_milliseconds: Option<NonZeroU64>,
    sweep_milliseconds: Option<NonZeroU64>,
    capacity: Option<NonZeroUsize>,
}

impl VersusDraft {
    pub(super) fn self_defense(&self, profile: &Source) -> Result<Option<SelfDefenseRules>, ContentError> {
        self.self_defense
            .as_ref()
            .map(|layer| {
                Ok(SelfDefenseRules {
                    duration: Duration::from_millis(
                        layer
                            .duration_milliseconds
                            .ok_or_else(|| missing(profile, "versus.self_defense.duration_milliseconds"))?
                            .get(),
                    ),
                    sweep_milliseconds: layer
                        .sweep_milliseconds
                        .ok_or_else(|| missing(profile, "versus.self_defense.sweep_milliseconds"))?,
                    capacity: layer
                        .capacity
                        .ok_or_else(|| missing(profile, "versus.self_defense.capacity"))?,
                })
            })
            .transpose()
    }
}
