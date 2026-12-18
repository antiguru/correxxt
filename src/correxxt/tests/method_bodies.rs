//! The method-body table: whether each documented method **works**,
//! where gate table C only asks whether `hasMethod` answers for it.

#![expect(
    clippy::disallowed_methods,
    reason = "this harness times or bounds real runs"
)]

mod gate_tables;
mod support;
mod watchdog;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use correxxt::{Invocation, Outcome};
use gate_tables::{
    Descriptors, Report, Structural, assert_no_structural_failures, compare_raw, excerpt, is_loud,
    refused_construct, verdict,
};
use support::oracle::{CppOutcome, did_not_finish, wrapped_exit_code};

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// The committed table, beside `corpus/builtin-status.txt` rather than under
/// `corpus/docs/`: that directory is asserted to hold exactly what
/// `rexx-extract-docs` writes, and this table is derived by running both
/// interpreters, which is what `builtin-status.txt` is too.
const TABLE_FILE: &str = "method-bodies.txt";

/// The env var that rewrites [`TABLE_FILE`] from the run.
const REFRESH_ENV: &str = "REXX_METHOD_BODIES_REFRESH";

/// The field separator the committed table shares with every other row set
/// here.
const FIELDS: usize = 5;

/// The placeholder a row with no evidence to carry writes, spelled as
/// `corpus/docs/`'s own.
const NO_EVIDENCE: &str = "-";

/// Which side's own answer moved, for an [`Body::Unstable`] row's evidence.
const UNSTABLE_CRATE: &str = "this crate";
const UNSTABLE_ORACLE: &str = "the oracle";

/// Two zones twenty-six hours apart, so that no instant puts them on the same
/// calendar date.
const SHIFTED_ZONES: (&str, &str) = ("Etc/GMT+12", "Etc/GMT-14");

// ------------------------------------------------------------------ verdicts

/// What one row's zero-argument send did.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Body {
    /// This crate refused at `NOT_IMPLEMENTED_EXIT` with its own marker,
    /// rather than answering. The evidence column names the construct.
    Loud,
    /// The send reached a body and agreed with the oracle on all three
    /// descriptors. The evidence column is the status both sides gave.
    Answers,
    /// The send answered and disagreed with the oracle. The evidence column
    /// is which channels moved.
    Diverge,
    /// One side's own answer moved between two runs of it, so there is
    /// nothing reproducible to compare and neither `answers` nor `diverge`
    /// would be a claim the run made. The evidence column names the side.
    Unstable,
    /// **The send never reached the method, so the run learned nothing about
    /// it** -- the instance arm of a class with no committed construction
    /// expression, whose receiver is a bare `~new` that raises. The probe's
    /// one `say` line does not run, both sides agree on the constructor's
    /// raise, and [`Body::Answers`] would be a claim about a method nobody
    /// asked.
    Unanswered,
}

impl Body {
    fn label(self) -> &'static str {
        match self {
            Body::Loud => "loud",
            Body::Answers => "answers",
            Body::Diverge => "diverge",
            Body::Unstable => "unstable",
            Body::Unanswered => "unanswered",
        }
    }

    /// Every cell there is, for a caller that enumerates them without knowing
    /// how many there are.
    fn all() -> &'static [Body] {
        &[
            Body::Loud,
            Body::Answers,
            Body::Diverge,
            Body::Unstable,
            Body::Unanswered,
        ]
    }

    fn parse(text: &str) -> Option<Body> {
        Body::all()
            .iter()
            .copied()
            .find(|cell| cell.label() == text)
    }
}

/// Whether a row moving from `was` to `now` is the regression this table
/// gates.
fn regressed(was: Body, now: Body) -> bool {
    match (was, now) {
        (Body::Loud, Body::Loud) => false,
        (Body::Loud, Body::Answers) => false,
        (Body::Loud, Body::Diverge) => true,
        (Body::Loud, Body::Unstable) => false,
        (Body::Answers, Body::Loud) => true,
        (Body::Answers, Body::Answers) => false,
        (Body::Answers, Body::Diverge) => true,
        (Body::Answers, Body::Unstable) => true,
        (Body::Diverge, Body::Loud) => false,
        (Body::Diverge, Body::Answers) => false,
        (Body::Diverge, Body::Diverge) => false,
        (Body::Diverge, Body::Unstable) => false,
        (Body::Unstable, Body::Loud) => false,
        (Body::Unstable, Body::Answers) => false,
        (Body::Unstable, Body::Diverge) => true,
        (Body::Unstable, Body::Unstable) => false,
        // **A row losing its evidence is a regression when it had some.**
        // `Answers` -> `Unanswered` is a class that used to construct and
        // stopped, which is the case this arm exists to catch.
        (Body::Answers, Body::Unanswered) => true,
        (Body::Diverge, Body::Unanswered) => false,
        (Body::Loud, Body::Unanswered) => false,
        (Body::Unstable, Body::Unanswered) => false,
        // Out of `Unanswered` nothing is a regression: the row carried no
        // claim to lose. Reaching `Diverge` is the exception every other
        // verdict makes too.
        (Body::Unanswered, Body::Diverge) => true,
        (Body::Unanswered, Body::Loud) => false,
        (Body::Unanswered, Body::Answers) => false,
        (Body::Unanswered, Body::Unstable) => false,
        (Body::Unanswered, Body::Unanswered) => false,
    }
}

// ---------------------------------------------------------------- the row set

/// Reads one committed row file as tab-separated fields, dropping comments
/// and blank lines and panicking on a row of the wrong width.
fn read_table(path: &Path, fields: usize) -> Vec<Vec<String>> {
    let text =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut rows = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let row: Vec<String> = line.split('\t').map(str::to_string).collect();
        assert_eq!(
            row.len(),
            fields,
            "{}: row {line:?} has the wrong number of fields",
            path.display()
        );
        rows.push(row);
    }
    assert!(
        !rows.is_empty(),
        "{} named no rows -- that is a defect in the row file, not an empty pass",
        path.display()
    );
    rows
}

/// One documented class, from `class-set.txt`.
struct ClassRow {
    name: String,
    /// The committed construction expression, or `None` where the row set
    /// offers no route to an instance.
    construction: Option<String>,
    /// The directive the probe carries below the send, for an expression that
    /// reads one.
    directive: Option<String>,
}

fn read_classes(corpus: &Path) -> Vec<ClassRow> {
    read_table(&corpus.join("docs/class-set.txt"), 9)
        .into_iter()
        .map(|row| ClassRow {
            name: row[0].clone(),
            construction: (row[6] != NO_EVIDENCE).then(|| row[6].clone()),
            directive: (row[7] != NO_EVIDENCE).then(|| row[7].clone()),
        })
        .collect()
}

