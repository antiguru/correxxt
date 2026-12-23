//! Gate table C: the concept and class surface.

mod gate_tables;
mod support;
mod table_c;
mod watchdog;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gate_tables::{
    Descriptors, Report, Structural, Verdict, assert_no_structural_failures, excerpt, stdout_lines,
    verdict, verdict_is_gated, verdict_label,
};
use table_c::checks::{
    OracleShape, Ran, argutil_assertion, check_concept_line_counts, check_documented_edge,
    check_edge_endpoints, check_entry_kinds, check_entry_present, check_interpolated_text,
    check_oracle_shape, check_probe_text, class_probe_shape, probe_set, run_probe,
};
use table_c::probes::{
    CLASS_SUBDIR, CONCEPT_SUBDIR, EDGE_SUBDIR, METHOD_SUBDIR, class_probe, class_probe_text,
    concept_probe, derived_say_lines, edge_probe, edge_probe_text, method_probe, method_probe_text,
};
use table_c::rows::{
    ClassRow, Construction, Section, read_classes, read_edges, read_method_rows, read_sections,
};

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// One concept row and the negative control that would redden it.
struct Concept {
    /// The `provide.xml` section id, which is also the probe's file stem.
    id: &'static str,
    /// The change that would redden the row.
    control: &'static str,
    /// How many lines of `stdout` this section's probe prints on the oracle.
    oracle_lines: usize,
    /// The Deviation whose behaviour departs from the section's own sentence,
    /// and what this crate answers under it. See [`concept_licence`].
    licensed_by: Option<Licence>,
}

/// A concept row's licence to answer differently from the oracle.
struct Licence {
    /// The Deviation, which must be an active row of `deviations.tsv` naming
    /// this table.
    deviation: u32,
    /// The `stdout` the Deviation predicts for the row's probe on this crate.
    crate_stdout: &'static str,
}

