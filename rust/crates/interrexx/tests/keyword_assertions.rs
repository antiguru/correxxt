//! Runs every method body `interrexx-extract`'s
//! `keyword` module lifts out of `ootest/ooRexx/base/keyword/` through
//! `interrexx`'s public entry point, and checks each `self~assertSame` the
//! way the ooTest framework's own `assertSame` does.

#[cfg(feature = "sharing")]
mod watchdog;

use interrexx::{NOT_IMPLEMENTED_EXIT, Outcome, run_program};
use interrexx_extract::find_test_groups;
use interrexx_extract::keyword::{ASSERTION_MARKER, DropReason, KeywordBody, extract_keyword};
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The path every rewritten body is reported under. There is no real file
/// behind one -- the program is assembled from a `.testGroup` method -- so
/// this is a label, in the same spirit as `assertions.rs`'s `ROW_PATH`.
const BODY_PATH: &str = "/nonexistent/keyword-body.rex";

/// Env var that flips this test from a progress report into the gate.
/// Named separately from the other two gates because the three measure
/// independent things and a caller should be able to run one without the
/// others.
const GATE_ENV: &str = "REXX_KEYWORD_GATE";

/// The ooTest revision this harness's committed exempt set was measured at.
/// `ootest/` is git-ignored and is an SVN working copy, not checked-in test
/// data, so it can move with nothing in this repository changing; read it
/// back with `svn info ootest`.
const OOTEST_REVISION: &str = "r13624";

fn gate_mode() -> bool {
    match env::var(GATE_ENV) {
        Ok(value) => !value.is_empty() && value != "0",
        Err(_) => false,
    }
}

fn suite_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ootest/ooRexx/base/keyword")
}

fn exempt_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/keyword-exempt.txt")
}

/// Every extracted body in the suite, in sorted file order.
fn collect_bodies() -> Vec<KeywordBody> {
    collect().0
}

/// Every extracted body, plus the per-reason accounting for the calls that
/// did **not** become one.
fn collect() -> (Vec<KeywordBody>, BTreeMap<DropReason, (usize, usize)>) {
    let dir = suite_root();
    let groups = find_test_groups(&dir);
    assert!(
        !groups.is_empty(),
        "no .testGroup files under {} -- suite_root points at the wrong directory, or the \
         ootest checkout is missing base/keyword entirely",
        dir.display()
    );

    let mut bodies = Vec::new();
    let mut dropped: BTreeMap<DropReason, (usize, usize)> = BTreeMap::new();
    for path in &groups {
        let bytes =
            fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let source = String::from_utf8_lossy(&bytes);
        let group = path.file_stem().and_then(|s| s.to_str()).unwrap_or("group");
        let extraction = extract_keyword(group, &source);
        for blocked in &extraction.blocked {
            let entry = dropped.entry(blocked.reason).or_default();
            entry.0 += 1;
            entry.1 += blocked.dropped;
        }
        bodies.extend(extraction.bodies);
    }
    assert!(
        !bodies.is_empty(),
        "extract_keyword produced no bodies at all -- that is an extraction defect, not an \
         empty pass"
    );
    (bodies, dropped)
}

/// What running one body decided.
#[derive(Debug)]
enum RunOutcome {
    /// Exited 0, emitted at least one marker, and every marker read `1`.
    Pass { verified: usize },
    /// Emitted markers and at least one read `0`: an assertion the ooTest
    /// suite asserts holds does not hold here.
    AssertionFailed { failed: usize, total: usize },
    /// Hit [`NOT_IMPLEMENTED_EXIT`]. `construct` is what the body ran into
    /// first; `owner` is the owner its refusal names, if any.
    Blocked {
        construct: String,
        owner: Option<String>,
    },
    /// Exited non-zero for a reason other than a loud gap: a real condition
    /// escaped a body the ooTest suite asserts passes.
    Raised { detail: String },
    /// Exited 0 having emitted no marker at all. Not a pass: see the module
    /// doc.
    NoAssertionExecuted,
}

