//! Who may use whom. A new crate, or a new dependency between our own crates, is added here on purpose.

// The permission in clippy.toml covers #[test] functions, not the helpers they call.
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

/// The crates of the project, and which other crates of the project each one uses.
fn internal_dependencies() -> BTreeMap<String, BTreeSet<String>> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata must be able to run");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let metadata: Value = serde_json::from_slice(&output.stdout).expect("cargo metadata returns JSON");
    let packages = metadata["packages"].as_array().expect("there is a list of packages");
    let name_of = |value: &Value| value["name"].as_str().expect("every package has a name").to_owned();
    let own: BTreeSet<String> = packages.iter().map(name_of).collect();

    packages
        .iter()
        .map(|package| {
            let uses = package["dependencies"]
                .as_array()
                .expect("there is a list of dependencies")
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
            .unwrap_or_else(|| panic!("`{name}` is not in the ALLOWED table"));
        for used in uses {
            assert!(may_use.contains(&used.as_str()), "`{name}` may not use `{used}`");
        }
    }
}

#[test]
fn every_crate_in_the_table_exists() {
    let found = internal_dependencies();
    for (name, _) in ALLOWED {
        assert!(
            found.contains_key(*name),
            "`{name}` is in the ALLOWED table, but does not exist"
        );
    }
}
