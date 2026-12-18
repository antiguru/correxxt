//! Gate table D: the directive and option surface.

mod gate_tables;
mod support;
mod watchdog;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use gate_tables::{
    Descriptors, Report, Structural, Verdict, assert_no_structural_failures, compare_raw, excerpt,
    is_loud, refused_construct, run_gate_probe, stdout_lines, unfinished_probe, verdict,
    verdict_is_gated, verdict_label,
};
use support::oracle::{did_not_finish, wrapped_exit_code};

/// The committed row set, derived from the two authorities by
/// `rexx-extract-docs` and re-derived in both directions by
/// `src/extract/tests/extract_docs.rs`.
fn row_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/docs/directive-options.txt")
}

/// Where this table's probe programs live, relative to the corpus root.
const PROBE_SUBDIR: &str = "gate-tables/directives";

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// One row of the table: a directive, one keyword of it, and the position the
/// keyword occupies. The three together are the row's identity, and the two
/// `::OPTIONS` keywords that appear at more than one position are why the
/// position is part of it rather than a note beside it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Row {
    directive: String,
    keyword: String,
    position: String,
}

impl Row {
    /// The probe program this row runs, as a corpus-relative path.
    fn probe_path(&self) -> String {
        let directive = self.directive.trim_start_matches(':').to_ascii_lowercase();
        let keyword = self.keyword.to_ascii_lowercase();
        let mut position = String::new();
        for c in self.position.chars() {
            if c.is_ascii_alphanumeric() {
                position.push(c.to_ascii_lowercase());
            } else if !position.ends_with('_') {
                position.push('_');
            }
        }
        let position = position.trim_matches('_');
        format!("{PROBE_SUBDIR}/{directive}__{keyword}__{position}.rex")
    }
}

/// Reads the committed row set. Comment and blank lines are dropped, the same
/// way every other reader of a corpus list drops them.
fn read_rows() -> Vec<Row> {
    let path = row_file();
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut rows = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        let directive = fields.next().expect("a row has a directive").to_string();
        let keyword = fields
            .next()
            .unwrap_or_else(|| panic!("row {line:?} has no keyword field"))
            .to_string();
        let position = fields
            .next()
            .unwrap_or_else(|| panic!("row {line:?} has no position field"))
            .to_string();
        rows.push(Row {
            directive,
            keyword,
            position,
        });
    }
    rows
}

/// What this row waits on, which keeps it out of the gate: the two
/// `cross-reference` rows wait on the rendering of a parse error.
fn waits_on(row: &Row) -> Option<&'static str> {
    match (row.directive.as_str(), row.keyword.as_str()) {
        ("::CLASS", "CLASS") | ("::RESOURCE", "LIBRARY") => Some("parse-error-rendering"),
        _ => None,
    }
}

/// The rows whose probe the oracle refuses before it reaches its `say`.
const ORACLE_REFUSES: &[(&str, &str)] = &[
    ("::ATTRIBUTE", "EXTERNAL"),
    ("::CLASS", "CLASS"),
    ("::METHOD", "EXTERNAL"),
    ("::REQUIRES", "LIBRARY"),
    ("::REQUIRES", "NAMESPACE"),
    ("::RESOURCE", "LIBRARY"),
    ("::ROUTINE", "EXTERNAL"),
];

/// Whether [`ORACLE_REFUSES`] names this row.
fn oracle_refuses(row: &Row) -> bool {
    ORACLE_REFUSES
        .iter()
        .any(|&(directive, keyword)| directive == row.directive && keyword == row.keyword)
}

/// How many lines of `stdout` a row's probe prints on the oracle: one, unless
/// the row is one [`ORACLE_REFUSES`] names, and then none.
fn expected_oracle_lines(row: &Row) -> usize {
    usize::from(!oracle_refuses(row))
}

/// Whether the oracle answered a refusing row's question.
fn refusal_answered(oracle_stderr: &[u8]) -> bool {
    !oracle_stderr.is_empty()
}

/// Every row [`ORACLE_REFUSES`] names has a probe that asks something before
/// its directive.
fn check_refusing_probe_says(
    corpus: &Path,
    row: &Row,
    probe: &str,
    structural: &mut Vec<Structural>,
) {
    let Ok(text) = fs::read_to_string(corpus.join(probe)) else {
        // Missing or unreadable is the set check's case, reported there.
        return;
    };
    let asks = text
        .lines()
        .take_while(|line| !line.trim_start().starts_with("::"))
        .any(|line| line.trim_start().starts_with("say "));
    if !asks {
        structural.push(Structural {
            subject: probe.to_string(),
            detail: format!(
                "`ORACLE_REFUSES` names {} {}, so this row's bound is that the oracle \
                 wrote a report on `stderr` and printed nothing on `stdout` -- and the \
                 second half means nothing unless the program asks for output before its \
                 first directive. This one has no `say` clause there",
                row.directive, row.keyword
            ),
        });
    }
}

