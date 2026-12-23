use std::fs;
use std::path::{Path, PathBuf};

use toml::Spanned;

use crate::{ContentError, Source, profile};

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
        return Err(manifest.wrong(catalog, format!("invalid catalog name {name:?}")));
    }
    let catalogs = content.join("catalogs");
    let folder = catalogs.join(name);
    if folder.is_dir() {
        return Ok(folder.join("items.toml"));
    }
    let available = folder_names(&catalogs).join(", ");
    Err(manifest.wrong(catalog, format!("unknown catalog {name:?}; available: {available}")))
}

// A missing or unreadable folder offers nothing, and the error still names the bad value.
fn folder_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}
