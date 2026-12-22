//! Generation data and server content settings.
#![deny(missing_docs)]

mod classes;
mod generation;
mod items;
mod maps;
mod npcs;
mod profile;
mod shops;
mod vip;

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::de::DeserializeOwned;
use thiserror::Error;
use toml::Spanned;

pub use classes::ClassData;
pub use classes::grants::StarterAddition;
pub use generation::{CharacterRules, Generation, load_for_world};
pub use profile::{GameRules, LootAccess, LootRule, LootRules, RewardRate, RewardRates, validate_game_profile_name};
pub use shops::{ShopEntry, ShopStock};
pub use vip::{VipBonuses, VipCatalog, VipPackage};

/// A generation or settings file could not be read or contained invalid data.
#[derive(Debug, Error)]
#[error(transparent)]
pub struct ContentError(FileError);

#[derive(Debug, Error)]
enum FileError {
    #[error(
        "invalid game profile name {0:?}: start with an ASCII letter or digit, then use ASCII letters, digits or ._-"
    )]
    InvalidProfile(String),
    #[error("game profile {name:?} is absent from the generation ({})", path.display())]
    MissingProfile { path: PathBuf, name: String },
    #[error("{}: no value configured for {field}", profile.display())]
    MissingRule { profile: PathBuf, field: &'static str },
    #[error("{}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{}:{line}: {reason}", path.display())]
    Invalid { path: PathBuf, line: usize, reason: String },
}

impl ContentError {
    /// A missing profile points back to the caller that selected its name.
    pub fn is_missing_game_profile(&self) -> bool {
        matches!(self.0, FileError::MissingProfile { .. })
    }

    fn new(path: &Path, line: usize, reason: impl Into<String>) -> Self {
        Self(FileError::Invalid {
            path: path.to_owned(),
            line,
            reason: reason.into(),
        })
    }
}

#[derive(Debug)]
struct Source {
    path: PathBuf,
    text: String,
}

impl Source {
    fn open(path: PathBuf) -> Result<Self, ContentError> {
        let bytes = fs::read(&path).map_err(|source| {
            ContentError(FileError::Read {
                path: path.clone(),
                source,
            })
        })?;
        let text = String::from_utf8(bytes).map_err(|error| {
            let offset = error.utf8_error().valid_up_to();
            let line = line_at(error.as_bytes(), offset);
            ContentError::new(&path, line, format!("invalid UTF-8 at byte offset {offset}"))
        })?;
        Ok(Self { path, text })
    }

    fn parse<T: DeserializeOwned>(&self) -> Result<T, ContentError> {
        toml::from_str(&self.text).map_err(|mut error: toml::de::Error| {
            let start = error.span().map_or(0, |span| span.start);
            error.set_input(None);
            let rendered = error.to_string();
            let suffix = rendered.strip_prefix(error.message()).unwrap_or_default().trim();
            let mut reason = escape_controls(error.message());
            if !suffix.is_empty() {
                reason.push(' ');
                reason.push_str(&escape_controls(suffix));
            }
            self.error_at(start, reason)
        })
    }

    fn wrong<T>(&self, value: &Spanned<T>, reason: impl Into<String>) -> ContentError {
        self.error_at(value.span().start, reason)
    }

    fn error_at(&self, offset: usize, reason: impl Into<String>) -> ContentError {
        ContentError::new(&self.path, line_at(self.text.as_bytes(), offset), reason)
    }
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() || matches!(character, '\u{2028}' | '\u{2029}') {
            escaped.extend(character.escape_debug());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn line_at(bytes: &[u8], offset: usize) -> usize {
    bytes.iter().take(offset).filter(|&&byte| byte == b'\n').count() + 1
}