/// The five cells partition the cube of three booleans.
#[test]
fn the_verdict_function_partitions_the_descriptor_cube() {
    let mut seen: BTreeMap<Verdict, Vec<Descriptors>> = BTreeMap::new();
    let mut points = 0usize;
    for status in [false, true] {
        for stdout in [false, true] {
            for stderr in [false, true] {
                let differs = Descriptors {
                    status,
                    stdout,
                    stderr,
                };
                seen.entry(verdict(differs)).or_default().push(differs);
                points += 1;
            }
        }
    }
    assert_eq!(points, 8, "the cube of three booleans has eight points");
    assert_eq!(
        seen.values().map(Vec::len).sum::<usize>(),
        points,
        "every point of the cube landed in exactly one cell"
    );
    for cell in Verdict::all() {
        assert!(
            seen.contains_key(cell),
            "the `{}` cell has an empty preimage over the descriptor cube, so no \
             comparison can ever produce it: {seen:?}",
            cell.label()
        );
    }
    assert_eq!(
        seen.len(),
        Verdict::all().len(),
        "every cell of the verdict function is reachable and no other value is"
    );
}

/// One row's finished measurement, for the report.
struct Measured {
    row: Row,
    probe: String,
    waits_on: Option<&'static str>,
    /// `None` where the oracle did not answer the row's question at all, so
    /// no comparison of the two sides means anything. The row stays in the
    /// table as `unanswered`, never `agree`, and its own structural failure
    /// reddens the run.
    verdict: Option<Verdict>,
    loud: bool,
    refused: Option<String>,
    oracle_exit: i32,
    oracle_stdout: Vec<u8>,
    oracle_stderr: Vec<u8>,
    crate_exit: i32,
    crate_stdout: Vec<u8>,
    crate_stderr: Vec<u8>,
}

