//! Mentions of a Deviation in a page's prose (`Deviation 12`), and the
//! entries of the Deviations chapter they name.
//!
//! A page names a Deviation by writing `Deviation N` in its text; the
//! renderer links each such mention to the chapter's entry, so a page does
//! not link one by hand. A mention the line breaks between the word and the
//! number is still one mention.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::page::{FenceLine, closes, fence_line};
use crate::{deviation_number, parse_page};

/// The Deviations chapter's path, relative to the book's `src`.
pub const DEVIATIONS_PAGE: &str = "deviations.md";

/// The anchor of Deviation `n`'s entry in the chapter.
pub fn deviation_anchor(n: u32) -> String {
    format!("deviation-{n}")
}

/// One `Deviation N` in a page's prose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub number: u32,
    /// 1-based line of the word `Deviation`.
    pub line: usize,
    /// Byte range of the mention in the page's text, from the word to the
    /// last digit.
    pub start: usize,
    pub end: usize,
    /// The mention is inside a link's text, or another `[...]`, so the
    /// renderer leaves it as it is.
    pub in_brackets: bool,
    /// When the mention is inside a link's text, the link's target as
    /// written.
    pub link: Option<String>,
}

/// One `## N. Title` heading of the Deviations chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    /// 1-based line of the heading.
    pub line: usize,
}

impl Entry {
    /// Whether the entry is a withdrawn Deviation: its title is `Withdrawn`.
    pub fn withdrawn(&self) -> bool {
        self.title == "Withdrawn"
    }
}

/// The `## N. Title` headings of `text`, the Deviations chapter, outside its
/// code blocks, by number.
pub fn deviation_entries(text: &str) -> BTreeMap<u32, Entry> {
    let mut entries = BTreeMap::new();
    let mut fence = None;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim_end();
        if let Some(open) = fence {
            if closes(line, open) {
                fence = None;
            }
            continue;
        }
        if let FenceLine::Fence { ticks, .. } = fence_line(line) {
            fence = Some(ticks);
            continue;
        }
        if let Some((number, title)) = entry_heading(line) {
            entries.entry(number).or_insert(Entry {
                title: title.to_string(),
                line: i + 1,
            });
        }
    }
    entries
}

/// The number and title of `line` when it is an entry heading `## N. Title`.
pub(crate) fn entry_heading(line: &str) -> Option<(u32, &str)> {
    let (number, title) = line.strip_prefix("## ")?.split_once(". ")?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((number.parse().ok()?, title.trim()))
}

/// Whether `path` (relative to the book's `src`) is the Deviations chapter.
pub fn is_deviations_page(path: &Path) -> bool {
    path == Path::new(DEVIATIONS_PAGE)
}

/// Every `Deviation N` in the prose of `text`, a whole page with its front
/// matter, in order.
///
/// Prose is what Markdown renders as text: code blocks, code spans, HTML
/// tags, link targets, headings and `r[ID]` lines are left out. A mention is
/// the word `Deviation`, not inside a longer word, then blanks or one line
/// break (a block quote's `>` after it included), then a number not followed
/// by a letter or digit.
pub fn deviation_mentions(text: &str) -> Vec<Mention> {
    let mut mentions = Vec::new();
    let mut offset = 0;
    let mut lines = text.split_inclusive('\n').enumerate().peekable();
    // The front matter: a first `---` line up to the next.
    if lines.peek().is_some_and(|(_, l)| l.trim_end() == "---") {
        let mut closed = false;
        let mut skipped = 0;
        for (_, l) in lines.by_ref() {
            skipped += l.len();
            if skipped > l.len() && l.trim_end() == "---" {
                closed = true;
                break;
            }
        }
        if !closed {
            return mentions;
        }
        offset = skipped;
    }

    let mut fence = None;
    // The open paragraph: its start offset and first line.
    let mut paragraph: Option<(usize, usize)> = None;
    for (i, raw) in lines {
        let line = raw.trim_end();
        let start = offset;
        offset += raw.len();
        if let Some(open) = fence {
            if closes(line, open) {
                fence = None;
            }
            continue;
        }
        let ends_paragraph = line.is_empty()
            || is_heading(line)
            || line.starts_with("r[")
            || !matches!(fence_line(line), FenceLine::Text);
        if ends_paragraph {
            if let Some((from, first)) = paragraph.take() {
                scan(
                    text.get(from..start).unwrap_or(""),
                    from,
                    first,
                    &mut mentions,
                );
            }
            if let FenceLine::Fence { ticks, .. } = fence_line(line) {
                fence = Some(ticks);
            }
            continue;
        }
        paragraph.get_or_insert((start, i + 1));
    }
    if let Some((from, first)) = paragraph {
        scan(text.get(from..).unwrap_or(""), from, first, &mut mentions);
    }
    mentions
}

