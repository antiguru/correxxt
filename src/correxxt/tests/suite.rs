//! The ooTest suite: every group `testOORexx.rex` finds under `ootest/ooRexx`,
//! each run whole through its single-group form, once on the oracle and on this
//! crate until a run ends normally. The suite run is
//! gate-only, under `REXX_SUITE_GATE`; `REXX_SUITE_GROUPS` restricts it to the
//! comma-separated `dir/group` names it lists.
//!
//! Each side runs from its own copy: [`group_runner::fresh_copy_from`], the
//! group file's namesakes elsewhere in the copy deleted, the assertions its
//! Unspecified rows name guarded ([`suite_rows::guards::guard_assertions`]), the
//! conditions they name replaced ([`suite_rows::guards::guard_conditions`]), and each
//! test's start marked in [`marker`]'s file. Each run has an API service of its own
//! ([`private_service`]), stopped after it. A run of this crate that a
//! refusal, a crash, a timeout or the memory cap ends has its last started test
//! renamed out, and runs again.

#[path = "../../capi-rxapi/tests/support/cdylibs.rs"]
mod cdylibs;
#[path = "support/host_process.rs"]
mod host_process;
#[path = "suite/launch/mod.rs"]
mod launch;
pub use launch::{
    crate_deadline, crate_run_once, run_group, run_group_on_crate, run_group_on_crate_within,
    run_group_on_oracle, run_group_on_oracle_from,
};

#[path = "suite/diagnostics.rs"]
mod diagnostics;
#[path = "support/group_runner.rs"]
mod group_runner;

/// What [`group_runner::fresh_copy_from`] does to each copy after making it:
/// nothing here.
const COPY_HOOK: Option<fn(&std::path::Path, &str)> = None;
#[path = "suite/private_service.rs"]
mod private_service;
#[path = "suite/process_ownership/mod.rs"]
mod process_ownership;
#[path = "suite/selection/mod.rs"]
mod selection;
#[path = "support/suite_rows/mod.rs"]
mod suite_rows;
mod support;
mod watchdog;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use correxxt_oracle::private_service::{PrivateService, Side};
use group_runner::{
    Ended, ProcessRun, VERBOSITY, crate_environment_with_path, failing, fresh_copy_from,
    groups_root, interpreter_bin, mark_starts_in_file, place, read_bytes, refusal, renamed,
    run_process, set_environment, skip, source_test_names_in, started_in_file, worktree,
};
use private_service::service_binaries;
use suite_rows::{Context, Owner, Row, check_rows, group_path, read_rows, table_path};
use support::oracle::{ORACLE_MEMORY_LIMIT_KIB, oracle_root};

/// Runs the suite when set to anything but empty or `0`.
pub const GATE_ENV: &str = "REXX_SUITE_GATE";

/// The `dir/group` names, comma-separated, the gate runs instead of every
/// group.
pub const GROUPS_ENV: &str = "REXX_SUITE_GROUPS";

/// The crate's least bound in seconds, where set.
pub const FLOOR_ENV: &str = "REXX_SUITE_CRATE_FLOOR";

/// The bound on one oracle run.
pub const ORACLE_DEADLINE: Duration = Duration::from_secs(300);

/// A crate run's bound is the oracle's time times this, and at least the
/// floor.
pub const CRATE_FACTOR: u32 = 4;
pub const CRATE_FLOOR: Duration = Duration::from_secs(60);

/// The most runs of one group on this crate.
pub const MAX_RUNS: usize = 60;

/// How many groups run at once.
pub const GROUPS_AT_ONCE: usize = 8;

/// The crate side's `PATH` after its own `bin`.
pub const SYSTEM_PATH: &[&str] = &["/usr/local/bin", "/usr/bin", "/bin"];

/// The crate's address-space limit in KiB, which `bounded-run -v` sets. It bounds
/// reserved address space, which a group that starts many threads fills well
/// before its resident set does (`tests/support/bounded_run.rs`), so an
/// out-of-memory end can be this limit rather than a leak.
pub const CRATE_MEMORY_LIMIT_KIB: u64 = 4_194_304;

/// The file the ootest checkout's svn revision is recorded in, relative to
/// the repository root.
pub const REVISION_FILE: &str = "corpus/suite-revision.txt";

/// Files outside a group's directory that its tests open by a path relative
/// to the group's, by `dir/group`, each relative to `ootest/ooRexx`: the
/// copy holds them where the checkout does.
pub const NEIGHBOURS: &[(&str, &[&str])] = &[
    (
        "base/bif/STREAM",
        &["base/class/Array.testGroup", "API/oo/CONVERSION.testGroup"],
    ),
    ("base/class/Stream", &["base/bif/STREAM.testGroup"]),
];

/// The groups that run one at a time, after the others and beside none: each
/// binds a fixed port, so two at once fail with `EADDRINUSE` on the oracle
/// (`corpus/suite-oracle-runs/samples-*.txt`), and each passes alone.
pub const ALONE: &[&str] = &[
    "samples/scclient",
    "samples/scserver",
    "samples/sfclient",
    "samples/sfserver",
];

/// `groups` split into those that run [`GROUPS_AT_ONCE`] at a time and those
/// [`ALONE`] names, each in `groups`' order.
pub fn schedule(groups: Vec<(String, String)>) -> (Vec<(String, String)>, Vec<(String, String)>) {
    groups
        .into_iter()
        .partition(|(dir, group)| !ALONE.contains(&group_path(dir, group).as_str()))
}

/// What bounded a side's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapKind {
    /// The crate's `bounded-run -v` at [`CRATE_MEMORY_LIMIT_KIB`].
    CrateLimit,
    /// The oracle's `ulimit -v` at [`ORACLE_MEMORY_LIMIT_KIB`].
    OracleUlimit,
}

impl CapKind {
    pub fn label(self) -> String {
        match self {
            CapKind::CrateLimit => format!("bounded-run -v {CRATE_MEMORY_LIMIT_KIB}"),
            CapKind::OracleUlimit => format!("ulimit -v {ORACLE_MEMORY_LIMIT_KIB}"),
        }
    }
}

/// One group on one side. A test is its upper-cased method name.
#[derive(Debug)]
pub struct GroupRun {
    /// `dir/group`, as `base/bif/C2X`.
    pub group: String,
    pub expected: BTreeSet<String>,
    /// Each test any run started.
    pub started: BTreeSet<String>,
    /// The tests started in the run that ended normally, by its `-V 2`
    /// detail.
    pub passed: BTreeSet<String>,
    pub failed: BTreeSet<String>,
    /// Each test a run ended in, with the refusal or how the run ended.
    pub blocked: BTreeMap<String, String>,
    /// How the first run ended, where it ended before any test started.
    pub blocked_at_load: Option<String>,
    /// How a later run ended, where it started no test and ended early.
    pub ended_before_a_test: Option<String>,
    pub iterations: usize,
    /// Whether the last run ended with the framework's summary.
    pub ended_normally: bool,
    pub cap: CapKind,
    /// The framework's own `Tests ran:` figure of the run that ended normally.
    pub tests_ran: Option<String>,
    /// The runs' time, summed.
    pub took: Duration,
    /// The failure and error blocks of the run that ended normally, as
    /// [`failure_details`] cuts them from its `-V 2` detail.
    pub failure_details: Vec<String>,
    /// The reason of the Excluded row that takes the group out of the gate
    /// on this side, which every test's verdict then is.
    pub excluded: Option<String>,
}

impl GroupRun {
    fn new(group: String, cap: CapKind) -> GroupRun {
        GroupRun {
            group,
            expected: BTreeSet::new(),
            started: BTreeSet::new(),
            passed: BTreeSet::new(),
            failed: BTreeSet::new(),
            blocked: BTreeMap::new(),
            blocked_at_load: None,
            ended_before_a_test: None,
            iterations: 0,
            ended_normally: false,
            cap,
            tests_ran: None,
            took: Duration::ZERO,
            failure_details: Vec::new(),
            excluded: None,
        }
    }

    /// What this side found of `test`.
    fn verdict(&self, test: &str) -> String {
        if let Some(reason) = &self.excluded {
            format!("excluded: {reason}")
        } else if let Some(reason) = &self.blocked_at_load {
            format!("blocked at load: {reason}")
        } else if let Some(reason) = self.blocked.get(test) {
            format!("blocked: {reason}")
        } else if self.passed.contains(test) {
            "passed".to_string()
        } else if self.failed.contains(test) {
            "failed".to_string()
        } else if self.started.contains(test) {
            "started".to_string()
        } else {
            "not started".to_string()
        }
    }
}

/// Where the groups come from and how the crate side is bounded.
pub struct CrateSettings {
    /// The directory the groups' `dir`s are below.
    pub root: PathBuf,
    pub floor: Duration,
    pub max_runs: usize,
}