impl RunOutcome {
    /// What this body is exempt under, in the vocabulary the committed exempt
    /// file uses. `None` for a passing body.
    fn attribution(&self) -> Option<String> {
        match self {
            RunOutcome::Pass { .. } => None,
            // The parser accepts CATCH and FINALLY, but their runtime is still
            // tracked by #804.
            RunOutcome::Blocked {
                construct,
                owner: None,
            } if construct == "CATCH" => Some("defect:catch-runtime".to_string()),
            RunOutcome::Blocked {
                construct,
                owner: None,
            } if construct == "FINALLY" => Some("defect:finally-runtime".to_string()),
            RunOutcome::Blocked { owner, construct } => Some(
                owner
                    .clone()
                    .unwrap_or_else(|| format!("UNATTRIBUTED:{construct}")),
            ),
            RunOutcome::AssertionFailed { .. } => {
                Some("defect:compound-do-control-variable".to_string())
            }
            RunOutcome::Raised { .. } => Some("RAISED".to_string()),
            RunOutcome::NoAssertionExecuted => Some("NO-ASSERTION-EXECUTED".to_string()),
        }
    }
}

/// Splits a `interrexx: X is not implemented (OWNER)` line into `X` and
/// `OWNER`. The owner is optional.
fn parse_loud(stderr: &[u8]) -> (String, Option<String>) {
    let text = String::from_utf8_lossy(stderr);
    const MARKER: &str = "interrexx: ";
    const SUFFIX: &str = " is not implemented";
    let Some(after) = text.find(MARKER).map(|at| &text[at + MARKER.len()..]) else {
        return ("<unnamed>".to_string(), None);
    };
    let Some(end) = after.find(SUFFIX) else {
        return ("<unnamed>".to_string(), None);
    };
    let construct = after[..end].to_string();
    let owner = after[end + SUFFIX.len()..]
        .trim_start()
        .strip_prefix('(')
        .and_then(|rest| rest.split(')').next())
        .map(str::to_string);
    (construct, owner)
}

/// Runs one body and classifies what happened.
fn evaluate(body: &KeywordBody) -> RunOutcome {
    let outcome = run_program(
        BODY_PATH,
        body.program.clone().into_bytes(),
        interrexx::Invocation::none(),
    );
    #[cfg(feature = "sharing")]
    watchdog::log_sharing(BODY_PATH, &outcome);
    classify(outcome)
}

/// The classification step alone, so the constructed witnesses below can
/// reuse it without duplicating the exit-code logic.
fn classify(outcome: Outcome) -> RunOutcome {
    if outcome.exit_code == NOT_IMPLEMENTED_EXIT {
        let (construct, owner) = parse_loud(&outcome.stderr);
        return RunOutcome::Blocked { construct, owner };
    }
    if outcome.exit_code != 0 {
        return RunOutcome::Raised {
            detail: format!(
                "exit {}; stderr={}",
                outcome.exit_code,
                excerpt(&outcome.stderr)
            ),
        };
    }

    let stdout = String::from_utf8_lossy(&outcome.stdout);
    let markers: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with(ASSERTION_MARKER))
        .collect();
    if markers.is_empty() {
        return RunOutcome::NoAssertionExecuted;
    }
    // Each marker line is `@@ASSERTSAME <n> <0|1>`, the `<0|1>` being what
    // the body's own `==` produced. A line that does not end ` 1` is a
    // failed assertion whether it ends ` 0` or anything else, so this does
    // not have to trust the comparison to render only those two.
    let failed = markers.iter().filter(|line| !line.ends_with(" 1")).count();
    if failed == 0 {
        // Distinct assertion indices, so a loop's repeats collapse to the
        // one assertion they re-run. `@@ASSERTSAME <n> <0|1>` -- take `<n>`.
        let verified: std::collections::BTreeSet<&str> = markers
            .iter()
            .filter_map(|line| line.split_whitespace().nth(1))
            .collect();
        RunOutcome::Pass {
            verified: verified.len(),
        }
    } else {
        RunOutcome::AssertionFailed {
            failed,
            total: markers.len(),
        }
    }
}