/// One documented (class, method, arm), from `class-methods.txt`.
#[derive(Clone)]
struct MethodRow {
    class: String,
    method: String,
    arm: String,
}

impl MethodRow {
    fn key(&self) -> (String, String, String) {
        (self.class.clone(), self.method.clone(), self.arm.clone())
    }
}

fn read_method_rows(corpus: &Path) -> Vec<MethodRow> {
    read_table(&corpus.join("docs/class-methods.txt"), 7)
        .into_iter()
        .map(|row| MethodRow {
            class: row[0].clone(),
            method: row[1].clone(),
            arm: row[2].clone(),
        })
        .collect()
}

/// One row of the committed table.
struct Committed {
    verdict: Body,
    evidence: String,
}

/// The committed table, or an empty baseline when it does not exist yet and
/// this run is the one creating it.
fn read_committed(
    corpus: &Path,
    refreshing: bool,
) -> BTreeMap<(String, String, String), Committed> {
    let path = corpus.join(TABLE_FILE);
    if !path.is_file() {
        assert!(
            refreshing,
            "{} does not exist, so this table has no baseline and no move of a verdict can be \
             a regression. Create it with `{REFRESH_ENV}=1 cargo test --release -p correxxt \
             --test method_bodies`",
            path.display()
        );
        return BTreeMap::new();
    }
    read_table(&path, FIELDS)
        .into_iter()
        .map(|row| {
            let verdict = Body::parse(&row[3]).unwrap_or_else(|| {
                panic!(
                    "{TABLE_FILE}: row {:?} {:?} {:?} carries the verdict {:?}, which is not one \
                     of {:?}",
                    row[0],
                    row[1],
                    row[2],
                    row[3],
                    Body::all().iter().map(|c| c.label()).collect::<Vec<_>>()
                )
            });
            (
                (row[0].clone(), row[1].clone(), row[2].clone()),
                Committed {
                    verdict,
                    evidence: row[4].clone(),
                },
            )
        })
        .collect()
}

// ----------------------------------------------------------------- the probes

/// The two method names with no printable spelling, written in the row set as
/// the placeholders the class tables use.
fn method_name_literal(name: &str) -> &str {
    match name {
        "(abuttal)" => "",
        "(blank)" => " ",
        other => other,
    }
}

/// Sends whose answer is a string's hash code, which this crate keys by the
/// hash seed drawn for each run (`r[class.string.hashcode]`), so that two
/// runs answer differently by specification. `DateTime`, `File` and
/// `TimeSpan` answer the hash code of a string of their own. Such a row is `unstable` in this
/// crate, and reaching that from `answers` is not the row stopping.
const SEEDED_SENDS: &[(&str, &str)] = &[
    ("String", "hashCode"),
    ("DateTime", "hashCode"),
    ("File", "hashCode"),
    ("TimeSpan", "hashCode"),
];

/// Rows whose answer is a path naming the interpreter that ran, so neither
/// side's rendering can match the other's: the probe prints the answer's
/// class and whether the file it names exists.
const PATH_VALUED: &[(&str, &str)] = &[("RexxInfo", "executable"), ("RexxInfo", "libraryPath")];

/// Rows whose answer carries the build date, which each side stamps itself: the probe prints the
/// answer with the date left out.
const BUILD_VALUED: &[(&str, &str, &str)] = &[
    ("RexxInfo", "date", "v~class v~words"),
    ("RexxInfo", "name", "v~word(1) v~word(2) v~words"),
];

/// A class whose `class-set.txt` construction expression cannot be this
/// table's receiver, with the expression that replaces it.
const RECEIVER_OVERRIDES: &[(&str, &str)] = &[
    (
        "DateTime",
        ".DateTime~fromIsoDate('2020-01-02T03:04:05.678901')",
    ),
    ("MutableBuffer", ".MutableBuffer~new('abc')"),
    // Collections: a zero-argument probe on an empty documented receiver
    // cannot discriminate, so each holds something.
    ("Array", ".Array~of('a','b','c')"),
    ("Queue", ".Queue~of('a','b','c')"),
    ("List", ".List~of('a','b','c')"),
    ("CircularQueue", ".CircularQueue~of('a','b','c')"),
    // The mapped classes: a zero-argument probe against an empty map cannot
    // tell a body that works from one that refuses.
    ("Table", ".Table~new~~put('v1','k1')~~put('v2','k2')"),
    (
        "IdentityTable",
        ".IdentityTable~new~~put('v1','k1')~~put('v2','k2')",
    ),
    ("Set", ".Set~of('a','b','c')"),
    ("Bag", ".Bag~of('a','a','b')"),
    // Two equal entries at one index: a Relation lists its entries in the
    // order they were put and the oracle does not (Deviation 33), so two
    // distinct items would diverge on every listing.
    ("Relation", ".Relation~new~~put('v','k')~~put('v','k')"),
    (
        "Directory",
        ".Directory~new~~put('v1','k1')~~put('v2','k2')",
    ),
    (
        "StringTable",
        ".StringTable~new~~put('v1','k1')~~put('v2','k2')",
    ),
    (
        "Properties",
        ".Properties~new~~put('v1','k1')~~put('v2','k2')",
    ),
    // One tail: a Stem lists its tails in assignment order, which the oracle
    // does not (Deviation 1), so two tails would diverge on every listing.
    ("Stem", ".Stem~new~~put('v1','k1')"),
    // A cancelled timer whose replied activity has ended, by a `SysSleep`
    // after the cancel: a second cancel before the alarm clears
    // `eventSemHandle` posts the oracle's freed semaphore (`oracle-crashes.txt`
    // 25), and a row re-running `Ticker~init` would race the ticker's loop.
    (
        "Alarm",
        ".Array~of(.Alarm~new(99999, .Message~new(.Object~new, 'STRING'))~~cancel, \
         SysSleep(0.2))[1]",
    ),
    (
        "Ticker",
        ".Array~of(.Ticker~new(99999, .Message~new(.Object~new, 'STRING'))~~cancel, \
         SysSleep(0.2))[1]",
    ),
    // `StackFrame` has no construction expression in
    // `corpus/docs/class-set.txt` -- the reference says the user cannot make
    // one -- so the fallback receiver is a bare `~new`, which the oracle and
    // this crate both refuse at `93.967`. That leaves all ten instance rows
    // `unanswered`: the method was never sent, on either side.
    ("StackFrame", ".context~stackFrames[1]"),
    // `class-set.txt` now commits `.File~new('/nonexistent-gate-table-c-file')`
    // for File, which cannot be this table's receiver: this sweep stages one
    // directory per row so that an oracle run's own working directory holds
    // exactly its program, so the two sides run from different directories and
    // every method deriving from `.` -- `absolutePath`, `parent`, `parentFile`,
    // `absoluteFile`, `makeString`, `hashCode`, `list`, `listFiles` -- answers
    // a different path on each. Measured: eleven rows diverge on stdout with
    // `.`, and none with an absolute receiver. Gate table C's own receiver
    // constructs without touching the filesystem because it only sends
    // `hasMethod`; this table sends the documented methods themselves, which
    // need a real path to answer from, so the two tables cannot share a
    // receiver and `check_receivers_match_table_c` skips both permanently.
    //
    // `/` rather than `/tmp`: both are stable across the two runs, and the
    // root also reaches the branches a busy directory does not -- `parent` and
    // `parentFile` answer `.nil`, `name` and `extension` answer empty -- while
    // its own contents do not move between the two runs the way a temporary
    // directory's can.
    ("File", ".File~new('/')"),
    // `class-set.txt` now commits `.Stream~new('/nonexistent-gate-table-c-stream')`
    // for Stream, for the same reason it cannot be this table's receiver as
    // File's above: this table's rows open, read and write the stream, which
    // a name nothing backs cannot do. `/dev/null` is absolute, so the two
    // sides answer the same qualified name from their own directories, and it
    // exists and does not move. It is writable, which the rows that write
    // need, and reading it is always at end of file.
    ("Stream", ".Stream~new('/dev/null')"),
    // **A persistent file, where `Stream`'s own receiver is `/dev/null`.**
    // Positioning a transient stream is 93.958, and `StreamSupplier~init`
    // reads line 1, so a supplier over `/dev/null` raises before it exists --
    // identically on both sides, which this table would have recorded as
    // `answers` while measuring nothing about any of the methods.
    // `/etc/hostname` is absolute, readable, unwritten by every row here, and
    // the same file for both sides. Gate table C's own committed receiver
    // reads a fixture this crate's corpus carries for exactly this purpose
    // (`corpus/gate-tables/fixtures/streamsupplier_seed.txt`), locating it
    // relative to the running probe's own path rather than an absolute one,
    // since a `RECEIVER_OVERRIDES` entry here would need the same portable
    // resolution for no benefit `/etc/hostname` does not already give this
    // table.
    ("StreamSupplier", ".Stream~new('/etc/hostname')~supplier"),
];

