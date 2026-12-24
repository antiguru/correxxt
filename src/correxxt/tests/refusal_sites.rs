//! `corpus/refusal-sites.tsv` holds every `Loud` and `Raised` constructor in
//! `src/`, and the ones a message send itself can produce carry a verdict for
//! an instance receiver. This file re-derives the enumeration from the source
//! and holds the committed one equal to it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One committed row.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    kind: String,
    name: String,
    surface: String,
    definition: String,
    verdict: String,
    reached: String,
    answer: String,
    witness: String,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits two levels below the repository root")
        .to_path_buf()
}

fn table_path() -> PathBuf {
    repo_root().join("corpus/refusal-sites.tsv")
}

fn committed() -> Vec<Row> {
    let text = std::fs::read_to_string(table_path()).expect("the table is checked in");
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split('\t');
            let mut next = || {
                fields
                    .next()
                    .unwrap_or_else(|| panic!("eight tab-separated fields in {line:?}"))
                    .to_string()
            };
            Row {
                kind: next(),
                name: next(),
                surface: next(),
                definition: next(),
                verdict: next(),
                reached: next(),
                answer: next(),
                witness: next(),
            }
        })
        .collect()
}

mod refusal_scanner;
use refusal_scanner::{bodies, code_lines, definitions, sources, surface};

/// What a constructor's `answer` column may say, derived from the constructor
/// itself: every `M.N` it builds with `syntax(M, N)`, and the text of its own
/// definition and of its construction sites.
struct Identifiers {
    numbers: Vec<String>,
    text: String,
}

impl Identifiers {
    fn admits(&self, answer: &str) -> bool {
        self.numbers.iter().any(|number| number == answer)
            || (answer.chars().count() >= 4 && self.text.contains(answer))
    }
}

fn identifiers(body: &str, sites: &str) -> Identifiers {
    let mut numbers = Vec::new();
    let mut at = 0;
    while let Some(hit) = body[at..].find("syntax(") {
        let rest = &body[at + hit + "syntax(".len()..];
        at += hit + "syntax(".len();
        let rest = rest.trim_start();
        let major: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if major.is_empty() {
            continue;
        }
        let rest = rest[major.len()..].trim_start();
        let Some(rest) = rest.strip_prefix(',') else {
            continue;
        };
        let rest = rest.trim_start();
        let minor: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !minor.is_empty() {
            numbers.push(format!("{major}.{minor}"));
        }
    }
    Identifiers {
        numbers,
        text: format!("{body}\n{sites}"),
    }
}

/// The file of a definition site `path:line`. The table names the file only,
/// so that an edit above a constructor does not move its row; the name
/// already identifies the constructor.
fn definition_file(at: &str) -> String {
    at.rsplit_once(':').map_or(at, |(path, _)| path).to_string()
}

/// The four derived columns, as the committed file spells them.
fn derived() -> Vec<(String, String, String, String)> {
    let files: BTreeMap<PathBuf, Vec<(usize, String)>> = sources()
        .into_iter()
        .map(|path| {
            let lines = code_lines(&path);
            (path, lines)
        })
        .collect();
    let definitions = definitions(&files);
    let (surfaces, _) = surface(&files, &definitions);
    definitions
        .iter()
        .map(|(name, (kind, at))| {
            (
                kind.clone(),
                name.clone(),
                surfaces[name].clone(),
                definition_file(at),
            )
        })
        .collect()
}

/// Each constructor's admissible `answer` values.
fn admissible() -> BTreeMap<String, Identifiers> {
    let files: BTreeMap<PathBuf, Vec<(usize, String)>> = sources()
        .into_iter()
        .map(|path| {
            let lines = code_lines(&path);
            (path, lines)
        })
        .collect();
    let definitions = definitions(&files);
    let (_, sites) = surface(&files, &definitions);
    let bodies = bodies(&files, &definitions);
    definitions
        .keys()
        .map(|name| {
            let body = bodies.get(name).map_or("", String::as_str);
            let site = sites.get(name).map_or("", String::as_str);
            (name.clone(), identifiers(&delegated(body, &bodies), site))
        })
        .collect()
}

/// `body`, followed by the body of every constructor it delegates to.
///
/// One level, because that is what the source does: a constructor like
/// `missing_internal_argument` calls another and then sets a delivery flag, so
/// its own text names no `syntax(M, N)` and the number it answers with belongs
/// to the one it called. Without this the check reads a delegating constructor
/// as producing no identifier at all, and every probe that reaches it looks
/// like a probe that went somewhere else.
fn delegated(body: &str, bodies: &BTreeMap<String, String>) -> String {
    let mut out = body.to_string();
    for (name, other) in bodies {
        for prefix in ["Raised::", "Loud::"] {
            if body.contains(&format!("{prefix}{name}(")) {
                out.push('\n');
                out.push_str(other);
            }
        }
    }
    out
}

