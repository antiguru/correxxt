//! The user guide shows the SDK example that the release checks build against each archive and
//! package (`.github/workflows/release.yml`): its two code blocks are the files in `docs/sdk/`,
//! `host.c` without its leading comments.

#[path = "support/guide.rs"]
mod guide;

use guide::block;
use std::path::{Path, PathBuf};

fn docs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs")
}

#[test]
fn the_user_guide_shows_the_sdk_example_as_it_is_built() {
    let guide = std::fs::read_to_string(docs().join("embedding.md")).expect("the embedding guide");
    let host_c = std::fs::read_to_string(docs().join("sdk/host.c")).expect("host.c");
    let code: String = host_c
        .lines()
        .skip_while(|line| line.starts_with("/*") || line.starts_with(" *"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(block(&guide, "### The SDK example", "c"), code);
    let host_rex = std::fs::read_to_string(docs().join("sdk/host.rex")).expect("host.rex");
    assert_eq!(block(&guide, "### The SDK example", "rexx"), host_rex);
}