/// The expression a row's send is made to, or `None` for the class arm, which
/// sends to the class object itself.
fn instance_receiver(class: &ClassRow) -> String {
    if let Some((_, expression)) = RECEIVER_OVERRIDES
        .iter()
        .find(|(name, _)| *name == class.name)
    {
        return (*expression).to_string();
    }
    match &class.construction {
        Some(program) => program.clone(),
        None => format!(".{}~new", class.name),
    }
}

/// Whether this class's instance receiver is an expression this table
/// **committed**, rather than the bare `~new` fallback -- which is the whole
/// of what "the method was really sent" turns on below.
fn receiver_is_committed(class: &ClassRow) -> bool {
    class.construction.is_some()
        || RECEIVER_OVERRIDES
            .iter()
            .any(|(name, _)| *name == class.name)
}

/// The text of one row's probe program.
fn probe_text(class: &ClassRow, row: &MethodRow) -> String {
    let receiver = match row.arm.as_str() {
        "class" => format!(".{}", class.name),
        _ => instance_receiver(class),
    };
    probe_text_to(class, row, &receiver)
}

/// The text of one row's probe program, sending to `receiver`.
fn probe_text_to(class: &ClassRow, row: &MethodRow, receiver: &str) -> String {
    let mut text = format!(
        "/* Method-body row: {} {} ({} arm). The documented name is sent with no\n\
         \x20  arguments to `{receiver}`. Derived by\n\
         \x20  src/correxxt/tests/method_bodies.rs on every run. */\n",
        class.name, row.method, row.arm
    );
    text.push_str(&format!("o = {receiver}\n"));
    let send = format!("o~'{}'()", method_name_literal(&row.method));
    if PATH_VALUED.contains(&(class.name.as_str(), row.method.as_str())) {
        text.push_str(&format!("v = {send}\nsay v~class v~exists\n"));
    } else if let Some((_, _, shown)) = BUILD_VALUED
        .iter()
        .find(|(c, m, _)| (*c, *m) == (class.name.as_str(), row.method.as_str()))
    {
        text.push_str(&format!("v = {send}\nsay {shown}\n"));
    } else {
        text.push_str(&format!("say {send}\n"));
    }
    if row.arm != "class"
        && let Some(directive) = &class.directive
    {
        text.push_str(&format!("{directive}\n"));
    }
    text
}

// -------------------------------------------------------------- the two sides

/// What this crate did with one probe, and whether its own answer was
/// reproducible.
struct CrateSide {
    outcome: Outcome,
    stable: bool,
}

/// Runs one probe twice, bounded, and reports whether the two runs agreed.
///
/// **The two compared runs are subprocesses with `TZ` set to
/// [`support::PINNED_ZONE`]**, the zone the oracle is run in, because a
/// `.File` timestamp is read in the zone of the process rather than the one in
/// the program's environment, so an in-process run would answer in the
/// developer's zone whatever the invocation says. A third, in-process and
/// bounded, run goes first: it is what notices a body the compiler refused,
/// and it bounds a probe that never ends before a subprocess is left to. A
/// run it stopped comes back as it ended, for the caller to fail as a
/// structural failure: it is no verdict of the row's.
fn run_probe_twice(abs: &Path, text: &[u8]) -> CrateSide {
    let path = abs
        .to_str()
        .unwrap_or_else(|| panic!("probe path {} is not valid UTF-8", abs.display()));
    let bounded = watchdog::run_bounded(
        path,
        text.to_vec(),
        Invocation::none().with_environment(unseeded_environment()),
    );
    assert!(
        bounded.chunks_refused == 0,
        "a body of {path} was refused by the compiler, so this row did not measure what it \
         reports",
    );
    if watchdog::did_not_finish(&bounded) {
        return CrateSide {
            outcome: bounded,
            stable: true,
        };
    }
    let first = run_crate_in_zone(abs, support::PINNED_ZONE);
    let second = run_crate_in_zone(abs, support::PINNED_ZONE);
    let stable = same_outcome(&first, &second);
    CrateSide {
        outcome: first,
        stable,
    }
}

/// Whether two crate runs agree on all three descriptors.
fn same_outcome(left: &Outcome, right: &Outcome) -> bool {
    wrapped_exit_code(left.exit_code) == wrapped_exit_code(right.exit_code)
        && left.stdout == right.stdout
        && left.stderr == right.stderr
}

