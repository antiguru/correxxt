//! The two files of tests the suite gate does not require to pass, and each
//! owner's check. A row is
//! `dir/group<TAB>TEST<TAB>owner<TAB>reason`, or, for an Excluded row, which
//! covers the whole group, `dir/group<TAB>*<TAB>Excluded<TAB>reason`; `#` starts a comment line, and
//! each file holds one `# ootest revision N` line naming the revision its rows
//! were derived at. Declared with `#[path]` beside `group_runner`.

// Pulled in by more than one test binary, each of which uses part of it.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::group_runner::{
    read_lossy, source_classes, source_test_names_in, test_classes, worktree,
};

/// The Deviation, Environment, Flaky and Unspecified rows.
pub const LICENCES: &str = "corpus/suite-licences.txt";
/// The tests the framework does not run on this host, and the groups the gate
/// does not judge on this crate.
pub const NOT_RUN: &str = "corpus/suite-not-run.txt";
pub const FILES: [&str; 2] = [LICENCES, NOT_RUN];

/// The ootest revision the files must name, relative to the worktree.
pub const REVISION: &str = "corpus/suite-revision.txt";

/// Where an Environment row's oracle run record lives, relative to the
/// worktree.
pub const ORACLE_RUNS: &str = "corpus/suite-oracle-runs/";

/// The file of tests that fail on every CI platform, which a Flaky row cites.
pub const COMMON_FAILURES: &str = ".github/known-test-failures/common.txt";

/// The Deviations table a Deviation row's number must be active in.
pub const DEVIATIONS: &str = crate::support::deviations::TABLE;

/// Where the suite gate writes its table; the oracle-difference report, the
/// per-test record and the verdicts go beside it.
pub const TABLE_ENV: &str = "REXX_SUITE_TABLE";

/// The per-test record's name beside the table: `group`, `test`, the row's
/// owner or `-`, and each side's verdict.
pub const TESTS_FILE: &str = "tests.tsv";

/// The per-test record's line naming a run of every group; a run restricted
/// by `REXX_SUITE_GROUPS` writes `# groups ` and the names instead.
pub const ALL_GROUPS_LINE: &str = "# groups all";

/// The independently maintained census of groups at the pin.
pub fn expected_groups(revision: &str) -> Result<BTreeSet<String>, String> {
    manifest_groups(
        include_str!("../../../../../corpus/suite-groups.txt"),
        revision,
    )
}

fn manifest_groups(text: &str, revision: &str) -> Result<BTreeSet<String>, String> {
    let mut lines = text.lines();
    if lines.next() != Some(format!("# ootest revision {revision}").as_str()) {
        return Err(format!(
            "suite-groups.txt does not name revision {revision}"
        ));
    }
    let mut groups = BTreeSet::new();
    for line in lines {
        if line.is_empty() || !groups.insert(line.to_string()) {
            return Err(format!(
                "suite-groups.txt has an empty or repeated path: {line}"
            ));
        }
    }
    if groups.is_empty() {
        return Err("suite-groups.txt has no group paths".into());
    }
    Ok(groups)
}

/// Compare identities, not merely counts, of the groups found or judged.
pub fn check_group_census(
    expected: &BTreeSet<String>,
    actual: &BTreeSet<String>,
) -> Result<(), String> {
    if expected == actual {
        return Ok(());
    }
    Err(format!(
        "group census differs: missing {:?}; extra {:?}",
        expected.difference(actual).collect::<Vec<_>>(),
        actual.difference(expected).collect::<Vec<_>>()
    ))
}

/// Whether the per-test record is complete over every group at the pin.
pub fn full_run_record(text: &str, revision: &str) -> Result<(), String> {
    check_full_run(text, revision, &expected_groups(revision)?)
}