/// Rewrite the committed table from the source, carrying each measured column
/// forward by constructor name.
///
/// Runs only under `REXX_REFUSAL_SITES_REFRESH`, and only from the test below,
/// so a refresh run wants `--test-threads=1`: the other tests in this binary
/// read the file this writes. A constructor the source no longer defines is
/// dropped and one that moved off the send surface loses its verdict, because
/// the verdict was about a send. A new row on the send surface is written with
/// its measured columns empty, which `every_send_surface_row_is_walked` then
/// rejects by name, because only a probe against the oracle can supply them.
fn refresh() {
    let text = std::fs::read_to_string(table_path()).expect("the table is checked in");
    let header: String = text
        .lines()
        .take_while(|line| line.starts_with('#') || line.trim().is_empty())
        .map(|line| format!("{line}\n"))
        .collect();
    let measured: BTreeMap<String, Row> = committed()
        .into_iter()
        .map(|row| (row.name.clone(), row))
        .collect();
    let mut out = header;
    for (kind, name, surface, definition) in derived() {
        let on_send = surface.split('+').any(|tag| tag == "send");
        let carried = measured
            .get(&name)
            .filter(|row| on_send == row.surface.split('+').any(|tag| tag == "send"));
        let (verdict, reached, answer, witness) = match (carried, on_send) {
            (Some(row), _) => (
                row.verdict.clone(),
                row.reached.clone(),
                row.answer.clone(),
                row.witness.clone(),
            ),
            (None, true) => (String::new(), String::new(), String::new(), String::new()),
            (None, false) => (
                "off-send-surface".to_string(),
                "-".to_string(),
                "-".to_string(),
                "-".to_string(),
            ),
        };
        out.push_str(&format!(
            "{kind}\t{name}\t{surface}\t{definition}\t{verdict}\t{reached}\t{answer}\t{witness}\n"
        ));
    }
    std::fs::write(table_path(), out).expect("the table is writable");
}

/// The committed table is what the source says, so a constructor added later
/// is red here rather than silently unwalked.
#[test]
fn the_table_holds_every_constructor_the_source_defines() {
    if std::env::var_os("REXX_REFUSAL_SITES_REFRESH").is_some() {
        refresh();
    }
    let derived = derived();
    let committed: Vec<(String, String, String, String)> = committed()
        .into_iter()
        .map(|row| (row.kind, row.name, row.surface, row.definition))
        .collect();
    // The rows themselves, not the whole vectors: the table is long enough
    // that an `assert_eq!` on it prints both copies and buries the one line
    // that moved.
    let only_derived: Vec<&(String, String, String, String)> = derived
        .iter()
        .filter(|row| !committed.contains(row))
        .collect();
    let only_committed: Vec<&(String, String, String, String)> = committed
        .iter()
        .filter(|row| !derived.contains(row))
        .collect();
    assert!(
        only_derived.is_empty() && only_committed.is_empty(),
        "corpus/refusal-sites.tsv disagrees with src/correxxt/src; re-derive it rather \
         than editing the disagreeing row.\n  in the source, not the table: {only_derived:#?}\
         \n  in the table, not the source: {only_committed:#?}"
    );
}

/// Every constructor a message send can produce carries a verdict and the
/// witness it was taken on; everything else carries neither.
#[test]
fn every_send_surface_row_is_walked() {
    for row in committed() {
        if row.surface.split('+').any(|tag| tag == "send") {
            assert!(
                ["agrees", "diverges", "recorded", "not-run"].contains(&row.verdict.as_str()),
                "{}: {:?} is not one of the four verdicts",
                row.name,
                row.verdict
            );
            // A row that reached its site names the program that reached it. A
            // row that did not may name the program that went elsewhere, or
            // none at all -- `corpus/oracle-crashes.txt`'s shapes have no
            // witness because running one is what the entry forbids.
            assert!(
                row.reached != "yes" || (row.witness != "-" && !row.witness.trim().is_empty()),
                "{}: reached=yes with no witness naming the program that reached it",
                row.name
            );
        } else {
            assert_eq!(
                (
                    row.verdict.as_str(),
                    row.reached.as_str(),
                    row.answer.as_str(),
                    row.witness.as_str()
                ),
                ("off-send-surface", "-", "-", "-"),
                "{}: a row off the send surface carries no verdict",
                row.name
            );
        }
    }
}

