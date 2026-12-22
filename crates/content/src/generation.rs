use std::collections::BTreeMap;
use std::num::NonZeroU8;
use std::path::Path;
use std::time::Duration;

use game::items::ItemCatalog;
use game::{MapNumber, MapRules, VisibilityUpdate};
use regex::Regex;
use serde::Deserialize;
use toml::Spanned;

use crate::classes::grants::StarterGrant;
use crate::classes::{self, ClassContent, ClassData, ClassOverride};
use crate::items;
use crate::maps::{self, MapContent, VisibilitySetting};
use crate::profile::{self, GameRuleLayers, GameRules, LootLayer, RewardLayer};
use crate::vip::{VipLayer, VipProfile};
use crate::{ContentError, Source, StarterAddition, VipCatalog};
use crate::{npcs, shops};

/// Rules and starting data for one generation of the game.
#[derive(Debug)]
pub struct Generation {
    /// Generation name.
    pub name: String,
    /// Protocol identifier.
    pub protocol: String,
    /// Terrain and movement rules keyed by map number.
    pub maps: BTreeMap<MapNumber, MapRules>,
    /// Canonical names of maps exposed to commands and scripts.
    pub map_keys: BTreeMap<String, MapNumber>,
    /// How moves due at the same time update visibility.
    pub visibility_update: VisibilityUpdate,
    /// Minimum interval between accepted walk requests from a player.
    pub walk_receive_interval: Duration,
    /// Enabled classes and their starting data.
    pub classes: Vec<ClassData>,
    /// Validated item definitions.
    pub items: ItemCatalog,
    /// Validated stationary actors.
    pub npcs: Vec<game::Npc>,
    /// Shop stocks indexed by their configured key.
    pub shops: BTreeMap<String, crate::ShopStock>,
    /// VIP packages and effects for this world.
    pub vip: VipCatalog,
    /// Effective rules when loaded with a game profile.
    pub game_rules: Option<GameRules>,
    /// Character creation rules.
    pub characters: CharacterRules,
}