fn check_full_run(text: &str, revision: &str, expected: &BTreeSet<String>) -> Result<(), String> {
    let wanted = format!("# ootest revision {revision}");
    if text
        .lines()
        .filter(|line| line.starts_with("# ootest revision "))
        .collect::<Vec<_>>()
        != [wanted.as_str()]
    {
        return Err(format!("the record does not say exactly one `{wanted}`"));
    }
    if text
        .lines()
        .filter(|line| line.starts_with("# groups "))
        .collect::<Vec<_>>()
        != [ALL_GROUPS_LINE]
    {
        return Err(format!(
            "the record is not of every group (no unique `{ALL_GROUPS_LINE}`)"
        ));
    }
    let mut judged = BTreeSet::new();
    let mut footer = None;
    let mut row_groups = BTreeSet::new();
    let mut header_seen = false;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if footer.is_some() {
            return Err("the completion line must be last".into());
        }
        if let Some(path) = line.strip_prefix("# judged ") {
            if path.is_empty() || !judged.insert(path.to_string()) {
                return Err(format!("empty or repeated judged group: {path}"));
            }
        } else if let Some(count) = line.strip_prefix("# complete ") {
            footer = count.parse::<usize>().ok();
            if footer.is_none() {
                return Err("invalid completion count".into());
            }
        } else if line == "group\ttest\trow\toracle\tcrate" {
            if header_seen {
                return Err("repeated per-test header".into());
            }
            header_seen = true;
        } else if !line.starts_with('#') {
            let group = line.split_once('\t').ok_or("malformed test row")?.0;
            row_groups.insert(group.to_string());
        }
    }
    if !header_seen {
        return Err("missing per-test header".into());
    }
    if footer != Some(judged.len()) {
        return Err("missing or incorrect completion count".into());
    }
    if !row_groups.is_subset(&judged) {
        return Err("test rows name groups not judged".into());
    }
    check_group_census(expected, &judged)
}

#[test]
fn a_full_run_requires_the_exact_group_census() {
    let expected = manifest_groups("# ootest revision 1\na/A\nb/B\n", "1").unwrap();
    let header = "# ootest revision 1\n# groups all\ngroup\ttest\trow\toracle\tcrate\na/A\tTEST\t-\tpassed\tpassed\n";
    let run = |tail: &str| check_full_run(&format!("{header}{tail}"), "1", &expected);
    // B can have no test rows (a legitimately excluded group).
    assert!(run("# judged b/B\n# judged a/A\n# complete 2\n").is_ok());
    for bad in [
        "",
        "# judged a/A\n# judged b/B\n",
        "# judged a/A\n# complete 1\n",
        "# judged a/A\n# judged b/B\n# judged c/C\n# complete 3\n",
        "# judged a/A\n# judged c/C\n# complete 2\n",
        "# judged a/A\n# judged a/A\n# complete 2\n",
        "# judged a/A\n# judged b/B\n# complete 1\n",
        "# judged a/A\n# judged b/B\n# complete 2\n# complete 2\n",
    ] {
        assert!(run(bad).is_err(), "{bad}");
    }
    assert!(manifest_groups("# ootest revision 2\na/A\n", "1").is_err());
}

/// Where the table goes: [`TABLE_ENV`]'s path, else `target/suite/table.tsv`.
pub fn table_path() -> PathBuf {
    std::env::var_os(TABLE_ENV).map_or_else(
        || {
            PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
                .parent()
                .expect("the target directory")
                .join("suite/table.tsv")
        },
        PathBuf::from,
    )
}

/// A row's owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Deviation(u32),
    Environment,
    /// The whole group is outside the gate on this crate: its row's test is
    /// [`WHOLE_GROUP`] and its reason names the issue whose resolution ends
    /// the exclusion, as `#N`. Both sides still run the group; the crate's
    /// run gates only in that a green one reddens the group, so the row is
    /// removed once the cause is gone.
    Excluded,
    Flaky,
    NotRun,
    /// Assertions of the test check behaviour the specification leaves
    /// unspecified: the reason names their lines and, for a condition that
    /// tests wording, its line and a structural replacement ([`named_lines`]),
    /// and cites the rule that says so, as `r[ID]`. The test stays expected;
    /// only the named assertions are kept from running
    /// ([`guards::guard_assertions`]) and only the named conditions are
    /// replaced ([`guards::guard_conditions`]).
    Unspecified,
}