fn excerpt(bytes: &[u8]) -> String {
    const BOUND: usize = 200;
    let text = String::from_utf8_lossy(bytes);
    if text.chars().count() > BOUND {
        format!("{}...", text.chars().take(BOUND).collect::<String>())
    } else {
        text.into_owned()
    }
}

/// The committed exempt set, `GROUP::METHOD -> unblocked_by`.
fn committed_exempt() -> BTreeMap<String, String> {
    let path = exempt_path();
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, attribution) = line.split_once('\t').unwrap_or_else(|| {
            panic!(
                "{}: line is not `GROUP::METHOD<TAB>unblocked_by`: {line:?}",
                path.display()
            )
        });
        if let Some(previous) = out.insert(key.to_string(), attribution.to_string()) {
            panic!(
                "{}: {key} is listed twice ({previous:?} and {attribution:?})",
                path.display()
            );
        }
    }
    out
}

/// How many tests each of the two body passes is spread over: the unit
/// nextest runs in parallel is a test function. A body belongs to the shard
/// its index in the sorted file order, modulo this count, names.
const SHARDS: usize = 16;

fn shard_bodies(bodies: Vec<KeywordBody>, shard: usize) -> Vec<KeywordBody> {
    bodies
        .into_iter()
        .enumerate()
        .filter(|(index, _)| index % SHARDS == shard)
        .map(|(_, body)| body)
        .collect()
}

fn body_key(body: &KeywordBody) -> String {
    format!("{}::{}", body.group, body.method)
}

/// Every shard index below `SHARDS` has a test running it, for both passes.
#[test]
fn every_body_shard_has_a_test() {
    let source = include_str!("keyword_assertions.rs");
    for shard in 0..SHARDS {
        for call in ["exempt_set_shard", "differential_shard"] {
            let call = format!("\n    {call}({shard});\n");
            assert_eq!(source.matches(&call).count(), 1, "{call:?}");
        }
    }
}

/// The part of the exempt-set check no one shard can make: every committed
/// entry names a body the suite yields. (A shard checks the entries of its
/// own bodies, both ways; an entry naming no body belongs to no shard.)
#[test]
fn every_exempt_entry_names_a_body() {
    let keys: std::collections::BTreeSet<String> = collect_bodies().iter().map(body_key).collect();
    let orphans: Vec<String> = committed_exempt()
        .into_keys()
        .filter(|key| !keys.contains(key))
        .collect();
    assert!(
        orphans.is_empty(),
        "committed exempt entries naming no body of the suite (now gone -- remove them): \
         {orphans:?}"
    );
}

/// Polices the committed exempt set itself, in every mode, independent of
/// [`GATE_ENV`]: the current failure set of one shard's bodies must equal the
/// committed entries of those bodies exactly, attribution included.
fn exempt_set_shard(shard: usize) {
    let bodies = shard_bodies(collect_bodies(), shard);
    let mut measured = BTreeMap::new();
    for body in &bodies {
        if let Some(attribution) = evaluate(body).attribution() {
            measured.insert(body_key(body), attribution);
        }
    }
    let keys: Vec<String> = bodies.iter().map(body_key).collect();
    let committed: BTreeMap<String, String> = committed_exempt()
        .into_iter()
        .filter(|(key, _)| keys.contains(key))
        .collect();

    let mut problems = Vec::new();
    for (key, attribution) in &measured {
        match committed.get(key) {
            None => problems.push(format!(
                "{key} is failing ({attribution}) and is not on the committed exempt list"
            )),
            Some(listed) if listed != attribution => problems.push(format!(
                "{key} is listed as {listed:?} but now measures {attribution:?} -- its blocker \
                 moved"
            )),
            Some(_) => {}
        }
    }
    for key in committed.keys() {
        if !measured.contains_key(key) {
            problems.push(format!(
                "{key} now PASSES but is still on the committed exempt list -- remove it"
            ));
        }
    }

    assert!(
        problems.is_empty(),
        "the committed exempt set of shard {shard} ({}) no longer describes reality ({} failing). Measured at \
         ooTest {OOTEST_REVISION}; check `svn info ootest` first if the corpus may have moved.\n{}",
        committed.len(),
        measured.len(),
        problems.join("\n")
    );
}

