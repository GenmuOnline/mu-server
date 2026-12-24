//! Generation data and server content settings.
#![deny(missing_docs)]

mod catalog;
mod classes;
mod generation;
mod items;
mod maps;
mod monsters;
mod npcs;
mod population;
mod profile;
mod shops;
mod spawns;
mod vip;
mod wear;

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::de::DeserializeOwned;
use thiserror::Error;
use toml::Spanned;

pub use classes::ClassData;
pub use classes::grants::StarterAddition;
pub use generation::{CharacterRules, Generation, load_for_database, load_for_world};
pub use items::check_item_catalog;
pub use profile::{GameRules, LootAccess, LootRule, LootRules, RewardRate, RewardRates, validate_game_profile_name};
pub use shops::{ShopEntry, ShopStock};
pub use vip::{VipBonuses, VipCatalog, VipPackage};
pub use wear::WearSettings;

/// The class keys that the `classes.toml` of a content folder defines.
pub fn class_keys(content_folder: &Path) -> Result<Vec<game::ClassKey>, ContentError> {
    classes::ClassContent::load(content_folder)?.keys()
}

/// A generation or settings file could not be read or contained invalid data.
#[derive(Debug, Error)]
#[error(transparent)]
pub struct ContentError(FileError);

#[derive(Debug, Error)]
enum FileError {
    #[error(
        "invalid game profile name \"{}\": start with an ASCII letter or digit, then use ASCII letters, digits or ._-",
        escape_controls(.0)
    )]
    InvalidProfile(String),
    #[error("game profile {name:?} is absent from the generation ({})", diagnostic_path(.path))]
    MissingProfile { path: PathBuf, name: String },
    #[error("{}: no value configured for {field}", diagnostic_path(.profile))]
    MissingRule { profile: PathBuf, field: &'static str },
    #[error("{}: {source}", diagnostic_path(.path))]
    Read { path: PathBuf, source: io::Error },
    #[error("{}:{line}: {reason}", diagnostic_path(.path))]
    Invalid { path: PathBuf, line: usize, reason: String },
    #[error("{}: {reason}", diagnostic_path(.path))]
    Unlocated { path: PathBuf, reason: String },
}

impl ContentError {
    /// A missing profile points back to the caller that selected its name.
    pub fn is_missing_game_profile(&self) -> bool {
        matches!(self.0, FileError::MissingProfile { .. })
    }

    /// The line and reason of a mistake that sits on one line of a file.
    pub fn location(&self) -> Option<(usize, &str)> {
        match &self.0 {
            FileError::Invalid { line, reason, .. } => Some((*line, reason)),
            _ => None,
        }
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
        toml::from_str(&self.text).map_err(|error: toml::de::Error| {
            let span = error.span();
            let reason = toml_reason(error, &self.text);
            match span {
                Some(span) => self.error_at(span.start, reason),
                None => ContentError(FileError::Unlocated {
                    path: self.path.clone(),
                    reason,
                }),
            }
        })
    }

    fn wrong<T>(&self, value: &Spanned<T>, reason: impl Into<String>) -> ContentError {
        self.error_at(value.span().start, reason)
    }

    fn error_at(&self, offset: usize, reason: impl Into<String>) -> ContentError {
        ContentError::new(&self.path, line_at(self.text.as_bytes(), offset), reason)
    }
}

/// Display a source path without letting its characters alter the diagnostic.
pub fn diagnostic_path(path: &Path) -> String {
    escape_controls(&path.to_string_lossy())
}

/// Keep available TOML locations and key paths without excerpts; only Serde's unknown fields and variants use raw names.
pub fn diagnostic_toml(error: &toml::de::Error) -> String {
    diagnostic_toml_in(error, "")
}

/// Like [`diagnostic_toml`], using the original document to name a duplicate key when TOML omits its path.
pub fn diagnostic_toml_in(error: &toml::de::Error, document: &str) -> String {
    let reason = toml_reason(error.clone(), document);
    let rendered = error.to_string();
    match rendered.lines().next() {
        Some(location) if error.span().is_some() && location.starts_with("TOML parse error at line ") => {
            format!("{}: {reason}", escape_controls(location))
        }
        _ => reason,
    }
}

fn escape_controls(text: &str) -> String {
    escape_text(text, Quoting::Raw)
}

fn toml_reason(mut error: toml::de::Error, document: &str) -> String {
    error.set_input(None);
    let rendered = error.to_string();
    let message = error.message();
    let suffix = rendered.strip_prefix(message).unwrap_or_default().trim();
    let mut reason = if message.starts_with("unknown field `") || message.starts_with("unknown variant `") {
        escape_controls(message)
    } else {
        escape_text(message, Quoting::Formatted)
    };
    if !suffix.is_empty() {
        reason.push(' ');
        reason.push_str(&escape_controls(suffix));
    } else if message == "duplicate key"
        && let Some(key) = error.span().and_then(|span| document.get(span))
        && !key.is_empty()
    {
        reason.push_str(&format!(" `{}`", escape_controls(key)));
    }
    reason
}

enum Quoting {
    Raw,
    Formatted,
}

fn escape_text(text: &str, quoting: Quoting) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' | '\'' | '\\' if matches!(quoting, Quoting::Formatted) => escaped.push(character),
            // Hangul fillers are invisible even though Rust treats them as printable.
            '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' => escaped.extend(character.escape_unicode()),
            _ => escaped.extend(character.escape_debug()),
        }
    }
    escaped
}

fn line_at(bytes: &[u8], offset: usize) -> usize {
    bytes.iter().take(offset).filter(|&&byte| byte == b'\n').count() + 1
}