/// [`support::zone_pinned_environment`] without [`correxxt::HASH_SEED_ENV`]:
/// each run of this crate draws its own hash seed, as a [`SEEDED_SENDS`] row
/// needs to come out `unstable` rather than `diverge`, whatever the
/// developer's environment fixes.
fn unseeded_environment() -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut environment = support::zone_pinned_environment(&[]);
    environment.retain(|(name, _)| name != correxxt::HASH_SEED_ENV.as_bytes());
    environment
}

/// This crate's answer to `abs` with `TZ` set, as a subprocess, under a hash
/// seed of its own ([`unseeded_environment`]). The run is bounded as the
/// in-process run is, and one stopped at the bound fails the test, with what
/// it printed: a probe that ends in-process but hangs as a subprocess would
/// otherwise hold the shard.
fn run_crate_in_zone(abs: &Path, zone: &str) -> Outcome {
    run_crate_in_zone_within(abs, zone, watchdog::ROW_ABANDON)
}

/// [`run_crate_in_zone`] under `bound`.
fn run_crate_in_zone_within(abs: &Path, zone: &str, bound: std::time::Duration) -> Outcome {
    let out = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5"])
        .arg(format!("{}", bound.as_secs_f64()))
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(abs)
        .env("TZ", zone)
        .env_remove(correxxt::HASH_SEED_ENV)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "failed to run this crate on {} under TZ={zone}: {e}",
                abs.display()
            )
        });
    let out = support::bounded::ended_on_its_own(
        out,
        &format!("this crate's run of {} under TZ={zone}", abs.display()),
    );
    Outcome::new(out.status.code().unwrap_or(-1), out.stdout, out.stderr)
}

/// A subprocess run of a probe that does not end within its bound fails, with
/// what it printed.
#[test]
fn a_subprocess_run_past_its_bound_fails_with_what_it_printed() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("method-bodies-bound-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("the probe directory");
    let probe = dir.join("probe.rex");
    fs::write(&probe, "say 'begun'\ncall SysSleep 30\n").expect("the probe");
    let failed = std::panic::catch_unwind(|| {
        run_crate_in_zone_within(
            &probe,
            support::PINNED_ZONE,
            std::time::Duration::from_secs(1),
        )
    });
    let _ = fs::remove_dir_all(&dir);
    let message = failed
        .expect_err("a run past its bound passed")
        .downcast_ref::<String>()
        .cloned()
        .expect("a formatted message");
    assert!(
        message.contains("did not end on its own") && message.contains("begun"),
        "{message}"
    );
}

/// A row this crate answered, held between the oracle's first run and the
/// second pass that decides what its verdict is allowed to be.
struct Pending {
    key: (String, String, String),
    subject: String,
    abs: PathBuf,
    /// Whether this row's receiver actually builds something. False for the
    /// instance arm of a class `class-set.txt` gives no construction
    /// expression, whose bare `~new` raises -- see the `Unanswered` arm of
    /// the second pass.
    constructs: bool,
    arm: String,
    crate_side: Outcome,
    oracle: CppOutcome,
}

/// The channels a `diverge` row moved on **in any of the three
/// environments**, which is the comparison its verdict rests on.
fn channels_that_moved_anywhere(row: &Pending, shifted: &[(&str, CppOutcome)]) -> Descriptors {
    let mut moved = compare_raw(&row.crate_side, &row.oracle);
    for (_, out) in shifted {
        let also = compare_raw(&row.crate_side, out);
        moved.status |= also.status;
        moved.stdout |= also.stdout;
        moved.stderr |= also.stderr;
    }
    moved
}

/// Whether two oracle runs of one probe produced the same three descriptors.
fn same_oracle(left: &CppOutcome, right: &CppOutcome) -> bool {
    left.termination == right.termination
        && left.stdout == right.stdout
        && left.stderr == right.stderr
}

/// One finished row.
struct Measured {
    verdict: Body,
    evidence: String,
    /// Both sides rendered, for the rows the report prints in full: a
    /// divergence, and a row whose own answer moved.
    detail: Option<String>,
}

// ------------------------------------------------------------------- the sweep

/// Where the derived probes are written, one directory per row so that an
/// oracle run's own working directory holds exactly the program it runs.
fn staging_root(shard: Option<usize>) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "method-bodies-{}-{shard:?}-{nanos}",
        std::process::id()
    ))
}

/// Every `class-set.txt` name a [`RECEIVER_OVERRIDES`] entry claims exists.
fn check_overrides(classes: &[ClassRow], structural: &mut Vec<Structural>) {
    let names: BTreeSet<&str> = classes.iter().map(|row| row.name.as_str()).collect();
    for (name, _) in RECEIVER_OVERRIDES {
        if !names.contains(name) {
            structural.push(Structural {
                subject: format!("RECEIVER_OVERRIDES entry {name}"),
                detail: "names a class class-set.txt does not carry, so the override applies to \
                         no row and the class it was written for is being sent the documented \
                         expression after all"
                    .to_string(),
            });
        }
    }
}

/// Every instance receiver this table sends to is the one gate table C's
/// committed probe constructs, or an override. A class in
/// [`RECEIVER_OVERRIDES`] is skipped rather than reconciled: this table sends
/// the documented methods and needs a receiver they can act on, where gate
/// table C only sends `hasMethod` and needs one that merely constructs, so
/// File, Stream and StreamSupplier are permanently exempt rather than pending
/// a fix.
fn check_receivers_match_table_c(
    corpus: &Path,
    classes: &[ClassRow],
    arms: &BTreeSet<(String, String)>,
    structural: &mut Vec<Structural>,
) {
    let overridden: BTreeSet<&str> = RECEIVER_OVERRIDES.iter().map(|(name, _)| *name).collect();
    for class in classes {
        if overridden.contains(class.name.as_str())
            || !arms.contains(&(class.name.clone(), "instance".to_string()))
        {
            continue;
        }
        let probe = corpus.join(format!(
            "gate-tables/methods/{}__instance.rex",
            class.name.to_ascii_lowercase()
        ));
        let Ok(committed) = fs::read_to_string(&probe) else {
            structural.push(Structural {
                subject: format!("class-set.txt row {}", class.name),
                detail: format!(
                    "gate table C has instance-arm rows for it but {} cannot be read, so this \
                     table's receiver cannot be held against the one table C constructs",
                    probe.display()
                ),
            });
            continue;
        };
        let theirs = committed
            .lines()
            .find_map(|line| line.strip_prefix("o = "))
            .unwrap_or("<no `o = ` line>");
        let ours = instance_receiver(class);
        if theirs != ours {
            structural.push(Structural {
                subject: format!("class-set.txt row {}", class.name),
                detail: format!(
                    "this table sends to `{ours}` and gate table C's committed probe constructs \
                     `{theirs}`. The two derive the receiver from the same column, so a \
                     difference means one of them is asking about an object the other never \
                     sees"
                ),
            });
        }
    }
}