/// The runner, for one shard of the bodies. REPORT by default, STRICT under
/// [`GATE_ENV`].
fn differential_shard(shard: usize) {
    let (bodies, dropped) = collect();
    let bodies = shard_bodies(bodies, shard);
    let committed = committed_exempt();

    let mut passing_bodies = 0usize;
    let mut passing_assertions = 0usize;
    let mut total_assertions = 0usize;
    let mut by_attribution: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_construct: BTreeMap<String, usize> = BTreeMap::new();
    let mut per_group: BTreeMap<String, (usize, usize, usize, usize)> = BTreeMap::new();
    let mut unaccounted = Vec::new();
    let mut divergences = Vec::new();
    let mut partial = Vec::new();

    for body in &bodies {
        total_assertions += body.assertions;
        let group = per_group.entry(body.group.clone()).or_insert((0, 0, 0, 0));
        group.0 += 1;
        group.1 += body.assertions;

        let outcome = evaluate(body);
        let key = format!("{}::{}", body.group, body.method);
        if let RunOutcome::Blocked { construct, .. } = &outcome {
            *by_construct.entry(construct.clone()).or_insert(0) += 1;
        }
        match &outcome {
            RunOutcome::AssertionFailed { failed, total } => {
                divergences.push(format!("  {key}: {failed} of {total} assertions failed"));
            }
            // Zero bodies reach this today, so the detail would be dead
            // weight if it were only stored. It is reported for the same
            // reason `corpus.rs` reports an UNCLASSIFIED divergence in full:
            // a condition escaping a body the ooTest suite asserts passes is
            // the one case a reader cannot diagnose from the summary alone.
            RunOutcome::Raised { detail } => divergences.push(format!("  {key}: raised {detail}")),
            _ => {}
        }
        match outcome.attribution() {
            None => {
                let verified = match outcome {
                    RunOutcome::Pass { verified } => verified,
                    _ => 0,
                };
                if verified != body.assertions {
                    partial.push(format!(
                        "  {key}: {verified} of {} assertions actually ran",
                        body.assertions
                    ));
                }
                passing_bodies += 1;
                passing_assertions += verified;
                group.2 += 1;
                group.3 += verified;
            }
            Some(attribution) => {
                *by_attribution.entry(attribution.clone()).or_insert(0) += 1;
                if committed.get(&key) != Some(&attribution) {
                    unaccounted.push(format!("  {key}: {attribution}"));
                }
            }
        }
    }

    let gate = gate_mode();
    emit_uncaptured(&build_report(
        bodies.len(),
        passing_bodies,
        total_assertions,
        passing_assertions,
        &dropped,
        &by_attribution,
        &by_construct,
        &per_group,
        &divergences,
        &partial,
        &unaccounted,
        gate,
        shard,
    ));

    assert!(
        !gate || unaccounted.is_empty(),
        "STRICT ({GATE_ENV}) mode: {} body/bodies of shard {shard} are failing with no matching entry in the \
         committed exempt list; see the report above.",
        unaccounted.len()
    );
}

#[test]
fn the_exempt_set_matches_the_current_failures_0() {
    exempt_set_shard(0);
}

#[test]
fn keyword_assertions_differential_0() {
    differential_shard(0);
}

#[test]
fn the_exempt_set_matches_the_current_failures_1() {
    exempt_set_shard(1);
}

#[test]
fn keyword_assertions_differential_1() {
    differential_shard(1);
}

#[test]
fn the_exempt_set_matches_the_current_failures_2() {
    exempt_set_shard(2);
}

#[test]
fn keyword_assertions_differential_2() {
    differential_shard(2);
}

#[test]
fn the_exempt_set_matches_the_current_failures_3() {
    exempt_set_shard(3);
}

#[test]
fn keyword_assertions_differential_3() {
    differential_shard(3);
}

#[test]
fn the_exempt_set_matches_the_current_failures_4() {
    exempt_set_shard(4);
}

