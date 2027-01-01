//! The links of the pages under `docs/`, for the book the site has of them.
//!
//! The pages link as files of the repository, so that GitHub shows them. In
//! the book, a link to another of its pages stays, one to a page of the
//! specification leads to the specification published beside the book, and one
//! to any other file leads to the file on GitHub. Links to the API references,
//! tutorial and playground select the same version as the book.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use crate::deviation_anchor;
use crate::mention::{DEVIATIONS_PAGE, closing_run, link_end, run_length};
use crate::page::closes;

const REPOSITORY: &str = "https://github.com/antiguru/correxxt";

/// A link of a page under `docs/`: its target as written and where that
/// stands in the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocLink {
    pub target: String,
    pub at: Range<usize>,
}

impl DocLink {
    /// The file of the repository that the link leads to from the page at
    /// `here`, a path relative to `docs/`; `None` for a web address and for a
    /// place on the page itself.
    pub fn file(&self, here: &Path) -> Option<PathBuf> {
        let (path, _) = split_anchor(&self.target);
        if path.is_empty() || path.contains(':') {
            return None;
        }
        let from = Path::new("docs").join(here);
        let mut file = PathBuf::new();
        for part in from.parent()?.join(path).components() {
            match part {
                Component::ParentDir => {
                    file.pop();
                }
                Component::Normal(name) => file.push(name),
                _ => {}
            }
        }
        Some(file)
    }
}

fn split_anchor(target: &str) -> (&str, Option<&str>) {
    match target.split_once('#') {
        Some((path, anchor)) => (path, Some(anchor)),
        None => (target, None),
    }
}

/// Every inline link of `text`, a whole page, in order. Code blocks and code
/// spans hold none.
pub fn doc_links(text: &str) -> Vec<DocLink> {
    let mut links = Vec::new();
    let mut fence: Option<usize> = None;
    let mut paragraph = 0;
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        // A fence may be indented, as in a list.
        let line = raw.trim();
        if let Some(open) = fence {
            if closes(line, open) {
                fence = None;
            }
            paragraph = offset;
            continue;
        }
        let ticks = line.bytes().take_while(|b| *b == b'`').count();
        let opens = ticks >= 3 && !line.get(ticks..).unwrap_or("").contains('`');
        if line.is_empty() || opens {
            scan(text, paragraph..start, &mut links);
            paragraph = offset;
        }
        if opens {
            fence = Some(ticks);
        }
    }
    scan(text, paragraph..text.len(), &mut links);
    links
}

/// The links of the paragraph at `range` of `text`.
fn scan(text: &str, range: Range<usize>, links: &mut Vec<DocLink>) {
    let base = range.start;
    let para = text.get(range).unwrap_or("");
    let bytes = para.as_bytes();
    let mut i = 0;
    while let Some(b) = bytes.get(i) {
        match b {
            b'\\' => i += 2,
            b'`' => {
                let run = run_length(bytes, i, b'`');
                i = closing_run(bytes, i + run, run).unwrap_or(i + run);
            }
            b']' if bytes.get(i + 1) == Some(&b'(') => {
                let end = link_end(bytes, i + 2);
                if let Some(target) = para.get(i + 2..end) {
                    links.push(DocLink {
                        target: target.to_string(),
                        at: base + i + 2..base + end,
                    });
                }
                i = end;
            }
            _ => i += 1,
        }
    }
}

/// `text`, the page at `here`, with its links as the book of `version` needs
/// them. `pages` are the book's pages; they and `here` are relative to
/// `docs/`, which `repository` holds. `version` is `main` or a tag: the name
/// of the book's directory on the site, of the specification's there, and of
/// the revision on GitHub.
pub fn render_doc(
    text: &str,
    here: &Path,
    pages: &BTreeSet<PathBuf>,
    repository: &Path,
    version: &str,
) -> String {
    let up = "../".repeat(here.components().count() + 1);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for link in doc_links(text) {
        let (path, anchor) = split_anchor(&link.target);
        let Some(file) = link.file(here) else {
            if let Some(target) = published(path, &up, version) {
                out.push_str(text.get(copied..link.at.start).unwrap_or(""));
                out.push_str(&target);
                // Leave the fragment, including a playground program, verbatim.
                copied = link.at.start + path.len();
            }
            continue;
        };
        if (file.strip_prefix("docs")).is_ok_and(|page| pages.contains(page)) {
            continue;
        }
        let page =
            (file.strip_prefix("spec/src").ok()).filter(|p| p.extension() == Some("md".as_ref()));
        let (mut target, anchor) = if let Some(page) = page {
            let anchor = anchor.map(|a| match entry(page, a) {
                Some(n) => deviation_anchor(n),
                None => a.to_string(),
            });
            (
                format!(
                    "{up}spec/{version}/{}",
                    slashes(&page.with_extension("html"))
                ),
                anchor,
            )
        } else {
            let kind = if repository.join(&file).is_dir() {
                "tree"
            } else {
                "blob"
            };
            (
                format!("{REPOSITORY}/{kind}/{version}/{}", slashes(&file)),
                anchor.map(str::to_string),
            )
        };
        if let Some(anchor) = anchor {
            target.push('#');
            target.push_str(&anchor);
        }
        out.push_str(text.get(copied..link.at.start).unwrap_or(""));
        out.push_str(&target);
        copied = link.at.end;
    }
    out.push_str(text.get(copied..).unwrap_or(""));
    out
}

/// The site's redirects and the files that travel with each tutorial (deploy-spec.yml).
fn published(path: &str, up: &str, version: &str) -> Option<String> {
    let section = path.strip_prefix("https://antiguru.github.io/correxxt/")?;
    // Only the tutorial's index has a redirect. Link to main's files on GitHub.
    if let Some(file) = section.strip_prefix("tutorial/main/")
        && matches!(
            file,
            "correxxt.wasm" | "wasi.js" | "THIRD-PARTY-NOTICES.txt"
        )
    {
        return Some(format!("{up}tutorial/{version}/{file}"));
    }
    match section {
        "api/" | "capi/" | "tutorial/" => Some(format!("{up}{section}{version}/")),
        "playground/" => Some(format!("{up}tutorial/{version}/playground.html")),
        _ => None,
    }
}

/// The Deviation whose entry `anchor` names on `page`: GitHub makes the anchor
/// from the entry's heading, `N. Title`, and the published chapter from its
/// number alone.
fn entry(page: &Path, anchor: &str) -> Option<u32> {
    if page != Path::new(DEVIATIONS_PAGE) {
        return None;
    }
    anchor.split('-').next()?.parse().ok()
}

fn slashes(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
    parts.join("/")
}