impl CrateSettings {
    pub fn from_env() -> CrateSettings {
        CrateSettings {
            root: groups_root(),
            floor: floor_from(std::env::var(FLOOR_ENV).ok().as_deref()),
            max_runs: MAX_RUNS,
        }
    }
}

/// The crate floor `value` names in seconds, else [`CRATE_FLOOR`].
pub fn floor_from(value: Option<&str>) -> Duration {
    value.map_or(CRATE_FLOOR, |value| {
        Duration::from_secs(
            value
                .parse()
                .unwrap_or_else(|_| panic!("{FLOOR_ENV} is not a count of seconds: {value:?}")),
        )
    })
}

/// Each `*.testGroup` below `ootest/ooRexx`, as `(dir, group)`, in the order
/// of their paths, as `ooTestFinder::findFiles` lists them (`ooTest.frm`).
pub fn discover_groups() -> Vec<(String, String)> {
    discover_in(&groups_root())
}

fn discover_in(root: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, at: &Path, found: &mut Vec<(String, String)>) {
        for entry in
            fs::read_dir(at).unwrap_or_else(|e| panic!("cannot read {}: {e}", at.display()))
        {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                walk(root, &path, found);
            } else if let Some(group) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".testGroup"))
            {
                let dir = path
                    .parent()
                    .and_then(|parent| parent.strip_prefix(root).ok())
                    .expect("a group below the root");
                found.push((dir.to_string_lossy().into_owned(), group.to_string()));
            }
        }
    }
    let mut found = Vec::new();
    walk(root, root, &mut found);
    found.sort_by_key(|(dir, group)| format!("{}.testGroup", group_path(dir, group)));
    found
}

/// The tests of `group` of `dir`, as [`group_runner::source_test_names`]
/// enumerates them: the denominator before the row files' rows.
pub fn expected_set(dir: &str, group: &str) -> BTreeSet<String> {
    expected_set_in(&groups_root(), dir, group)
}

/// [`expected_set`] over the groups below `root`.
pub fn expected_set_in(root: &Path, dir: &str, group: &str) -> BTreeSet<String> {
    source_test_names_in(root, dir, group).into_iter().collect()
}

/// `value` as a `PATH` string.
pub fn path_of(value: Option<std::ffi::OsString>) -> String {
    value.map_or_else(String::new, |value| value.to_string_lossy().into_owned())
}

/// Where `name` resolves on `path`, as `command -v` resolves it: the first
/// directory holding an executable file of that name, or `name` itself where
/// it holds a `/`.
pub fn resolve(name: &str, path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let executable = |candidate: &Path| {
        fs::metadata(candidate)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(|candidate| executable(candidate));
    }
    path.split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| executable(candidate))
}

/// Whether the crate side's `path` resolves `rexx` and `rexxc` inside `bin`,
/// and `bin` holds no ELF file but copies of this crate's `rexx` and `rexxc`
/// and of its [`service_binaries`] and staged CLI libraries.
pub fn check_path(path: &str, bin: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let identity = |path: &Path| fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()));
    let ours: Vec<PathBuf> = [
        PathBuf::from(env!("CARGO_BIN_EXE_rexx")),
        PathBuf::from(env!("CARGO_BIN_EXE_rexxc")),
    ]
    .into_iter()
    .chain(service_binaries())
    .collect();
    let libraries = group_runner::launcher_libraries();
    for entry in fs::read_dir(bin).map_err(|e| format!("cannot read {}: {e}", bin.display()))? {
        let file = entry.map_err(|e| e.to_string())?.path();
        let mut permitted = ours.iter().chain(
            libraries
                .iter()
                .filter(|(_, name)| file.file_name().is_some_and(|file| file == *name))
                .map(|(source, _)| source),
        );
        if identity(&file).is_some()
            && permitted
                .clone()
                .any(|binary| identity(&file) == identity(binary))
        {
            continue;
        }
        let bytes = fs::read(&file).unwrap_or_default();
        if bytes.starts_with(b"\x7fELF")
            && !permitted.any(|binary| bytes == fs::read(binary).unwrap_or_default())
        {
            return Err(format!(
                "{} is a binary other than this crate's",
                file.display()
            ));
        }
    }
    for name in ["rexx", "rexxc"] {
        let found = resolve(name, path);
        if found.as_deref() != Some(bin.join(name).as_path()) {
            return Err(format!(
                "{name} resolves to {found:?} on {path}, not inside {}",
                bin.display()
            ));
        }
    }
    Ok(())
}

/// [`interpreter_bin`] for the copy `run`, with the oracle's class files
/// ([`lay_class_files`]) and this crate's [`service_binaries`] laid beside
/// `rexx`, where `rexx` finds its daemon and a test its `rxqueue` and `rxsubcom`.
pub fn crate_bin(run: &Path) -> PathBuf {
    let bin = interpreter_bin(run);
    lay_class_files(&bin);
    for binary in service_binaries() {
        place(
            &bin.join(binary.file_name().expect("a file name")),
            &binary.to_string_lossy(),
        );
    }
    bin
}

/// The oracle's class files the crate side does not get, because it ships a
/// copy of its own. Lent, one would be found ahead of the shipped copy.
/// `oosockets.cls`, the package of the ooSockets extension, would besides run
/// ooRexx's native library under this crate's C API; a nightly build ships it
/// and the stable build does not (`r[oosockets.index.nightly]`).
pub const WITHHELD_CLASS_FILES: &[&str] = &[
    "oosockets.cls",
    "logicalwrapper.cls",
    "json.cls",
    "checksum.cls",
    "yaml.cls",
    "csvStream.cls",
    "dateparser.cls",
    "rxftp.cls",
];

/// Copies the oracle `bin`'s Rexx class files (`*.cls`) but
/// [`WITHHELD_CLASS_FILES`], and its directories, whole, into the crate
/// side's `bin`, so a program searching `PATH` for one finds it on both
/// sides. A package's own files sit in such a directory and are required by
/// a path relative to it, as `parser.cls` requires `parser/DebugSettings.cls`.
fn lay_class_files(bin: &Path) {
    let from = oracle_root().join("bin");
    for entry in
        fs::read_dir(&from).unwrap_or_else(|e| panic!("cannot read {}: {e}", from.display()))
    {
        let file = entry.expect("a directory entry").path();
        let to = bin.join(file.file_name().expect("a file name"));
        let withheld = file
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| WITHHELD_CLASS_FILES.contains(&name));
        if file.is_dir() {
            copy_tree(&file, &to);
        } else if !withheld && file.extension().is_some_and(|extension| extension == "cls") {
            fs::copy(&file, &to).unwrap_or_else(|e| panic!("cannot copy {}: {e}", file.display()));
        }
    }
}

/// Copies the directory `from` and everything below it to `to`.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|e| panic!("cannot create {}: {e}", to.display()));
    for entry in
        fs::read_dir(from).unwrap_or_else(|e| panic!("cannot read {}: {e}", from.display()))
    {
        let file = entry.expect("a directory entry").path();
        let target = to.join(file.file_name().expect("a file name"));
        if file.is_dir() {
            copy_tree(&file, &target);
        } else {
            fs::copy(&file, &target)
                .unwrap_or_else(|e| panic!("cannot copy {}: {e}", file.display()));
        }
    }
}

/// The environment a crate run of the copy `run` gets: `PATH` is
/// [`interpreter_bin`], [`testbinaries`] and [`SYSTEM_PATH`], and
/// [`testbinaries`] then [`extensions`] come first on `LD_LIBRARY_PATH`, so the
/// native-API test libraries, `hostemu` and `orxncurses` load as built against
/// this crate's libraries, not the oracle's. No `RXQUEUE` or `RXQUEUESESSION`
/// is inherited.
pub fn crate_side_environment(run: &Path) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut environment = crate_environment_with_path(
        run,
        std::iter::once(testbinaries().to_path_buf())
            .chain(SYSTEM_PATH.iter().map(PathBuf::from))
            .collect(),
    );
    environment.retain(|(name, _)| name != b"RXQUEUE" && name != b"RXQUEUESESSION");
    for (name, value) in &mut environment {
        if name == b"LD_LIBRARY_PATH" {
            let mut first = testbinaries().as_os_str().as_encoded_bytes().to_vec();
            first.push(b':');
            first.extend_from_slice(extensions().as_os_str().as_encoded_bytes());
            first.push(b':');
            first.append(value);
            *value = first;
        }
    }
    environment
}

/// ooRexx's native-API test libraries and drivers, built once by
/// `scripts/build-testbinaries.sh` from the shared objects cargo built, as `classic_api.rs` builds them.
pub fn testbinaries() -> &'static Path {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT.get_or_init(|| {
        let deps = cdylibs::libs_dir(Path::new(env!("CARGO_TARGET_TMPDIR")));
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("suite-testbinaries");
        let output = Command::new(worktree().join("scripts/build-testbinaries.sh"))
            .arg("--libs")
            .arg(&deps)
            .arg("--out")
            .arg(&out)
            .output()
            .expect("the build script runs");
        assert!(
            output.status.success(),
            "build-testbinaries.sh failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        out
    })
}