#[test]
fn keyword_assertions_differential_4() {
    differential_shard(4);
}

#[test]
fn the_exempt_set_matches_the_current_failures_5() {
    exempt_set_shard(5);
}

#[test]
fn keyword_assertions_differential_5() {
    differential_shard(5);
}

#[test]
fn the_exempt_set_matches_the_current_failures_6() {
    exempt_set_shard(6);
}

#[test]
fn keyword_assertions_differential_6() {
    differential_shard(6);
}

#[test]
fn the_exempt_set_matches_the_current_failures_7() {
    exempt_set_shard(7);
}

#[test]
fn keyword_assertions_differential_7() {
    differential_shard(7);
}

#[test]
fn the_exempt_set_matches_the_current_failures_8() {
    exempt_set_shard(8);
}

#[test]
fn keyword_assertions_differential_8() {
    differential_shard(8);
}

#[test]
fn the_exempt_set_matches_the_current_failures_9() {
    exempt_set_shard(9);
}

#[test]
fn keyword_assertions_differential_9() {
    differential_shard(9);
}

#[test]
fn the_exempt_set_matches_the_current_failures_10() {
    exempt_set_shard(10);
}

#[test]
fn keyword_assertions_differential_10() {
    differential_shard(10);
}

#[test]
fn the_exempt_set_matches_the_current_failures_11() {
    exempt_set_shard(11);
}

#[test]
fn keyword_assertions_differential_11() {
    differential_shard(11);
}

#[test]
fn the_exempt_set_matches_the_current_failures_12() {
    exempt_set_shard(12);
}

#[test]
fn keyword_assertions_differential_12() {
    differential_shard(12);
}

#[test]
fn the_exempt_set_matches_the_current_failures_13() {
    exempt_set_shard(13);
}

#[test]
fn keyword_assertions_differential_13() {
    differential_shard(13);
}

#[test]
fn the_exempt_set_matches_the_current_failures_14() {
    exempt_set_shard(14);
}

#[test]
fn keyword_assertions_differential_14() {
    differential_shard(14);
}

#[test]
fn the_exempt_set_matches_the_current_failures_15() {
    exempt_set_shard(15);
}

#[test]
fn keyword_assertions_differential_15() {
    differential_shard(15);
}