/// The committed table's row set is the documented row set, both directions.
fn check_row_set(
    rows: &[MethodRow],
    committed: &BTreeMap<(String, String, String), Committed>,
    structural: &mut Vec<Structural>,
) {
    let derived: BTreeSet<(String, String, String)> = rows.iter().map(MethodRow::key).collect();
    let held: BTreeSet<(String, String, String)> = committed.keys().cloned().collect();
    for missing in derived.difference(&held) {
        structural.push(Structural {
            subject: format!("{} {} ({})", missing.0, missing.1, missing.2),
            detail: format!(
                "class-methods.txt documents this row and {TABLE_FILE} does not carry it, so \
                 nothing holds a baseline for it and no move of its verdict can be a regression"
            ),
        });
    }
    for extra in held.difference(&derived) {
        structural.push(Structural {
            subject: format!("{} {} ({})", extra.0, extra.1, extra.2),
            detail: format!(
                "{TABLE_FILE} carries a row class-methods.txt does not document, so nothing \
                 runs it and its verdict is about nothing"
            ),
        });
    }
}

/// The committed table's text, header included.
fn render(rows: &[MethodRow], measured: &BTreeMap<(String, String, String), Measured>) -> String {
    let mut text = String::from(TABLE_HEADER);
    for row in rows {
        let Some(cell) = measured.get(&row.key()) else {
            continue;
        };
        writeln!(
            &mut text,
            "{}\t{}\t{}\t{}\t{}",
            row.class,
            row.method,
            row.arm,
            cell.verdict.label(),
            cell.evidence
        )
        .unwrap();
    }
    text
}

/// The committed table's header, which is where a reader of the data meets
/// the four verdicts and the rule they are gated by.
const TABLE_HEADER: &str = "\
# The method-body table: one row per (class, method, arm) of
# corpus/docs/class-methods.txt, classified by sending the documented name
# with NO ARGUMENTS to a real receiver -- the class object for the class arm,
# and class-set.txt's construction expression for the instance arm.
#
# One `class<TAB>method<TAB>arm<TAB>verdict<TAB>evidence` per line, in
# class-methods.txt's own order.
#
# `loud`     this crate refused rather than answering, and `evidence` is the
#            construct its message named. This is the safety property the
#            gate protects: an unimplemented method is loud, never wrong.
# `answers`  the send reached a body and agreed with the oracle on all three
#            descriptors, and `evidence` is the status both sides gave. A
#            method needing arguments is sent none, so for such a row this is
#            agreement about an arity error rather than about a result.
# `diverge`  the send answered and disagreed, and `evidence` names the
#            channels that moved in ANY of the three environments below --
#            a union, because a row that agrees in this machine's zone and
#            disagrees in another would otherwise carry an evidence value
#            that changes with the hour.
# `unstable` the answer a verdict would have rested on is not reproducible,
#            so neither `answers` nor `diverge` would be a claim the run
#            made. `evidence` names what moved: `this crate` (its two engine
#            runs differ) or `the oracle` (its own two runs differ).
# `unanswered` the send never reached the method, so the run learned nothing
#            about it. The instance arm of a class class-set.txt gives no
#            construction expression takes a bare `~new` as its receiver;
#            that raises, the probe's one `say` line never runs, and both
#            sides agree on the CONSTRUCTOR. `answers` there would be a claim
#            about a method nobody asked -- which is what let File's rows read
#            as fifty working methods while .File~new('/tmp') could not
#            construct at all. The class arm is unaffected: its receiver is
#            `.Name` and constructs nothing.
#
# `answers` is agreement under THREE environments -- this machine's zone and
# two more twenty-six hours apart, so that no instant puts them on one
# calendar date. Anything less is `diverge`: the crate answers one string, so
# a zone it fails to match is a zone it is wrong under, and a row that read
# the wall clock would otherwise agree for twenty-two hours a day and diverge
# for two.
#
# THE GATE IS ONE RULE, and it is red in every mode: a row that was not
# diverging may not start, and a row that was answering may not stop. A count
# of implemented bodies is not a criterion.
# src/correxxt/tests/method_bodies.rs is the derivation; refresh with
#   REXX_METHOD_BODIES_REFRESH=1 cargo test --release -p correxxt \\
#       --test method_bodies
# which refuses to write a regression rather than laundering one.
#
# The classification is of the zero-argument send alone. A `loud` row may
# answer at another arity, and an `answers` row may refuse at one.
#
# It is also a measurement on this machine. Some `DateTime` rows turn on the
# local timezone: measured, `utcIsoDate` reads `answers` under TZ=UTC and
# `diverge` under CEST+0200, because the oracle applies the offset and this
# crate does not.
";

/// How many tests the rows are spread over: the unit nextest runs in parallel
/// is a test function.
const SHARDS: usize = 16;

fn refresh_requested() -> bool {
    matches!(std::env::var(REFRESH_ENV), Ok(value) if !value.is_empty() && value != "0")
}

/// The shard each class's rows belong to. The rows of a class stay together, in their own
/// order, because they share what their receivers touch: the `File` rows make, delete and ask
/// about one path, so a `canWrite` row decides differently before and after the `makeDir` row,
/// and the `RexxQueue` rows count the queues the service has made. Classes go, the largest
/// first and ties by name, to the shard with the fewest rows so far, lowest index first.
fn shard_of_classes(rows: &[MethodRow]) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(row.class.as_str()).or_insert(0) += 1;
    }
    let mut classes: Vec<(&str, usize)> = counts.into_iter().collect();
    classes.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(right.0)));
    let mut load = [0usize; SHARDS];
    let mut assignment = BTreeMap::new();
    for (class, count) in classes {
        let shard = (0..SHARDS)
            .min_by_key(|shard| (load[*shard], *shard))
            .expect("there is at least one shard");
        load[shard] += count;
        assignment.insert(class.to_string(), shard);
    }
    assignment
}

/// Every shard index below `SHARDS` has a test running it.
#[test]
fn every_row_shard_has_a_test() {
    let source = include_str!("method_bodies.rs");
    for shard in 0..SHARDS {
        let call = format!("\n    run_table(Some({shard}));\n");
        assert_eq!(source.matches(&call).count(), 1, "shard {shard}");
    }
}