/// `hostemu` and `orxncurses`, built once by `scripts/build-extensions.sh`
/// from the shared objects cargo built.
fn extensions() -> &'static Path {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT.get_or_init(|| {
        let deps = cdylibs::libs_dir(Path::new(env!("CARGO_TARGET_TMPDIR")));
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("suite-extensions");
        let output = Command::new(worktree().join("scripts/build-extensions.sh"))
            .arg("--libs")
            .arg(&deps)
            .arg("--out")
            .arg(&out)
            .output()
            .expect("the build script runs");
        assert!(
            output.status.success(),
            "build-extensions.sh failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        out
    })
}

/// The ootest checkout's svn revision, asserted equal to [`REVISION_FILE`]'s.
pub fn suite_revision() -> String {
    let output = Command::new("svn")
        .args(["info", "--show-item", "revision"])
        .arg(worktree().join("ootest"))
        .output()
        .expect("cannot run svn");
    assert!(output.status.success(), "svn info: {output:?}");
    let revision = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let recorded =
        fs::read_to_string(worktree().join(REVISION_FILE)).expect("the recorded suite revision");
    assert_eq!(
        revision,
        recorded.trim(),
        "the ootest checkout is not at {REVISION_FILE}'s revision"
    );
    revision
}

/// A directory of its own for one run of a group on one side.
fn work_dir(group: &str, side: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "suite-{}-{}-{side}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        group.replace('/', "__")
    ))
}

/// Lays out the copy `run` of `group` with `left_out` renamed out, the
/// assertions the group's Unspecified rows name guarded, each test's start
/// marked in [`marker`]'s file, which is emptied, and answers its group file.
fn prepare(
    root: &Path,
    run: &Path,
    dir: &str,
    group: &str,
    left_out: &BTreeSet<String>,
) -> PathBuf {
    fresh_copy_from(run, root, dir);
    let group_file = run
        .join("ooRexx")
        .join(dir)
        .join(format!("{group}.testGroup"));
    remove_namesakes(&run.join("ooRexx"), &group_file);
    let path = group_path(dir, group);
    for (_, files) in NEIGHBOURS.iter().filter(|(listed, _)| *listed == path) {
        for file in *files {
            let to = run.join("ooRexx").join(file);
            fs::create_dir_all(to.parent().expect("a directory"))
                .unwrap_or_else(|e| panic!("cannot create {}: {e}", to.display()));
            fs::copy(root.join(file), &to).unwrap_or_else(|e| panic!("cannot copy {file}: {e}"));
        }
    }
    skip(&group_file, group, left_out);
    let (rows, malformed) = read_rows();
    assert!(malformed.is_empty(), "the row files: {malformed:#?}");
    suite_rows::guards::guard_assertions(
        &group_file,
        &suite_rows::guards::guarded_assertions(&rows, &path),
    );
    suite_rows::guards::guard_conditions(
        &group_file,
        &suite_rows::guards::guarded_conditions(&rows, &path),
    );
    let marker = marker(run);
    if marker.exists() {
        fs::remove_file(&marker)
            .unwrap_or_else(|e| panic!("cannot remove {}: {e}", marker.display()));
    }
    mark_starts_in_file(run, &marker);
    group_file
}

/// The file the copy `run` names each test in as it starts, beside the copy
/// rather than in it: a test reading its directory sees only the copy.
/// A file rather than stderr because this crate hands its stderr to the
/// descriptor only at a read, an idle or the end, so a run killed at its bound
/// would name no test.
pub fn marker(run: &Path) -> PathBuf {
    run.parent().expect("a parent").join("started.txt")
}

/// Deletes each file below `at` named as `group_file` is, other than it.
fn remove_namesakes(at: &Path, group_file: &Path) {
    for entry in fs::read_dir(at).unwrap_or_else(|e| panic!("cannot read {}: {e}", at.display())) {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            remove_namesakes(&path, group_file);
        } else if path.file_name() == group_file.file_name() && path != group_file {
            fs::remove_file(&path)
                .unwrap_or_else(|e| panic!("cannot remove {}: {e}", path.display()));
        }
    }
}

/// The driver's words for `group_file`.
fn driver_args(run: &Path, group_file: &Path) -> Vec<String> {
    vec![
        run.join("testOORexx.rex").to_string_lossy().into_owned(),
        "-f".to_string(),
        group_file.to_string_lossy().into_owned(),
        "-U".to_string(),
        "-V".to_string(),
        VERBOSITY.to_string(),
    ]
}

/// The renamed-out set a side starts from: the caller's tests of `group`.
fn left_out(group: &str, renamed_out: &BTreeSet<String>) -> BTreeSet<String> {
    renamed_out
        .iter()
        .filter(|name| name.starts_with(&format!("{group}.")))
        .cloned()
        .collect()
}

/// The framework's `Tests ran:` figure in `stdout`.
fn tests_ran(stdout: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stdout)
        .lines()
        .find_map(|line| line.strip_prefix("Tests ran:"))
        .map(|rest| rest.trim().to_string())
}

/// How a run ended early, or `None` where it exited below 128, other than
/// `timeout`'s 124, with the framework's summary. Stderr's text only labels a
/// run that ended early: a command the run starts writes to the same stderr.
fn end_reason(process: &ProcessRun, deadline: Duration) -> Option<String> {
    let summary = tests_ran(&process.run.stdout).is_some();
    let early = match process.ended {
        Ended::Exited(code) => code == 124 || code >= 128 || !summary,
        Ended::Signaled(_) | Ended::Killed => true,
    };
    if !early {
        return None;
    }
    let stderr = String::from_utf8_lossy(&process.run.stderr);
    let line_with = |needle: &str| {
        stderr
            .lines()
            .find(|line| line.contains(needle))
            .map(str::to_string)
    };
    if let Some(line) = line_with("memory allocation of") {
        return Some(format!("out of memory: {line}"));
    }
    Some(match process.ended {
        Ended::Killed => format!("timeout: killed after {:?}", process.took),
        Ended::Exited(124 | 137) => format!("timeout after {} s", deadline.as_secs_f64()),
        Ended::Signaled(signal) => format!("crash: signal {signal}"),
        Ended::Exited(code) => {
            if let Some(line) = refusal(&process.run) {
                line
            } else if let Some(line) = line_with("panicked at") {
                format!("crash: {line}")
            } else if code >= 128 {
                format!("crash: rc {code}")
            } else {
                let last = stderr.lines().last().unwrap_or("");
                format!("no summary: rc {code}, stderr ends {last:?}")
            }
        }
    })
}

/// The most lines [`failure_details`] keeps of one block.
const DETAIL_LINES: usize = 40;

/// Each `[failure]` or `[error]` block of a `-V 2` run's `stdout`, from its
/// header line to the blank line that ends it, at most [`DETAIL_LINES`]
/// lines of it, so that a red group's reasons can be read without the
/// group's whole output.
fn failure_details(stdout: &[u8]) -> Vec<String> {
    let mut blocks = Vec::new();
    let text = String::from_utf8_lossy(stdout);
    let mut block: Option<Vec<&str>> = None;
    for line in text.lines() {
        if group_runner::opens_detail(line) {
            blocks.extend(block.take().map(|lines| lines.join("\n")));
            block = Some(vec![line]);
        } else if line.trim().is_empty() {
            blocks.extend(block.take().map(|lines| lines.join("\n")));
        } else if let Some(lines) = block.as_mut()
            && lines.len() < DETAIL_LINES
        {
            lines.push(line);
        }
    }
    blocks.extend(block.map(|lines| lines.join("\n")));
    blocks
}

/// Records one run's tests in `result`, and answers how it ended early.
fn record(
    result: &mut GroupRun,
    process: &ProcessRun,
    tests: Vec<String>,
    deadline: Duration,
) -> Option<String> {
    result.iterations += 1;
    result.took += process.took;
    result.started.extend(tests.iter().cloned());
    let reason = end_reason(process, deadline);
    match &reason {
        None => {
            result.ended_normally = true;
            result.tests_ran = tests_ran(&process.run.stdout);
            result
                .failure_details
                .extend(failure_details(&process.run.stdout));
            let failing: BTreeSet<String> = failing(&process.run)
                .iter()
                .map(|name| name.to_ascii_uppercase())
                .collect();
            for test in tests {
                if failing.contains(&test) {
                    result.failed.insert(test);
                } else {
                    result.passed.insert(test);
                }
            }
        }
        Some(reason) => match tests.last() {
            None if result.iterations == 1 => result.blocked_at_load = Some(reason.clone()),
            None => result.ended_before_a_test = Some(reason.clone()),
            Some(last) => {
                result.blocked.insert(last.clone(), reason.clone());
            }
        },
    }
    reason
}