#[expect(
    clippy::too_many_arguments,
    reason = "a report formatter with one parameter per measured column; bundling them into a \
              struct used once would move the same list three lines up"
)]
fn build_report(
    total_bodies: usize,
    passing_bodies: usize,
    total_assertions: usize,
    passing_assertions: usize,
    dropped: &BTreeMap<DropReason, (usize, usize)>,
    by_attribution: &BTreeMap<String, usize>,
    by_construct: &BTreeMap<String, usize>,
    per_group: &BTreeMap<String, (usize, usize, usize, usize)>,
    divergences: &[String],
    partial: &[String],
    unaccounted: &[String],
    gate: bool,
    shard: usize,
) -> String {
    let banner = "=".repeat(78);
    let mut report = String::new();
    let w = &mut report;
    writeln!(w, "{banner}").unwrap();
    writeln!(
        w,
        "interrexx keyword body report -- ootest/ooRexx/base/keyword @ {OOTEST_REVISION} -- \
         shard {shard} of {SHARDS}"
    )
    .unwrap();
    if gate {
        writeln!(w, "mode: STRICT (the gate) -- {GATE_ENV} is set").unwrap();
    } else {
        writeln!(
            w,
            "*** REPORT MODE -- NOT THE GATE. Set {GATE_ENV}=1 to run this as the gate. ***"
        )
        .unwrap();
    }
    let caveat = if gate {
        ""
    } else {
        " -- REPORT MODE, NOT THE GATE"
    };
    writeln!(
        w,
        "{passing_bodies} of {total_bodies} bodies passing, carrying {passing_assertions} of \
         {total_assertions} assertSame calls{caveat}"
    )
    .unwrap();

    writeln!(
        w,
        "per group (bodies passing/total, assertions passing/total):"
    )
    .unwrap();
    for (group, (bodies, assertions, ok_bodies, ok_assertions)) in per_group {
        writeln!(
            w,
            "  {group:<20} {ok_bodies:>4}/{bodies:<4}  {ok_assertions:>5}/{assertions}"
        )
        .unwrap();
    }

    writeln!(
        w,
        "outside the extracted population, by reason (methods, assertSame calls):"
    )
    .unwrap();
    for reason in DropReason::ALL {
        let (methods, calls) = dropped.get(reason).copied().unwrap_or((0, 0));
        writeln!(w, "  {:<40} {methods:>5} {calls:>7}", reason.label()).unwrap();
    }

    writeln!(w, "not passing, by what would unblock it:").unwrap();
    for (attribution, count) in by_attribution {
        writeln!(w, "  {attribution:<40} {count}").unwrap();
    }
    writeln!(w, "first construct hit, for a body that failed loudly:").unwrap();
    for (construct, count) in by_construct {
        writeln!(w, "  {construct:<40} {count}").unwrap();
    }

    if !divergences.is_empty() {
        writeln!(
            w,
            "assertion failures ({}) -- not gaps: the body ran and disagreed:",
            divergences.len()
        )
        .unwrap();
        for line in divergences {
            writeln!(w, "{line}").unwrap();
        }
    }
    // Zero entries today, and the line is printed only when there are any.
    // A passing body whose assertions did not all run is credited only what
    // ran, so this cannot inflate the headline -- it exists so the
    // difference is visible rather than merely handled.
    if !partial.is_empty() {
        writeln!(
            w,
            "passing bodies that did not run every assertion ({}) -- credited only what ran:",
            partial.len()
        )
        .unwrap();
        for line in partial {
            writeln!(w, "{line}").unwrap();
        }
    }
    if !unaccounted.is_empty() {
        writeln!(
            w,
            "NOT on the committed exempt list ({}) -- what STRICT would fail on:",
            unaccounted.len()
        )
        .unwrap();
        for line in unaccounted {
            writeln!(w, "{line}").unwrap();
        }
    }

    if !gate {
        writeln!(
            w,
            "*** REPORT MODE -- NOT THE GATE. {passing_bodies} of {total_bodies} means {} bodies \
             are not passing yet; it is a progress signal, not a claim that base/keyword is \
             covered. ***",
            total_bodies - passing_bodies
        )
        .unwrap();
    }
    writeln!(w, "{banner}").unwrap();
    report
}