/// One arm per `provide.xml` section id.
const CONCEPTS: &[Concept] = &[
    Concept {
        id: "typcla",
        control: "make `::CLASS ... METACLASS` a no-op, so the declared class is an \
                  instance of `.Class` like a plain one. The section's abstract \
                  kind has no control here: this probe asks each class its `~class~id`, \
                  which an abstract class answers exactly as a plain one does, and abstract \
                  enforcement is `abscla`'s row",
        oracle_lines: 4,
        licensed_by: None,
    },
    Concept {
        id: "objcla",
        control: "copy the class's methods into an instance when it is created, as the \
                  section says, so a method defined afterwards does not answer: the row \
                  then agrees with the oracle and its Deviation 110 licence is stale",
        oracle_lines: 3,
        licensed_by: Some(Licence {
            deviation: 110,
            crate_stdout: "before 0\nafter 1\nfresh 1\n",
        }),
    },
    Concept {
        id: "xmixin",
        control: "answer `~baseClass` with the class itself rather than with the mixin's \
                  first non-mixin superclass, or merge an INHERIT target's methods in front \
                  of the class's own",
        oracle_lines: 4,
        licensed_by: None,
    },
    Concept {
        id: "abscla",
        control: "drop `checkAbstract` from the `~new` path, so an abstract class \
                  constructs",
        oracle_lines: 1,
        licensed_by: None,
    },
    Concept {
        id: "xmetac",
        control: "ignore `METACLASS`, so a class declared with one is still an instance of \
                  `.Class`",
        oracle_lines: 3,
        licensed_by: None,
    },
    Concept {
        id: "xcremet",
        control: "install a quoted `::CLASS` identifier under a different name, or give the \
                  new class a superclass other than Object",
        oracle_lines: 3,
        licensed_by: None,
    },
    Concept {
        id: "usingcl",
        control: "answer `~subclass` with a class whose superclass is Object rather than the \
                  receiver",
        oracle_lines: 4,
        licensed_by: None,
    },
    Concept {
        id: "xscope",
        control: "answer `~method` from the flattened all-scopes dictionary, so an inherited \
                  name answers where the oracle raises",
        oracle_lines: 2,
        licensed_by: None,
    },
    Concept {
        id: "usesem",
        control: "put a `setMethod` definition in the class's dictionary rather than in the \
                  object's own scope, so it reaches the class's other instances",
        oracle_lines: 4,
        licensed_by: None,
    },
    Concept {
        id: "methna",
        control: "stop uppercasing a method name as it is added, so a name defined in lower \
                  case is not found by the message that names it. Both sites have to go \
                  together, measured: `dispatch/class_protocol.rs`'s own `method_name_pair`, and \
                  `MethodDict::replace_method`. Either one alone leaves this row `agree` \
                  and the corpus untouched",
        oracle_lines: 4,
        licensed_by: None,
    },
    Concept {
        id: "xmeths",
        control: "search a superclass before the class's own dictionary, or drop the \
                  `UNKNOWN` step so a miss goes straight to NOMETHOD",
        oracle_lines: 3,
        licensed_by: None,
    },
    Concept {
        id: "unkno",
        control: "delete the `UNKNOWN` step",
        oracle_lines: 1,
        licensed_by: None,
    },
    Concept {
        id: "chsrod",
        control: "start a scope-override send at the receiver's own class rather than at the \
                  named scope, which makes `self~type:super` recurse or answer the \
                  subclass's method",
        oracle_lines: 1,
        licensed_by: None,
    },
    Concept {
        id: "pubpri",
        control: "let a PRIVATE method answer a send from outside the object, so the \
                  outside-send line answers instead of raising 97.2",
        oracle_lines: 2,
        licensed_by: None,
    },
    Concept {
        id: "creo",
        control: "stop calling `init` after `~new` builds the object, or pass `~new`'s \
                  arguments to the wrong `init`",
        oracle_lines: 3,
        licensed_by: None,
    },
    Concept {
        id: "obdes",
        control: "skip the termination sweep, since a class object's storage is never \
                  reclaimed and no collection ever reaches one. The row reddens on stdout \
                  alone, rc 0 with empty stderr on both sides",
        oracle_lines: 2,
        licensed_by: None,
    },
    Concept {
        id: "reqstr",
        control: "delete the `makeString` limb, or answer `makeString` with the wrong \
                  string, which reddens the row at rc 0 with empty stderr on both sides",
        oracle_lines: 6,
        licensed_by: None,
    },
    Concept {
        id: "concurr",
        control: "refuse `REPLY` inside a method body, or stop returning its expression to \
                  the sender",
        oracle_lines: 3,
        licensed_by: None,
    },
    Concept {
        id: "classmeth",
        control: "drop a class from the registry, so its `~id` line cannot answer",
        oracle_lines: 31,
        licensed_by: None,
    },
    Concept {
        id: "chi",
        control: "answer `~superClass` with the whole superclass list's last element rather \
                  than the class's direct superclass",
        oracle_lines: 8,
        licensed_by: None,
    },
    Concept {
        id: "methodsbyclass",
        control: "route `matrix[2, 3] = 0` to a single-index `[]=`, so the element read back \
                  is not the one written; or transpose the index mapping, which the `order` \
                  line reads and no write-then-read pair can. Transpose the **offset \
                  accumulation alone**, leaving `multi_dimension_position`'s bounds pass \
                  pairing each subscript with its own dimension: reversing that pairing does \
                  not terminate, because a subscript past the dimension it was mispaired with \
                  re-enters `array_extend_multi` and the interpreter thread overflows its \
                  stack at rc 134, which reads as an infrastructure failure and not as a \
                  reddened row",
        oracle_lines: 5,
        licensed_by: None,
    },
];

/// What a method row that is never expected to agree waits on.
const NEVER_AGREES: &str = "never-expected-to-agree";

/// The `class-set.txt` status [`method_row_waits_on`] pairs with
/// [`INSTANCE_ARM`] to read a row as one no run can ever move.
const UNREACHABLE_STATUS: &str = "unreachable";

/// The `class-methods.txt` arm in that pair.
const INSTANCE_ARM: &str = "instance";

/// What one method row waits on, which keeps it out of the gate: its class's
/// `waits-on` column, or [`NEVER_AGREES`] for a row that can never agree.
fn method_row_waits_on(class: &ClassRow, arm: &str, status: &str) -> Option<String> {
    if status == UNREACHABLE_STATUS && arm == INSTANCE_ARM {
        Some(NEVER_AGREES.to_string())
    } else {
        class.waits_on.clone()
    }
}

