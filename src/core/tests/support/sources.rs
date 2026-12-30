//! The workspace's sources, for the tests that hold a rule over all of them.

use std::path::{Path, PathBuf};

/// The workspace root, which is two directories above this crate.
pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root is two directories above this crate")
}

/// Every `.rs` file under `src/`, workspace-relative and sorted.
pub fn rust_files() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut found = Vec::new();
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("a readable directory under src/") {
            let path = entry.expect("a readable directory entry").path();
            if path.is_dir() {
                // `target` directories hold generated sources that no policy
                // here is about, and a stray one would make this test depend
                // on whether somebody had built inside a crate.
                if path.file_name().is_some_and(|name| name == "target") {
                    continue;
                }
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let relative = path
                    .strip_prefix(&root)
                    .expect("every path came from under the root")
                    .to_owned();
                found.push(relative);
            }
        }
    }
    found.sort();
    found
}

/// `line` with any `//` comment cut off, so that prose about `unsafe` -- of
/// which `bytes.rs` has a good deal, including every `SAFETY:` note -- is not
/// read as code saying it.
pub fn code_of(line: &str) -> &str {
    match line.find("//") {
        Some(at) => &line[..at],
        None => line,
    }
}