/// One table row.
fn table_row(side: &str, run: &GroupRun) -> String {
    let blocked: Vec<String> = run
        .blocked
        .iter()
        .map(|(test, reason)| format!("{test}={reason}"))
        .collect();
    [
        run.group.clone(),
        side.to_string(),
        run.expected.len().to_string(),
        run.started.len().to_string(),
        run.passed.len().to_string(),
        run.failed.iter().cloned().collect::<Vec<_>>().join(" "),
        blocked.join(" | "),
        run.blocked_at_load
            .clone()
            .unwrap_or_else(|| "-".to_string()),
        run.ended_before_a_test
            .clone()
            .unwrap_or_else(|| "-".to_string()),
        run.iterations.to_string(),
        if run.ended_normally { "yes" } else { "no" }.to_string(),
        run.cap.label(),
        run.tests_ran.clone().unwrap_or_else(|| "-".to_string()),
    ]
    .join("\t")
}

/// The table of `results`, headed by the suite's `revision`.
pub fn table(revision: &str, results: &[(GroupRun, GroupRun)]) -> String {
    let mut table = format!(
        "# ootest revision {revision}\n\
         group\tside\texpected\tstarted\tpassed\tfailed\tblocked\tblocked at load\tended before a test\titerations\tended normally\tcap\ttests ran\n"
    );
    for (oracle, ours) in results {
        for (side, run) in [("oracle", oracle), ("crate", ours)] {
            table.push_str(&table_row(side, run));
            table.push('\n');
        }
    }
    table
}

/// The most failure and error blocks [`failure_section`] keeps of one side.
const DETAIL_BLOCKS: usize = 25;

/// A red group's section of `failures.txt`: each side's failure and error
/// blocks, the first [`DETAIL_BLOCKS`] of them, so that why a group is red
/// can be read from the gate's log, whose artifacts are not always at hand.
fn failure_section(oracle: &GroupRun, ours: &GroupRun) -> String {
    let mut section = String::new();
    for (side, run) in [("crate", ours), ("oracle", oracle)] {
        let _ = writeln!(
            section,
            "== {} ({side}): {} blocks",
            run.group,
            run.failure_details.len()
        );
        for block in run.failure_details.iter().take(DETAIL_BLOCKS) {
            let _ = writeln!(section, "{block}\n");
        }
    }
    section
}

/// Each test whose verdict differs between the sides, with both.
pub fn oracle_differences(revision: &str, results: &[(GroupRun, GroupRun)]) -> String {
    let mut report = format!("# ootest revision {revision}\ngroup\ttest\toracle\tcrate\n");
    for (oracle, ours) in results.iter().filter(|(_, ours)| ours.excluded.is_none()) {
        let tests: BTreeSet<&String> = [oracle, ours]
            .iter()
            .flat_map(|run| run.started.iter().chain(run.blocked.keys()))
            .collect();
        for test in tests {
            let (theirs, mine) = (oracle.verdict(test), ours.verdict(test));
            if theirs != mine {
                let _ = writeln!(report, "{}\t{test}\t{theirs}\t{mine}", oracle.group);
            }
        }
    }
    report
}

fn selected(groups: Vec<(String, String)>) -> Vec<(String, String)> {
    selection::selected(groups, std::env::var(GROUPS_ENV).ok().as_deref())
}

/// The directory of the ooSockets groups, each of which requires
/// `oosockets.cls`.
const OOSOCKETS_DIR: &str = "extensions/sockets";

/// The groups of `groups` this build runs: all on a nightly build, and on the
/// stable build all but the ooSockets groups, since that build does not ship
/// the package (`r[oosockets.index.nightly]`). Each group left out is named on
/// standard error.
fn on_this_build(groups: Vec<(String, String)>, nightly: bool) -> Vec<(String, String)> {
    let (kept, left): (Vec<_>, Vec<_>) = groups
        .into_iter()
        .partition(|(dir, _)| nightly || Path::new(dir) != Path::new(OOSOCKETS_DIR));
    for (dir, group) in &left {
        eprintln!(
            "suite: {} is left out, as the stable build does not ship ooSockets",
            group_path(dir, group)
        );
    }
    kept
}

/// The per-test record's groups line for a run with `names` in [`GROUPS_ENV`]
/// on a build that is `nightly` or not. Only a run that left no group out
/// writes [`suite_rows::ALL_GROUPS_LINE`], so that the stable build's record,
/// which lacks the ooSockets groups ([`on_this_build`]), is not taken for a
/// full run ([`suite_rows::full_run_record`]).
fn groups_line(names: Option<&str>, nightly: bool) -> String {
    match names {
        Some(names) => format!("# groups {names}"),
        None if nightly => suite_rows::ALL_GROUPS_LINE.to_string(),
        None => format!("# groups all but {OOSOCKETS_DIR}"),
    }
}

fn suite_gate() -> bool {
    std::env::var(GATE_ENV).is_ok_and(|value| !value.is_empty() && value != "0")
}

/// The rows of `group` (`dir/group`).
fn rows_of<'a>(rows: &'a [Row], group: &str) -> Vec<&'a Row> {
    rows.iter().filter(|row| row.group == group).collect()
}

/// The `GROUP.TEST` names of `rows` the harness renames out on both sides.
fn renamed_out_by_rows(group: &str, rows: &[&Row]) -> BTreeSet<String> {
    rows.iter()
        .filter(|row| row.renamed_out())
        .map(|row| format!("{group}.{}", row.test))
        .collect()
}

