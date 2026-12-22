//! Which crates of the project may use which.

#![allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use serde::Deserialize;

const ALLOWED: &[(&str, &[&str])] = &[
    ("architecture", &[]),
    ("game", &[]),
    ("content", &["game"]),
    ("protocol", &[]),
    ("obfuscation", &["protocol"]),
    ("runtime", &["protocol"]),
    ("storage", &[]),
    ("config", &["runtime", "storage"]),
    ("protocol-gen", &[]),
    ("mu-login", &["protocol", "runtime", "obfuscation", "storage", "config"]),
    (
        "mu-world",
        &[
            "runtime",
            "storage",
            "config",
            "content",
            "game",
            "protocol",
            "obfuscation",
        ],
    ),
];

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
}

fn workspace_packages() -> Vec<Package> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata must be able to run");
    let metadata: Metadata = serde_json::from_slice(&output.stdout).expect("cargo metadata returns its packages");
    metadata.packages
}

#[test]
fn crates_only_use_what_they_may() {
    let allowed: BTreeMap<&str, &[&str]> = ALLOWED.iter().copied().collect();
    let packages = workspace_packages();
    let ours: BTreeSet<&str> = packages.iter().map(|package| package.name.as_str()).collect();

    for package in &packages {
        let may_use = allowed
            .get(package.name.as_str())
            .unwrap_or_else(|| panic!("`{}` is not in the ALLOWED table", package.name));
        let used = package.dependencies.iter().map(|dependency| dependency.name.as_str());
        for name in used.filter(|name| ours.contains(name)) {
            assert!(may_use.contains(&name), "`{}` may not use `{name}`", package.name);
        }
    }
}

#[test]
fn every_crate_in_the_table_exists() {
    let packages = workspace_packages();
    for (name, _) in ALLOWED {
        assert!(
            packages.iter().any(|package| package.name == *name),
            "`{name}` is in the ALLOWED table, but does not exist"
        );
    }
}

#[test]
fn pure_crates_do_not_depend_on_rand() {
    for package in workspace_packages() {
        if matches!(package.name.as_str(), "game" | "protocol" | "obfuscation") {
            assert!(
                package.dependencies.iter().all(|dependency| dependency.name != "rand"),
                "`{}` may not use `rand`",
                package.name
            );
        }
    }
}
