use std::num::{NonZeroU16, NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use game::{
    AutomaticAreaTargets, Reputation, ReputationEnforcement, ReputationRecovery, SelfDefenseRules, VersusRules,
};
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
    reputation_recovery: Option<super::Table<ReputationRecoveryLayer>>,
    reputation_enforcement: Option<super::Table<EnforcementLayer>>,
}

#[derive(Default)]
pub(super) struct VersusDraft {
    declared: bool,
    minimum_level: Option<NonZeroU16>,
    automatic_area_targets: Option<AutomaticAreaTargets>,
    self_defense: Option<SelfDefenseLayer>,
    reputation_recovery: Option<ReputationRecoveryDraft>,
    pub(super) reputation_enforcement: Option<ReputationEnforcement>,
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
        if let Some(super::Table(layer)) = layer.reputation_recovery {
            let current = self
                .reputation_recovery
                .get_or_insert_with(ReputationRecoveryDraft::default);
            current.points_per_second = layer.points_per_second.or(current.points_per_second);
            current.points_per_pve_kill = layer.points_per_pve_kill.or(current.points_per_pve_kill);
            if let Some(cost) = layer.step_cost {
                current.step_cost = Some(validated_cost(source, &cost)?);
            }
        }
        if let Some(super::Table(layer)) = layer.reputation_enforcement {
            layer.apply(source, self.reputation_enforcement.get_or_insert_with(Default::default))?;
        }
        Ok(())
    }

    pub(super) fn reputation_recovery(&self, profile: &Source) -> Result<Option<ReputationRecovery>, ContentError> {
        self.reputation_recovery
            .as_ref()
            .map(|layer| layer.resolve(profile))
            .transpose()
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

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReputationRecoveryLayer {
    points_per_second: Option<u32>,
    points_per_pve_kill: Option<u32>,
    step_cost: Option<Spanned<u32>>,
}

#[derive(Default)]
struct ReputationRecoveryDraft {
    points_per_second: Option<u32>,
    points_per_pve_kill: Option<u32>,
    step_cost: Option<NonZeroU32>,
}

fn validated_cost(source: &Source, cost: &Spanned<u32>) -> Result<NonZeroU32, ContentError> {
    NonZeroU32::new(*cost.get_ref())
        .filter(|value| value.get() <= i32::MAX.unsigned_abs())
        .ok_or_else(|| {
            source.wrong(
                cost,
                "versus.reputation_recovery.step_cost must be positive and fit the reputation balance",
            )
        })
}

impl ReputationRecoveryDraft {
    fn resolve(&self, profile: &Source) -> Result<ReputationRecovery, ContentError> {
        let step_cost = self
            .step_cost
            .ok_or_else(|| missing(profile, "versus.reputation_recovery.step_cost"))?;
        Ok(ReputationRecovery {
            step_cost,
            points_per_second: self
                .points_per_second
                .ok_or_else(|| missing(profile, "versus.reputation_recovery.points_per_second"))?,
            points_per_pve_kill: self
                .points_per_pve_kill
                .ok_or_else(|| missing(profile, "versus.reputation_recovery.points_per_pve_kill"))?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnforcementLayer {
    guard_species: Option<Vec<String>>,
    guard_targets: Option<Spanned<Vec<String>>>,
    deny_shop: Option<Spanned<Vec<String>>>,
    deny_vault: Option<Spanned<Vec<String>>>,
    deny_travel: Option<Spanned<Vec<String>>>,
}

impl EnforcementLayer {
    fn apply(self, source: &Source, rules: &mut ReputationEnforcement) -> Result<(), ContentError> {
        if let Some(species) = self.guard_species {
            rules.guard_species = species;
        }
        for (key, input, target) in [
            ("guard_targets", self.guard_targets, &mut rules.guard_targets),
            ("deny_shop", self.deny_shop, &mut rules.deny_shop),
            ("deny_vault", self.deny_vault, &mut rules.deny_vault),
            ("deny_travel", self.deny_travel, &mut rules.deny_travel),
        ] {
            if let Some(input) = input {
                *target = input
                    .get_ref()
                    .iter()
                    .map(|name| enforcement_rank(source, &input, key, name))
                    .collect::<Result<_, _>>()?;
            }
        }
        Ok(())
    }
}

fn enforcement_rank(
    source: &Source,
    input: &Spanned<Vec<String>>,
    key: &str,
    name: &str,
) -> Result<Reputation, ContentError> {
    use Reputation::{Commoner, GreatHero, Hero, Murderer, Outlaw, Warned};
    [GreatHero, Hero, Commoner, Warned, Outlaw, Murderer]
        .into_iter()
        .find(|rank| rank.stored_name() == name)
        .ok_or_else(|| {
            source.wrong(
                input,
                format!("versus.reputation_enforcement.{key}: unknown rank {name:?}"),
            )
        })
}