/// Whether one method row's own `stdout` channel differs.
fn method_row_stdout(oracle: &[Vec<u8>], crate_side: &[Vec<u8>], index: usize) -> bool {
    if oracle.len() != crate_side.len() {
        return true;
    }
    match (oracle.get(index), crate_side.get(index)) {
        (Some(left), Some(right)) => left != right,
        // Reached only where the group expects no line at all -- a class with
        // no instance -- and then the two sides' whole `stdout` has already
        // been compared by the caller.
        (None, None) => false,
        _ => true,
    }
}

/// One finished measurement, whatever row class it came from.
struct Measured {
    kind: &'static str,
    /// The row's identity, as the report prints it.
    subject: String,
    /// Everything the row's key does not carry: a citation, a title.
    detail: String,
    probe: String,
    /// `None` where the oracle did not answer the row's question at all, so
    /// no comparison of the two sides means anything. The row stays in the
    /// table as `unanswered`, never `agree`, and its own structural failure
    /// makes the run red.
    verdict: Option<Verdict>,
    loud: bool,
    refused: Option<String>,
    oracle_exit: i32,
    oracle_stdout: Vec<u8>,
    oracle_stderr: Vec<u8>,
    crate_exit: i32,
    crate_stdout: Vec<u8>,
    crate_stderr: Vec<u8>,
    /// What keeps the row out of the gate although it may not `agree`: the
    /// Deviation a concept row is licensed by.
    licensed: Option<String>,
}

/// The table's name in `deviations.tsv`'s models column.
const LICENCE_MODEL: &str = "gate_table_c";

/// Checks a concept row's licence and answers what keeps the row out of the
/// gate. The licence holds only while its Deviation is an active row of
/// `deviations.tsv` naming this table and this crate answers exactly what the
/// licence predicts, on `stdout`, with the oracle's exit status and `stderr`,
/// neither loud nor refusing. Anything else is a structural failure, so the
/// licence covers the one departure its Deviation makes and no other: a row
/// that agrees with the oracle has lost that departure, and one that answers
/// otherwise has a difference nothing licenses.
fn concept_licence(
    concept: &Concept,
    subject: &str,
    verdict: Option<Verdict>,
    ran: &Ran,
    structural: &mut Vec<Structural>,
) -> Option<String> {
    let licence = concept.licensed_by.as_ref()?;
    let number = licence.deviation;
    let table = support::deviations::load(&support::deviations::repository());
    let named = table
        .get(&number)
        .is_some_and(|row| row.active && row.models.iter().any(|m| m == LICENCE_MODEL));
    if !named {
        structural.push(Structural {
            subject: subject.to_string(),
            detail: format!(
                "is licensed by Deviation {number}, which is not an active row of \
                 deviations.tsv naming `{LICENCE_MODEL}`"
            ),
        });
    }
    if verdict == Some(Verdict::Agree) {
        structural.push(Structural {
            subject: subject.to_string(),
            detail: format!(
                "agrees with the oracle although Deviation {number} licenses it to differ, \
                 so the departure the licence names has gone and the licence is stale"
            ),
        });
    } else if ran.crate_stdout != licence.crate_stdout.as_bytes()
        || ran.crate_exit != ran.oracle_exit
        || ran.crate_stderr != ran.oracle_stderr
        || ran.crate_loud
        || ran.crate_refused.is_some()
    {
        structural.push(Structural {
            subject: subject.to_string(),
            detail: format!(
                "answers other than Deviation {number} predicts (stdout {:?}, exit {} where \
                 the oracle's is {}), and the licence covers only that answer",
                String::from_utf8_lossy(&ran.crate_stdout),
                ran.crate_exit,
                ran.oracle_exit,
            ),
        });
    }
    Some(format!("Deviation {number}"))
}

