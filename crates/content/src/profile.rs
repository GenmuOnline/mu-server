mod loot;

use std::io;
use std::path::Path;

use game::items::ItemCatalog;
use serde::{Deserialize, Deserializer, de};
use toml::Spanned;

use crate::{ContentError, FileError, Source};

use loot::LootDraft;
pub(super) use loot::LootLayer;
pub use loot::{LootAccess, LootRule, LootRules};

const EXPERIENCE: &str = "rewards.experience.monster_multiplier";
const COMMON_CHANCE: &str = "rewards.loot.monsters.common_chance_multiplier";
const ZEN_AMOUNT: &str = "rewards.loot.monsters.zen_amount_multiplier";

/// Effective game rules for a world with a selected profile.
#[derive(Debug)]
pub struct GameRules {
    /// Fixed rates for monster rewards.
    pub rewards: RewardRates,
    /// Pickup access and expiration for monster drops.
    pub loot: LootRules,
}

/// Multipliers applied to ordinary monster rewards.
#[derive(Debug, Clone, Copy)]
pub struct RewardRates {
    /// Scales experience awarded for monster kills independently of other XP sources.
    pub monster_multiplier: f64,
    /// Scales the chance of an ordinary drop without changing item weights.
    pub common_chance_multiplier: f64,
    /// Scales the amount of Zen independently of monster experience.
    pub zen_amount_multiplier: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    rewards: Option<RewardLayer>,
    loot: Option<LootLayer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RewardLayer {
    experience: Option<ExperienceLayer>,
    loot: Option<RewardLootLayer>,
    #[serde(default, rename = "events", deserialize_with = "reject_events")]
    _events: (),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExperienceLayer {
    monster_multiplier: Option<Spanned<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RewardLootLayer {
    monsters: Option<MonsterRewardLayer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MonsterRewardLayer {
    common_chance_multiplier: Option<Spanned<f64>>,
    zen_amount_multiplier: Option<Spanned<f64>>,
}

fn reject_events<'de, D: Deserializer<'de>>(_: D) -> Result<(), D::Error> {
    Err(de::Error::custom("rewards.events is not supported"))
}

/// A profile name must select a single file inside the generation's profiles directory.
pub fn valid_game_profile_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

pub(super) fn open(folder: &Path, name: &str) -> Result<Source, ContentError> {
    if !valid_game_profile_name(name) {
        return Err(ContentError(FileError::InvalidProfile(name.to_owned())));
    }
    let path = folder.join("profiles").join(format!("{name}.toml"));
    Source::open(path.clone()).map_err(|error| match &error.0 {
        FileError::Read { source, .. } if source.kind() == io::ErrorKind::NotFound => ContentError::new(
            &path,
            1,
            format!("world.game_profile {name:?} is absent from the generation"),
        ),
        _ => error,
    })
}

#[derive(Default)]
pub(super) struct GameRuleLayers {
    experience: Option<f64>,
    common_chance: Option<f64>,
    zen_amount: Option<f64>,
    loot: LootDraft,
}

impl GameRuleLayers {
    pub(super) fn apply_profile(&mut self, source: &Source, catalog: &ItemCatalog) -> Result<(), ContentError> {
        let profile: Profile = source.parse()?;
        self.apply(source, profile.rewards, profile.loot, catalog)
    }

    pub(super) fn apply(
        &mut self,
        source: &Source,
        rewards: Option<RewardLayer>,
        loot: Option<LootLayer>,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        if let Some(rewards) = rewards {
            self.apply_rewards(source, rewards)?;
        }
        if let Some(loot) = loot {
            self.loot.apply(source, loot, catalog)?;
        }
        Ok(())
    }

    fn apply_rewards(&mut self, source: &Source, rewards: RewardLayer) -> Result<(), ContentError> {
        if let Some(experience) = rewards.experience.and_then(|layer| layer.monster_multiplier) {
            self.experience = Some(rate(source, experience, EXPERIENCE)?);
        }
        if let Some(monsters) = rewards.loot.and_then(|layer| layer.monsters) {
            if let Some(chance) = monsters.common_chance_multiplier {
                self.common_chance = Some(rate(source, chance, COMMON_CHANCE)?);
            }
            if let Some(amount) = monsters.zen_amount_multiplier {
                self.zen_amount = Some(rate(source, amount, ZEN_AMOUNT)?);
            }
        }
        Ok(())
    }

    pub(super) fn resolve(self, profile: &Source, catalog: &ItemCatalog) -> Result<GameRules, ContentError> {
        let required = |rate: Option<f64>, field| rate.ok_or_else(|| missing(profile, field));
        Ok(GameRules {
            rewards: RewardRates {
                monster_multiplier: required(self.experience, EXPERIENCE)?,
                common_chance_multiplier: required(self.common_chance, COMMON_CHANCE)?,
                zen_amount_multiplier: required(self.zen_amount, ZEN_AMOUNT)?,
            },
            loot: self.loot.resolve(profile, catalog)?,
        })
    }
}

fn rate(source: &Source, value: Spanned<f64>, field: &str) -> Result<f64, ContentError> {
    let rate = *value.get_ref();
    if !rate.is_finite() || rate < 0.0 {
        return Err(source.wrong(&value, format!("{field} must be finite and nonnegative, got {rate}")));
    }
    Ok(rate)
}

fn missing(profile: &Source, field: &str) -> ContentError {
    profile.error_at(0, format!("no value configured for {field}"))
}
