//! `--muna-types` helps a module author without starting a world.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{fs, io};

const EXAMPLE: &str = include_str!("../../../config/mu-world.example.toml");

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> io::Result<Self> {
        let folder = std::env::temp_dir().join(format!("mu-world-types-{label}-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

const SETTINGS: &str = "[muna]\napi = 1\nmodules = ['broken']\n[muna.limits]\nmodules = 1\n\
    source_bytes = 1024\nmemory_bytes = 4194304\ntimeout_ms = 500\nadditions_per_class = 1\n";

const OPTIONS: &str = "export type StarterOptions = {
    skill: number?,
    luck: number?,
    additional: number?,
    excellent: number?,
    wing_special: number?,
}";

const SETTINGS_FIELDS: &str = "export type StarterSettings = {
    level: number?,
    durability: number?,
    options: StarterOptions?,
    count: number?,
    slot: number?,
}";

/// Runs the program without a database address, so it cannot be opening one.
fn types(scratch: &Scratch, generation: &Path) -> io::Result<Output> {
    types_with(scratch, generation, SETTINGS)
}

fn types_with(scratch: &Scratch, generation: &Path, settings: &str) -> io::Result<Output> {
    fs::write(scratch.0.join("world-settings.toml"), settings)?;
    // Written as TOML, so that a path with backslashes stays a path.
    let generation = toml::Value::from(generation.display().to_string()).to_string();
    let config = EXAMPLE
        .replace("obfuscation = true", "obfuscation = false")
        .replace("\"../generations/season-1\"", &generation)
        .replace("[client]", "content_settings = \"world-settings.toml\"\n\n[client]");
    let path = scratch.0.join("world.toml");
    fs::write(&path, config)?;
    Command::new(env!("CARGO_BIN_EXE_mu-world"))
        .arg("--config")
        .arg(&path)
        .arg("--muna-types")
        .env_remove("DATABASE_URL")
        .output()
}

fn declarations(output: io::Result<Output>) -> Result<String, Box<dyn Error>> {
    let output = output?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

#[test]
fn muna_types_follow_the_generation() {
    let scratch = Scratch::new("bundled").expect("scratch folder");
    let declarations = declarations(types(&scratch, &season_one())).expect("declarations");
    for expected in [
        "read dark_lord: CharacterClass",
        "read ring_of_warrior_40: ItemDefinition",
        "read ring_of_warrior_80: ItemDefinition",
        "read required_strength: (self: ItemDefinition, level: number) -> number,",
        "read add: (self: StarterKit, item: ItemDefinition, settings: StarterSettings?) -> (),",
        OPTIONS,
        SETTINGS_FIELDS,
        "on_starter",
    ] {
        assert!(declarations.contains(expected), "{expected}: {declarations}");
    }
}

#[test]
fn muna_types_drop_the_keys_a_catalog_no_longer_has() {
    let scratch = Scratch::new("trimmed").expect("scratch folder");
    let generation = scratch.0.join("generation");
    copy_folder(&season_one(), &generation).expect("copy the generation");
    let items = generation.join("content/items.toml");
    let catalog = fs::read_to_string(&items).expect("read the catalog");
    let renamed = catalog.replace("ring_of_warrior_80", "ring_of_the_brave");
    fs::write(&items, renamed).expect("write the catalog");
    let declarations = declarations(types(&scratch, &generation)).expect("declarations");
    assert!(declarations.contains("read ring_of_the_brave: ItemDefinition"));
    assert!(!declarations.contains("ring_of_warrior_80"));
}

#[test]
fn muna_types_refuse_the_api_version_a_start_would_refuse() {
    let scratch = Scratch::new("old-api").expect("scratch folder");
    let settings = SETTINGS.replace("api = 1", "api = 2");
    let output = types_with(&scratch, &season_one(), &settings).expect("run mu-world");
    assert!(!output.status.success() && output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    for detail in ["\"Main\"", "world-settings.toml:2:", "muna.api is 2"] {
        assert!(error.contains(detail), "{error}");
    }
}
