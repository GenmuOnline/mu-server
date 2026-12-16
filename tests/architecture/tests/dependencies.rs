//! Quién puede usar a quién. Una crate nueva, o una dependencia nueva entre crates propias, se agrega acá a propósito.

// El permiso de clippy.toml alcanza a las funciones #[test], no a las que ellas usan.
#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use serde_json::Value;

const ALLOWED: &[(&str, &[&str])] = &[
    ("architecture", &[]),
    ("protocol", &[]),
    ("foxanti", &["protocol"]),
    ("runtime", &["protocol"]),
    ("mu-login", &["protocol", "runtime", "foxanti"]),
];

/// Las crates del proyecto, y qué otras crates del proyecto usa cada una.
fn internal_dependencies() -> BTreeMap<String, BTreeSet<String>> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata tiene que poder ejecutarse");
    assert!(
        output.status.success(),
        "cargo metadata falló: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let metadata: Value = serde_json::from_slice(&output.stdout).expect("cargo metadata devuelve JSON");
    let packages = metadata["packages"].as_array().expect("hay una lista de paquetes");
    let name_of = |value: &Value| value["name"].as_str().expect("todo paquete tiene nombre").to_owned();
    let own: BTreeSet<String> = packages.iter().map(name_of).collect();

    packages
        .iter()
        .map(|package| {
            let uses = package["dependencies"]
                .as_array()
                .expect("hay una lista de dependencias")
                .iter()
                .map(name_of)
                .filter(|name| own.contains(name))
                .collect();
            (name_of(package), uses)
        })
        .collect()
}

#[test]
fn crates_only_use_what_they_may() {
    let allowed: BTreeMap<&str, &[&str]> = ALLOWED.iter().copied().collect();
    for (name, uses) in internal_dependencies() {
        let may_use = allowed
            .get(name.as_str())
            .unwrap_or_else(|| panic!("`{name}` no está en la tabla ALLOWED"));
        for used in uses {
            assert!(may_use.contains(&used.as_str()), "`{name}` no puede usar `{used}`");
        }
    }
}

#[test]
fn every_crate_in_the_table_exists() {
    let found = internal_dependencies();
    for (name, _) in ALLOWED {
        assert!(
            found.contains_key(*name),
            "`{name}` está en la tabla ALLOWED, pero no existe"
        );
    }
}