/// What no one shard can check: the table's structure, over the whole row set.
/// The overrides and the receivers are sound, and the
/// committed file is its header and one line per documented row, in the
/// documented order, so a shard that finds each of its own rows as committed
/// has found the whole table.
#[test]
fn the_committed_table_describes_the_whole_row_set() {
    if refresh_requested() {
        return;
    }
    let corpus = corpus_dir();
    let mut structural = Vec::new();
    let classes = read_classes(&corpus);
    let rows = read_method_rows(&corpus);
    let committed = read_committed(&corpus, false);
    let committed_text = fs::read_to_string(corpus.join(TABLE_FILE)).unwrap_or_default();
    let arms: BTreeSet<(String, String)> = rows
        .iter()
        .map(|row| (row.class.clone(), row.arm.clone()))
        .collect();
    check_overrides(&classes, &mut structural);
    check_receivers_match_table_c(&corpus, &classes, &arms, &mut structural);
    check_row_set(&rows, &committed, &mut structural);
    assert_no_structural_failures(&structural);

    let as_committed: BTreeMap<(String, String, String), Measured> = committed
        .iter()
        .map(|(key, cell)| {
            (
                key.clone(),
                Measured {
                    verdict: cell.verdict,
                    evidence: cell.evidence.clone(),
                    detail: None,
                },
            )
        })
        .collect();
    assert!(
        committed_text == render(&rows, &as_committed),
        "{TABLE_FILE} is not its header and one line per row of class-methods.txt, in that \
         order, so its text no longer describes the tree. Refresh it with `{REFRESH_ENV}=1 \
         cargo test --release -p correxxt --test method_bodies` and read the diff"
    );
}

/// Under [`REFRESH_ENV`], the whole table measured in one run and written;
/// otherwise nothing. The shards stand aside while it is set.
#[test]
fn refresh_the_method_body_table_when_asked() {
    run_table(None);
}