impl Owner {
    pub fn parse(text: &str) -> Option<Owner> {
        if let Some(number) = text.strip_prefix("Deviation ") {
            return number
                .parse()
                .ok()
                .filter(|_| number.bytes().all(|byte| byte.is_ascii_digit()))
                .map(Owner::Deviation);
        }
        match text {
            "Environment" => Some(Owner::Environment),
            "Excluded" => Some(Owner::Excluded),
            "Flaky" => Some(Owner::Flaky),
            "NotRun" => Some(Owner::NotRun),
            "Unspecified" => Some(Owner::Unspecified),
            _ => None,
        }
    }

    /// The file a row of this owner belongs in.
    pub fn file(self) -> &'static str {
        match self {
            Owner::Deviation(_) | Owner::Environment | Owner::Flaky | Owner::Unspecified => {
                LICENCES
            }
            Owner::Excluded | Owner::NotRun => NOT_RUN,
        }
    }
}

/// An [`Owner::Excluded`] row's test: the row covers every test of its group.
pub const WHOLE_GROUP: &str = "*";

/// The Excluded row among `rows`, the rows of one group.
pub fn excluded<'a>(rows: &[&'a Row]) -> Option<&'a Row> {
    rows.iter()
        .copied()
        .find(|row| row.owner == Owner::Excluded)
}

/// One row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The file it is in, relative to the worktree.
    pub file: String,
    pub line: usize,
    /// `dir/group`.
    pub group: String,
    /// Upper case.
    pub test: String,
    pub owner: Owner,
    pub reason: String,
}

impl Row {
    /// Where the row is, for a message.
    pub fn at(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }

    /// Whether the harness renames this row's test out on both sides: an
    /// Environment row whose reason says the test hangs.
    pub fn renamed_out(&self) -> bool {
        self.owner == Owner::Environment && self.reason.starts_with("hangs")
    }
}

/// The rows of `text`, the file `file`, its `# ootest revision` and what is
/// malformed in it.
pub fn parse_rows(file: &str, text: &str) -> (Option<String>, Vec<Row>, Vec<String>) {
    let mut revision = None;
    let mut rows = Vec::new();
    let mut problems = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let line_number = at + 1;
        if let Some(comment) = line.strip_prefix('#') {
            if let Some(found) = comment.trim().strip_prefix("ootest revision ")
                && revision.replace(found.trim().to_string()).is_some()
            {
                problems.push(format!("{file}:{line_number}: a second revision line"));
            }
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [group, test, owner, reason] = fields.as_slice() else {
            problems.push(format!(
                "{file}:{line_number}: not four tab-separated fields: {line:?}"
            ));
            continue;
        };
        let Some(owner) = Owner::parse(owner) else {
            problems.push(format!("{file}:{line_number}: no owner {owner:?}"));
            continue;
        };
        if owner.file() != file {
            problems.push(format!(
                "{file}:{line_number}: a {owner:?} row belongs in {}",
                owner.file()
            ));
        }
        if test.to_ascii_uppercase() != *test || reason.trim().is_empty() {
            problems.push(format!(
                "{file}:{line_number}: the test is not upper case or the reason is empty"
            ));
        }
        if owner == Owner::Unspecified
            && let Err(problem) = named_lines(reason)
        {
            problems.push(format!("{file}:{line_number}: {problem}"));
        }
        rows.push(Row {
            file: file.to_string(),
            line: line_number,
            group: (*group).to_string(),
            test: (*test).to_string(),
            owner,
            reason: (*reason).to_string(),
        });
    }
    if revision.is_none() {
        problems.push(format!("{file}: no `# ootest revision` line"));
    }
    (revision, rows, problems)
}