/// The concept rows, with [`CONCEPTS`] checked against the committed section
/// set in both directions.
fn concept_rows<'a>(
    sections: &'a [Section],
    structural: &mut Vec<Structural>,
) -> Vec<(&'a Section, &'static Concept)> {
    let assigned: BTreeSet<&str> = CONCEPTS.iter().map(|concept| concept.id).collect();
    let derived: BTreeSet<&str> = sections.iter().map(|section| section.id.as_str()).collect();
    for missing in derived.difference(&assigned) {
        structural.push(Structural {
            subject: format!("provide.xml section {missing}"),
            detail: "no arm of `CONCEPTS` covers this section, so nothing owes it an \
                     `agree`, no gate could ever read it, and no control is named for it"
                .to_string(),
        });
    }
    for extra in assigned.difference(&derived) {
        structural.push(Structural {
            subject: format!("CONCEPTS arm {extra}"),
            detail: "names a section `provide-sections.txt` does not carry, so this arm's \
                     row does not exist and its control is about nothing"
                .to_string(),
        });
    }
    let mut rows = Vec::new();
    for section in sections {
        if let Some(concept) = CONCEPTS.iter().find(|arm| arm.id == section.id) {
            rows.push((section, concept));
        }
    }
    rows
}

#[test]
fn concept_and_class_gate_table() {
    let oracle = support::oracle::locate();
    let corpus = corpus_dir();
    let mut structural = Vec::new();

    let sections = read_sections();
    let classes = read_classes();
    let edges = read_edges();
    let method_rows = read_method_rows();

    let concepts = concept_rows(&sections, &mut structural);

    // Method rows, grouped into the (class, arm) programs they share, in the
    // row set's own order on both axes.
    let mut method_groups: Vec<MethodGroup> = Vec::new();
    let mut group_index: BTreeMap<(String, String), usize> = BTreeMap::new();
    let class_row: BTreeMap<&str, &ClassRow> =
        classes.iter().map(|row| (row.name.as_str(), row)).collect();
    for (index, row) in method_rows.iter().enumerate() {
        let key = (row.class.clone(), row.arm.clone());
        let Some(class) = class_row.get(row.class.as_str()) else {
            structural.push(Structural {
                subject: format!("{} {} ({})", row.class, row.method, row.arm),
                detail: "class-methods.txt names a class class-set.txt does not carry, so \
                         the row's probe shape -- which comes from that class's `status` -- \
                         cannot be derived"
                    .to_string(),
            });
            continue;
        };
        assert_eq!(
            row.status, class.status,
            "class-methods.txt and class-set.txt disagree on {}'s status",
            row.class
        );
        match group_index.get(&key) {
            Some(&at) => method_groups[at].rows.push(index),
            None => {
                group_index.insert(key.clone(), method_groups.len());
                method_groups.push(MethodGroup {
                    class: row.class.clone(),
                    arm: row.arm.clone(),
                    status: class.status.clone(),
                    reason: class.reason.clone(),
                    construction: class.construction.clone(),
                    waits_on: method_row_waits_on(class, &row.arm, &row.status),
                    rows: vec![index],
                });
            }
        }
    }

    // Both directions between every family's derived path set and its
    // directory, before anything runs.
    let concept_paths: BTreeSet<String> = concepts
        .iter()
        .map(|(section, _)| concept_probe(&section.id))
        .collect();
    let class_paths: BTreeSet<String> = classes.iter().map(|row| class_probe(&row.name)).collect();
    let edge_paths: BTreeSet<String> = edges
        .iter()
        .map(|edge| edge_probe(&edge.child, &edge.parent))
        .collect();
    let method_paths: BTreeSet<String> = method_groups
        .iter()
        .map(|group| method_probe(&group.class, &group.arm))
        .collect();
    let concept_on_disk = probe_set(&corpus, CONCEPT_SUBDIR, &concept_paths, &mut structural);
    let class_on_disk = probe_set(&corpus, CLASS_SUBDIR, &class_paths, &mut structural);
    let edge_on_disk = probe_set(&corpus, EDGE_SUBDIR, &edge_paths, &mut structural);
    let method_on_disk = probe_set(&corpus, METHOD_SUBDIR, &method_paths, &mut structural);

    // And the derived text against the committed file, for the three families
    // whose programs a row defines.
    for row in &classes {
        check_probe_text(
            &corpus,
            &class_probe(&row.name),
            &class_probe_text(&row.name),
            &class_on_disk,
            &mut structural,
        );
    }
    for edge in &edges {
        check_probe_text(
            &corpus,
            &edge_probe(&edge.child, &edge.parent),
            &edge_probe_text(&edge.child, &edge.parent),
            &edge_on_disk,
            &mut structural,
        );
    }
    for group in &method_groups {
        let names: Vec<&str> = group
            .rows
            .iter()
            .map(|&at| method_rows[at].method.as_str())
            .collect();
        check_probe_text(
            &corpus,
            &method_probe(&group.class, &group.arm),
            &method_probe_text(
                &group.class,
                &group.arm,
                &group.status,
                &group.reason,
                &group.construction,
                &names,
            ),
            &method_on_disk,
            &mut structural,
        );
    }

    check_concept_line_counts(&concepts, &mut structural);
    check_entry_kinds(&classes, &mut structural);
    check_interpolated_text(&classes, &mut structural);
    check_edge_endpoints(&classes, &edges, &mut structural);
    let argutil = argutil_assertion(&classes, &edges, &mut structural);

    let mut measured: Vec<Measured> = Vec::new();

    for (section, concept) in &concepts {
        let probe = concept_probe(&section.id);
        let subject = format!("{} ({})", section.id, section.title);
        let Some(ran) = run_probe(
            &oracle,
            &corpus,
            &probe,
            &subject,
            &concept_on_disk,
            &mut structural,
        ) else {
            continue;
        };
        let answered = check_oracle_shape(
            &probe,
            &subject,
            OracleShape::Exactly(concept.oracle_lines),
            &ran.oracle_stdout,
            &mut structural,
        );
        let verdict = answered.then(|| verdict(ran.differs));
        let licensed = concept_licence(concept, &subject, verdict, &ran, &mut structural);
        measured.push(Measured {
            kind: "concept",
            subject: format!("{} {}", section.id, section.title),
            detail: format!(
                "depth {} parent {} provide.xml:{}",
                section.depth, section.parent, section.line
            ),
            probe,
            verdict,
            loud: ran.crate_loud,
            refused: ran.crate_refused,
            oracle_exit: ran.oracle_exit,
            oracle_stdout: ran.oracle_stdout,
            oracle_stderr: ran.oracle_stderr,
            crate_exit: ran.crate_exit,
            crate_stdout: ran.crate_stdout,
            crate_stderr: ran.crate_stderr,
            licensed,
        });
    }

    for row in &classes {
        let probe = class_probe(&row.name);
        let Some(ran) = run_probe(
            &oracle,
            &corpus,
            &probe,
            &row.name,
            &class_on_disk,
            &mut structural,
        ) else {
            continue;
        };
        // Two checks, and neither subsumes the other. The bound says the
        // program printed what a row filed this way prints; the presence
        // check says the name is an entry at all, which no line count can
        // decide because an unresolved environment symbol answers the
        // opening questions as a string.
        let answered =
            check_oracle_shape(
                &probe,
                &row.name,
                class_probe_shape(&row.name, &row.entry),
                &ran.oracle_stdout,
                &mut structural,
            ) && check_entry_present(&probe, &row.name, &ran.oracle_stdout, &mut structural);
        measured.push(Measured {
            kind: "class",
            subject: row.name.clone(),
            detail: format!("{} {} {}", row.entry, row.status, row.cite),
            probe,
            verdict: answered.then(|| verdict(ran.differs)),
            loud: ran.crate_loud,
            refused: ran.crate_refused,
            oracle_exit: ran.oracle_exit,
            oracle_stdout: ran.oracle_stdout,
            oracle_stderr: ran.oracle_stderr,
            crate_exit: ran.crate_exit,
            crate_stdout: ran.crate_stdout,
            crate_stderr: ran.crate_stderr,
            licensed: None,
        });
    }

    for edge in &edges {
        let probe = edge_probe(&edge.child, &edge.parent);
        let subject = format!("{} <- {}", edge.child, edge.parent);
        let Some(ran) = run_probe(
            &oracle,
            &corpus,
            &probe,
            &subject,
            &edge_on_disk,
            &mut structural,
        ) else {
            continue;
        };
        let asked = derived_say_lines(&edge_probe_text(&edge.child, &edge.parent));
        let answered = check_oracle_shape(
            &probe,
            &subject,
            OracleShape::Exactly(asked),
            &ran.oracle_stdout,
            &mut structural,
        );
        if answered {
            check_documented_edge(&probe, &subject, &ran.oracle_stdout, &mut structural);
        }
        measured.push(Measured {
            kind: "edge",
            subject,
            detail: format!("provide.xml:{}", edge.line),
            probe,
            verdict: answered.then(|| verdict(ran.differs)),
            loud: ran.crate_loud,
            refused: ran.crate_refused,
            oracle_exit: ran.oracle_exit,
            oracle_stdout: ran.oracle_stdout,
            oracle_stderr: ran.oracle_stderr,
            crate_exit: ran.crate_exit,
            crate_stdout: ran.crate_stdout,
            crate_stderr: ran.crate_stderr,
            licensed: None,
        });
    }

    // One measurement per method row, from one run per (class, arm).
    let mut method_measured: Vec<(usize, Option<Verdict>, bool, Option<String>, Option<String>)> =
        Vec::new();
    let mut method_programs: Vec<MethodProgram> = Vec::new();
    for group in &method_groups {
        let MethodGroup {
            class, arm, rows, ..
        } = group;
        let probe = method_probe(class, arm);
        let subject = format!("{class} ({arm} arm)");
        let Some(ran) = run_probe(
            &oracle,
            &corpus,
            &probe,
            &subject,
            &method_on_disk,
            &mut structural,
        ) else {
            continue;
        };
        let oracle_lines: Vec<Vec<u8>> = stdout_lines(&ran.oracle_stdout)
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        let crate_lines: Vec<Vec<u8>> = stdout_lines(&ran.crate_stdout)
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        // The class arm asks its questions of the class object directly, so
        // every `say` is reached. An instance arm with a committed
        // construction program claims that program answers an instance, so
        // every `say` below it is reached too, and a group whose oracle
        // construction raised is a structural failure -- **this is what makes
        // `covered` mean the probe constructs**, rather than a status a
        // string edit can move. An instance arm without one asks a bare
        // `~new` the row set says nothing about, and no count between all and
        // none is reachable.
        let shape = match (arm.as_str(), &group.construction) {
            ("class", _) | (_, Construction::Constructs { .. }) => OracleShape::Exactly(rows.len()),
            (_, Construction::Raises) => OracleShape::AllOrNothing(rows.len()),
        };
        let shape_held =
            check_oracle_shape(&probe, &subject, shape, &ran.oracle_stdout, &mut structural);
        let whole_stdout_differs = ran.differs.stdout;
        for (at, &index) in rows.iter().enumerate() {
            let differs = Descriptors {
                status: ran.differs.status,
                stdout: whole_stdout_differs && method_row_stdout(&oracle_lines, &crate_lines, at),
                stderr: ran.differs.stderr,
            };
            // **A row whose own line is absent from both sides was asked of
            // neither, and has no verdict.** That is the group whose `~new`
            // raised: the program answered none of its names, so `agree`
            // would be a claim about a question nobody put and `diverge`
            // would be a claim about the constructor rather than about this
            // row. The group's own report line still carries the two sides'
            // exit statuses and `stderr`, which is where the constructor's
            // divergence is visible.
            let asked = oracle_lines.get(at).is_some() || crate_lines.get(at).is_some();
            // Kept, not dropped, when the shape check failed: a group that
            // vanished would take its rows out of every count, including the
            // gated one.
            method_measured.push((
                index,
                (shape_held && asked).then(|| verdict(differs)),
                ran.crate_loud,
                ran.crate_refused.clone(),
                group.waits_on.clone(),
            ));
        }
        method_programs.push(MethodProgram {
            class: class.clone(),
            arm: arm.clone(),
            waits_on: group.waits_on.clone(),
            probe,
            rows: rows.clone(),
            loud: ran.crate_loud,
            refused: ran.crate_refused,
            oracle_exit: ran.oracle_exit,
            oracle_stdout: ran.oracle_stdout,
            oracle_stderr: ran.oracle_stderr,
            crate_exit: ran.crate_exit,
            crate_stdout: ran.crate_stdout,
            crate_stderr: ran.crate_stderr,
        });
    }
    let method_verdicts: BTreeMap<usize, Option<Verdict>> = method_measured
        .iter()
        .map(|(index, verdict, _, _, _)| (*index, *verdict))
        .collect();

    // ---------------------------------------------------------------- report

    let mut report = Report::new(
        "correxxt gate table C -- the concept and class surface \
         (corpus/docs/provide-sections.txt, class-set.txt, hierarchy-edges.txt, \
         class-methods.txt)",
    );
    report.line(&format!(
        "concept rows: {}, one probe each under corpus/{CONCEPT_SUBDIR}/. \
         class wiring rows: {}, under corpus/{CLASS_SUBDIR}/. hierarchy edge rows: {}, \
         under corpus/{EDGE_SUBDIR}/. method rows: {}, sharing {} program(s) under \
         corpus/{METHOD_SUBDIR}/. stderr is compared raw on every row.",
        concepts.len(),
        classes.len(),
        edges.len(),
        method_measured.len(),
        method_programs.len(),
    ));
    report.line("");
    report.line(&format!("the ArgUtil assertion: {argutil}"));

    report.line("");
    report.line("concept rows (verdict / loud / section / probe):");
    for row in measured.iter().filter(|row| row.kind == "concept") {
        emit_row(&mut report, row, CONCEPT_SUBDIR);
    }
    report.line("");
    report.line("the negative control each concept row carries:");
    for (section, concept) in &concepts {
        report.line(&format!("  {:<16} {}", section.id, concept.control));
    }

    report.line("");
    report.line("class wiring rows (verdict / loud / class / probe):");
    for row in measured.iter().filter(|row| row.kind == "class") {
        emit_row(&mut report, row, CLASS_SUBDIR);
    }

    report.line("");
    report.line("hierarchy edge rows (verdict / loud / edge / probe):");
    for row in measured.iter().filter(|row| row.kind == "edge") {
        emit_row(&mut report, row, EDGE_SUBDIR);
    }

    report.line("");
    report.line(
        "method rows, by the program their group shares. A group whose rows do not all \
         read the same verdict is listed row by row:",
    );
    for program in &method_programs {
        let mut by_verdict: BTreeMap<Option<Verdict>, usize> = BTreeMap::new();
        for &index in &program.rows {
            *by_verdict.entry(method_verdicts[&index]).or_insert(0) += 1;
        }
        let summary: Vec<String> = by_verdict
            .iter()
            .map(|(verdict, count)| format!("{}={count}", verdict_label(*verdict)))
            .collect();
        report.line(&format!(
            "  {:<28} {:<9} loud={:<3} {:<32} {:<4} row(s): {:<40} {}",
            program.class,
            program.arm,
            if program.loud { "yes" } else { "no" },
            program.waits_on.as_deref().unwrap_or("-"),
            program.rows.len(),
            summary.join(" "),
            program
                .probe
                .strip_prefix(METHOD_SUBDIR)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(&program.probe),
        ));
        if by_verdict.len() > 1 {
            for &index in &program.rows {
                report.line(&format!(
                    "      {:<14} {} ({})",
                    verdict_label(method_verdicts[&index]),
                    method_rows[index].method,
                    method_rows[index].origin,
                ));
            }
        }
        if by_verdict
            .keys()
            .any(|verdict| *verdict != Some(Verdict::Agree))
        {
            report.line(&format!(
                "      oracle rc={:<4} out={} err={}",
                program.oracle_exit,
                excerpt(&program.oracle_stdout),
                excerpt(&program.oracle_stderr),
            ));
            report.line(&format!(
                "      crate  rc={:<4} out={} err={}{}",
                program.crate_exit,
                excerpt(&program.crate_stdout),
                excerpt(&program.crate_stderr),
                match &program.refused {
                    Some(construct) => format!("   [{construct}]"),
                    None => String::new(),
                },
            ));
        }
    }

    let mut by_verdict: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_construct: BTreeMap<String, usize> = BTreeMap::new();
    let mut loud_rows = 0usize;
    let mut gated: Vec<String> = Vec::new();
    let mut record = |verdict: Option<Verdict>,
                      waits_on: Option<&str>,
                      loud: bool,
                      refused: &Option<String>,
                      probe: &str| {
        *by_verdict.entry(verdict_label(verdict)).or_insert(0) += 1;
        // `unanswered` is not `agree`, so a row nothing could answer is gated.
        if verdict != Some(Verdict::Agree) && verdict_is_gated(waits_on) {
            gated.push(probe.to_string());
        }
        if loud {
            loud_rows += 1;
        }
        if let Some(construct) = refused {
            *by_construct.entry(construct.clone()).or_insert(0) += 1;
        }
    };
    for row in &measured {
        record(
            row.verdict,
            row.licensed.as_deref(),
            row.loud,
            &row.refused,
            &row.probe,
        );
    }
    for (index, verdict, loud, refused, waits_on) in &method_measured {
        record(
            *verdict,
            waits_on.as_deref(),
            *loud,
            refused,
            &method_probe(&method_rows[*index].class, &method_rows[*index].arm),
        );
    }

    report.line("");
    report.line("verdicts, over every row of this table:");
    for (label, count) in &by_verdict {
        report.line(&format!("  {label}: {count}"));
    }
    report.line(&format!(
        "  loud (this crate declined rather than answered): {loud_rows}"
    ));

    // Said here, in the summary a reader meets the counts in, rather than
    // only in a report nobody reads at the moment they see green. These are
    // the method rows no documented name was asked of: their group's probe
    // raised before reaching them, so they are `unanswered` above rather than
    // `agree`, and no run of this table can move them until an instance
    // exists.
    let unasked = method_measured
        .iter()
        .filter(|(_, verdict, _, _, _)| verdict.is_none())
        .count();
    report.line(&format!(
        "  method rows no documented name was asked of, on either side, because their \
         group's probe raised first: {unasked}"
    ));

    if !by_construct.is_empty() {
        report.line("");
        report.line("what the loud rows are waiting on:");
        for (construct, count) in &by_construct {
            report.line(&format!("  {construct}: {count}"));
        }
    }

    report.line("");
    report.line(&format!(
        "gated by this run: {} row(s) waiting on nothing whose verdict is not `agree`",
        gated.len()
    ));

    gate_tables::emit_uncaptured(&report.finish());

    // Unconditional and first, as in table D: a structural failure is red in
    // every mode, and the gate mode exists to relax a *verdict* comparison
    // rather than to decide whether a run that produced nothing to compare
    // gets noticed.
    assert_no_structural_failures(&structural);

    let named: Vec<&String> = gated.iter().take(20).collect();
    assert!(
        gated.is_empty(),
        "{} gated row(s) of gate table C do not `agree` with the oracle; the first of them are {named:?}. See the report above for each row's \
         three descriptors on both sides.",
        gated.len(),
    );
}

