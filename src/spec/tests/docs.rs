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
fn published_references_and_examples_follow_the_guides_version() {
    assert_eq!(
        rendered(
            "design/native-api.md",
            "[C](https://antiguru.github.io/correxxt/capi/) \
             [Rust](https://antiguru.github.io/correxxt/api/)\n"
        ),
        "[C](../../../capi/v1/) [Rust](../../../api/v1/)\n"
    );
    assert_eq!(
        rendered(
            "user-guide.md",
            "[Learn](https://antiguru.github.io/correxxt/tutorial/) \
             [Run](https://antiguru.github.io/correxxt/playground/#program=say%202%20%2B%202)\n"
        ),
        "[Learn](../../tutorial/v1/) \
         [Run](../../tutorial/v1/playground.html#program=say%202%20%2B%202)\n"
    );
    for file in ["correxxt.wasm", "wasi.js", "THIRD-PARTY-NOTICES.txt"] {
        let link = format!("[{file}](https://antiguru.github.io/correxxt/tutorial/main/{file})");
        assert_eq!(
            rendered("embedding.md", &link),
            format!("[{file}](../../tutorial/v1/{file})")
        );
    }
    let fixed = "[Report](https://antiguru.github.io/correxxt/conformance/) \
                 [Pinned](https://antiguru.github.io/correxxt/api/v0/) \
                 [Module](https://antiguru.github.io/correxxt/tutorial/v0/correxxt.wasm)\n";
    assert_eq!(rendered("user-guide.md", fixed), fixed);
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

/// The anchors that GitHub gives the headings of `markdown`: the text of each
/// in lower case, blanks as `-` and other punctuation left out, with `-1`,
/// `-2` and so on after one that came before.
fn anchors(markdown: &str) -> BTreeSet<String> {
    let mut anchors = BTreeSet::new();
    let mut fence = None;
    for line in markdown.lines() {
        let line = line.trim_start();
        let ticks = line.bytes().take_while(|b| *b == b'`').count();
        match fence {
            Some(open) if ticks >= open => fence = None,
            None if ticks >= 3 => fence = Some(ticks),
            None => {
                let text = line.trim_start_matches('#');
                if text.len() == line.len() || !text.starts_with(' ') {
                    continue;
                }
                // A link's target is no part of the heading's text.
                let mut heading = text.trim().to_string();
                for link in doc_links(text.trim()).into_iter().rev() {
                    heading.replace_range(link.at, "");
                }
                let anchor: String = (heading.to_lowercase().chars())
                    .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                    .map(|c| if c == ' ' { '-' } else { c })
                    .collect();
                let again = (1..).map(|n| format!("{anchor}-{n}"));
                let free = std::iter::once(anchor.clone())
                    .chain(again)
                    .find(|a| !anchors.contains(a));
                anchors.extend(free);
            }
            Some(_) => {}
        }
    }
    anchors
}

#[test]
fn a_heading_has_the_anchor_that_github_gives_it() {
    let text = "# A `b_c`, and D's e-f\n```sh\n# no heading\n```\n## [Link](x.md) 1.0\n## Same\n## Same\n#1 no\n";
    let expected = ["a-b_c-and-ds-e-f", "link-10", "same", "same-1"].map(String::from);
    assert_eq!(anchors(text), expected.into());
}

#[test]
fn every_link_of_a_page_leads_to_a_file_and_a_heading() {
    let mut broken = Vec::new();
    let (mut files, mut headings) = (0, 0);
    for page in pages() {
        let markdown = text(&page);
        for link in doc_links(&markdown) {
            let anchor = link.target.split_once('#').map(|(_, anchor)| anchor);
            let target = match link.file(&page) {
                Some(file) => repository().join(file),
                // A place on the page itself, or a web address.
                None if link.target.starts_with('#') => repository().join("docs").join(&page),
                None => continue,
            };
            files += 1;
            let leads = target.exists()
                && anchor.is_none_or(|anchor| {
                    headings += 1;
                    let text = std::fs::read_to_string(&target).expect("a readable page");
                    anchors(&text).contains(anchor)
                });
            if !leads {
                broken.push(format!("{}: {}", page.display(), link.target));
            }
        }
    }
    assert!(files > 0 && headings > 0, "no page links to a heading");
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