/// Every row of the two files below `worktree`, and what is malformed,
/// including a file whose revision is not [`REVISION`]'s.
pub fn read_rows_in(worktree: &Path) -> (Vec<Row>, Vec<String>) {
    let recorded = fs::read_to_string(worktree.join(REVISION)).expect("the recorded revision");
    let mut rows = Vec::new();
    let mut problems = Vec::new();
    for file in FILES {
        let text = fs::read_to_string(worktree.join(file))
            .unwrap_or_else(|e| panic!("cannot read {file}: {e}"));
        let (revision, more, malformed) = parse_rows(file, &text);
        if revision
            .as_deref()
            .is_some_and(|found| found != recorded.trim())
        {
            problems.push(format!(
                "{file} names revision {revision:?}, {REVISION} {:?}",
                recorded.trim()
            ));
        }
        rows.extend(more);
        problems.extend(malformed);
    }
    (rows, problems)
}

/// [`read_rows_in`] for this worktree.
pub fn read_rows() -> (Vec<Row>, Vec<String>) {
    read_rows_in(&worktree())
}

/// `rows` by `(group, test)`.
pub fn by_test(rows: &[Row]) -> BTreeMap<(String, String), &Row> {
    rows.iter()
        .map(|row| ((row.group.clone(), row.test.clone()), row))
        .collect()
}

/// The `extensions/` directories of pure-Rexx packages.
pub const REXX_EXTENSION_DIRS: &[&str] = &[
    "extensions/dateparser/",
    "extensions/json/",
    "extensions/yaml/",
];

/// The directory of the groups that need a Windows API this host lacks, each
/// test of which a `platform windows` NotRun row records.
pub const WINDOWS_DIR: &str = "extensions/platform/windows/";

/// What the owner checks need besides the rows.
pub struct Context {
    /// The directory the groups' `dir`s are below.
    pub root: PathBuf,
    /// Every group, as `dir/group`.
    pub groups: BTreeSet<String>,
    /// The numbers of [`DEVIATIONS`]' section, withdrawn ones left out.
    pub deviations: BTreeSet<u32>,
    /// [`COMMON_FAILURES`]' entries, upper case.
    pub flaky: BTreeSet<String>,
    /// The test types the framework does not run by default.
    pub skipped_types: BTreeSet<String>,
    /// The worktree, for an Environment row's record.
    pub worktree: PathBuf,
}

impl Context {
    /// The context of `groups` (as `(dir, group)`) below `root`.
    pub fn new(root: &Path, groups: &[(String, String)]) -> Context {
        let worktree = worktree();
        Context {
            root: root.to_path_buf(),
            groups: groups
                .iter()
                .map(|(dir, group)| group_path(dir, group))
                .collect(),
            deviations: deviations(&read_lossy(&worktree.join(DEVIATIONS))),
            flaky: common_failures(&read_lossy(&worktree.join(COMMON_FAILURES))),
            skipped_types: skipped_types(&read_lossy(&worktree.join("ootest/ooTest.frm"))),
            worktree,
        }
    }

    fn group_file(&self, group: &str) -> PathBuf {
        self.root.join(format!("{group}.testGroup"))
    }
}

/// `dir/group`, or `group` for a group at the top.
pub fn group_path(dir: &str, group: &str) -> String {
    if dir.is_empty() {
        group.to_string()
    } else {
        format!("{dir}/{group}")
    }
}

/// The active numbers of the Deviations table `text`; none when it does not
/// parse, so every Deviation row then fails its check.
pub fn deviations(text: &str) -> BTreeSet<u32> {
    crate::support::deviations::parse(text)
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, deviation)| deviation.active)
        .map(|(number, _)| number)
        .collect()
}

/// The `GROUP.testGroup/TEST` entries of a known-failures file, upper case.
pub fn common_failures(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_ascii_uppercase)
        .collect()
}

