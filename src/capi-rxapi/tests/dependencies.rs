//! The workspace crates `librexxapi` is built from, read from the manifests with
//! `cargo metadata`: no interpreter crate is among them.
//!
//! `librexxapi` forwards every name to `librexx`, which owns the API's state; a second copy of
//! the interpreter or of the API client linked in would keep state of its own. Such a copy need
//! export no name, so the library's exported symbols cannot show it, and this test keeps the
//! crates out by name instead of by reading symbols.
//!
//! The same manifests say whether cargo optimizes the two libraries at link time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

/// The workspace crates the library is built from, through its normal dependencies on every
/// target. `correxxt-api` holds the `#[repr(C)]` structs of `api/rexx.h`, and the rest are what
/// it needs in turn. A crate added here is linked into `librexxapi`: it must not be one of the
/// interpreter's (`correxxt`, `correxxt-rxapi`, `correxxt-classes`, `correxxt-lib`,
/// `correxxt-parse`), nor `correxxt-capi`, which builds `librexx` itself.
const BUILT_FROM: &[&str] = &[
    "correxxt-api",
    "correxxt-cast",
    "correxxt-core",
    "correxxt-forks",
    "correxxt-held",
    "correxxt-inventory",
    "correxxt-names",
    "correxxt-num",
];

/// The crate's directory where the test runs: the one nextest sets for a remapped archive, or
/// the one it was built in.
fn manifest_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from)
}

/// The workspace's packages, from `cargo metadata --no-deps`, which reads the manifests and no
/// registry.
fn workspace_packages() -> Vec<Value> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(&cargo)
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(manifest_dir().join("Cargo.toml"))
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut metadata: Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");
    match metadata["packages"].take() {
        Value::Array(packages) => packages,
        other => panic!("not a package list: {other}"),
    }
}

/// Each workspace member's name and the names of its normal dependencies on any target.
fn workspace_dependencies() -> BTreeMap<String, Vec<String>> {
    workspace_packages()
        .iter()
        .map(|package| {
            let name = package["name"].as_str().expect("a package name").to_owned();
            let dependencies = package["dependencies"]
                .as_array()
                .expect("a dependency list")
                .iter()
                .filter(|dependency| dependency["kind"].is_null())
                .map(|dependency| {
                    dependency["name"]
                        .as_str()
                        .expect("a dependency name")
                        .to_owned()
                })
                .collect();
            (name, dependencies)
        })
        .collect()
}

/// The `lto` of the release profile reaches a library only when each of its crate types can take
/// it: cargo builds a `cdylib` that is also an `rlib` without. `rexx` runs the interpreter in
/// `librexx`, so with a second crate type there the whole interpreter would lose it, with nothing
/// failing and no warning.
#[test]
fn both_libraries_are_a_cdylib_alone() {
    let packages = workspace_packages();
    for name in ["correxxt-capi", "correxxt-capi-rxapi"] {
        let package = packages
            .iter()
            .find(|package| package["name"] == name)
            .expect("the crate is a workspace member");
        let libraries: Vec<&Value> = package["targets"]
            .as_array()
            .expect("a target list")
            .iter()
            .map(|target| &target["crate_types"])
            .filter(|types| {
                types
                    .as_array()
                    .is_some_and(|types| types.iter().any(|kind| kind == "cdylib"))
            })
            .collect();
        assert_eq!(libraries, [&serde_json::json!(["cdylib"])], "{name}");
    }
}

#[test]
fn the_library_is_built_from_no_interpreter_crate() {
    let members = workspace_dependencies();
    let mut reached = BTreeSet::new();
    let mut pending = vec!["correxxt-capi-rxapi".to_owned()];
    while let Some(name) = pending.pop() {
        let dependencies = members.get(&name).expect("the crate is a workspace member");
        for dependency in dependencies {
            if members.contains_key(dependency) && reached.insert(dependency.clone()) {
                pending.push(dependency.clone());
            }
        }
    }
    let expected: BTreeSet<String> = BUILT_FROM.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(reached, expected);
}