#[test]
fn directive_option_gate_table() {
    let oracle = support::oracle::locate();
    let corpus = corpus_dir();
    let rows = read_rows();
    let mut structural = Vec::new();

    assert!(
        !rows.is_empty(),
        "the committed row set named no rows -- that is a defect in the row \
         file, not an empty pass"
    );

    // Both directions between the row set and the probe corpus, before
    // anything runs. A row with no probe is structural, and so is a probe no
    // row names: an orphan program is one nothing ever runs, which is the
    // shape a deleted row leaves behind.
    let expected: BTreeSet<String> = rows.iter().map(|row| row.probe_path()).collect();
    let probe_dir = corpus.join(PROBE_SUBDIR);
    let on_disk: BTreeSet<String> = fs::read_dir(&probe_dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", probe_dir.display()))
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".rex"))
        .map(|name| format!("{PROBE_SUBDIR}/{name}"))
        .collect();
    for missing in expected.difference(&on_disk) {
        structural.push(Structural {
            subject: missing.clone(),
            detail: "a row has no probe program. A row without one is structural and \
                     is never skipped: the table reddens on the missing program rather \
                     than shrinking to the rows that still have one"
                .to_string(),
        });
    }
    for orphan in on_disk.difference(&expected) {
        structural.push(Structural {
            subject: orphan.clone(),
            detail: "a probe program no row names, so nothing runs it".to_string(),
        });
    }

    let mut measured = Vec::new();
    for row in rows {
        let probe = row.probe_path();
        // A channel of its own rather than a fallthrough to the set check
        // above, because that check answers a different question. It reads
        // `read_dir`, which lists an entry by name whatever the name resolves
        // to -- so a probe that is a **dangling symlink** is present in the
        // listing, passes the set comparison, and would leave the table here.
        // With this path silent, such a row simply vanishes: one row fewer,
        // no structural failure, exit 0.
        let abs = match fs::canonicalize(corpus.join(&probe)) {
            Ok(abs) => abs,
            Err(error) => {
                // Guarded, because a row whose probe was simply deleted
                // reaches here too and the set check has already reported it.
                // Without the guard that row reports twice and this message
                // states the one fact separating the two cases -- that the
                // name is in the listing -- about a name that is not.
                if on_disk.contains(&probe) {
                    structural.push(Structural {
                        subject: probe.clone(),
                        detail: format!(
                            "the probe is listed in the directory but cannot be \
                             resolved: {error}. The row for {} {} {} therefore has no \
                             program to run, which is structural -- it is never a row \
                             the table drops",
                            row.directive, row.keyword, row.position
                        ),
                    });
                }
                continue;
            }
        };

        let crate_side = run_gate_probe(&abs);
        if let Some(failure) = unfinished_probe(&crate_side, &probe) {
            structural.push(failure);
            continue;
        }
        let cpp = oracle.run(&abs);
        if did_not_finish(&cpp) {
            structural.push(Structural {
                subject: probe.clone(),
                detail: format!(
                    "the oracle did not finish: {:?}. Whatever it left on its \
                     descriptors is where it was interrupted, not an answer to \
                     compare",
                    cpp.termination
                ),
            });
            continue;
        }

        // Before any verdict: did the oracle answer at all? Two sides that
        // fail identically agree on all three descriptors, so a row whose
        // probe the oracle never reached would read `agree` and be counted
        // as satisfied with nothing asked.
        let answered = stdout_lines(&cpp.stdout).len();
        let expected = expected_oracle_lines(&row);
        if oracle_refuses(&row) {
            check_refusing_probe_says(&corpus, &row, &probe, &mut structural);
        }
        let refusal_missing = expected == 0 && !refusal_answered(&cpp.stderr);
        if refusal_missing {
            structural.push(Structural {
                subject: probe.clone(),
                detail: "the oracle refuses this row's probe, so its answer is the report \
                         it writes on `stderr` -- and it wrote none. A row whose two sides \
                         both produce nothing on either channel agrees on all three \
                         descriptors and would read `agree` for a question neither was \
                         asked"
                    .to_string(),
            });
        }
        if answered != expected {
            structural.push(Structural {
                subject: probe.clone(),
                detail: format!(
                    "the oracle answered {answered} line(s) on `stdout` where this row \
                     expects {expected}. Every probe here prints one line so that the \
                     oracle side shows the program ran; the rows the oracle refuses are \
                     the ones `ORACLE_REFUSES` names, and this row is {}named there. \
                     Either the probe stopped running or the list is wrong -- and a row \
                     whose two sides both answer nothing reads `agree` for a question \
                     neither was asked",
                    if expected == 0 { "" } else { "not " }
                ),
            });
        }

        let differs = compare_raw(&crate_side, &cpp);
        measured.push(Measured {
            probe,
            waits_on: waits_on(&row),
            verdict: (answered == expected && !refusal_missing).then(|| verdict(differs)),
            loud: is_loud(&crate_side),
            refused: refused_construct(&crate_side.stderr),
            oracle_exit: cpp.expect_exit_code(),
            oracle_stdout: cpp.stdout,
            oracle_stderr: cpp.stderr,
            crate_exit: wrapped_exit_code(crate_side.exit_code),
            crate_stdout: crate_side.stdout,
            crate_stderr: crate_side.stderr,
            row,
        });
    }

    let mut report = Report::new(
        "correxxt gate table D -- the directive and option surface \
         (corpus/docs/directive-options.txt)",
    );
    report.line(&format!(
        "{} rows, one committed probe each under corpus/{PROBE_SUBDIR}/. \
         stderr is compared raw on every row.",
        measured.len()
    ));
    report.line("");
    report.line(
        "rows (verdict / loud / waits on / row / probe, whose directory is \
         named above):",
    );
    for row in &measured {
        report.line(&format!(
            "  {:<14} loud={:<3} {:<29} {:<12} {:<12} {:<16} {}",
            verdict_label(row.verdict),
            if row.loud { "yes" } else { "no" },
            row.waits_on.unwrap_or("-"),
            row.row.directive,
            row.row.keyword,
            row.row.position,
            row.probe
                .strip_prefix(PROBE_SUBDIR)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(&row.probe),
        ));
        if row.verdict != Some(Verdict::Agree) {
            report.line(&format!(
                "      oracle rc={:<4} out={} err={}",
                row.oracle_exit,
                excerpt(&row.oracle_stdout),
                excerpt(&row.oracle_stderr),
            ));
            report.line(&format!(
                "      crate  rc={:<4} out={} err={}{}",
                row.crate_exit,
                excerpt(&row.crate_stdout),
                excerpt(&row.crate_stderr),
                match &row.refused {
                    Some(construct) => format!("   [{construct}]"),
                    None => String::new(),
                },
            ));
        }
    }

    let mut by_verdict: BTreeMap<&str, usize> = BTreeMap::new();
    for row in &measured {
        *by_verdict.entry(verdict_label(row.verdict)).or_insert(0) += 1;
    }
    report.line("");
    report.line("verdicts, over every row of this table:");
    for (label, count) in &by_verdict {
        report.line(&format!("  {label}: {count}"));
    }
    report.line(&format!(
        "  loud (this crate declined rather than answered): {}",
        measured.iter().filter(|row| row.loud).count()
    ));

    let mut by_construct: BTreeMap<&str, usize> = BTreeMap::new();
    for row in &measured {
        if let Some(construct) = &row.refused {
            *by_construct.entry(construct.as_str()).or_insert(0) += 1;
        }
    }
    if !by_construct.is_empty() {
        report.line("");
        report.line("what the loud rows are waiting on:");
        for (construct, count) in &by_construct {
            report.line(&format!("  {construct}: {count}"));
        }
    }

    let gated: Vec<&Measured> = measured
        .iter()
        .filter(|row| row.verdict != Some(Verdict::Agree) && verdict_is_gated(row.waits_on))
        .collect();
    report.line("");
    report.line(&format!(
        "gated by this run: {} row(s) waiting on nothing whose verdict is not `agree`",
        gated.len()
    ));

    gate_tables::emit_uncaptured(&report.finish());

    // Unconditional and first: a structural failure is red in every mode, and
    // the gate mode exists to relax a *verdict* comparison rather than to
    // decide whether a run that produced nothing to compare gets noticed.
    assert_no_structural_failures(&structural);

    let names: Vec<&str> = gated.iter().map(|row| row.probe.as_str()).collect();
    assert!(
        gated.is_empty(),
        "{} gated row(s) of gate table D do not `agree` with the oracle: {names:?}. See the report above for each row's \
         three descriptors on both sides.",
        gated.len()
    );
}