/// The `ooTestTypes` constants of `ooTest.frm`'s `text` that its
/// `defaultTestSet` leaves out, upper case.
pub fn skipped_types(text: &str) -> BTreeSet<String> {
    let mut in_types = false;
    let mut types = BTreeSet::new();
    for line in text.lines() {
        let lower = line.trim_start().to_ascii_lowercase();
        if lower.starts_with("::class") {
            in_types = lower.contains("'ootesttypes'");
        } else if in_types
            && let Some(rest) = lower.strip_prefix("::constant")
            && let Some(name) = rest.split_whitespace().next()
            && name.ends_with("_test")
        {
            types.insert(name.to_ascii_uppercase());
        }
    }
    let start = text
        .find("tests = .set~of(")
        .expect("ooTest.frm's defaultTestSet");
    let end = start + text[start..].find(")\n").expect("the end of the set");
    let default: BTreeSet<String> = text[start..end]
        .split("self~")
        .skip(1)
        .map(|word| {
            word.trim_end_matches([',', ' ', '-', '\n', '\r'])
                .trim()
                .to_ascii_uppercase()
        })
        .collect();
    assert!(!default.is_empty(), "defaultTestSet names no type");
    types.retain(|name| !default.contains(name));
    types
}

/// What is wrong with `rows` against `context`: each row's owner check, a
/// test with more than one row, and an excluded group with any other row.
pub fn check_rows(rows: &[Row], context: &Context) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: BTreeMap<(&str, &str), &Row> = BTreeMap::new();
    let excluded: BTreeMap<&str, &Row> = rows
        .iter()
        .filter(|row| row.owner == Owner::Excluded)
        .map(|row| (row.group.as_str(), row))
        .collect();
    for row in rows {
        if let Some(exclusion) = excluded.get(row.group.as_str())
            && row.owner != Owner::Excluded
        {
            problems.push(format!(
                "{}: {} {} is in a group {} excludes",
                row.at(),
                row.group,
                row.test,
                exclusion.at()
            ));
        }
        if let Some(first) = seen.insert((&row.group, &row.test), row) {
            problems.push(format!(
                "{}: {} {} has a row at {} too",
                row.at(),
                row.group,
                row.test,
                first.at()
            ));
        }
        if let Err(problem) = check_row(row, context) {
            problems.push(format!(
                "{}: {} {}: {problem}",
                row.at(),
                row.group,
                row.test
            ));
        }
    }
    problems
}

mod checks;
use checks::check_not_run;
pub use checks::check_row;
pub mod guards;
use guards::{condition_span, enclosing, guardable, named_lines};

/// The rows the group files alone determine, one line each as the files hold
/// them: every test of a group below [`WINDOWS_DIR`]; every test of another
/// group whose `restrictOS` leaves this host out; and every other test of a
/// test class whose type the framework skips by default.
pub fn derived_rows(context: &Context) -> Vec<String> {
    let mut lines = Vec::new();
    for group in &context.groups {
        let (dir, name) = group.rsplit_once('/').unwrap_or(("", group));
        let text = read_lossy(&context.group_file(group));
        let tests: BTreeSet<String> = source_test_names_in(&context.root, dir, name)
            .into_iter()
            .collect();
        if group.starts_with(WINDOWS_DIR) {
            for test in &tests {
                lines.push(format!("{group}\t{test}\tNotRun\tplatform windows"));
            }
            continue;
        }
        let restricted = text.lines().enumerate().find_map(|(at, line)| {
            let probe = Row {
                file: NOT_RUN.to_string(),
                line: 0,
                group: group.clone(),
                test: String::new(),
                owner: Owner::NotRun,
                reason: format!("restrictOS line {}", at + 1),
            };
            (line.to_ascii_lowercase().contains("restrictos(")
                && check_not_run(&probe, &text, context).is_ok())
            .then_some(at + 1)
        });
        if let Some(line) = restricted {
            for test in &tests {
                lines.push(format!("{group}\t{test}\tNotRun\trestrictOS line {line}"));
            }
            continue;
        }
        let classes = source_classes(&text);
        let test_class_names = test_classes(&classes);
        for class in classes
            .iter()
            .filter(|class| test_class_names.contains(&class.name))
        {
            let Some(name) = context.skipped_types.iter().find(|name| {
                class.body.contains("ootesttype")
                    && class
                        .body
                        .contains(&format!("~{}", name.to_ascii_lowercase()))
            }) else {
                continue;
            };
            for test in class.methods.iter().filter(|test| tests.contains(*test)) {
                lines.push(format!("{group}\t{test}\tNotRun\ttest type {name}"));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests;
