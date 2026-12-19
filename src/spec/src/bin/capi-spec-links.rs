//! Doxygen input filter for the C and C++ API reference: writes a header with
//! each `r[rule.id]` it cites turned into a link to that rule in the published
//! specification, so the reference shows `rule.id` as a link and not the
//! bracketed ID.
//!
//! Usage:
//!
//! - `capi-spec-links SPEC BASE HEADER` writes `HEADER` to standard output
//!   with its rule IDs linked. `SPEC` is the specification's root (`spec`),
//!   and `BASE` the URL of the published book's root, which each rule's page
//!   path follows (`../../spec/0.1.0/` for the reference published beside it).
//!   This is the form `docs/capi/Doxyfile` runs as its `INPUT_FILTER`, which
//!   adds `HEADER`.
//! - `capi-spec-links --check SPEC HEADER...` writes nothing and fails,
//!   naming each one, where a header cites an ID that is no rule of the
//!   specification. `scripts/build-capi-docs.sh` runs it first, since Doxygen
//!   does not stop on a filter's failure.
//!
//! The text of the header is kept line for line, so Doxygen's line numbers
//! stay the header's.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use correxxt_spec::{is_rule_id, load};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("capi-spec-links: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [flag, spec, headers @ ..] if flag == "--check" && !headers.is_empty() => {
            let pages = rule_pages(Path::new(spec))?;
            let mut unknown = Vec::new();
            for header in headers {
                let text = read(header)?;
                for id in cited(&text) {
                    if !pages.contains_key(id) {
                        unknown.push(format!("{header}: r[{id}] is no rule of the specification"));
                    }
                }
            }
            if unknown.is_empty() {
                Ok(())
            } else {
                Err(unknown.join("\n"))
            }
        }
        [spec, base, header] => {
            let pages = rule_pages(Path::new(spec))?;
            let text = read(header)?;
            std::io::stdout()
                .write_all(linked(&text, &pages, base).as_bytes())
                .map_err(|e| format!("writing standard output: {e}"))
        }
        _ => Err("usage: capi-spec-links SPEC BASE HEADER | --check SPEC HEADER...".into()),
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("reading {path}: {e}"))
}

/// Each rule ID of the specification at `spec`, with the path of its page's
/// HTML relative to the book's root.
fn rule_pages(spec: &Path) -> Result<BTreeMap<String, String>, String> {
    let (pages, problems) = load(spec);
    if pages.is_empty() {
        return Err(format!(
            "no specification page under {} ({} problem(s))",
            spec.display(),
            problems.len()
        ));
    }
    let src = spec.join("src");
    let mut rules = BTreeMap::new();
    for page in pages {
        let relative = page.path.strip_prefix(&src).unwrap_or(&page.path);
        let html = html_path(relative);
        for rule in page.rules {
            rules.entry(rule.id).or_insert_with(|| html.clone());
        }
    }
    Ok(rules)
}

/// The path mdBook writes the page at `relative` to: its `.md` as `.html`,
/// with `/` between its parts.
fn html_path(relative: &Path) -> String {
    let html: PathBuf = relative.with_extension("html");
    html.iter()
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The well-formed rule IDs `text` cites as `r[id]`, in order.
fn cited(text: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some((_, id, after)) = next_citation(rest) {
        ids.push(id);
        rest = after;
    }
    ids
}

/// The text before the first `r[id]` in `text` whose `id` is a well-formed
/// rule ID, the ID, and the text after its `]`. An `r` that ends a word, as in
/// `buffer[`, does not open a citation.
fn next_citation(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    while let Some(at) = text[from..].find("r[").map(|at| from + at) {
        let after_open = at + 2;
        let starts_word = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        if starts_word && let Some(len) = text[after_open..].find(']') {
            let id = &text[after_open..after_open + len];
            if is_rule_id(id) {
                return Some((&text[..at], id, &text[after_open + len + 1..]));
            }
        }
        from = after_open;
    }
    None
}

/// `text` with each `r[id]` that names a rule of `pages` written as an HTML
/// link to the rule's anchor on its page under `base`, showing `id`. An ID
/// that is no rule stays as written.
fn linked(text: &str, pages: &BTreeMap<String, String>, base: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, id, after)) = next_citation(rest) {
        out.push_str(before);
        match pages.get(id) {
            Some(page) => {
                out.push_str(&format!("<a href=\"{base}{page}#r-{id}\">{id}</a>"));
            }
            None => {
                out.push_str("r[");
                out.push_str(id);
                out.push(']');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages() -> BTreeMap<String, String> {
        BTreeMap::from([(
            "native.header.handles".to_string(),
            "native/header.html".to_string(),
        )])
    }

    #[test]
    fn a_citation_becomes_a_link_to_its_rule() {
        assert_eq!(
            linked(
                "/** See r[native.header.handles]. */\n",
                &pages(),
                "../../spec/1.0/"
            ),
            "/** See <a href=\"../../spec/1.0/native/header.html#r-native.header.handles\">\
             native.header.handles</a>. */\n"
        );
    }

    #[test]
    fn an_unknown_id_and_an_index_stay_as_written() {
        let text = "r[native.no.such] buffer[native.header.handles] r[1]\n";
        assert_eq!(linked(text, &pages(), "x/"), text);
        assert_eq!(cited(text), vec!["native.no.such"]);
    }

    #[test]
    fn the_lines_stay_where_they_were() {
        let text = "a r[native.header.handles]\nb\nr[native.header.handles] c\n";
        assert_eq!(
            linked(text, &pages(), "x/").lines().count(),
            text.lines().count()
        );
    }

    #[test]
    fn a_page_in_a_chapter_is_its_html() {
        assert_eq!(
            html_path(Path::new("native/header.md")),
            "native/header.html"
        );
    }

    /// Every rule ID the headers in `include/` cite is a rule of the
    /// specification, so the reference links each one.
    #[test]
    fn the_headers_cite_only_rules_of_the_specification() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pages = rule_pages(&root.join("spec")).expect("the specification loads");
        let mut unknown = Vec::new();
        let mut count = 0;
        for dir in ["include", "include/platform/unix"] {
            for entry in std::fs::read_dir(root.join(dir)).expect("the headers are there") {
                let path = entry.expect("a directory entry").path();
                if path.extension().is_some_and(|ext| ext == "h") {
                    let text = std::fs::read_to_string(&path).expect("a header reads");
                    for id in cited(&text) {
                        count += 1;
                        if !pages.contains_key(id) {
                            unknown.push(format!("{}: {id}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(count > 0, "the headers cite no rule");
        assert!(
            unknown.is_empty(),
            "not rules of the specification: {unknown:#?}"
        );
    }
}
