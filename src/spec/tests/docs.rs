//! The pages under `docs/` and the book the site has of them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use correxxt_spec::{doc_links, render_doc};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `text` as the page at `here` of the book of `v1`, which has the pages
/// `user-guide.md` and `design/testing.md`.
fn rendered(here: &str, text: &str) -> String {
    let pages = ["user-guide.md", "design/testing.md"].map(PathBuf::from);
    render_doc(text, Path::new(here), &pages.into(), &repository(), "v1")
}

#[test]
fn links_within_the_book_and_to_the_web_stay() {
    let text = "[a](user-guide.md#known-limits), [b](#here), [c](https://example.org/x.md) \
                and [d](design/testing.md)\n";
    assert_eq!(rendered("user-guide.md", text), text);
}

#[test]
fn a_link_to_the_specification_leads_to_the_published_one() {
    assert_eq!(
        rendered(
            "user-guide.md",
            "[a](../spec/src/native/threads.md) [b](../spec/src/deviations.md#40-buffered-output)\n"
        ),
        "[a](../../spec/v1/native/threads.html) [b](../../spec/v1/deviations.html#deviation-40)\n"
    );
    assert_eq!(
        rendered(
            "design/testing.md",
            "[a](../../spec/src/conventions.md#errors-and-results)\n"
        ),
        "[a](../../../spec/v1/conventions.html#errors-and-results)\n"
    );
}

#[test]
fn a_link_to_another_file_leads_to_github() {
    assert_eq!(
        rendered("user-guide.md", "[a](../README.md#x) and [b](sdk)\n"),
        "[a](https://github.com/antiguru/correxxt/blob/v1/README.md#x) and \
         [b](https://github.com/antiguru/correxxt/tree/v1/docs/sdk)\n"
    );
}

#[test]
fn code_holds_no_link() {
    let text = "`[a](../README.md)` and\n\n   ```sh\n   [b](../README.md)\n   ```\n\n\
                ```rexx\n[c](../README.md)\n```\n";
    assert_eq!(rendered("user-guide.md", text), text);
}

/// Every page under `docs/`, relative to it.
fn pages() -> BTreeSet<PathBuf> {
    let docs = repository().join("docs");
    let mut pages = BTreeSet::new();
    let mut folders = vec![docs.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("a readable folder") {
            let path = entry.expect("a readable entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension() == Some("md".as_ref()) {
                let page = path.strip_prefix(&docs).expect("a path under docs/");
                pages.insert(page.to_path_buf());
            }
        }
    }
    assert!(pages.remove(Path::new("SUMMARY.md")), "no docs/SUMMARY.md");
    pages
}

fn text(page: &Path) -> String {
    let path = repository().join("docs").join(page);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_book_has_every_page() {
    let summary = text(Path::new("SUMMARY.md"));
    let listed: Vec<PathBuf> = (doc_links(&summary).iter())
        .map(|link| PathBuf::from(&link.target))
        .collect();
    let once: BTreeSet<PathBuf> = listed.iter().cloned().collect();
    assert_eq!(listed.len(), once.len(), "a page is listed twice");
    assert_eq!(once, pages(), "docs/SUMMARY.md lists the pages under docs/");
}

#[test]
fn every_link_of_a_page_leads_to_a_file() {
    let mut broken = Vec::new();
    let mut files = 0;
    for page in pages() {
        for link in doc_links(&text(&page)) {
            let Some(file) = link.file(&page) else {
                continue;
            };
            files += 1;
            if !repository().join(&file).exists() {
                broken.push(format!("{}: {}", page.display(), link.target));
            }
        }
    }
    assert!(files > 0, "no page links to a file");
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