/// Rules for creating characters on an account.
#[derive(Debug)]
pub struct CharacterRules {
    /// Maximum number of characters on an account.
    pub per_account: u8,
    /// Regular expression for a character name.
    pub name_pattern: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: Spanned<String>,
    protocol: Spanned<String>,
    vip: Option<VipLayer>,
    rewards: Option<RewardLayer>,
    loot: Option<LootLayer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CharacterFile {
    per_account: NonZeroU8,
    name_pattern: Spanned<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServerSettings {
    vip: Option<VipLayer>,
    rewards: Option<RewardLayer>,
    loot: Option<LootLayer>,
    step_milliseconds: Option<Spanned<u64>>,
    walk_receive_milliseconds: Option<u64>,
    visibility_update: Option<VisibilitySetting>,
    #[serde(default, rename = "class")]
    classes: Vec<ClassOverride>,
    #[serde(default, rename = "starter_grant")]
    starter_grants: Vec<StarterGrant>,
}

/// Loads generation content or reports the file and any relevant line of an error.
pub fn load(folder: &Path) -> Result<Generation, ContentError> {
    load_with_vip_profile(folder, None, None)
}

/// Loads generation content with overrides from the specified server settings file.
pub fn load_for_server(folder: &Path, settings: &Path) -> Result<Generation, ContentError> {
    load_with_vip_profile(folder, Some(settings), None)
}

/// Loads generation content with an optional VIP profile and server overrides.
pub fn load_with_vip_profile(
    folder: &Path,
    settings: Option<&Path>,
    vip_profile: Option<&Path>,
) -> Result<Generation, ContentError> {
    load_generation(folder, settings, vip_profile, None)
}

/// Loads generation data with the world's selected game profile and optional overrides.
pub fn load_for_world(
    folder: &Path,
    game_profile: &str,
    settings: Option<&Path>,
    vip_profile: Option<&Path>,
) -> Result<Generation, ContentError> {
    load_generation(folder, settings, vip_profile, Some(game_profile))
}

fn load_generation(
    folder: &Path,
    settings: Option<&Path>,
    vip_profile: Option<&Path>,
    game_profile: Option<&str>,
) -> Result<Generation, ContentError> {
    let source = Source::open(folder.join("generation.toml"))?;
    let manifest: Manifest = source.parse()?;
    let profile = game_profile.map(|name| profile::open(folder, name)).transpose()?;
    let mut vip = VipCatalog::default();
    vip.apply(&source, manifest.vip)?;
    if let Some(profile) = vip_profile {
        let source = Source::open(profile.to_owned())?;
        let profile: VipProfile = source.parse()?;
        vip.apply(&source, profile.vip)?;
    }
    let name = required_text(&source, manifest.name, "name")?;
    let protocol = required_text(&source, manifest.protocol, "protocol")?;
    let content = folder.join("content");
    let MapContent {
        maps,
        map_keys,
        visibility_update,
        walk_receive_interval,
        max_step_milliseconds,
    } = maps::load(&content)?;
    let npcs = npcs::load(&content, &maps)?;
    let class_content = ClassContent::load(&content)?;
    let classes = class_content.data(&maps)?;
    let items = items::load(&content.join("items.toml"), &classes, None)?;
    let shops = shops::load(&content, &items, &npcs)?;
    let mut rules = GameRuleLayers::default();
    rules.apply(&source, manifest.rewards, manifest.loot, &items)?;
    if let Some(profile) = &profile {
        rules.apply_profile(profile, &items)?;
    }
    let mut generation = Generation {
        name,
        protocol,
        maps,
        map_keys,
        visibility_update,
        walk_receive_interval,
        classes,
        items,
        npcs,
        shops,
        characters: load_characters(&content)?,
        vip,
        game_rules: None,
    };
    if let Some(settings) = settings {
        let source = Source::open(settings.to_owned())?;
        generation.apply_settings(&source, max_step_milliseconds, &mut rules)?;
    }
    generation.game_rules = profile.as_ref().map(|source| rules.resolve(source)).transpose()?;
    rebuild_kits(&mut generation.classes, &generation.items)?;
    Ok(generation)
}

fn rebuild_kits(classes: &mut [ClassData], catalog: &ItemCatalog) -> Result<(), ContentError> {
    for class in classes {
        class.rebuild_starter_items(catalog)?;
    }
    Ok(())
}

impl Generation {
    /// Prepares every class using the configured kits and only the supplied additions.
    pub fn starter_classes(&self, additions: &[StarterAddition]) -> Result<Vec<ClassData>, ContentError> {
        let mut classes = self.classes.clone();
        for class in &mut classes {
            class.starter_additions.clear();
        }
        for entry in additions {
            let class = classes
                .iter_mut()
                .find(|class| class.key == entry.class)
                .ok_or_else(|| {
                    ContentError::new(&entry.file, entry.line, format!("unknown class {:?}", entry.class.0))
                })?;
            class.starter_additions.push(entry.clone());
        }
        rebuild_kits(&mut classes, &self.items)?;
        Ok(classes)
    }

    /// Reloads the catalog and rebuilds starter kits after verifying them against the changes.
    pub fn reload_items(&mut self, file: &Path) -> Result<(), ContentError> {
        let items = items::load(file, &self.classes, Some(&self.items))?;
        let mut classes = self.classes.clone();
        rebuild_kits(&mut classes, &items)?;
        self.classes = classes;
        self.items = items;
        Ok(())
    }

    fn apply_settings(
        &mut self,
        source: &Source,
        max_step_milliseconds: u64,
        rules: &mut GameRuleLayers,
    ) -> Result<(), ContentError> {
        let settings: ServerSettings = source.parse()?;
        self.vip.apply(source, settings.vip)?;
        rules.apply(source, settings.rewards, settings.loot, &self.items)?;
        classes::apply_overrides(source, &mut self.classes, &self.maps, settings.classes)?;
        for grant in settings.starter_grants {
            grant.apply(source, &mut self.classes)?;
        }
        if let Some(step) = settings.step_milliseconds {
            let step = maps::step_time(source, &step, max_step_milliseconds)?;
            for rules in self.maps.values_mut() {
                rules.step = step;
            }
        }
        if let Some(interval) = settings.walk_receive_milliseconds {
            self.walk_receive_interval = Duration::from_millis(interval);
        }
        if let Some(mode) = settings.visibility_update {
            self.visibility_update = mode.into();
        }
        Ok(())
    }
}

fn load_characters(content: &Path) -> Result<CharacterRules, ContentError> {
    let source = Source::open(content.join("characters.toml"))?;
    let file: CharacterFile = source.parse()?;
    Regex::new(file.name_pattern.get_ref())
        .map_err(|error| source.wrong(&file.name_pattern, format!("invalid name_pattern: {error}")))?;
    Ok(CharacterRules {
        per_account: file.per_account.get(),
        name_pattern: required_text(&source, file.name_pattern, "name_pattern")?,
    })
}

fn required_text(source: &Source, text: Spanned<String>, field: &str) -> Result<String, ContentError> {
    if text.get_ref().trim().is_empty() {
        return Err(source.wrong(&text, format!("{field} must not be empty")));
    }
    Ok(text.into_inner())
}
