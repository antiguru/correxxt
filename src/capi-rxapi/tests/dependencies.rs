//! The workspace crates `librexxapi` is built from, read from the manifests with
//! `cargo metadata`: no interpreter crate is among them.
//!
//! `librexxapi` forwards every name to `librexx`, which owns the API's state; a second copy of
//! the interpreter or of the API client linked in would keep state of its own. Such a copy need
//! export no name, so the library's exported symbols cannot show it, and this test keeps the
//! crates out by name instead of by reading symbols.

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

/// Each workspace member's name and the names of its normal dependencies on any target, from
/// `cargo metadata --no-deps`, which reads the workspace's manifests and no registry.
fn workspace_dependencies() -> BTreeMap<String, Vec<String>> {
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
    let metadata: Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");
    metadata["packages"]
        .as_array()
        .expect("a package list")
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