/// Whether `line` is an ATX heading: one to six `#` and then a blank or the
/// line's end. A line such as `#2209).` continues a paragraph.
fn is_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line.as_bytes().get(hashes).is_none_or(|b| *b == b' ')
}

/// Scan one paragraph, `para`, which starts at byte `base` of the page and on
/// line `first`.
fn scan(para: &str, base: usize, first: usize, out: &mut Vec<Mention>) {
    const WORD: &[u8] = b"Deviation";
    let bytes = para.as_bytes();
    let line_at = |at: usize| first + bytes.get(..at).map_or(0, |b| bytes_count(b, b'\n'));
    // Open `[`s: each one's index into `out` at the time it opened.
    let mut brackets: Vec<usize> = Vec::new();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 2,
            b'`' => {
                let run = run_length(bytes, i, b'`');
                i = match closing_run(bytes, i + run, run) {
                    Some(end) => end,
                    None => i + run,
                };
            }
            b'<' if bytes
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'/' || *c == b'!') =>
            {
                i = bytes
                    .get(i..)
                    .and_then(|rest| rest.iter().position(|c| *c == b'>'))
                    .map_or(i + 1, |p| i + p + 1);
            }
            b'[' => {
                brackets.push(out.len());
                i += 1;
            }
            b']' => {
                i += 1;
                let Some(first_inside) = brackets.pop() else {
                    continue;
                };
                if bytes.get(i) == Some(&b'(') {
                    let end = link_end(bytes, i + 1);
                    let target = para.get(i + 1..end).unwrap_or("").trim().to_string();
                    for m in out.iter_mut().skip(first_inside) {
                        m.link.get_or_insert_with(|| target.clone());
                    }
                    i = end + 1;
                }
            }
            b'D' if bytes.get(i..i + WORD.len()) == Some(WORD)
                && (i == 0 || bytes.get(i - 1).is_some_and(|c| !c.is_ascii_alphanumeric())) =>
            {
                let after = i + WORD.len();
                match number_after(bytes, after) {
                    Some((number, end)) => {
                        out.push(Mention {
                            number,
                            line: line_at(i),
                            start: base + i,
                            end: base + end,
                            in_brackets: !brackets.is_empty(),
                            link: None,
                        });
                        i = end;
                    }
                    None => i = after,
                }
            }
            _ => i += 1,
        }
    }
}

fn bytes_count(bytes: &[u8], c: u8) -> usize {
    bytes.iter().filter(|b| **b == c).count()
}

pub(crate) fn run_length(bytes: &[u8], at: usize, c: u8) -> usize {
    bytes
        .get(at..)
        .map_or(0, |rest| rest.iter().take_while(|b| **b == c).count())
}