/// **The coverage claim is over the sites a probe reached, not over the rows
/// that exist.** A `reached` of `yes` requires the row's `answer` to be an
/// identifier the constructor itself can produce, and a `no` requires it not to
/// be -- so a row cannot say it walked a site without naming that site's own
/// error number or message, and cannot say it did not while carrying one.
#[test]
fn a_reached_row_carries_its_own_site_identifier_and_an_unreached_one_does_not() {
    let admissible = admissible();
    for row in committed() {
        if !row.surface.split('+').any(|tag| tag == "send") {
            continue;
        }
        let identifiers = admissible
            .get(&row.name)
            .unwrap_or_else(|| panic!("{}: no constructor to derive identifiers from", row.name));
        assert!(
            ["yes", "no"].contains(&row.reached.as_str()),
            "{}: reached is {:?}, which is neither yes nor no",
            row.name,
            row.reached
        );
        assert!(
            !row.answer.trim().is_empty() && row.answer != "-",
            "{}: a send-surface row says what its probe answered",
            row.name
        );
        if row.reached == "yes" {
            assert!(
                identifiers.admits(&row.answer),
                "{}: reached=yes, but {:?} is none of this constructor's own identifiers \
                 (its syntax(M, N) numbers are {:?}) and appears nowhere in its definition or \
                 its construction sites -- so the probe reached a different check",
                row.name,
                row.answer,
                identifiers.numbers
            );
        } else {
            assert!(
                !identifiers.admits(&row.answer),
                "{}: reached=no, but {:?} is one of this constructor's own identifiers, \
                 so the probe did reach it",
                row.name,
                row.answer
            );
        }
    }
}

/// The `answer` values more than one send-surface row carries, with the rows
/// that carry them.
const SHARED_ANSWERS: &[(&str, &[&str])] = &[
    // An extension's `logical_t` argument and the receiver a string method
    // tests, raised from different constructors because the native one is
    // delivered against the declaring package.
    ("34.901", &["native_argument_not_logical", "not_logical"]),
    // Three constructors for one number, and the check cannot tell them apart
    // because they differ in delivery rather than in the answer: one is a
    // stream method's own missing option, one a named argument, one an
    // extension's declared parameter that arrived absent.
    (
        "88.901",
        &[
            "missing_internal_argument",
            "missing_named_argument",
            "missing_native_argument",
        ],
    ),
    // A stream method's own `int64_t` and `size_t` arguments and an
    // extension's declared integer, which differ in how the range's ends are
    // passed.
    (
        "88.907",
        &[
            "native_argument_out_of_range",
            "native_argument_out_of_range_unsigned",
            "native_argument_outside_range",
        ],
    ),
    (
        "88.909",
        &[
            "argument_needs_a_string_value",
            "named_argument_needs_a_string_value",
            "native_argument_needs_a_string_value",
        ],
    ),
    (
        "88.914",
        &[
            "argument_not_a_class",
            "argument_not_an_instance",
            "native_argument_not_an_instance",
            "scope_override_not_a_class",
        ],
    ),
    // The same subcode by design: the catalogue's one substitution is whatever
    // the raiser passes, a position for one and the word `SEEK` for the other.
    (
        "93.903",
        &["missing_argument_named", "missing_method_argument"],
    ),
    // An extension's declared array and a message's argument array, which
    // differ in delivery.
    (
        "98.913",
        &[
            "native_argument_not_an_array",
            "object_not_single_dimensional",
        ],
    ),
];

/// The rows sharing an `answer` are the recorded ones, so the table's own
/// header cannot go stale about what its check does not see.
#[test]
fn the_answers_more_than_one_row_shares_are_the_recorded_ones() {
    let mut by_answer: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in committed() {
        if row.surface.split('+').any(|tag| tag == "send") {
            by_answer.entry(row.answer).or_default().push(row.name);
        }
    }
    let shared: Vec<(String, Vec<String>)> = by_answer
        .into_iter()
        .filter(|(_, names)| names.len() > 1)
        .collect();
    let recorded: Vec<(String, Vec<String>)> = SHARED_ANSWERS
        .iter()
        .map(|(answer, names)| {
            (
                (*answer).to_string(),
                names.iter().map(|name| (*name).to_string()).collect(),
            )
        })
        .collect();
    assert_eq!(
        shared, recorded,
        "the send-surface rows sharing an `answer` have changed. The table's header names \
         the pairs this file's check cannot discriminate; correct both together"
    );
}

/// The scanner reads the source rather than a copy of the answer: the file it
/// is pointed at decides what it finds.
#[test]
fn the_scanner_finds_constructors_and_only_constructors() {
    let derived = derived();
    assert!(
        derived
            .iter()
            .any(|(kind, name, _, _)| kind == "Loud" && name == "unbound_method"),
        "the scanner missed a constructor `impl Loud` defines"
    );
    assert!(
        derived
            .iter()
            .any(|(kind, name, _, _)| kind == "Raised" && name == "no_method"),
        "the scanner missed a constructor `error.rs` defines"
    );
    assert!(
        !derived.iter().any(|(_, name, _, _)| name == "parse"),
        "`Loud::parse` is named only in comments and must not be counted"
    );
    assert!(
        derived
            .iter()
            .any(|(_, name, _, _)| name == "raised_if_not_logical"),
        "the scanner missed a constructor that is not spelled `Raised::` at its definition"
    );
}
