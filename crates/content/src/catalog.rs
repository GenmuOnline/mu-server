use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use toml::Spanned;

use crate::{ContentError, Source, diagnostic_path, profile};

/// The item file of the generation: a package under `catalogs`, or the content folder itself.
pub(crate) fn items_file(
    manifest: &Source,
    content: &Path,
    catalog: Option<&Spanned<String>>,
) -> Result<PathBuf, ContentError> {
    let Some(catalog) = catalog else {
        return Ok(content.join("items.toml"));
    };
    let name = catalog.get_ref();
    if !profile::is_file_name(name) {
        let reason = format!(
            "invalid catalog name {name:?}: start with an ASCII letter or digit, then use ASCII letters, digits or ._-"
        );
        return Err(manifest.wrong(catalog, reason));
    }
    selected(&content.join("catalogs"), name).map_err(|reason| manifest.wrong(catalog, reason))
}

fn selected(catalogs: &Path, name: &str) -> Result<PathBuf, String> {
    let folder = catalogs.join(name);
    let file = folder.join("items.toml");
    if found(&folder)?.is_some_and(|metadata| metadata.is_dir()) {
        return match found(&file)? {
            Some(_) => Ok(file),
            None => Err(format!("catalog {name:?} has no items.toml")),
        };
    }
    let names = selectable(catalogs)?;
    let available = if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    };
    Err(format!("unknown catalog {name:?}; available: {available}"))
}

// Only a missing path means there is nothing there: any other failure is reported as itself.
fn found(path: &Path) -> Result<Option<Metadata>, String> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unreadable(path, &error)),
    }
}

fn unreadable(path: &Path, error: &io::Error) -> String {
    format!("cannot read {}: {error}", diagnostic_path(path))
}

fn selectable(folder: &Path) -> Result<Vec<String>, String> {
    if found(folder)?.is_none() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).map_err(|error| unreadable(folder, &error))? {
        let entry = entry.map_err(|error| unreadable(folder, &error))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if profile::is_file_name(&name) && entry.path().join("items.toml").is_file() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}