/// The index after the first run of exactly `len` backticks at or after
/// `from`, which closes a code span opened by such a run.
pub(crate) fn closing_run(bytes: &[u8], from: usize, len: usize) -> Option<usize> {
    let mut i = from;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'`') {
            let run = run_length(bytes, i, b'`');
            if run == len {
                return Some(i + run);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

/// The index of the `)` that ends a link target starting at `from`, nested
/// parentheses counted; the paragraph's end when there is none.
pub(crate) fn link_end(bytes: &[u8], from: usize) -> usize {
    let mut depth = 0usize;
    let mut i = from;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' if depth == 0 => return i,
            b')' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// The number after the word `Deviation`, which ends at `at`, and the index
/// after its last digit: blanks or one line break (with a block quote's `>`
/// markers) between them, and no letter or digit after the number.
fn number_after(bytes: &[u8], at: usize) -> Option<(u32, usize)> {
    let mut i = at;
    let blank = |c: &u8| *c == b' ' || *c == b'\t';
    let mut breaks = 0;
    loop {
        match bytes.get(i) {
            Some(c) if blank(c) => i += 1,
            Some(b'\r') => i += 1,
            Some(b'\n') if breaks == 0 => {
                breaks += 1;
                i += 1;
                while bytes.get(i).is_some_and(|c| blank(c) || *c == b'>') {
                    i += 1;
                }
            }
            _ => break,
        }
    }
    let digits = run_digits(bytes, i);
    if i == at || digits == 0 {
        return None;
    }
    let end = i + digits;
    if bytes
        .get(end)
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
    {
        return None;
    }
    let number = std::str::from_utf8(bytes.get(i..end)?).ok()?.parse().ok()?;
    Some((number, end))
}

fn run_digits(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..).map_or(0, |rest| {
        rest.iter().take_while(|b| b.is_ascii_digit()).count()
    })
}

/// A place that cites a Deviation, as the chapter's entry lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    /// The page, relative to the book's `src`.
    pub path: PathBuf,
    /// The anchor on the page, if the citation is a part of it.
    pub anchor: Option<String>,
    /// What the link reads.
    pub label: String,
}

/// What rendering one page needs to know about the rest of the book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Book {
    /// Each rule ID's page, relative to the book's `src`.
    pub rules: BTreeMap<String, PathBuf>,
    /// The entries of the Deviations chapter; empty when the book has none.
    pub entries: BTreeMap<u32, Entry>,
    /// For each Deviation, the pages that cite it without stating it as a
    /// rule, and the other entries of the chapter that cite it, in book
    /// order.
    pub cited: BTreeMap<u32, Vec<Citation>>,
}

impl Book {
    /// The book of `pages`, each a path relative to the book's `src` with its
    /// text, in book order. A page that does not parse adds no rules and is
    /// cited by its path.
    pub fn new(pages: &[(PathBuf, String)]) -> Book {
        let mut book = Book::default();
        let mut parsed = Vec::new();
        for (path, text) in pages {
            let page = parse_page(path, text).ok();
            if let Some(page) = &page {
                for rule in &page.rules {
                    book.rules
                        .entry(rule.id.clone())
                        .or_insert_with(|| path.clone());
                }
            }
            if is_deviations_page(path) {
                book.entries = deviation_entries(text);
            }
            parsed.push((path, text, page));
        }
        for (path, text, page) in parsed {
            let (mentions, title) = match &page {
                Some(page) => (page.mentions.clone(), page.front.element.clone()),
                None => (deviation_mentions(text), path.display().to_string()),
            };
            if is_deviations_page(path) {
                for m in mentions {
                    // The entry the mention is in: the last heading above it.
                    let Some((&from, _)) = book
                        .entries
                        .iter()
                        .filter(|(_, e)| e.line < m.line)
                        .max_by_key(|(_, e)| e.line)
                    else {
                        continue;
                    };
                    if from != m.number {
                        book.cite(
                            m.number,
                            Citation {
                                path: path.clone(),
                                anchor: Some(deviation_anchor(from)),
                                label: format!("Deviation {from}"),
                            },
                        );
                    }
                }
                continue;
            }
            for m in mentions {
                let states = page.as_ref().is_some_and(|p| {
                    p.rules
                        .iter()
                        .any(|r| deviation_number(&r.id) == Some(m.number))
                });
                if !states {
                    book.cite(
                        m.number,
                        Citation {
                            path: path.clone(),
                            anchor: None,
                            label: title.clone(),
                        },
                    );
                }
            }
        }
        book
    }

    fn cite(&mut self, number: u32, citation: Citation) {
        let list = self.cited.entry(number).or_default();
        if !list.contains(&citation) {
            list.push(citation);
        }
    }

    /// The rules that state Deviation `n`, by ID, with their pages.
    pub fn stated_by(&self, n: u32) -> impl Iterator<Item = (&str, &Path)> {
        self.rules
            .iter()
            .filter(move |(id, _)| deviation_number(id) == Some(n))
            .map(|(id, path)| (id.as_str(), path.as_path()))
    }
}