/// Writes `text` to the real, process-level stderr. Identical mechanism to
/// `corpus.rs::emit_uncaptured` -- see that file's own doc for why
/// `println!` cannot do this from inside a `#[test]` and how it was
/// verified. Not shared, because both are integration tests in different
/// crates' `tests/` directories and cannot depend on each other.
fn emit_uncaptured(text: &str) {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg("cat >&2")
        .stdin(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawning `sh -c 'cat >&2'` to bypass libtest's output capture");
    child
        .stdin
        .take()
        .expect("stdin was requested as piped")
        .write_all(text.as_bytes())
        .expect("writing the report to the uncaptured-output child's stdin");
    let status = child
        .wait()
        .expect("waiting for the uncaptured-output child");
    assert!(
        status.success(),
        "the uncaptured-output child (`sh -c 'cat >&2'`) exited abnormally: {status}"
    );
}

/// The falsification proof: perturbing one passing body's assertion must
/// make exactly that body fail.
#[test]
fn the_falsification_proof() {
    let bodies = collect_bodies();
    let body = bodies
        .iter()
        .find(|b| matches!(evaluate(b), RunOutcome::Pass { .. }))
        .expect("at least one body passes; if none does, this harness is measuring nothing");

    let mut perturbed = body.clone();
    perturbed.program = body.program.replacen(
        &format!("'{ASSERTION_MARKER} 1' (("),
        &format!("'{ASSERTION_MARKER} 1' (('ZZZ-FALSIFICATION-MARKER' || "),
        1,
    );
    assert_ne!(
        perturbed.program, body.program,
        "the perturbation did not apply, so the assertion below would prove nothing"
    );
    assert!(
        matches!(
            evaluate(&perturbed),
            RunOutcome::AssertionFailed { failed: 1, .. }
        ),
        "perturbing an operand did not make the body fail -- the harness is not sensitive to \
         what the assertions compare, which is exactly the vacuous-table shape this exists to \
         avoid. Program:\n{}",
        perturbed.program
    );

    // The other direction: the unperturbed body still passes, so the failure
    // above is the perturbation and not something leaking between runs.
    assert!(matches!(evaluate(body), RunOutcome::Pass { .. }));
}

/// A body that emits no marker has verified nothing and must not pass.
#[test]
fn a_body_whose_assertions_never_run_is_not_a_pass() {
    let never = KeywordBody {
        group: "SYNTHETIC".to_string(),
        method: "never_runs".to_string(),
        program: format!("do i = 1 to 0\n  say '{ASSERTION_MARKER} 1' ((1) == (1))\nend\n"),
        assertions: 1,
    };
    assert!(
        matches!(evaluate(&never), RunOutcome::NoAssertionExecuted),
        "a body that ran to completion without executing its assertion was not distinguished \
         from one that ran it and passed"
    );

    // The adjacent success, so the rule above is pinned to "no assertion
    // ran" rather than to the loop: the same body with a bound that does
    // execute passes.
    let runs = KeywordBody {
        program: never.program.replace("to 0", "to 1"),
        ..never.clone()
    };
    assert!(matches!(evaluate(&runs), RunOutcome::Pass { .. }));
}

/// An assertion inside a loop is checked on **every** pass, not once.
#[test]
fn an_assertion_inside_a_loop_is_checked_on_every_pass() {
    let body = KeywordBody {
        group: "SYNTHETIC".to_string(),
        method: "loops".to_string(),
        program: format!("do i = 1 to 5\n  say '{ASSERTION_MARKER} 1' ((i) == (3))\nend\n"),
        assertions: 1,
    };
    assert!(
        matches!(
            evaluate(&body),
            RunOutcome::AssertionFailed {
                failed: 4,
                total: 5
            }
        ),
        "expected 4 of 5 executions to fail (i equals 3 on exactly one pass), got {:?}",
        evaluate(&body)
    );
}

/// The exempt file's `unblocked_by` column is an explicit `defect:` tag or one
/// of the two categories [`RunOutcome::attribution`] emits for a body that
/// neither passes nor names a construct. Nothing else,
/// so a typo cannot quietly become a new category that the set-equality test
/// then happily matches against itself.
#[test]
fn every_exempt_attribution_is_a_declared_outcome_or_defect() {
    const DERIVED: &[&str] = &["RAISED", "NO-ASSERTION-EXECUTED"];
    for (key, attribution) in committed_exempt() {
        assert!(
            DERIVED.contains(&attribution.as_str()) || attribution.starts_with("defect:"),
            "{key} is attributed to {attribution:?}, which is none of {DERIVED:?} nor a \
             `defect:` tag"
        );
    }
}

/// A body can pass having run only *some* of its assertions, and the credit
/// it gets is what ran -- not its static count.
#[test]
fn a_body_that_runs_only_some_of_its_assertions_is_credited_only_those() {
    let partial = KeywordBody {
        group: "SYNTHETIC".to_string(),
        method: "partial".to_string(),
        program: format!(
            "say '{ASSERTION_MARKER} 1' ((1) == (1))\n\
             if 0 then say '{ASSERTION_MARKER} 2' ((2) == (2))\n"
        ),
        assertions: 2,
    };
    assert!(
        matches!(evaluate(&partial), RunOutcome::Pass { verified: 1 }),
        "expected a pass credited 1 of its 2 assertions, got {:?}",
        evaluate(&partial)
    );

    // The adjacent success, so this is pinned to "only some ran" rather than
    // to the `IF`: with the branch taken, both are credited.
    let whole = KeywordBody {
        program: partial.program.replace("if 0 then ", "if 1 then "),
        ..partial.clone()
    };
    assert!(matches!(evaluate(&whole), RunOutcome::Pass { verified: 2 }));
}
