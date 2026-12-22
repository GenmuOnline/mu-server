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

const PURE_CRATES: &[&str] = &["game", "protocol", "obfuscation"];

const KNOWN_RANDOMNESS_CRATES: &[&str] = &[
    "fastrand",
    "getrandom",
    "nanorand",
    "oorandom",
    "quad-rand",
    "rand",
    "rand_chacha",
    "rand_core",
    "rand_distr",
    "rand_hc",
    "rand_isaac",
    "rand_jitter",
    "rand_mt",
    "rand_os",
    "rand_pcg",
    "rand_xorshift",
    "rand_xoshiro",
    "tinyrand",
    "wyrand",
];

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_members: BTreeSet<String>,
    resolve: Option<Resolve>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<ResolvedPackage>,
}

#[derive(Deserialize)]
struct ResolvedPackage {
    id: String,
    deps: Vec<ResolvedDependency>,
}

#[derive(Deserialize)]
struct ResolvedDependency {
    pkg: String,
    dep_kinds: Vec<DependencyKind>,
}

#[derive(Deserialize)]
struct DependencyKind {
    kind: Option<String>,
}

fn cargo_metadata(options: &[&str]) -> Metadata {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--format-version", "1"])
        .args(options)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata must be able to run");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("cargo metadata returns its packages")
}

fn workspace_packages() -> Vec<Package> {
    cargo_metadata(&["--no-deps"]).packages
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
fn pure_crates_do_not_declare_rand_directly() {
    for package in workspace_packages() {
        if PURE_CRATES.contains(&package.name.as_str()) {
            assert!(
                !package.dependencies.iter().any(|dependency| dependency.name == "rand"),
                "`{}` declares `rand` directly",
                package.name
            );
        }
    }
}

#[test]
fn pure_crates_exclude_known_randomness_crates_from_normal_dependencies() {
    let metadata = cargo_metadata(&["--all-features"]);
    let resolve = metadata
        .resolve
        .expect("full cargo metadata includes resolved dependencies");
    let names: BTreeMap<_, _> = metadata
        .packages
        .iter()
        .map(|package| (package.id.as_str(), package.name.as_str()))
        .collect();
    let graph: BTreeMap<_, _> = resolve
        .nodes
        .iter()
        .map(|package| (package.id.as_str(), &package.deps))
        .collect();
    let mut violations = Vec::new();

    for &root in PURE_CRATES {
        let package = metadata
            .packages
            .iter()
            .find(|package| package.name == root && metadata.workspace_members.contains(&package.id))
            .expect("the pure crate is a workspace member");
        let mut pending = vec![package.id.as_str()];
        let mut visited = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let name = names[id];
            if KNOWN_RANDOMNESS_CRATES.contains(&name) {
                violations.push(format!("`{root}` reaches `{name}` through normal dependencies"));
            }
            pending.extend(
                graph[id]
                    .iter()
                    .filter(|dependency| dependency.dep_kinds.iter().any(|kind| kind.kind.is_none()))
                    .map(|dependency| dependency.pkg.as_str()),
            );
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}