#[test]
fn no_row_started_diverging_or_stopped_answering_00() {
    run_table(Some(0));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_01() {
    run_table(Some(1));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_02() {
    run_table(Some(2));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_03() {
    run_table(Some(3));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_04() {
    run_table(Some(4));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_05() {
    run_table(Some(5));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_06() {
    run_table(Some(6));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_07() {
    run_table(Some(7));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_08() {
    run_table(Some(8));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_09() {
    run_table(Some(9));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_10() {
    run_table(Some(10));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_11() {
    run_table(Some(11));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_12() {
    run_table(Some(12));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_13() {
    run_table(Some(13));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_14() {
    run_table(Some(14));
}

#[test]
fn no_row_started_diverging_or_stopped_answering_15() {
    run_table(Some(15));
}

/// One run over the rows of one shard, or, with `None`, over all of them to
/// refresh the table.
fn run_table(shard: Option<usize>) {
    let refreshing = refresh_requested();
    if refreshing != shard.is_none() {
        return;
    }
    let oracle = support::oracle::locate();
    let corpus = corpus_dir();
    let mut structural = Vec::new();

    let classes = read_classes(&corpus);
    let rows = read_method_rows(&corpus);
    let committed = read_committed(&corpus, refreshing);

    let by_name: BTreeMap<&str, &ClassRow> =
        classes.iter().map(|row| (row.name.as_str(), row)).collect();
    let arms: BTreeSet<(String, String)> = rows
        .iter()
        .map(|row| (row.class.clone(), row.arm.clone()))
        .collect();
    if refreshing {
        check_overrides(&classes, &mut structural);
        check_receivers_match_table_c(&corpus, &classes, &arms, &mut structural);
    }

    let staging = staging_root(shard);
    let mut measured: BTreeMap<(String, String, String), Measured> = BTreeMap::new();
    let mut pending: Vec<Pending> = Vec::new();
    let shard_of = shard_of_classes(&rows);
    for (index, row) in rows.iter().enumerate() {
        if shard.is_some_and(|shard| shard_of[&row.class] != shard) {
            continue;
        }
        let Some(class) = by_name.get(row.class.as_str()) else {
            structural.push(Structural {
                subject: format!("{} {} ({})", row.class, row.method, row.arm),
                detail: "class-methods.txt names a class class-set.txt does not carry, so no \
                         receiver can be derived for it"
                    .to_string(),
            });
            continue;
        };
        let text = probe_text(class, row);
        let dir = staging.join(format!("{index:04}"));
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
        let file = dir.join("probe.rex");
        fs::write(&file, &text).unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
        let abs = fs::canonicalize(&file)
            .unwrap_or_else(|e| panic!("cannot canonicalize {}: {e}", file.display()));

        let subject = format!("{} {} ({})", row.class, row.method, row.arm);
        let crate_side = run_probe_twice(&abs, text.as_bytes());
        if let Some(failure) = gate_tables::unfinished_probe(&crate_side.outcome, &subject) {
            structural.push(failure);
            continue;
        }
        if !crate_side.stable {
            measured.insert(
                row.key(),
                Measured {
                    verdict: Body::Unstable,
                    evidence: UNSTABLE_CRATE.to_string(),
                    detail: Some(format!(
                        "two runs of one engine differ; the last was rc={} out={} err={}",
                        wrapped_exit_code(crate_side.outcome.exit_code),
                        excerpt(&crate_side.outcome.stdout),
                        excerpt(&crate_side.outcome.stderr),
                    )),
                },
            );
            continue;
        }
        if is_loud(&crate_side.outcome) {
            measured.insert(
                row.key(),
                Measured {
                    verdict: Body::Loud,
                    evidence: refused_construct(&crate_side.outcome.stderr)
                        .unwrap_or_else(|| NO_EVIDENCE.to_string()),
                    detail: None,
                },
            );
            continue;
        }
        let cpp: CppOutcome = oracle.run(&abs);
        if did_not_finish(&cpp) {
            structural.push(Structural {
                subject: subject.clone(),
                detail: format!(
                    "the oracle did not finish: {:?}. Whatever it left on its descriptors is \
                     where it was interrupted, not an answer to compare",
                    cpp.termination
                ),
            });
            continue;
        }
        pending.push(Pending {
            key: row.key(),
            subject,
            abs,
            constructs: receiver_is_committed(class),
            arm: row.arm.clone(),
            crate_side: crate_side.outcome,
            oracle: cpp,
        });
    }

    // **A second pass, which asks whether each row's verdict turns on
    // anything but the two interpreters.**
    for row in &pending {
        let shifted = [
            (
                SHIFTED_ZONES.0,
                oracle.run_in_zone(&row.abs, SHIFTED_ZONES.0),
            ),
            (
                SHIFTED_ZONES.1,
                oracle.run_in_zone(&row.abs, SHIFTED_ZONES.1),
            ),
        ];
        if let Some((zone, unfinished)) = shifted.iter().find(|(_, out)| did_not_finish(out)) {
            structural.push(Structural {
                subject: row.subject.clone(),
                detail: format!(
                    "the oracle did not finish under TZ={zone}: {:?}, so whether this row's \
                     verdict turns on the environment has no answer",
                    unfinished.termination
                ),
            });
            continue;
        }
        let agrees_in_process = |cpp: &CppOutcome| {
            verdict(compare_raw(&row.crate_side, cpp)) == gate_tables::Verdict::Agree
        };
        let oracle_is_zone_invariant = shifted.iter().all(|(_, out)| {
            out.stdout == row.oracle.stdout
                && out.stderr == row.oracle.stderr
                && out.termination == row.oracle.termination
        });
        let agrees_everywhere = if oracle_is_zone_invariant {
            agrees_in_process(&row.oracle) && shifted.iter().all(|(_, out)| agrees_in_process(out))
        } else {
            agrees_in_process(&row.oracle)
                && shifted.iter().all(|(zone, out)| {
                    let here = run_crate_in_zone(&row.abs, zone);
                    verdict(compare_raw(&here, out)) == gate_tables::Verdict::Agree
                })
        };
        if agrees_everywhere {
            // **Agreeing is not the same as having been asked.** A class with
            // no committed construction expression takes a bare `~new` as its
            // instance receiver, and for these classes that raises -- so the
            // probe's one `say` line never runs, both sides agree on the
            // constructor, and the method itself was never sent. Recording
            // that as `answers` is what let `File`'s rows read as fifty
            // working methods while `.File~new('/tmp')` could not construct at
            // all, and a phase was scoped on them.
            let asked = row.arm == "class" || row.constructs;
            measured.insert(
                row.key.clone(),
                if asked {
                    Measured {
                        verdict: Body::Answers,
                        evidence: format!("rc {}", wrapped_exit_code(row.crate_side.exit_code)),
                        detail: None,
                    }
                } else {
                    Measured {
                        verdict: Body::Unanswered,
                        evidence: "a bare `~new` raises; the method was never sent".to_string(),
                        detail: None,
                    }
                },
            );
            continue;
        }
        // The oracle is asked to repeat itself before this run is allowed to
        // call a divergence, and only here, where a divergence is what it
        // would otherwise call.
        let again: CppOutcome = oracle.run(&row.abs);
        if did_not_finish(&again) {
            structural.push(Structural {
                subject: row.subject.clone(),
                detail: format!(
                    "the oracle did not finish its repeat run: {:?}, so whether it reproduces \
                     this row is unknown and no divergence can rest on it",
                    again.termination
                ),
            });
            continue;
        }
        measured.insert(
            row.key.clone(),
            if same_oracle(&row.oracle, &again) {
                Measured {
                    verdict: Body::Diverge,
                    evidence: verdict(channels_that_moved_anywhere(row, &shifted))
                        .label()
                        .to_string(),
                    detail: Some(format!(
                        "oracle rc={} out={} err={}\n            crate  rc={} out={} err={}\n\
                         \x20           under TZ={} the oracle answers {} and under TZ={} {}",
                        row.oracle.expect_exit_code(),
                        excerpt(&row.oracle.stdout),
                        excerpt(&row.oracle.stderr),
                        wrapped_exit_code(row.crate_side.exit_code),
                        excerpt(&row.crate_side.stdout),
                        excerpt(&row.crate_side.stderr),
                        shifted[0].0,
                        excerpt(&shifted[0].1.stdout),
                        shifted[1].0,
                        excerpt(&shifted[1].1.stdout),
                    )),
                }
            } else {
                Measured {
                    verdict: Body::Unstable,
                    evidence: UNSTABLE_ORACLE.to_string(),
                    detail: Some(format!(
                        "the oracle answered {} and then {}",
                        excerpt(&row.oracle.stdout),
                        excerpt(&again.stdout),
                    )),
                }
            },
        );
    }

    // ---------------------------------------------------------------- report

    let scope = match shard {
        Some(shard) => format!("shard {shard} of {SHARDS}"),
        None => "every row".to_string(),
    };
    let mut report = Report::new(&format!(
        "correxxt method-body table -- whether each documented method works \
         (corpus/method-bodies.txt) -- {scope}",
    ));
    report.line(&format!(
        "{} row(s) over corpus/docs/class-methods.txt, one zero-argument send each. \
         The oracle ran {} time(s): the rows pass one did not classify.",
        rows.len(),
        oracle.invocations(),
    ));

    let mut by_verdict: BTreeMap<&str, usize> = BTreeMap::new();
    for cell in measured.values() {
        *by_verdict.entry(cell.verdict.label()).or_insert(0) += 1;
    }
    report.line("");
    report.line(&format!("verdicts, over the rows of {scope}:"));
    for (label, count) in &by_verdict {
        report.line(&format!("  {label}: {count}"));
    }

    report.line("");
    report.line("by (class, arm) -- rows, and what they did:");
    let mut groups: BTreeMap<(String, String), BTreeMap<&str, usize>> = BTreeMap::new();
    for row in &rows {
        if let Some(cell) = measured.get(&row.key()) {
            *groups
                .entry((row.class.clone(), row.arm.clone()))
                .or_default()
                .entry(cell.verdict.label())
                .or_insert(0) += 1;
        }
    }
    for ((class, arm), counts) in &groups {
        let total: usize = counts.values().sum();
        let summary: Vec<String> = counts
            .iter()
            .map(|(label, count)| format!("{label}={count}"))
            .collect();
        report.line(&format!(
            "  {class:<28} {arm:<9} {total:<4} row(s): {}",
            summary.join(" ")
        ));
    }

    report.line("");
    report.line("every row this crate answered without agreeing, and every unstable row:");
    for row in &rows {
        let Some(cell) = measured.get(&row.key()) else {
            continue;
        };
        let Some(detail) = &cell.detail else { continue };
        report.line(&format!(
            "  {:<9} {} {} ({} arm) [{}]",
            cell.verdict.label(),
            row.class,
            row.method,
            row.arm,
            cell.evidence
        ));
        report.line(&format!("            {detail}"));
    }

    // Every difference between the committed table and this run, whether or
    // not it is a regression: a baseline that no longer describes the tree
    // asserts `loud` over rows nobody has looked at since.
    let mut drifted: Vec<String> = Vec::new();
    let mut regressions: Vec<String> = Vec::new();
    for row in &rows {
        let (Some(cell), Some(was)) = (measured.get(&row.key()), committed.get(&row.key())) else {
            continue;
        };
        let seeded = SEEDED_SENDS
            .iter()
            .any(|(class, method)| *class == row.class && *method == row.method);
        if !(seeded && cell.verdict == Body::Unstable) && regressed(was.verdict, cell.verdict) {
            regressions.push(format!(
                "{} {} ({} arm): {} -> {} [{}]",
                row.class,
                row.method,
                row.arm,
                was.verdict.label(),
                cell.verdict.label(),
                cell.evidence
            ));
        } else if was.verdict != cell.verdict
            // **An unstable row's evidence is not compared.** It names the
            // side whose pair of runs was seen to differ first, and when both
            // sides move (`RexxQueue create` makes a fresh queue name in
            // each engine) which one that is changes from run to run.
            || (cell.verdict != Body::Unstable && was.evidence != cell.evidence)
        {
            drifted.push(format!(
                "{} {} ({} arm): {} [{}] -> {} [{}]",
                row.class,
                row.method,
                row.arm,
                was.verdict.label(),
                was.evidence,
                cell.verdict.label(),
                cell.evidence
            ));
        }
    }

    report.line("");
    report.line(&format!(
        "regressions this run: {}. other drift from the committed table: {}.",
        regressions.len(),
        drifted.len()
    ));
    for line in regressions.iter().chain(drifted.iter()).take(40) {
        report.line(&format!("  {line}"));
    }

    gate_tables::emit_uncaptured(&report.finish());

    // The regression rule first and unconditionally, and before the refresh
    // writes anything: a baseline that could be rewritten over a regression
    // would be a gate that regenerating turns off.
    assert!(
        regressions.is_empty(),
        "{} row(s) of the method-body table regressed -- a row that refused now answers \
         something the oracle does not, or a row that answered has stopped. This is red in \
         every mode and {REFRESH_ENV} will not write it:\n  {}",
        regressions.len(),
        regressions.join("\n  "),
    );

    assert_no_structural_failures(&structural);

    if refreshing {
        let derived_text = render(&rows, &measured);
        let path = corpus.join(TABLE_FILE);
        fs::write(&path, &derived_text)
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
    }

    // A shard's rows as committed, line by line; the table's header, order and
    // row set are `the_committed_table_describes_the_whole_row_set`'s.
    assert!(
        refreshing || drifted.is_empty(),
        "{TABLE_FILE} is not what this run derives for these rows, so the committed table no \
         longer describes the tree: {} row(s) drifted. Refresh it with `{REFRESH_ENV}=1 cargo \
         test --release -p correxxt --test method_bodies` and read the diff:\n  {}",
        drifted.len(),
        drifted.join("\n  "),
    );

    let _ = fs::remove_dir_all(&staging);
}

/// The second `Stem` receiver, holding several tails where the table's own
/// holds one, so that a method's answer over several items is compared too.
const STEM_SEVERAL_TAILS: &str = ".Stem~new~~put('v1','k1')~~put('v2','k2')~~put('v3','k3')";

/// The lines of `out`, sorted, so that two listings of one set of tails in
/// different orders read the same.
fn sorted_lines(out: &[u8]) -> Vec<u8> {
    let mut lines: Vec<&[u8]> = out.split_inclusive(|byte| *byte == b'\n').collect();
    lines.sort_unstable();
    lines.concat()
}

/// **Every `Stem` row the table records as `answers` answers the oracle's
/// way over a stem of several tails too, up to the order of the lines on
/// standard output.** The table's own `Stem` receiver holds one tail, since a
/// stem lists its tails in assignment order and the oracle does not
/// (Deviation 1). Sorting the output lines compares which tails and items an
/// answer holds, and how often, without their order.
#[test]
fn a_stem_of_several_tails_answers_as_the_oracle_does_up_to_order() {
    let oracle = support::oracle::locate();
    let corpus = corpus_dir();
    let classes = read_classes(&corpus);
    let rows = read_method_rows(&corpus);
    let committed = read_committed(&corpus, false);
    let stem = classes
        .iter()
        .find(|class| class.name == "Stem")
        .expect("class-set.txt carries Stem");
    let staging = staging_root(Some(SHARDS));
    let mut compared = 0;
    let mut differ = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.class != "Stem" || row.arm != "instance" {
            continue;
        }
        if committed.get(&row.key()).map(|cell| cell.verdict) != Some(Body::Answers) {
            continue;
        }
        let text = probe_text_to(stem, row, STEM_SEVERAL_TAILS);
        let dir = staging.join(format!("{index:04}"));
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
        let file = dir.join("probe.rex");
        fs::write(&file, &text).unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
        let abs = fs::canonicalize(&file)
            .unwrap_or_else(|e| panic!("cannot canonicalize {}: {e}", file.display()));
        let mut ours = run_crate_in_zone(&abs, support::PINNED_ZONE);
        let mut cpp: CppOutcome = oracle.run(&abs);
        assert!(
            !did_not_finish(&cpp),
            "the oracle did not finish Stem {}: {:?}",
            row.method,
            cpp.termination
        );
        ours.stdout = sorted_lines(&ours.stdout);
        cpp.stdout = sorted_lines(&cpp.stdout);
        compared += 1;
        if verdict(compare_raw(&ours, &cpp)) != gate_tables::Verdict::Agree {
            differ.push(format!(
                "Stem {}: oracle rc={} out={} err={}, crate rc={} out={} err={}",
                row.method,
                cpp.expect_exit_code(),
                excerpt(&cpp.stdout),
                excerpt(&cpp.stderr),
                wrapped_exit_code(ours.exit_code),
                excerpt(&ours.stdout),
                excerpt(&ours.stderr),
            ));
        }
    }
    assert!(compared > 0, "no Stem row was compared");
    assert!(
        differ.is_empty(),
        "{} Stem row(s) answer differently over several tails:\n  {}",
        differ.len(),
        differ.join("\n  "),
    );
    let _ = fs::remove_dir_all(&staging);
}

/// [`regressed`] is the two rules its doc states, checked over the whole
/// square from outside the `match`.
#[test]
fn the_regression_rule_is_the_two_rules_it_states() {
    for &was in Body::all() {
        for &now in Body::all() {
            let starts_diverging = now == Body::Diverge && was != Body::Diverge;
            let stops_answering = was == Body::Answers && now != Body::Answers;
            assert_eq!(
                regressed(was, now),
                starts_diverging || stops_answering,
                "{was:?} -> {now:?}"
            );
        }
    }
}

/// Every verdict round-trips through the label the committed table carries,
/// so a cell cannot be written under a name the reader does not know.
#[test]
fn every_verdict_parses_back_from_its_label() {
    for &cell in Body::all() {
        assert_eq!(Body::parse(cell.label()), Some(cell));
    }
    assert_eq!(Body::parse("agree"), None);
}
