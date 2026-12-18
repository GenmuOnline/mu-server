use std::collections::BTreeMap;
use std::num::NonZeroU8;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use game::items::ItemCatalog;
use game::{MapNumber, MapRules, VisibilityUpdate};
use regex::Regex;
use serde::Deserialize;
use toml::Spanned;

use crate::classes::items::StarterItems;
use crate::classes::{self, ClassContent, ClassData, ClassOverride};
use crate::items;
use crate::maps::{self, MapContent, VisibilitySetting};
use crate::{ContentError, Source};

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
    step_milliseconds: Option<Spanned<u64>>,
    walk_receive_milliseconds: Option<u64>,
    visibility_update: Option<VisibilitySetting>,
    #[serde(default, rename = "class")]
    classes: Vec<ClassOverride>,
}

/// Loads generation content or reports the file and any relevant line of an error.
pub fn load(folder: &Path) -> Result<Generation, ContentError> {
    load_generation(folder, None)
}

/// Loads generation content with overrides from the specified server settings file.
pub fn load_for_server(folder: &Path, settings: &Path) -> Result<Generation, ContentError> {
    load_generation(folder, Some(settings))
}

fn load_generation(folder: &Path, settings: Option<&Path>) -> Result<Generation, ContentError> {
    let source = Source::open(folder.join("generation.toml"))?;
    let manifest: Manifest = source.parse()?;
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
    let class_content = ClassContent::load(&content)?;
    let mut classes = class_content.data(&maps)?;
    let items = items::load(&content.join("items.toml"), &classes, None)?;
    let starter = StarterItems {
        catalog: &items,
        durability: items.durability_rules(),
    };
    for class in &mut classes {
        class.starter_items = class.build_starter_items(&starter)?;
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
        characters: load_characters(&content)?,
    };
    if let Some(settings) = settings {
        let source = Arc::new(Source::open(settings.to_owned())?);
        generation.apply_settings(&source, max_step_milliseconds)?;
    }
    Ok(generation)
}

impl Generation {
    /// Reloads the catalog and rebuilds starter kits after verifying them against the changes.
    pub fn reload_items(&mut self, file: &Path) -> Result<(), ContentError> {
        let items = items::load(file, &self.classes, Some(&self.items))?;
        let starter = StarterItems {
            catalog: &items,
            durability: items.durability_rules(),
        };
        let kits = self
            .classes
            .iter()
            .map(|class| class.build_starter_items(&starter))
            .collect::<Result<Vec<_>, _>>()?;
        for (class, kit) in self.classes.iter_mut().zip(kits) {
            class.starter_items = kit;
        }
        self.items = items;
        Ok(())
    }

    fn apply_settings(&mut self, source: &Arc<Source>, max_step_milliseconds: u64) -> Result<(), ContentError> {
        let settings: ServerSettings = source.parse()?;
        classes::apply_overrides(
            source,
            &mut self.classes,
            &self.maps,
            StarterItems {
                catalog: &self.items,
                durability: self.items.durability_rules(),
            },
            settings.classes,
        )?;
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
