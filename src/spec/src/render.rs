//! Rendering of one specification page for mdBook.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use crate::mention::{DEVIATIONS_PAGE, entry_heading, is_deviations_page};
use crate::page::{FenceLine, closes, fence_line};
use crate::{
    Book, Example, FrontMatter, deviation_anchor, deviation_number, is_rule_id, parse_page,
};

/// Render `text`, the page at `here`, as Markdown for mdBook.
///
/// `book` holds what the page needs of the others: each rule ID's page, the
/// entries of the Deviations chapter and what cites each. `here` and the
/// book's paths are relative to the book's `src`. A page that does not parse
/// is returned unchanged: the checker, not the renderer, enforces
/// correctness.
///
/// Every `Deviation N` in the page's prose that is not already inside a link
/// becomes a link to its entry in the chapter, and so does each Deviation of
/// the front matter's header and the marker of each rule that states one. In
/// the chapter itself, each entry's heading gets the anchor `deviation-N`,
/// which does not change when the title does, and the entry ends with the
/// rules that state it and the pages and entries that cite it.
pub fn render(text: &str, book: &Book, here: &Path) -> String {
    let Ok(page) = parse_page(here, text) else {
        return text.to_string();
    };
    let pages = &book.rules;
    let chapter = relative(here, Path::new(DEVIATIONS_PAGE));
    let entry_link = |n: u32| {
        book.entries
            .contains_key(&n)
            .then(|| format!("{chapter}#{}", deviation_anchor(n)))
    };
    let linked = link_mentions(text, &page.mentions, &entry_link);
    let body = strip_front_matter(&linked);
    let in_chapter = is_deviations_page(here);
    // The chapter's entry whose citations are still to be written.
    let mut open_entry: Option<u32> = None;

    let mut out = String::new();
    let mut header = Some(header(&page.front, &entry_link));
    let mut fence: Option<usize> = None;
    // Whether the open fence is an `output` block.
    let mut in_output = false;
    // Every `output` block of a page that parses is an example, in page order.
    let mut examples = page.examples.iter();
    let mut seen_content = false;
    for raw in body.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        let trimmed = line.trim_end();
        if let Some(open) = fence {
            out.push_str(raw);
            if closes(trimmed, open) {
                fence = None;
                if std::mem::take(&mut in_output)
                    && let Some(status) = examples.next().and_then(status)
                {
                    if !raw.ends_with('\n') {
                        out.push('\n');
                    }
                    let _ = write!(out, "\n<p class=\"example-status\">{status}</p>\n\n");
                }
            }
            continue;
        }
        if let FenceLine::Fence { ticks, info } = fence_line(trimmed) {
            fence = Some(ticks);
            in_output = info.split_whitespace().next() == Some("output");
            seen_content = true;
            out.push_str(raw);
            continue;
        }
        if let Some(id) = trimmed
            .strip_prefix("r[")
            .and_then(|t| t.strip_suffix(']'))
            .filter(|id| is_rule_id(id))
        {
            // The blank line ends the HTML block, so the rule's paragraph
            // under it is read as Markdown.
            let deviation = deviation_number(id)
                .and_then(|n| Some((n, entry_link(n)?)))
                .map(|(n, href)| {
                    format!(" <a class=\"deviation-link\" href=\"{href}\">Deviation {n}</a>")
                })
                .unwrap_or_default();
            let _ = write!(
                out,
                "<div class=\"rule\" id=\"r-{id}\"><a href=\"#r-{id}\">[{id}]</a>{deviation}</div>\n\n"
            );
            seen_content = true;
            continue;
        }
        if in_chapter && let Some((n, title)) = entry_heading(trimmed) {
            if let Some(done) = open_entry.replace(n) {
                out.push_str(&citations(book, done));
            }
            let _ = writeln!(out, "## {n}. {title} {{#{}}}", deviation_anchor(n));
            seen_content = true;
            continue;
        }
        let start = out.len();
        out.push_str(&rewrite_links(raw, pages, here));
        if !seen_content && !trimmed.is_empty() {
            seen_content = true;
            if trimmed.starts_with("# ") {
                // The header goes under the page title.
                if let Some(h) = header.take() {
                    out.push('\n');
                    out.push_str(&h);
                }
            } else if let Some(h) = header.take() {
                // No title first: put the header before the content.
                out.insert_str(start, &h);
            }
        }
    }
    if let Some(done) = open_entry {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&citations(book, done));
    }
    if let Some(h) = header {
        out.insert_str(0, &h);
    }
    out
}

/// `text` with each mention that is not inside brackets and whose entry
/// `entry_link` knows made a link to that entry. The mention's own text, a
/// line break included, is the link's text, so the page keeps its lines.
fn link_mentions(
    text: &str,
    mentions: &[crate::Mention],
    entry_link: &impl Fn(u32) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for m in mentions.iter().filter(|m| !m.in_brackets) {
        let (Some(href), Some(before), Some(mention)) = (
            entry_link(m.number),
            text.get(at..m.start),
            text.get(m.start..m.end),
        ) else {
            continue;
        };
        let _ = write!(out, "{before}[{mention}]({href})");
        at = m.end;
    }
    out.push_str(text.get(at..).unwrap_or(""));
    out
}