/// One (class, arm) group of method rows, with everything its shared program
/// is derived from.
struct MethodGroup {
    class: String,
    arm: String,
    status: String,
    reason: String,
    construction: Construction,
    /// What every row of this group waits on, from [`method_row_waits_on`].
    /// One value per group: it is keyed on the class's status and the arm, and
    /// a group is one (class, arm).
    waits_on: Option<String>,
    rows: Vec<usize>,
}

/// One (class, arm) program and the rows that share it.
struct MethodProgram {
    class: String,
    arm: String,
    waits_on: Option<String>,
    probe: String,
    rows: Vec<usize>,
    loud: bool,
    refused: Option<String>,
    oracle_exit: i32,
    oracle_stdout: Vec<u8>,
    oracle_stderr: Vec<u8>,
    crate_exit: i32,
    crate_stdout: Vec<u8>,
    crate_stderr: Vec<u8>,
}

/// One row of the report, with the three descriptors on both sides when the
/// row is not `agree`.
fn emit_row(report: &mut Report, row: &Measured, subdir: &str) {
    report.line(&format!(
        "  {:<14} loud={:<3} {:<40} {:<34} {}",
        verdict_label(row.verdict),
        if row.loud { "yes" } else { "no" },
        row.subject,
        row.detail,
        row.probe
            .strip_prefix(subdir)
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
