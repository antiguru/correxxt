use std::path::{Path, PathBuf};

use correxxt_spec::{Book, Citation, deviation_entries, deviation_mentions, render};

fn numbers(text: &str) -> Vec<(u32, usize, bool)> {
    deviation_mentions(text)
        .into_iter()
        .map(|m| (m.number, m.line, m.in_brackets))
        .collect()
}

#[test]
fn mentions_are_found_in_prose_only() {
    let text = "---\nelement: T\nkind: concept\n---\n\n# Deviation 1\n\n\
        See Deviation 2, Deviation\n3 and `Deviation 4` or\n`code\nDeviation 5` here.\n\
        > a note on Deviation\n> 6.\n\n\
        ```rexx\nsay 'Deviation 7'\n```\n\n\
        r[x.deviation.8]\nNot Deviations 9, nor ADeviation 10, nor Deviation 11a, nor <b title=\"Deviation 12\">.\n\
        [Deviation 13](r:x.deviation.13) and [see Deviation\n14](d.md) and \\[Deviation 15.\n";
    assert_eq!(
        numbers(text),
        vec![
            (2, 8, false),
            (3, 8, false),
            (6, 12, false),
            (13, 21, true),
            (14, 21, true),
            (15, 22, false),
        ]
    );
    let links: Vec<Option<String>> = deviation_mentions(text)
        .into_iter()
        .map(|m| m.link)
        .collect();
    assert_eq!(
        links,
        vec![
            None,
            None,
            None,
            Some("r:x.deviation.13".into()),
            Some("d.md".into()),
            None
        ]
    );
}

#[test]
fn a_mention_s_range_covers_its_word_and_number() {
    let text = "---\nelement: T\nkind: concept\n---\nA (Deviation\n  42).\n";
    let m = deviation_mentions(text).remove(0);
    assert_eq!(text.get(m.start..m.end), Some("Deviation\n  42"));
}

#[test]
fn a_line_that_starts_with_a_hash_and_a_digit_continues_the_paragraph() {
    let text = "---\nelement: T\nkind: concept\n---\nupstream bug\n#2209) is Deviation\n5.\n";
    assert_eq!(numbers(text), vec![(5, 6, false)]);
}

const CHAPTER: &str = "---\nelement: \"Deviations\"\nkind: chapter\n---\n\n# Deviations\n\n\
    Intro.\n\n## 1. One\n\nText.\n\n## 2. Withdrawn\n\nReplaced by Deviation 1.\n\n\
    ```text\n## 3. Not a heading\n```\n";

const PAGE: &str = "---\nelement: T\nkind: builtin\ndeviations: [1]\n---\n\n# T\n\n\
    T is as Deviation 1 says, unlike Deviation 77 and [Deviation 1](r:bif.t.deviation.1).\n\n\
    ## Deviations\n\nr[bif.t.deviation.1]\nRule.\n";

const OTHER: &str = "---\nelement: \"Other\"\nkind: concept\n---\n\n# Other\n\nSee Deviation\n1.\n";

fn book() -> Book {
    Book::new(&[
        (PathBuf::from("builtins/t.md"), PAGE.to_string()),
        (PathBuf::from("concepts/other.md"), OTHER.to_string()),
        (PathBuf::from("deviations.md"), CHAPTER.to_string()),
    ])
}

#[test]
fn the_chapter_s_entries_are_its_numbered_headings() {
    let entries = deviation_entries(CHAPTER);
    let list: Vec<(u32, &str, bool)> = entries
        .iter()
        .map(|(n, e)| (*n, e.title.as_str(), e.withdrawn()))
        .collect();
    assert_eq!(list, vec![(1, "One", false), (2, "Withdrawn", true)]);
}

#[test]
fn a_book_records_what_cites_each_deviation() {
    let book = book();
    assert_eq!(
        book.cited.get(&1),
        Some(&vec![
            Citation {
                path: PathBuf::from("concepts/other.md"),
                anchor: None,
                label: "Other".into(),
            },
            Citation {
                path: PathBuf::from("deviations.md"),
                anchor: Some("deviation-2".into()),
                label: "Deviation 2".into(),
            },
        ]),
        "a page that states it as a rule is not cited again"
    );
    let stated: Vec<(&str, &Path)> = book.stated_by(1).collect();
    assert_eq!(
        stated,
        vec![("bif.t.deviation.1", Path::new("builtins/t.md"))]
    );
}

#[test]
fn mentions_header_and_deviation_rules_link_the_entry() {
    let out = render(PAGE, &book(), Path::new("builtins/t.md"));
    assert!(
        out.contains("T is as [Deviation 1](../deviations.md#deviation-1) says"),
        "{out}"
    );
    assert!(
        out.contains(" Deviation 77 and"),
        "no entry, no link: {out}"
    );
    assert!(
        out.contains("[Deviation 1](#r-bif.t.deviation.1)"),
        "a link stays as written: {out}"
    );
    assert!(
        out.contains("Deviations: <a href=\"../deviations.md#deviation-1\">D1</a>"),
        "{out}"
    );
    assert!(
        out.contains(
            "[bif.t.deviation.1]</a> <a class=\"deviation-link\" href=\"../deviations.md#deviation-1\">Deviation 1</a></div>"
        ),
        "{out}"
    );
    let other = render(OTHER, &book(), Path::new("concepts/other.md"));
    assert!(
        other.contains("See [Deviation\n1](../deviations.md#deviation-1).\n"),
        "{other}"
    );
}

#[test]
fn the_chapter_anchors_its_entries_and_lists_what_cites_them() {
    let out = render(CHAPTER, &book(), Path::new("deviations.md"));
    assert!(out.contains("## 1. One {#deviation-1}\n"), "{out}");
    assert!(out.contains("## 2. Withdrawn {#deviation-2}\n"), "{out}");
    assert!(
        out.contains("## 3. Not a heading\n"),
        "fenced text stays: {out}"
    );
    assert!(
        out.contains("Replaced by [Deviation 1](#deviation-1)."),
        "{out}"
    );
    let uses = "<p class=\"deviation-uses\">Stated in <a href=\"builtins/t.md#r-bif.t.deviation.1\">\
        <code>bif.t.deviation.1</code></a>. Cited in <a href=\"concepts/other.md\">Other</a>, \
        <a href=\"#deviation-2\">Deviation 2</a>.</p>";
    let at = out.find(uses).unwrap_or_else(|| panic!("{out}"));
    assert!(
        at > out.find("Text.").unwrap_or(usize::MAX) && at < out.find("## 2.").unwrap_or(0),
        "the list ends its entry: {out}"
    );
    assert_eq!(out.matches("deviation-uses").count(), 1, "{out}");
}