/// The paragraph that ends Deviation `n`'s entry in the chapter: the rules
/// that state it and the places that cite it. Empty when there are none.
fn citations(book: &Book, n: u32) -> String {
    let here = Path::new(DEVIATIONS_PAGE);
    let stated: Vec<String> = book
        .stated_by(n)
        .map(|(id, path)| {
            format!(
                "<a href=\"{}#r-{id}\"><code>{id}</code></a>",
                relative(here, path)
            )
        })
        .collect();
    let cited: Vec<String> = book
        .cited
        .get(&n)
        .into_iter()
        .flatten()
        .map(|c| {
            let anchor = c
                .anchor
                .as_ref()
                .map(|a| format!("#{a}"))
                .unwrap_or_default();
            format!(
                "<a href=\"{}{anchor}\">{}</a>",
                relative(here, &c.path),
                escape(&c.label)
            )
        })
        .collect();
    let mut parts = Vec::new();
    if !stated.is_empty() {
        parts.push(format!("Stated in {}.", stated.join(", ")));
    }
    if !cited.is_empty() {
        parts.push(format!("Cited in {}.", cited.join(", ")));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("\n<p class=\"deviation-uses\">{}</p>\n\n", parts.join(" "))
}

/// The line shown under an example's output: what a reader cannot see in the
/// block itself, as "Reading an example" in `introduction.md` describes. `None`
/// when there is nothing to say.
fn status(example: &Example) -> Option<String> {
    let mut parts = Vec::new();
    if example.output.is_empty() {
        parts.push("No output.".to_string());
    }
    if example.rc != 0 {
        parts.push(format!("Exit code {}.", example.rc));
    }
    if example.escaped {
        parts.push("Written with escapes.".to_string());
    }
    if let Some(n) = example.defect {
        parts.push(format!(
            "correxxt fails this example today: <a href=\"{}/issues/{n}\">#{n}</a>.",
            env!("CARGO_PKG_REPOSITORY")
        ));
    }
    if example.no_oracle {
        parts.push("Not run on the oracle.".to_string());
    }
    if example.alike {
        parts.push("The oracle answers this example as shown.".to_string());
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn strip_front_matter(text: &str) -> &str {
    let mut lines = text.split_inclusive('\n');
    if lines.next().is_none_or(|l| l.trim_end() != "---") {
        return text;
    }
    let mut consumed = text.len() - lines.clone().map(str::len).sum::<usize>();
    for l in lines {
        consumed += l.len();
        if l.trim_end() == "---" {
            return text.get(consumed..).unwrap_or("");
        }
    }
    text
}

fn header(front: &FrontMatter, entry_link: &impl Fn(u32) -> Option<String>) -> String {
    let mut h = String::new();
    if let Some(syntax) = &front.syntax {
        let _ = write!(h, "\n```\n{syntax}\n```\n");
    }
    let mut refs = Vec::new();
    if let Some(a) = &front.ansi {
        refs.push(format!("ANSI: {}", escape(a)));
    }
    if let Some(r) = &front.rexxref {
        refs.push(format!("rexxref: {}", escape(r)));
    }
    if !refs.is_empty() {
        let _ = write!(h, "\n<p class=\"references\">{}</p>\n", refs.join("; "));
    }
    if !front.deviations.is_empty() {
        let list: Vec<String> = front
            .deviations
            .iter()
            .map(|&d| match entry_link(d) {
                Some(href) => format!("<a href=\"{href}\">D{d}</a>"),
                None => format!("D{d}"),
            })
            .collect();
        let _ = write!(
            h,
            "\n<p class=\"deviations\">Deviations: {}</p>\n",
            list.join(", ")
        );
    }
    if !h.is_empty() {
        h.push('\n');
    }
    h
}

/// `text` with `&`, `<`, `>` and `"` written as HTML entities.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Rewrite every `(r:ID)` link target on `line` whose ID is known.
fn rewrite_links(line: &str, pages: &BTreeMap<String, PathBuf>, here: &Path) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("](r:") {
        let (before, after) = rest.split_at(at + 2);
        out.push_str(before);
        let id_and_more = after.get(2..).unwrap_or("");
        let Some(end) = id_and_more.find(')') else {
            rest = after;
            break;
        };
        let id = id_and_more.get(..end).unwrap_or("").trim();
        match pages.get(id) {
            Some(target) => {
                let _ = write!(out, "{}#r-{id}", relative(here, target));
            }
            None => {
                let _ = write!(out, "r:{}", id_and_more.get(..end).unwrap_or(""));
            }
        }
        rest = id_and_more.get(end..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

/// The path of `target` as seen from the directory holding `here`; empty when
/// both are the same page.
fn relative(here: &Path, target: &Path) -> String {
    if here == target {
        return String::new();
    }
    let from: Vec<Component> = here
        .parent()
        .map(|p| p.components().collect())
        .unwrap_or_default();
    let to: Vec<Component> = target.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_string(); from.len().saturating_sub(common)];
    parts.extend(
        to.iter()
            .skip(common)
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}
