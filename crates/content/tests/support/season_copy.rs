//! A copy of season 1 that selects the item package a test asks for.

use std::fs;
use std::path::Path;

use crate::support::TestDirectory;

/// Without a catalog the copy loads what characters hold today, whatever season 1 comes to select.
#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
pub fn season_copy(catalog: Option<&str>) -> TestDirectory {
    let folder = TestDirectory::new().expect("folder");
    let season = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    copy(&season, folder.path());
    let manifest = folder.path().join("generation.toml");
    let text = fs::read_to_string(&manifest).expect("manifest");
    let mut table: toml::Table = text.parse().expect("manifest");
    table.remove("catalog");
    if let Some(catalog) = catalog {
        table.insert("catalog".to_owned(), catalog.into());
    }
    fs::write(manifest, toml::to_string(&table).expect("manifest")).expect("manifest");
    folder
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("folder");
    for entry in fs::read_dir(from).expect("season") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}