/// Judges this crate's run `ours` of a group whose rows are `rows`, its
/// `expected` already the enumeration less the rows other than Unspecified
/// rows, and the oracle's run
/// `oracle` against the rows: each reason the group is not green.
pub fn judge(oracle: &GroupRun, ours: &GroupRun, rows: &[&Row]) -> Vec<String> {
    let rowed: BTreeSet<&String> = rows.iter().map(|row| &row.test).collect();
    let mut problems = Vec::new();
    let list = |tests: Vec<&String>| {
        tests
            .iter()
            .map(|test| test.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    if !ours.ended_normally {
        let how = ours
            .blocked_at_load
            .as_ref()
            .map(|reason| format!("blocked at load: {reason}"))
            .or_else(|| {
                ours.ended_before_a_test
                    .as_ref()
                    .map(|reason| format!("a run started no test: {reason}"))
            })
            .unwrap_or_else(|| format!("after {} runs", ours.iterations));
        problems.push(format!("did not end normally, {how}"));
    }
    let not_started: Vec<&String> = ours.expected.difference(&ours.started).collect();
    if !not_started.is_empty() {
        problems.push(format!("not started: {}", list(not_started)));
    }
    let not_passed: Vec<&String> = ours
        .expected
        .intersection(&ours.started)
        .filter(|test| !ours.passed.contains(*test))
        .collect();
    if !not_passed.is_empty() {
        problems.push(format!("not passed: {}", list(not_passed)));
    }
    let outside: Vec<&String> = ours
        .started
        .iter()
        .filter(|test| !ours.expected.contains(*test) && !rowed.contains(test))
        .collect();
    if !outside.is_empty() {
        problems.push(format!(
            "started outside the expected set and the rows: {}",
            list(outside)
        ));
    }
    for row in rows {
        if row.owner == Owner::NotRun && oracle.started.contains(&row.test) {
            problems.push(format!("{}'s test started on the oracle", row.at()));
        }
    }
    problems
}

/// The denominator check on the oracle's run: the tests it started that are
/// neither expected nor rowed, and the expected tests it did not start.
pub fn oracle_denominator(oracle: &GroupRun, rows: &[&Row]) -> String {
    let rowed: BTreeSet<&String> = rows.iter().map(|row| &row.test).collect();
    let extra: Vec<&str> = oracle
        .started
        .iter()
        .filter(|test| !oracle.expected.contains(*test) && !rowed.contains(test))
        .map(String::as_str)
        .collect();
    let missing: Vec<&str> = oracle
        .expected
        .difference(&oracle.started)
        .map(String::as_str)
        .collect();
    if extra.is_empty() && missing.is_empty() {
        "equal".to_string()
    } else {
        format!(
            "started, not expected: [{}]; expected, not started: [{}]",
            extra.join(" "),
            missing.join(" ")
        )
    }
}

/// A group's line of `verdicts.tsv` but its name and denominator: `green`,
/// `red` with [`judge`]'s reasons, or, for a group an Excluded row takes out
/// of the gate, `excluded` with the row's reason. An excluded group is red
/// only when this crate's run of it is green, so the row is removed once its
/// cause is gone.
pub fn group_verdict(oracle: &GroupRun, ours: &GroupRun, rows: &[&Row]) -> (&'static str, String) {
    let problems = judge(oracle, ours, rows);
    match suite_rows::excluded(rows) {
        Some(row) if problems.is_empty() => (
            "red",
            format!(
                "{} excludes the group, yet it is green on this crate: remove the row",
                row.at()
            ),
        ),
        Some(row) => ("excluded", row.reason.clone()),
        None if problems.is_empty() => ("green", String::new()),
        None => ("red", problems.join(" | ")),
    }
}

/// Every test either side started or blocked, or the group expects or rows,
/// with its row's owner and each side's verdict. A `# judged` line names each
/// group of `results`, and a last line `# complete N` counts them: the
/// conformance summary (`scripts/conformance_summary.rex`) calls a record
/// without them unverified, since nothing else tells a whole run from one cut
/// short.
pub fn per_test(
    revision: &str,
    groups_line: &str,
    results: &[(GroupRun, GroupRun)],
    rows: &[Row],
) -> String {
    let mut report =
        format!("# ootest revision {revision}\n{groups_line}\ngroup\ttest\trow\toracle\tcrate\n");
    for (oracle, ours) in results {
        let group_rows = rows_of(rows, &oracle.group);
        let tests: BTreeSet<&String> = [oracle, ours]
            .iter()
            .flat_map(|run| {
                run.started
                    .iter()
                    .chain(run.blocked.keys())
                    .chain(run.expected.iter())
            })
            .chain(
                group_rows
                    .iter()
                    .filter(|row| row.owner != Owner::Excluded)
                    .map(|row| &row.test),
            )
            .collect();
        for test in tests {
            let owner = group_rows
                .iter()
                .find(|row| &row.test == test || row.owner == Owner::Excluded)
                .map_or_else(|| "-".to_string(), |row| format!("{:?}", row.owner));
            let _ = writeln!(
                report,
                "{}\t{test}\t{owner}\t{}\t{}",
                oracle.group,
                oracle.verdict(test),
                ours.verdict(test)
            );
        }
    }
    for (oracle, _) in results {
        let _ = writeln!(report, "# judged {}", oracle.group);
    }
    let _ = writeln!(report, "# complete {}", results.len());
    report
}

/// Judges the groups run, with the denominator check: every
/// group `testOORexx.rex` finds, or those [`GROUPS_ENV`] names, on both
/// sides, each judged against the row files. Writes the table, the
/// oracle-difference report, the per-test record, `verdicts.tsv` and each
/// red group's [`failure_section`] in `failures.txt` beside [`table_path`]
/// before asserting every group green or excluded ([`group_verdict`]).
#[test]
fn l3_core_suite() {
    if !suite_gate() {
        return;
    }
    let revision = suite_revision();
    let (rows, malformed) = read_rows();
    assert!(malformed.is_empty(), "the row files: {malformed:#?}");
    let discovered = discover_groups();
    let expected = suite_rows::expected_groups(&revision).expect("the pinned group manifest");
    let actual = discovered
        .iter()
        .map(|(dir, group)| group_path(dir, group))
        .collect();
    suite_rows::check_group_census(&expected, &actual).expect("the pinned ooTest checkout");
    let groups = on_this_build(selected(discovered), correxxt::NIGHTLY);
    let settings = CrateSettings::from_env();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(GROUPS_AT_ONCE)
        .thread_name(|at| format!("suite-group-{at}"))
        .build()
        .expect("cannot build the group pool");
    let judged = |(dir, group): &(String, String)| {
        let path = group_path(dir, group);
        let group_rows = rows_of(&rows, &path);
        let (mut oracle, mut ours) = run_group(
            &settings,
            dir,
            group,
            &renamed_out_by_rows(group, &group_rows),
        );
        let mut expected = expected_set(dir, group);
        // An Unspecified row's test stays expected: only the assertions the
        // row names are kept from running, in the copy.
        for row in group_rows
            .iter()
            .filter(|row| row.owner != Owner::Unspecified)
        {
            expected.remove(&row.test);
        }
        oracle.expected = expected.clone();
        ours.expected = expected;
        // Judged by `group_verdict`, which reads the row itself; this marks
        // the crate side's per-test verdicts.
        ours.excluded = suite_rows::excluded(&group_rows).map(|row| row.reason.clone());
        (oracle, ours)
    };
    let (pooled, alone) = schedule(groups);
    let mut results: Vec<(GroupRun, GroupRun)> = pool.install(|| {
        use rayon::prelude::*;
        pooled.par_iter().map(judged).collect()
    });
    results.extend(alone.iter().map(judged));
    let path = table_path();
    fs::create_dir_all(path.parent().expect("a directory")).expect("the table's directory");
    fs::write(&path, table(&revision, &results)).expect("cannot write the table");
    let beside = |name: &str| path.with_file_name(name);
    fs::write(
        beside("oracle-differences.tsv"),
        oracle_differences(&revision, &results),
    )
    .expect("cannot write the oracle-difference report");
    fs::write(
        beside(suite_rows::TESTS_FILE),
        per_test(
            &revision,
            &groups_line(std::env::var(GROUPS_ENV).ok().as_deref(), correxxt::NIGHTLY),
            &results,
            &rows,
        ),
    )
    .expect("cannot write the per-test record");
    let mut verdicts =
        format!("# ootest revision {revision}\ngroup\tverdict\tcrate\toracle denominator\n");
    let mut red = Vec::new();
    let mut excluded = 0;
    let mut failures = format!("# ootest revision {revision}\n");
    for (oracle, ours) in &results {
        let group_rows = rows_of(&rows, &oracle.group);
        let (verdict, detail) = group_verdict(oracle, ours, &group_rows);
        if verdict == "red" {
            red.push(oracle.group.clone());
            failures.push_str(&failure_section(oracle, ours));
        }
        if verdict == "excluded" {
            excluded += 1;
        }
        let _ = writeln!(
            verdicts,
            "{}\t{verdict}\t{detail}\t{}",
            oracle.group,
            oracle_denominator(oracle, &group_rows)
        );
    }
    let verdict_path = beside("verdicts.tsv");
    fs::write(&verdict_path, verdicts).expect("cannot write the verdicts");
    fs::write(beside("failures.txt"), failures).expect("cannot write the failures");
    eprintln!(
        "suite: {} groups, {} red, {excluded} excluded, table {}, verdicts {}",
        results.len(),
        red.len(),
        path.display(),
        verdict_path.display()
    );
    assert!(
        red.is_empty(),
        "{} of {} groups are not green; each reason is in {}",
        red.len(),
        results.len(),
        verdict_path.display()
    );
}

/// The row files' owner checks over every group, and each
/// row [`suite_rows::derived_rows`] derives from the group files present.
#[test]
fn the_row_files_hold_only_checked_rows() {
    let (rows, mut problems) = read_rows();
    let context = Context::new(&groups_root(), &discover_groups());
    problems.extend(check_rows(&rows, &context));
    let present: BTreeSet<String> = rows
        .iter()
        .map(|row| {
            let owner = match row.owner {
                Owner::Deviation(number) => format!("Deviation {number}"),
                other => format!("{other:?}"),
            };
            format!("{}\t{}\t{owner}\t{}", row.group, row.test, row.reason)
        })
        .collect();
    let missing: Vec<String> = suite_rows::derived_rows(&context)
        .into_iter()
        .filter(|line| !present.contains(line))
        .collect();
    if !missing.is_empty() {
        problems.push(format!("derived rows missing:\n{}", missing.join("\n")));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The RexxUtil gate-group file, and the derivation it is committed from.
mod rexxutil_groups {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use super::{group_path, groups_root, worktree};

    /// The file, relative to the worktree.
    const FILE: &str = "corpus/suite-rexxutil-groups.txt";

    /// The RexxUtil routines whose ooTest groups the file lists.
    const ROUTINES: &[&str] = &[
        "SysCls",
        "SysCreatePipe",
        "SysDropFuncs",
        "SysDumpVariables",
        "SysFileCopy",
        "SysFileMove",
        "SysFileSearch",
        "SysFork",
        "SysFormatMessage",
        "SysGetErrorText",
        "SysGetFileDateTime",
        "SysGetKey",
        "SysGetMessage",
        "SysGetMessageX",
        "SysIsFileDirectory",
        "SysIsFileLink",
        "SysLoadFuncs",
        "SysOpenEventSem",
        "SysOpenMutexSem",
        "SysQueryProcess",
        "SysSearchPath",
        "SysSetFileDateTime",
        "SysSetPriority",
        "SysStemCopy",
        "SysStemDelete",
        "SysStemInsert",
        "SysStemSort",
        "SysTempFileName",
        "SysUtilVersion",
        "SysWait",
        "SysFileTree",
        "SysFileXXX",
    ];

    /// The command line the file's header records.
    fn command() -> String {
        format!("grep -rlawiE '{}' ootest/ooRexx", ROUTINES.join("|"))
    }

    /// Whether `text` holds `name` as a whole word, ignoring ASCII case: the
    /// match `grep -w -i` makes, where a word is letters, digits and `_`.
    fn has_word(text: &[u8], name: &str) -> bool {
        let text = text.to_ascii_lowercase();
        let name = name.to_ascii_lowercase().into_bytes();
        let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
        text.windows(name.len()).enumerate().any(|(at, window)| {
            window == name.as_slice()
                && (at == 0 || !word(text[at - 1]))
                && text.get(at + name.len()).is_none_or(|&byte| !word(byte))
        })
    }

    /// Every regular file below `at`, dotfiles and binary files included,
    /// symbolic links not followed, as `grep -r` walks.
    fn files_below(at: &Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in
            fs::read_dir(at).unwrap_or_else(|e| panic!("cannot read {}: {e}", at.display()))
        {
            let entry = entry.expect("a directory entry");
            let kind = entry.file_type().expect("a file type");
            if kind.is_dir() {
                files_below(&entry.path(), found);
            } else if kind.is_file() {
                found.push(entry.path());
            }
        }
    }

    /// The `dir/group` of each `.testGroup` file that names a routine.
    fn grep_hits(root: &Path) -> BTreeSet<(String, String)> {
        let mut files = Vec::new();
        files_below(root, &mut files);
        let mut hits = BTreeSet::new();
        for path in files {
            let Some(group) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".testGroup"))
            else {
                continue;
            };
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            if ROUTINES.iter().any(|name| has_word(&bytes, name)) {
                let dir = path
                    .parent()
                    .and_then(|parent| parent.strip_prefix(root).ok())
                    .expect("a group below the root");
                hits.insert((dir.to_string_lossy().into_owned(), group.to_string()));
            }
        }
        hits
    }

    /// The groups the derivation gives, as `dir/group` in path order.
    fn derived(root: &Path) -> Vec<String> {
        let mut groups: Vec<(String, String)> = grep_hits(root).into_iter().collect();
        groups.sort_by_key(|(dir, group)| format!("{}.testGroup", group_path(dir, group)));
        groups
            .iter()
            .map(|(dir, group)| group_path(dir, group))
            .collect()
    }

    /// The names a file lists and the command its header records.
    fn parse(text: &str) -> (Vec<String>, bool) {
        let names = text
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .map(str::to_string)
            .collect();
        let recorded = format!("#   {}", command());
        (names, text.lines().any(|line| line == recorded))
    }

    #[test]
    fn the_rexxutil_group_file_is_what_its_derivation_gives() {
        let text = fs::read_to_string(worktree().join(FILE))
            .unwrap_or_else(|e| panic!("cannot read {FILE}: {e}"));
        let (listed, recorded) = parse(&text);
        assert!(recorded, "{FILE}'s header does not record `{}`", command());
        assert_eq!(listed, derived(&groups_root()));
    }

    #[test]
    fn a_word_match_is_grep_dash_w_dash_i() {
        assert!(has_word(b"call SYSSTEMSORT stem.", "SysStemSort"));
        assert!(has_word(b"SysStemSort", "SysStemSort"));
        assert!(!has_word(b"MySysStemSort", "SysStemSort"));
        assert!(!has_word(b"SysStemSorter", "SysStemSort"));
        assert!(!has_word(b"SysStemSort_x", "SysStemSort"));
        assert!(has_word(b"xSysStemSortx SysStemSort(", "SysStemSort"));
        assert!(!has_word(b"SysGetMessageX", "SysGetMessage"));
    }
}

/// The judgement and the renaming the rows ask for, on runs built by hand.
mod judging {
    use std::collections::BTreeSet;

    use super::suite_rows::{Owner, Row, WHOLE_GROUP};
    use super::{
        CapKind, GroupRun, group_verdict, groups_line, judge, on_this_build, oracle_denominator,
        per_test, renamed_out_by_rows,
    };

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    /// A run that ended normally, expecting `expected`, starting
    /// `started` and passing `passed`.
    fn run(expected: &[&str], started: &[&str], passed: &[&str]) -> GroupRun {
        let mut run = GroupRun::new("base/x/G".to_string(), CapKind::CrateLimit);
        run.expected = set(expected);
        run.started = set(started);
        run.passed = set(passed);
        run.ended_normally = true;
        run.iterations = 1;
        run
    }

    fn row(test: &str, owner: Owner, reason: &str) -> Row {
        Row {
            file: "f".to_string(),
            line: 1,
            group: "base/x/G".to_string(),
            test: test.to_string(),
            owner,
            reason: reason.to_string(),
        }
    }

    /// The stable build leaves out the ooSockets groups and keeps every other
    /// group; a nightly build keeps them all (spec: oosockets.index.nightly).
    #[test]
    fn the_stable_build_leaves_out_the_oosockets_groups() {
        let groups = || {
            vec![
                ("base/bif".to_string(), "ABS".to_string()),
                (
                    "extensions/sockets".to_string(),
                    "TCPServerSocket".to_string(),
                ),
                ("extensions/rxsock".to_string(), "rxsock".to_string()),
            ]
        };
        assert_eq!(on_this_build(groups(), true), groups());
        let mut stable = groups();
        stable.remove(1);
        assert_eq!(on_this_build(groups(), false), stable);
    }

    #[test]
    fn the_stable_builds_record_is_not_a_full_run() {
        use super::suite_rows::{ALL_GROUPS_LINE, full_run_record};
        use std::fmt::Write as _;
        let revision = include_str!("../../../corpus/suite-revision.txt").trim();
        let expected = super::suite_rows::expected_groups(revision).unwrap();
        let record = |line: String| {
            let mut text =
                format!("# ootest revision {revision}\n{line}\ngroup\ttest\trow\toracle\tcrate\n");
            for group in &expected {
                let _ = writeln!(text, "# judged {group}");
            }
            let _ = writeln!(text, "# complete {}", expected.len());
            text
        };
        assert_eq!(groups_line(None, true), ALL_GROUPS_LINE);
        assert!(full_run_record(&record(groups_line(None, true)), revision).is_ok());
        assert!(full_run_record(&record(groups_line(None, false)), revision).is_err());
        assert_eq!(groups_line(Some("a/b"), true), "# groups a/b");
    }

    #[test]
    fn a_group_is_green_only_when_every_expected_test_ran_and_passed_and_it_ended() {
        let oracle = run(&["TEST_A", "TEST_B"], &["TEST_A", "TEST_B", "TEST_R"], &[]);
        let flaky = row("TEST_R", Owner::Flaky, "common.txt: G.testGroup/TEST_R");
        let green = run(
            &["TEST_A", "TEST_B"],
            &["TEST_A", "TEST_B", "TEST_R"],
            &["TEST_A", "TEST_B"],
        );
        assert_eq!(judge(&oracle, &green, &[&flaky]), Vec::<String>::new());

        let unstarted = run(&["TEST_A", "TEST_B"], &["TEST_A"], &["TEST_A"]);
        assert_eq!(judge(&oracle, &unstarted, &[]), ["not started: TEST_B"]);

        let failing = run(&["TEST_A", "TEST_B"], &["TEST_A", "TEST_B"], &["TEST_A"]);
        assert_eq!(judge(&oracle, &failing, &[]), ["not passed: TEST_B"]);

        let unrowed = run(&["TEST_A"], &["TEST_A", "TEST_R"], &["TEST_A", "TEST_R"]);
        assert_eq!(
            judge(&oracle, &unrowed, &[]),
            ["started outside the expected set and the rows: TEST_R"]
        );

        let mut cut = run(&["TEST_A"], &["TEST_A"], &["TEST_A"]);
        cut.ended_normally = false;
        assert_eq!(judge(&oracle, &cut, &[]).len(), 1);
    }

    #[test]
    fn a_not_run_row_whose_test_started_on_the_oracle_reddens_its_group() {
        let oracle = run(&["TEST_A"], &["TEST_A"], &["TEST_A"]);
        let not_run = row("TEST_N", Owner::NotRun, "restrictOS line 1");
        let ours = run(&["TEST_A"], &["TEST_A"], &["TEST_A"]);
        assert_eq!(judge(&oracle, &ours, &[&not_run]), Vec::<String>::new());
        let started = run(&["TEST_A"], &["TEST_A", "TEST_N"], &["TEST_A"]);
        assert_eq!(judge(&started, &ours, &[&not_run]).len(), 1);
    }

    /// An excluded group is not red for failing on this crate, but is for
    /// passing there: the row then has to go.
    #[test]
    fn an_excluded_group_is_red_only_when_it_is_green_on_this_crate() {
        let oracle = run(&["TEST_A"], &["TEST_A"], &["TEST_A"]);
        let exclusion = row(WHOLE_GROUP, Owner::Excluded, "not shipped, #1245");
        let mut blocked = run(&["TEST_A"], &[], &[]);
        blocked.ended_normally = false;
        blocked.blocked_at_load = Some("refusal".to_string());
        assert_eq!(
            group_verdict(&oracle, &blocked, &[&exclusion]),
            ("excluded", "not shipped, #1245".to_string())
        );
        assert_eq!(group_verdict(&oracle, &blocked, &[]).0, "red");
        let green = run(&["TEST_A"], &["TEST_A"], &["TEST_A"]);
        assert_eq!(group_verdict(&oracle, &green, &[&exclusion]).0, "red");
        assert_eq!(
            group_verdict(&oracle, &green, &[]),
            ("green", String::new())
        );
    }

    /// The per-test record gives an excluded group's tests the Excluded owner
    /// and, on this crate's side, the exclusion as their verdict.
    #[test]
    fn the_per_test_record_shows_an_excluded_group_as_excluded() {
        let oracle = run(&["TEST_A"], &["TEST_A"], &["TEST_A"]);
        let mut ours = run(&["TEST_A"], &[], &[]);
        ours.excluded = Some("not shipped, #1245".to_string());
        let exclusion = row(WHOLE_GROUP, Owner::Excluded, "not shipped, #1245");
        let record = per_test("1", "# groups base/x/G", &[(oracle, ours)], &[exclusion]);
        let lines: Vec<&str> = record.lines().skip(3).collect();
        assert_eq!(
            lines,
            [
                "base/x/G\tTEST_A\tExcluded\tpassed\texcluded: not shipped, #1245",
                "# judged base/x/G",
                "# complete 1"
            ]
        );
    }

    #[test]
    fn the_oracle_denominator_reports_both_directions() {
        let rowed = row("TEST_R", Owner::Flaky, "common.txt: G.testGroup/TEST_R");
        let equal = run(&["TEST_A"], &["TEST_A", "TEST_R"], &[]);
        assert_eq!(oracle_denominator(&equal, &[&rowed]), "equal");
        let both = run(&["TEST_A"], &["TEST_X"], &[]);
        assert_eq!(
            oracle_denominator(&both, &[]),
            "started, not expected: [TEST_X]; expected, not started: [TEST_A]"
        );
    }

    #[test]
    fn only_an_environment_row_whose_test_hangs_is_renamed_out() {
        let hangs = row("TEST_H", Owner::Environment, "hangs; record: r");
        let fails = row("TEST_F", Owner::Environment, "fails; record: r");
        let flaky = row("TEST_L", Owner::Flaky, "hangs");
        assert_eq!(
            renamed_out_by_rows("G", &[&hangs, &fails, &flaky]),
            set(&["G.TEST_H"])
        );
    }
}

#[test]
fn the_port_binding_groups_run_alone_and_the_rest_together() {
    let groups = discover_groups();
    let (pooled, alone) = schedule(groups.clone());
    let paths = |list: &[(String, String)]| -> Vec<String> {
        list.iter()
            .map(|(dir, group)| group_path(dir, group))
            .collect()
    };
    assert_eq!(paths(&alone), ALONE);
    assert_eq!(pooled.len() + alone.len(), groups.len());
    assert!(
        paths(&pooled)
            .iter()
            .all(|path| !ALONE.contains(&path.as_str()))
    );
}

#[test]
fn only_a_record_of_every_group_at_the_recorded_revision_is_a_full_run() {
    use suite_rows::{ALL_GROUPS_LINE, full_run_record};
    let header = |revision: &str, groups: &str| {
        format!("# ootest revision {revision}\n{groups}\ngroup\ttest\trow\toracle\tcrate\n")
    };
    let revision = include_str!("../../../corpus/suite-revision.txt").trim();
    assert!(full_run_record(&header(revision, ALL_GROUPS_LINE), revision).is_err());
    assert!(full_run_record(&header(revision, "# groups base/bif/C2X"), revision).is_err());
    assert!(full_run_record(&header("13177", ALL_GROUPS_LINE), revision).is_err());
    assert!(
        full_run_record(
            &format!("# ootest revision {revision}\ngroup\ttest\n"),
            revision
        )
        .is_err()
    );
}

/// A block runs from its `[failure]` or `[error]` header to the blank line,
/// or the next header, that ends it, and keeps at most [`DETAIL_LINES`]
/// lines; what lies outside a block is not kept.
#[test]
fn the_failure_details_are_the_failure_and_error_blocks() {
    let long: String = (0..DETAIL_LINES + 5)
        .map(|at| format!("  line {at}\n"))
        .collect();
    let stdout = format!(
        "Interpreter: x\nFailures: 2\n\n\
         [failure] 20261214 01:02:03.000000\n  Test:   TEST_ONE\n  Expected: [1]\n\n\
         [error] 20261214 01:02:04.000000\n  Test:   TEST_TWO\n\
         [failure] 20261214 01:02:05.000000\n{long}\nTotal time: 1\n"
    );
    let blocks = failure_details(stdout.as_bytes());
    assert_eq!(
        blocks[..2],
        [
            "[failure] 20261214 01:02:03.000000\n  Test:   TEST_ONE\n  Expected: [1]",
            "[error] 20261214 01:02:04.000000\n  Test:   TEST_TWO",
        ]
    );
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[2].lines().count(), DETAIL_LINES);
    assert!(!blocks.iter().any(|block| block.contains("Total time")));
}

/// The expected set is what the group runs: the test methods of the classes
/// the file adds (`~add`, `~addWithSuite`, `~addWithCollection`) and of their
/// superclasses in the file, and not those of a class whose `add` is
/// commented out (r13347's `TIME.testGroup`), nor of one never added.
#[test]
fn the_expected_set_is_the_classes_the_group_adds() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("expected-set-adds");
    std::fs::create_dir_all(root.join("base")).expect("a group directory");
    std::fs::write(
        root.join("base/G.testGroup"),
        "parse source . . fileSpec\n\
         group = .TestGroup~new(fileSpec)\n\
         group~add(.G.fast.testGroup)\n\
         --group~add(.G.long.testGroup)\n\
         /* group~add(.G.block.testGroup) */\n\
         group~addWithSuite(.G.suited.testGroup, .GSuite)\n\
         return group\n\
         ::requires 'ooTest.frm'\n\
         ::class G.base subclass ooTestCase\n\
         ::method test_inherited\n\
         ::class G.fast.testGroup subclass G.base public\n\
         ::method test_fast\n\
         ::class G.long.testGroup subclass ooTestCase public\n\
         ::method test_long\n\
         ::class G.block.testGroup subclass ooTestCase public\n\
         ::method test_block\n\
         ::class G.suited.testGroup subclass ooTestCase public\n\
         ::method test_suited\n\
         ::class G.unadded subclass ooTestCase public\n\
         ::method test_unadded\n\
         ::class GSuite subclass ooTestSuite public\n",
    )
    .expect("the group file");
    let expected: BTreeSet<String> = ["TEST_FAST", "TEST_INHERITED", "TEST_SUITED"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(expected_set_in(&root, "base", "G"), expected);
}

/// Each owner's check, on rows each of which passes or fails it.
mod row_checks {
    use super::group_runner::groups_root;
    use super::suite_rows::{Context, LICENCES, NOT_RUN, check_row, check_rows, parse_rows};

    fn context(groups: &[&str]) -> Context {
        let groups: Vec<(String, String)> = groups
            .iter()
            .map(|path| match path.rsplit_once('/') {
                Some((dir, group)) => (dir.to_string(), group.to_string()),
                None => (String::new(), (*path).to_string()),
            })
            .collect();
        Context::new(&groups_root(), &groups)
    }

    /// What is wrong with the one row `line` in `file`.
    fn problems(file: &str, line: &str, context: &Context) -> Vec<String> {
        let (revision, rows, mut problems) =
            parse_rows(file, &format!("# ootest revision 13178\n{line}\n"));
        assert_eq!(revision.as_deref(), Some("13178"));
        for row in &rows {
            if let Err(problem) = check_row(row, context) {
                problems.push(problem);
            }
        }
        problems
    }

    const GROUPS: &[&str] = &[
        "base/bif/RXQUEUE",
        "base/bif/CHAROUT",
        "base/bif/ERRORTEXT",
        "base/keyword/TRACE",
        "base/keyword/TRACE_TraceObject",
        "base/class/RexxQueue",
        "extensions/json/json",
        "extensions/rxmath/RxMath",
        "extensions/platform/unix/rxunixsys/SysUnix",
        "extensions/platform/windows/rxwinsys/Clipboard",
        "API/oo/RexxStart",
        "utilities/rxapi",
        "base/rexxutil/platform/unix/tilde",
        "regressions/bug2061_newline_misalignment",
        "doc/rexxref/chapter7/Section4",
        "samples/sfserver",
        "base/rexxutil/SysEventSem",
        "extensions/sockets/TCPSocket",
    ];

    const PASSING: &[(&str, &str)] = &[
        (
            NOT_RUN,
            "extensions/platform/windows/rxwinsys/Clipboard\tTEST_01CREATE\tNotRun\tplatform windows",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tFlaky\tcommon.txt: CHAROUT.testGroup/TEST_STDOUT_START",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tDeviation 4\tidentity",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 56 61-62; asserts a wording, r[conv.error.text]",
        ),
        // An IF of an assertion, in a helper method that is no test.
        (
            LICENCES,
            "base/keyword/TRACE\tTEST_TRACE_EXPOSE\tUnspecified\tassertions 189; asserts a wording, r[conv.error.text]",
        ),
        // IF lines of the row's test, with and without assertions.
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tconditions 356 384 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tassertions 282; conditions 356 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "samples/sfserver\tTEST_04_SFSERVER.REX\tEnvironment\trecord: corpus/suite-oracle-runs/samples-sfserver.txt",
        ),
        (
            NOT_RUN,
            "regressions/bug2061_newline_misalignment\tTEST_STDOUT_NEWLINE\tNotRun\trestrictOS line 41",
        ),
        (
            NOT_RUN,
            "doc/rexxref/chapter7/Section4\tTEST_BEEP_EXAMPLE_7_4_6\tNotRun\ttest type DOC_EXAMPLE_NOISE_TEST",
        ),
        (
            NOT_RUN,
            "extensions/sockets/TCPSocket\t*\tExcluded\tnot shipped (#1245)",
        ),
    ];

    const FAILING: &[(&str, &str)] = &[
        (
            NOT_RUN,
            "extensions/platform/unix/rxunixsys/SysUnix\tTEST_SYSCRYPT\tNotRun\tplatform windows",
        ),
        (
            NOT_RUN,
            "extensions/platform/windows/rxwinsys/Clipboard\tTEST_NO_SUCH_TEST\tNotRun\tplatform windows",
        ),
        (
            NOT_RUN,
            "extensions/platform/windows/rxwinsys/NO_SUCH_GROUP\tTEST_A\tNotRun\tplatform windows",
        ),
        (
            NOT_RUN,
            "extensions/platform/windows/rxwinsys/Clipboard\tTEST_01CREATE\tLater\tgroup",
        ),
        (
            LICENCES,
            "extensions/platform/windows/rxwinsys/Clipboard\tTEST_01CREATE\tNotRun\tplatform windows",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tDeviation 5\twithdrawn",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 56; asserts a wording",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 56; r[conv.no.such.rule]",
        ),
        // No assertions named, or named badly.
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tasserts a wording, r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 62-61; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 56 56; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 0; r[conv.error.text]",
        ),
        // A line that is not there, the method's directive, an IF whose next
        // line is no assertion, and an assertion of another test.
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 9999; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/bif/ERRORTEXT\tTEST_ERRORTEXT\tUnspecified\tassertions 55; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE\tTEST_TRACE_EXPOSE\tUnspecified\tassertions 171; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE\tTEST_TRACE_EXPOSE\tUnspecified\tassertions 1211; r[conv.error.text]",
        ),
        // A condition line that is not there, is no IF, is a DO, is in another
        // test, or is named as an assertion too; and a malformed replacement.
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tconditions 9999 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tconditions 358 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tconditions 357 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tconditions 624 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tassertions 356; conditions 356 as x; r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/keyword/TRACE_TraceObject\tTEST_TRACEOBJECT_COLLECTOR\tUnspecified\tconditions 356 r[conv.error.text]",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tDeviation 999\tnone",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tDeviation x1\tnone",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tEnvironment\trecord: corpus/suite-oracle-runs/none.txt",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tEnvironment\trecord: corpus/suite-revision.txt",
        ),
        (
            LICENCES,
            "samples/sfserver\tTEST_04_SFSERVER.REX\tEnvironment\trecord: corpus/suite-oracle-runs/samples-scclient.txt",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tFlaky\tcommon.txt: LINEOUT.testGroup/TEST_LINE_TRANSIENT",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tFlaky\tit is slow",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_SIMPLE\tFlaky\tcommon.txt: CHAROUT.testGroup/TEST_SIMPLE",
        ),
        (
            LICENCES,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tNotRun\trestrictOS line 41",
        ),
        (
            NOT_RUN,
            "regressions/bug2061_newline_misalignment\tTEST_STDOUT_NEWLINE\tNotRun\trestrictOS line 40",
        ),
        // A restrictOS whose argument is an expression and not a string
        // literal: its value, here every system but macOS, is not read.
        (
            NOT_RUN,
            "base/rexxutil/SysEventSem\tTEST_CLOSED_HANDLE\tNotRun\trestrictOS line 41",
        ),
        (
            NOT_RUN,
            "base/rexxutil/platform/unix/tilde\tTEST_TILDE\tNotRun\trestrictOS line 41",
        ),
        (
            NOT_RUN,
            "doc/rexxref/chapter7/Section4\tTEST_BEEP_EXAMPLE_7_4_6\tNotRun\ttest type UNIT_TEST",
        ),
        (
            NOT_RUN,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tNotRun\ttest type DOC_EXAMPLE_NOISE_TEST",
        ),
        (
            NOT_RUN,
            "base/bif/CHAROUT\tTEST_STDOUT_START\tNotRun\tit does not run",
        ),
        (
            NOT_RUN,
            "base/bif/CHAROUT\ttest_stdout_start\tNotRun\trestrictOS line 41",
        ),
        // An exclusion of a group that is not there, of one test, with no
        // issue, or in the licence file; and a whole-group row of another owner.
        (
            NOT_RUN,
            "extensions/sockets/NoSuchGroup\t*\tExcluded\tnot shipped (#1245)",
        ),
        (
            NOT_RUN,
            "extensions/sockets/TCPSocket\tTEST_A_READ_TIMEOUT_OF_0_HAS_ITS_DESCRIPTION\tExcluded\tnot shipped (#1245)",
        ),
        (
            NOT_RUN,
            "extensions/sockets/TCPSocket\t*\tExcluded\tnot shipped",
        ),
        (
            NOT_RUN,
            "extensions/sockets/TCPSocket\t*\tExcluded\tnot shipped (#)",
        ),
        (
            LICENCES,
            "extensions/sockets/TCPSocket\t*\tExcluded\tnot shipped (#1245)",
        ),
        (
            NOT_RUN,
            "extensions/sockets/TCPSocket\t*\tNotRun\tplatform windows",
        ),
    ];

    #[test]
    fn each_owner_check_passes_its_rows_and_fails_the_others() {
        let context = context(GROUPS);
        for (file, line) in PASSING {
            assert_eq!(
                problems(file, line, &context),
                Vec::<String>::new(),
                "{file}: {line}"
            );
        }
        for (file, line) in FAILING {
            assert!(
                !problems(file, line, &context).is_empty(),
                "passed: {file}: {line}"
            );
        }
    }

    /// A group whose restrictOS argument is not a string literal gets no
    /// derived row: what the expression admits is not read from the text.
    #[test]
    fn a_restrict_os_expression_derives_no_row() {
        let context = context(&["base/rexxutil/SysEventSem"]);
        assert_eq!(
            super::suite_rows::derived_rows(&context),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_test_with_two_rows_is_a_problem() {
        let context = context(&["extensions/platform/windows/rxwinsys/Clipboard"]);
        let line = "extensions/platform/windows/rxwinsys/Clipboard\tTEST_01CREATE\tNotRun\tplatform windows";
        let file = |lines: &[&str]| {
            let (_, rows, malformed) = parse_rows(
                NOT_RUN,
                &format!("# ootest revision 13178\n{}\n", lines.join("\n")),
            );
            assert_eq!(malformed, Vec::<String>::new());
            check_rows(&rows, &context)
        };
        assert_eq!(file(&[line]), Vec::<String>::new());
        assert_eq!(file(&[line, line]).len(), 1, "a doubled row");
    }

    #[test]
    fn an_excluded_group_with_another_row_is_a_problem() {
        let context = context(&["extensions/sockets/TCPSocket"]);
        let exclusion = "extensions/sockets/TCPSocket\t*\tExcluded\tnot shipped (#1245)";
        let test = "extensions/sockets/TCPSocket\tTEST_A_READ_TIMEOUT_OF_0_HAS_ITS_DESCRIPTION\tNotRun\ttest type DOC_EXAMPLE_NOISE_TEST";
        let (_, rows, malformed) = parse_rows(
            NOT_RUN,
            &format!("# ootest revision 13178\n{exclusion}\n{test}\n"),
        );
        assert_eq!(malformed, Vec::<String>::new());
        let problems = check_rows(&rows, &context);
        assert!(
            problems.iter().any(|problem| problem.contains("excludes")),
            "{problems:?}"
        );
    }

    #[test]
    fn a_file_without_its_revision_is_malformed() {
        let (_, _, problems) = parse_rows(
            NOT_RUN,
            "regressions/bug2061_newline_misalignment\tTEST_STDOUT_NEWLINE\tNotRun\trestrictOS line 41\n",
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
    }
}

/// The harness's own behaviour, on the groups under `tests/suite/fixtures/`
/// with the real framework copied around them.
#[path = "suite/fixtures/mod.rs"]
mod fixtures;
