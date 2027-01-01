//! ooTest's classic-API groups on `rexx`, through the `testbinaries/` libraries compiled by
//! `scripts/build-testbinaries.sh` against this workspace's `librexx.so.4` and
//! `librexxapi.so.4`. Each run has a private `REXX_API_DIR` and stops its daemon after. `rxapi`
//! and `rxsubcom` are the `correxxt-rxapi` binaries beside `rexx`, which a workspace build makes.

use correxxt_inventory::errors::expand;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "support/api_socket.rs"]
mod api_socket;
#[path = "support/bounded.rs"]
mod bounded;
#[path = "../../capi-rxapi/tests/support/cdylibs.rs"]
mod cdylibs;
#[path = "support/guide.rs"]
mod guide;
#[path = "../../capi-rxapi/tests/support/names.rs"]
mod names;
#[path = "support/system_name.rs"]
mod system_name;

const REXX: &str = env!("CARGO_BIN_EXE_rexx");

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// This test's directory under cargo's target, which each run overwrites.
fn scratch() -> &'static Path {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static SCRATCH: OnceLock<PathBuf> = OnceLock::new();
    SCRATCH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("classic-api");
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        dir
    })
}

#[test]
fn concurrent_library_staging_preserves_the_source() {
    let dir = scratch().join(format!("stage-fixture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the fixture directory");
    let source = dir.join("source");
    let destination = dir.join("destination");
    let bytes = b"library fixture bytes";
    std::fs::write(&source, bytes).expect("the fixture source");

    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            let (start, source, destination) = (&start, &source, &destination);
            scope.spawn(move || {
                start.wait();
                for _ in 0..8 {
                    cdylibs::stage_library(source, destination).expect("the fixture stages");
                }
            });
        }
    });
    assert_eq!(std::fs::read(&source).expect("the source exists"), bytes);
    assert_eq!(
        std::fs::read(&destination).expect("the staged file exists"),
        bytes
    );
    assert_eq!(
        std::fs::read_dir(&dir)
            .expect("the fixture directory")
            .count(),
        2
    );
    std::fs::remove_dir_all(dir).expect("the fixture directory is removable");
}

/// The directory holding `rexx`, `rxapi` and `rxsubcom`.
fn bin_dir() -> PathBuf {
    let dir = Path::new(REXX).parent().expect("rexx has a directory");
    for name in ["rxapi", "rxsubcom"] {
        assert!(
            dir.join(name).is_file(),
            "{name} is not beside rexx; build the workspace's binaries first"
        );
    }
    dir.to_path_buf()
}

/// Runs `scripts/build-testbinaries.sh` with the shared objects cargo built, into `out`, with
/// `extra` arguments, and fails the test when it does.
fn run_build_testbinaries(out: &Path, extra: &[&str]) {
    let deps = cdylibs::libs_dir(scratch());
    let output = Command::new(repository().join("scripts/build-testbinaries.sh"))
        .arg("--libs")
        .arg(&deps)
        .arg("--out")
        .arg(out)
        .args(extra)
        .output()
        .expect("the build script runs");
    assert!(
        output.status.success(),
        "build-testbinaries.sh failed:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Staging into a directory that already holds the libraries never leaves a name of either
/// library missing, so a driver linking there while another test restages finds both, even
/// where `ln -sf` removes the old link before it makes the new one (as some do). The `ln` on
/// the script's path here is one of those, with a pause in between. It restages through
/// `build-testbinaries.sh` alone: `build-extensions.sh` stages with the same `api_stage`.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "this polls a real process's directory"
)]
fn restaging_keeps_every_library_name_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch().join(format!("restage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let tools = dir.join("tools");
    std::fs::create_dir_all(&tools).expect("a directory for the slow ln");
    let ln = tools.join("ln");
    std::fs::write(
        &ln,
        "#!/bin/sh\nfor last; do :; done\nrm -f \"$last\"\nsleep 0.3\nPATH=$REAL_PATH exec ln \"$@\"\n",
    )
    .expect("the slow ln");
    std::fs::set_permissions(&ln, std::fs::Permissions::from_mode(0o755))
        .expect("the slow ln is executable");
    let out = dir.join("staged");
    run_build_testbinaries(&out, &["--stage-only"]);
    // The script leaves an unchanged library alone, so each is one byte longer than its source.
    for library in ["librexx", "librexxapi"] {
        let name = format!("{library}{}", std::env::consts::DLL_SUFFIX);
        let mut staged = std::fs::OpenOptions::new()
            .append(true)
            .open(out.join(name))
            .expect("the staged library opens");
        std::io::Write::write_all(&mut staged, b"x").expect("the staged library takes a byte");
    }

    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut search = OsString::from(&tools);
    search.push(":");
    search.push(&path);
    let mut restage = Command::new(repository().join("scripts/build-testbinaries.sh"))
        .arg("--libs")
        .arg(cdylibs::libs_dir(scratch()))
        .arg("--out")
        .arg(&out)
        .arg("--stage-only")
        .env("PATH", search)
        .env("REAL_PATH", &path)
        .stdout(Stdio::null())
        .spawn()
        .expect("the build script runs");
    // Every name the script stages: each library's unversioned name and the versioned one it
    // links to, spelled as `api-flags.sh` spells them on this platform.
    let names: Vec<(String, String)> = ["librexx", "librexxapi"]
        .into_iter()
        .map(|library| {
            let versioned = if cfg!(target_vendor = "apple") {
                format!("{library}.4.dylib")
            } else {
                format!("{library}.so.4")
            };
            (
                format!("{library}{}", std::env::consts::DLL_SUFFIX),
                versioned,
            )
        })
        .collect();
    let mut missing = BTreeSet::new();
    let status = loop {
        for name in names
            .iter()
            .flat_map(|(plain, versioned)| [plain, versioned])
        {
            if std::fs::metadata(out.join(name)).is_err() {
                missing.insert(name.clone());
            }
        }
        if let Some(status) = restage.try_wait().expect("the build script is waited for") {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    assert!(status.success(), "{status:?}");
    assert_eq!(missing, BTreeSet::new());
    for (name, _) in &names {
        assert!(
            std::fs::metadata(out.join(name)).is_ok(),
            "{name} after restaging"
        );
    }
    std::fs::remove_dir_all(dir).expect("the fixture directory is removable");
}

/// Staging libraries that are in the directory already replaces neither, so a driver that links
/// there while another test process stages the same ones reads files that nothing renames.
#[test]
fn staging_the_same_libraries_again_replaces_neither() {
    use std::os::unix::fs::MetadataExt;
    let dir = scratch().join(format!("stage-again-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory for the libraries");
    let inodes = || {
        run_build_testbinaries(&dir, &["--stage-only"]);
        ["librexx", "librexxapi"].map(|library| {
            let name = format!("{library}{}", std::env::consts::DLL_SUFFIX);
            let link = std::fs::symlink_metadata(dir.join(&name)).expect("the link is there");
            let file = std::fs::metadata(dir.join(&name)).expect("the library is there");
            (link.ino(), file.ino())
        })
    };
    let first = inodes();
    assert_eq!(inodes(), first);
    std::fs::remove_dir_all(&dir).expect("the libraries' directory is removable");
}

/// A directory holding only this workspace's `librexx.so.4` and `librexxapi.so.4`, staged once
/// from the shared objects cargo built. It needs no upstream source, so the drivers this
/// repository owns link against it.
fn staged() -> &'static Path {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static STAGED: OnceLock<PathBuf> = OnceLock::new();
    STAGED.get_or_init(|| {
        let out = scratch().join("staged");
        run_build_testbinaries(&out, &["--stage-only"]);
        out
    })
}

/// The compiled upstream test libraries, built once from the shared objects cargo built.
/// Needs the `third_party/ooRexx` sources.
fn testbinaries() -> &'static Path {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let out = scratch().join("testbinaries");
        run_build_testbinaries(&out, &[]);
        out
    })
}

/// `hostemu` and `orxncurses`, built once by `scripts/build-extensions.sh` from the shared
/// objects cargo built.
fn extensions() -> &'static Path {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let deps = cdylibs::libs_dir(scratch());
        let out = scratch().join("extensions");
        let output = Command::new(repository().join("scripts/build-extensions.sh"))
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

/// The library search path a run gets: the compiled test libraries where `with_testbinaries`,
/// and otherwise none. The framework's own `rxregexp.cls` and `rxregexp` are this crate's.
fn library_path(with_testbinaries: bool) -> OsString {
    let mut directories = Vec::new();
    if with_testbinaries {
        directories.push(testbinaries().to_path_buf());
    }
    std::env::join_paths(directories).expect("a library path")
}

/// `rexx` running `arguments` from `cwd` against the service in `api`, with `library_path`.
fn rexx(arguments: &[&str], cwd: &Path, api: &Path, library_path: OsString) -> Command {
    rexx_within("600", arguments, cwd, api, library_path)
}

/// [`rexx`], killed once it has run for `seconds`.
fn rexx_within(
    seconds: &str,
    arguments: &[&str],
    cwd: &Path,
    api: &Path,
    library_path: OsString,
) -> Command {
    // The test drivers (`rexxinstance`) after `rexx`'s own directory.
    let path = std::env::join_paths([bin_dir(), testbinaries().to_path_buf()].into_iter().chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("a PATH");
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command
        .args(["-k", "5", seconds])
        .arg(REXX)
        .args(arguments)
        .current_dir(cwd)
        .env("REXX_API_DIR", api)
        .env("LD_LIBRARY_PATH", library_path)
        .env("PATH", path)
        .env_remove("RXQUEUESESSION")
        .env_remove("RXQUEUE")
        .stdin(Stdio::null());
    command
}

fn stop_service(api: &Path) {
    let _ = Command::new(bin_dir().join("rxapi"))
        .arg("--stop")
        .env("REXX_API_DIR", api)
        .output();
}

/// A group's outcome: how many tests ran, how many assertions they made, and which failed or
/// errored.
struct Outcome {
    ran: usize,
    assertions: usize,
    failed: BTreeSet<String>,
    stdout: String,
}

fn count(stdout: &str, label: &str) -> usize {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix(label))
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or_else(|| panic!("no {label} line:\n{stdout}"))
}

/// The tests a group run leaves out, as the group, the test and the reason.
const NOT_RUN: &[(&str, &str, &str)] = &[(
    "streamSocketClass",
    "TEST_SMTP_CONNECT",
    "Deviation 219: an SMTP session's localhost is the host's name, not a HostInfo, so the \
     test's NAME raises 97.1 before it connects; the server activity it started then waits in \
     accept and the program never ends",
)];

/// Renames the method `test` in the copied group file `group_file`, so the framework does not
/// count it a test; it must be defined there once.
fn leave_out(group_file: &Path, test: &str, reason: &str) {
    let text = std::fs::read_to_string(group_file).expect("the copied group file");
    let method = format!("::method {test}");
    let mut found = 0;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.trim().eq_ignore_ascii_case(&method) {
                found += 1;
                format!("::method SKIPPED_{test}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    assert_eq!(
        found,
        1,
        "{test}, left out for {reason}, is not defined once in {}",
        group_file.display()
    );
    std::fs::write(group_file, lines.join("\n")).expect("the copied group file is writable");
}

/// Runs `group` of `dir` through `testOORexx.rex`, from a fresh copy of the framework and the
/// group's directory, with `library_path`, leaving out the tests [`NOT_RUN`] names.
fn run_group(dir: &str, group: &str, library_path: OsString) -> Outcome {
    run_group_in(dir, group, library_path, &[])
}

/// One work directory per group invocation and a separate, short service path.
fn group_directories(root: &Path, group: &str) -> (PathBuf, PathBuf) {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let run = loop {
        let seq = RUNS.fetch_add(1, Ordering::Relaxed);
        let run = root.join(format!("run-{group}-{}-{seq}", std::process::id()));
        match std::fs::create_dir(&run) {
            Ok(()) => break run,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("creating {}: {error}", run.display()),
        }
    };
    // An overlong socket path makes rxapi fall back to the shared service.
    let api = api_socket::api_dir(&run);
    (run, api)
}

#[test]
fn repeated_group_runs_get_distinct_work_and_service_directories() {
    use std::os::unix::net::SocketAddr;

    let root = scratch().join(format!(
        "{}-{}",
        "long-scratch-path-".repeat(8),
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("long scratch root");
    let (first_run, first_api) = group_directories(&root, "ProcessInvocation");
    let (second_run, second_api) = group_directories(&root, "ProcessInvocation");
    assert_ne!(first_run, second_run);
    assert_ne!(first_api, second_api);
    for (run, api) in [(first_run, first_api), (second_run, second_api)] {
        assert!(run.is_dir());
        assert!(SocketAddr::from_pathname(api.join("rxapi.2.sock")).is_ok());
        api_socket::end_api_dir(&run);
    }
    std::fs::remove_dir_all(root).expect("remove group test fixture");
}

/// [`run_group`] with `env` added to the run's environment.
fn run_group_in(dir: &str, group: &str, library_path: OsString, env: &[(&str, &Path)]) -> Outcome {
    run_edited_group(dir, group, library_path, env, |_| {})
}

/// [`run_group_in`] with the copy of the group's file that is run handed to `edit` first.
fn run_edited_group(
    dir: &str,
    group: &str,
    library_path: OsString,
    env: &[(&str, &Path)],
    edit: impl Fn(&Path),
) -> Outcome {
    let ootest = repository().join("ootest");
    let (run, api) = group_directories(scratch(), group);
    std::fs::create_dir_all(run.join("ooRexx").join(dir)).expect("the run directory");
    let copy = |from: &Path, to: &Path| {
        let status = Command::new("cp")
            .arg("-r")
            .arg(from)
            .arg(to)
            .status()
            .expect("cp runs");
        assert!(status.success(), "cp {} {}", from.display(), to.display());
    };
    copy(&ootest.join("framework"), &run.join("framework"));
    copy(
        &ootest.join("ooRexx").join(dir),
        &run.join("ooRexx").join(dir).join(".."),
    );
    for file in ["testOORexx.rex", "worker.rex", "ooTest.frm"] {
        copy(&ootest.join(file), &run);
    }
    let group_file = format!("ooRexx/{dir}/{group}.testGroup");
    for (_, test, reason) in NOT_RUN.iter().filter(|(of, ..)| *of == group) {
        leave_out(&run.join(&group_file), test, reason);
    }
    edit(&run.join(&group_file));
    let mut command = rexx(
        &["testOORexx.rex", "-f", &group_file, "-U", "-V", "2"],
        &run,
        &api,
        library_path,
    );
    command.envs(env.iter().copied());
    let output = command.output();
    stop_service(&api);
    api_socket::end_api_dir(&run);
    let _ = std::fs::remove_dir_all(&run);
    // A run that has printed its summary can still be waiting for an activity a test left behind.
    let output = bounded::ended_on_its_own(output.expect("rexx runs"), group);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        stdout.contains("Tests ran:"),
        "no summary:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut failed = BTreeSet::new();
    let mut in_detail = false;
    for line in stdout.lines() {
        if line.starts_with("[failure]") || line.starts_with("[error]") {
            in_detail = true;
        } else if in_detail && let Some(test) = line.trim().strip_prefix("Test:") {
            failed.insert(test.trim().to_owned());
            in_detail = false;
        }
    }
    Outcome {
        ran: count(&stdout, "Tests ran:"),
        assertions: count(&stdout, "Assertions:"),
        failed,
        stdout,
    }
}

/// One run of the CLASSIC group, which every check below reads.
#[test]
fn the_classic_group_passes() {
    let classic = run_group("API/classic", "CLASSIC", library_path(true));
    the_classic_queue_memory_and_macrospace_tests_pass(&classic);
    the_classic_function_and_subcommand_tests_pass(&classic);
    the_whole_classic_group_passes(&classic);
}

fn assert_pass(outcome: &Outcome, tests: &[&str]) {
    let failing: Vec<&&str> = tests
        .iter()
        .filter(|test| outcome.failed.contains(**test))
        .collect();
    assert!(
        failing.is_empty() && outcome.ran >= tests.len(),
        "{failing:?} failed of {} run:\n{}",
        outcome.ran,
        outcome.stdout
    );
}

/// Queues, memory and the macrospace through `orxclassic`'s methods, which call `librexxapi`.
fn the_classic_queue_memory_and_macrospace_tests_pass(classic: &Outcome) {
    assert_pass(
        classic,
        &[
            "TEST_01_CREATE_QUEUE",
            "TEST_02_OPEN_QUEUE",
            "TEST_03_QUEUE_EXISTS",
            "TEST_04_DELETE_QUEUE",
            "TEST_05_QUERY_QUEUE",
            "TEST_06_ADD_QUEUE_1",
            "TEST_07_QUERY_QUEUE_2",
            "TEST_08_PULLFROM_QUEUE_1",
            "TEST_09_CLEAR_QUEUE",
            "TEST_10_PULLFROM_QUEUE_2",
            "TEST_11_DELETE_QUEUE",
            "TEST_20_ALLOCATEFREE_MEMORY",
            "TEST_70_MACROSPACE",
            "TEST_71_MACROSPACE",
            "TEST_72_MACROSPACE",
            "TEST_73_MACROSPACE",
            "TEST_74_MACROSPACE",
            "TEST_75_MACROSPACE",
            "TEST_76_MACROSPACE",
        ],
    );
}

/// `RxFuncAdd` of a C library, a classic function calling the registration API from inside the
/// interpreter, an entry point registered from C and called from Rexx, and registered `Dll` and
/// `Exe` subcommand environments.
fn the_classic_function_and_subcommand_tests_pass(classic: &Outcome) {
    assert_pass(
        classic,
        &[
            "TEST_50_EXTERNALFUNCTION",
            "TEST_51_EXTERNALFUNCTION",
            "TEST_52_EXTERNALFUNCTION",
            "TEST_53_EXTERNALFUNCTION",
            "TEST_54_EXTERNALFUNCTION",
            "TEST_56_EXTERNALFUNCTION",
            "TEST_60_SUBCOM",
            "TEST_61_SUBCOM",
            "TEST_62_SUBCOM",
            "TEST_63_SUBCOM",
            "TEST_77_FUNCTION",
        ],
    );
}

/// The whole CLASSIC group, its variable-pool tests included: `RexxVariablePool` from a routine
/// reaches its caller's variables (set, fetch and drop, direct and symbolic, the private names
/// and `RXSHV_NEXTV`), and from a method answers `RXSHV_NOAVL`.
fn the_whole_classic_group_passes(outcome: &Outcome) {
    assert!(
        outcome.failed.is_empty() && outcome.ran == 77,
        "{:?} failed of {} run:\n{}",
        outcome.failed,
        outcome.ran,
        outcome.stdout
    );
}

/// `RexxCallBack` from a classic function runs a label of its caller as an internal function:
/// results, arguments, shared variables, `SIGL`, nesting, and a condition or `EXIT` in the
/// label ending the external function.
#[test]
fn the_rexx_call_back_group_passes() {
    let outcome = run_group("API/classic", "RexxCallBack", library_path(true));
    assert!(
        outcome.failed.is_empty() && outcome.ran == 19,
        "{:?} failed of {} run:\n{}",
        outcome.failed,
        outcome.ran,
        outcome.stdout
    );
}

/// `rxsubcom LOAD` loads `orxclassic1` and finds its handler, so the group's `haveLibrary` tests
/// run their bodies: more assertions than the same group makes without the library to load.
#[test]
fn the_rxsubcom_group_runs_its_library_tests() {
    let with = run_group("utilities/rxsubcom", "rxsubcom", library_path(true));
    assert!(
        with.failed.is_empty(),
        "{:?}:\n{}",
        with.failed,
        with.stdout
    );
    let without = run_group("utilities/rxsubcom", "rxsubcom", library_path(false));
    assert!(
        without.failed.is_empty(),
        "{:?}:\n{}",
        without.failed,
        without.stdout
    );
    assert!(
        with.assertions > without.assertions,
        "{} assertions with the library, {} without",
        with.assertions,
        without.assertions
    );
}

/// Review Focus 3: a classic function answering non-zero raises 40.1, blaming the routine as the
/// oracle does.
#[test]
fn a_failing_classic_function_raises_40_1() {
    let work = scratch().join("failing");
    std::fs::create_dir_all(&work).expect("a work directory");
    std::fs::write(
        work.join("program.rex"),
        "say rxfuncadd('TestCallBack', 'orxclassic1', 'TestCallBack')\n\
         x = TestCallBack()\n",
    )
    .expect("the program is written");
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let output = rexx(&["program.rex"], &work, &api, library_path(true))
        .output()
        .expect("rexx runs");
    stop_service(&api);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n");
    assert_eq!(output.status.code(), Some(216), "{stderr}");
    assert_eq!(
        stderr.lines().next(),
        Some(expand("       *-* ⟨101.21¦TESTCALLBACK⟩").as_str()),
        "{stderr}"
    );
    assert!(
        stderr.ends_with(&expand("Error 40.1:  ⟨40.1¦TESTCALLBACK⟩\n")),
        "{stderr}"
    );
}

/// A classic function called while another activity runs, from that activity and from the
/// first: each call reads the queue name through `.local`'s `STDQUE`, Rexx that runs nested in
/// the call, and both answer. A `REPLY` thread that calls one before `Terminate` is case 2 of
/// `detach_root_terminate`.
#[test]
fn a_classic_function_answers_while_another_activity_runs() {
    let stdout = run_program(
        "classic-beside-reply",
        "call rxfuncadd 'MyTestExtFunc', 'orxclassic1', 'MyTestExtFunc'\n\
         .s~new~go\n\
         say 'first' MyTestExtFunc()\n\
         call syssleep 0.3\n\
         exit\n\
         ::class s\n\
         ::method go\n\
         reply\n\
         call syssleep 0.1\n\
         say 'replied' MyTestExtFunc()\n",
        &[],
    );
    assert_eq!(stdout, "first 0\nreplied 0\n");
}

/// A classic function's lookup that an `RxFuncDrop` overtakes is not kept: once the drop has
/// returned, a call does not reach the dropped function. With the daemon stopped, main's first
/// call of `ZZDROPPED`, registered from C so that nothing has looked it up yet, waits on its macro
/// search while a started activity runs one long clause, a product of numbers of as many digits as
/// main found to take a second. During that clause, which main's call waits for, the daemon
/// answers and is stopped again. Main's lookup of the registration then waits on the stopped
/// daemon while the activity runs `RxFuncDrop`, whose request reaches the daemon after the
/// lookup's. The lookup finds the registration, the drop removes it, and neither the first
/// call nor a call after the drop runs the function.
// spec: native.threads.blocking
#[test]
fn a_lookup_overtaken_by_a_drop_is_not_kept() {
    let work = scratch().join("lookup-overtaken-by-drop");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("a work directory");
    // The daemon must take the service directory for the program to stop it.
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    std::fs::write(
        work.join("program.rex"),
        r#".local~phase = 0
digits = 2000
do until time('E') > 1
  digits = digits * 2
  numeric digits digits
  factor = copies(7, digits)
  call time 'R'
  product = factor * factor
end
numeric digits
say 'registered' .reg~new~register('ZZDROPPED', 'orxclassic1', 'MyTestExtFunc')
d = .dropper~new~start('run', digits)
'kill -STOP $(cat "$REXX_API_DIR"/rxapi.*.lock)'
.local~phase = 1
call try 'first'
say 'dropped' d~result
call try 'second'
exit
try:
  signal on syntax name caught
  say arg(1) ZZDROPPED()
  return
caught:
  say arg(1) condition('o')~code
  return
::class reg
::method register external "LIBRARY orxclassic TestRegisterFunctionDll"
::class dropper
::method run
  use arg digits
  numeric digits digits
  factor = copies(7, digits)
  do until .phase = 1
  end
  call time 'R'
  do until time('E') > 0.3
  end
  '(sleep 0.2; kill -CONT $(cat "$REXX_API_DIR"/rxapi.*.lock); sleep 0.3;',
    'kill -STOP $(cat "$REXX_API_DIR"/rxapi.*.lock)) >/dev/null 2>&1 &'
  product = factor * factor
  call time 'R'
  do until time('E') > 0.3
  end
  '(sleep 1; kill -CONT $(cat "$REXX_API_DIR"/rxapi.*.lock)) >/dev/null 2>&1 &'
  return rxfuncdrop('ZZDROPPED')
"#,
    )
    .expect("the program is written");
    let output = rexx(&["program.rex"], &work, &api, library_path(true))
        .output()
        .expect("rexx runs");
    stop_service(&api);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "registered 0\nfirst 43.1\ndropped 0\nsecond 43.1\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs `program` as `program.rex` in a fresh directory `name` holding `files`, with the
/// compiled test libraries, against a private service it stops after. Its stdout.
fn run_program(name: &str, program: &str, files: &[(&str, &str)]) -> String {
    run_program_then(name, program, files, |_| {})
}

/// [`run_program`], calling `after` with the service directory once the program has ended and
/// before the service is stopped.
fn run_program_then(
    name: &str,
    program: &str,
    files: &[(&str, &str)],
    after: impl FnOnce(&Path),
) -> String {
    run_program_then_within("600", name, program, files, after)
}

/// [`run_program`], the run killed once it has run for `seconds`.
fn run_program_within(seconds: &str, name: &str, program: &str, files: &[(&str, &str)]) -> String {
    run_program_then_within(seconds, name, program, files, |_| {})
}

/// [`run_program_then`], the run killed once it has run for `seconds`.
fn run_program_then_within(
    seconds: &str,
    name: &str,
    program: &str,
    files: &[(&str, &str)],
    after: impl FnOnce(&Path),
) -> String {
    let work = scratch().join(name);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("a work directory");
    std::fs::write(work.join("program.rex"), program).expect("the program is written");
    for (file, text) in files {
        std::fs::write(work.join(file), text).expect("a file is written");
    }
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let output = rexx_within(seconds, &["program.rex"], &work, &api, library_path(true))
        .output()
        .expect("rexx runs");
    after(&api);
    stop_service(&api);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A program run reaches the service in its own private directory, whose length does not depend on
/// the work directory's: under a work directory with a long name the daemon's socket is in the
/// run's service directory, where a directory derived from the work directory would be too long
/// for a socket and refused.
#[test]
fn a_program_run_reaches_the_service_in_its_own_directory() {
    let name = "a-run-whose-name-alone-is-longer-than-a-unix-socket-path-may-be-".repeat(2);
    let mut socket = None;
    let stdout = run_program_then(
        &name,
        // The queue is left for the service to hold, so it is still running when `after` looks.
        "say rxqueue('create', 'ISSUE1811')\n",
        &[],
        |api| socket = Some(api.join("rxapi.2.sock").exists()),
    );
    assert_eq!(stdout, "ISSUE1811\n");
    assert_eq!(socket, Some(true));
}

/// The two programs of the group-signal tests and the tester class `main.rex` requires, written
/// into `work`: `main.rex ID` starts `inner.rex ID` through `RexxStart` on an activity of its own
/// and runs `main_command` (each `ID` substituted); `inner.rex` runs `touch inner.ID; sleep 30`.
/// Each traps `HALT`, and `main.rex` says how its command and the inner program ended.
fn write_group_signal_programs(work: &Path, before_command: &str, main_command: &str) {
    let tester =
        std::fs::read_to_string(repository().join("ootest/ooRexx/API/oo/INVOCATIONTester.cls"))
            .expect("INVOCATIONTester.cls");
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).expect("a work directory");
    let main = format!(
        "signal on halt\nparse arg id\n\
         a = .InvocationTester~new~start('callRexxStart', 'inner.rex', .array~of(id))\n\
         {before_command}'{main_command}'\nsay 'outer missed' rc a~result\nexit\n\
         halt: say 'outer halted' a~result\n::requires 'INVOCATIONTester.cls'\n"
    );
    for (file, text) in [
        ("main.rex", main.as_str()),
        (
            "inner.rex",
            "signal on halt\nparse arg id\n'touch inner.'id'; sleep 30'\n\
             return 'inner missed' rc\nhalt: return 'inner halted'\n",
        ),
        ("INVOCATIONTester.cls", &tester),
    ] {
        std::fs::write(work.join(file), text).expect("a file is written");
    }
}

/// `rexx main.rex id` in `work`, a process group of its own, its standard output in `out`.
fn start_group_signal_run(work: &Path, api: &Path, id: &str, out: &Path) -> std::process::Child {
    Command::new(REXX)
        .args(["main.rex", id])
        .current_dir(work)
        .env("REXX_API_DIR", api)
        .env("LD_LIBRARY_PATH", library_path(true))
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(out).expect("the output file"))
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("rexx starts")
}

/// Waits until every one of `files` exists, or `deadline` has passed since `began`.
#[expect(
    clippy::disallowed_methods,
    reason = "this waits on real processes' marker files"
)]
fn wait_for_files(files: &[PathBuf], began: std::time::Instant, deadline: std::time::Duration) {
    while !files.iter().all(|file| file.exists()) && began.elapsed() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// SIGINT to `child`'s process group, as a terminal's Ctrl-C sends it; a kill where it fails.
fn interrupt_group(child: &mut std::process::Child) {
    let group = format!("-{}", child.id());
    let sent = Command::new("kill")
        .args(["-INT", "--", &group])
        .status()
        .is_ok_and(|status| status.success());
    if !sent {
        let _ = child.kill();
    }
}

/// Waits for `child` to end, killing it after `deadline`; whether it ended before the kill.
#[expect(clippy::disallowed_methods, reason = "this waits on a real process")]
fn finish(child: &mut std::process::Child, deadline: std::time::Duration) -> bool {
    let began = std::time::Instant::now();
    let mut ended = false;
    while !ended && began.elapsed() < deadline {
        ended = child.try_wait().ok().flatten().is_some();
        if !ended {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    ended
}

/// Queue item 4: two interpreters in one process, `rexx` and one an extension starts with
/// `RexxStart`, each wait on a command when the process group takes a SIGINT, as a terminal's
/// Ctrl-C sends it. The kernel hands the process's signal to one of its threads, often not the
/// one waiting on the inner command, and that command's child ends at once; the inner command's
/// clause is halted all the same, never run on past. The miss is a race the thread the signal
/// went to loses when it is slow to run its handler, so the runs go in batches beside threads
/// that keep every CPU busy.
///
/// Each command writes a marker before it sleeps, and a run's signal is sent once both of its
/// markers exist. The earlier form sent the signals one after another with a fixed 300 ms pause
/// each, so under load a batch's last runs were signalled after their 10-second `sleep` had
/// ended; traced, the halt was posted to both interpreters 10.1 s after the outer command's spawn,
/// which then reads as `outer missed 0`.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "this test times and loads real runs"
)]
fn a_group_signal_halts_both_interpreters_waiting_on_commands() {
    const BATCHES: usize = 4;
    const AT_ONCE: usize = 30;
    let work = scratch().join("group-signal");
    write_group_signal_programs(&work, "", "touch outer.'id'; sleep 30");
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cpus = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let busy: Vec<_> = (0..cpus + cpus / 2)
        .map(|_| {
            let stop = std::sync::Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            })
        })
        .collect();
    let deadline = std::time::Duration::from_secs(60);
    let mut wrong = Vec::new();
    for batch in 0..BATCHES {
        let runs: Vec<_> = (0..AT_ONCE)
            .map(|at| {
                let id = format!("{batch}-{at}");
                let out = work.join(format!("out.{id}"));
                let child = start_group_signal_run(&work, &api, &id, &out);
                (id, out, child, std::time::Instant::now())
            })
            .collect();
        let signalled: Vec<_> = runs
            .into_iter()
            .map(|(id, out, mut child, began)| {
                let markers = [
                    work.join(format!("inner.{id}")),
                    work.join(format!("outer.{id}")),
                ];
                wait_for_files(&markers, began, deadline);
                interrupt_group(&mut child);
                (id, out, child)
            })
            .collect();
        for (id, out, mut child) in signalled {
            let ended = finish(&mut child, deadline);
            let stdout = std::fs::read_to_string(&out).unwrap_or_default();
            if !ended {
                wrong.push(format!("{id}: killed after {deadline:?}: {stdout:?}"));
            } else if stdout != "outer halted inner halted\n" {
                wrong.push(format!("{id}: {stdout:?}"));
            }
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for thread in busy {
        thread.join().expect("a busy thread");
    }
    stop_service(&api);
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{wrong:#?}",
        wrong.len(),
        BATCHES * AT_ONCE
    );
}

/// A group SIGINT that arrives while the inner interpreter waits on its command and the outer
/// one runs clauses before issuing its own: the halt reaches the outer interpreter at its next
/// clause, before any command is spawned, and the inner command's clause is halted. The outer
/// program loops until halted, so the order is fixed: no marker of an outer command may exist.
#[test]
#[expect(clippy::disallowed_methods, reason = "this test times real runs")]
fn a_group_signal_before_the_outer_command_halts_both_interpreters() {
    let work = scratch().join("group-signal-before");
    write_group_signal_programs(
        &work,
        "do while \\ SysFileExists('inner.'id); call SysSleep 0.01; end\n\
         call lineout 'ready.'id, 'x'; call lineout 'ready.'id\n\
         do forever; nop; end\n",
        "touch outer.'id'; sleep 30",
    );
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let deadline = std::time::Duration::from_secs(60);
    for id in ["a", "b", "c"] {
        let out = work.join(format!("out.{id}"));
        let mut child = start_group_signal_run(&work, &api, id, &out);
        wait_for_files(
            &[work.join(format!("ready.{id}"))],
            std::time::Instant::now(),
            deadline,
        );
        interrupt_group(&mut child);
        let ended = finish(&mut child, deadline);
        let stdout = std::fs::read_to_string(&out).unwrap_or_default();
        assert!(ended, "{id}: killed after {deadline:?}: {stdout:?}");
        assert_eq!(stdout, "outer halted inner halted\n", "{id}");
        assert!(!work.join(format!("outer.{id}")).exists(), "{id}");
    }
    stop_service(&api);
}

/// A macro an extension adds or drops through the C API reaches a call site that resolved the
/// name before: the site does not keep its earlier resolution. Matches the oracle.
#[test]
fn a_macrospace_change_through_the_c_api_reaches_a_resolved_call_site() {
    let stdout = run_program(
        "macro-generation",
        "m = .M~new\n\
         do i = 1 to 3\n\
         \x20 if i = 2 then say 'add' m~add('FOO', 'macro.rex', 1)\n\
         \x20 if i = 3 then say 'drop' m~drop('FOO')\n\
         \x20 say foo()\n\
         end\n\
         ::class M\n\
         ::method add external \"LIBRARY orxclassic TestAddMacro\"\n\
         ::method drop external \"LIBRARY orxclassic TestDropMacro\"\n",
        &[
            ("foo.rex", "return 'file'\n"),
            ("macro.rex", "return 'macro'\n"),
        ],
    );
    assert_eq!(stdout, "file\nadd 0\nmacro\ndrop 0\nfile\n");
}

/// The C API and the program see one session queue: an extension's query and pull find a line
/// the program queued while the interpreter held the queue in process, and the program pulls a
/// line the extension added. Matches the oracle.
#[test]
fn the_c_api_and_the_program_share_the_session_queue() {
    let stdout = run_program(
        "session-queue",
        "q = .Q~new\n\
         queue 'from rexx'\n\
         say 'count' q~count('SESSION') q~flag\n\
         say 'pull' q~pull('SESSION') q~flag\n\
         say 'add' q~add('SESSION', 'from c', 0) queued()\n\
         parse pull line; say 'line' line\n\
         ::class Q\n\
         ::attribute flag get\n\
         ::method count external \"LIBRARY orxclassic TestQueryQueue\"\n\
         ::method pull external \"LIBRARY orxclassic TestPullFromQueue\"\n\
         ::method add external \"LIBRARY orxclassic TestAddQueue\"\n",
        &[],
    );
    assert_eq!(
        stdout,
        "count 0 1\npull 0 from rexx\nadd 0 1\nline from c\n"
    );
}

/// `RexxStart` in process (`RexxStart`, an extension's native method calling it) and from the
/// `rexxinstance` driver (`ProcessRexxStart`): arguments, an omitted one, the call type, the
/// initial environment, a classic subcommand handler using the variable pool, a syntax
/// error's negated number, and every system exit, registered in the process or from a library.
/// The oracle's counts: `RexxStart` 20 tests and 60 assertions, `ProcessRexxStart` 20 and 59,
/// none failing.
#[test]
fn rexx_start_runs_programs_in_process_and_from_a_driver() {
    for (group, assertions) in [("RexxStart", 60), ("ProcessRexxStart", 59)] {
        let outcome = run_group("API/oo", group, library_path(true));
        assert!(
            outcome.failed.is_empty() && outcome.ran == 20 && outcome.assertions == assertions,
            "{group}: {:?} failed, {} ran, {} assertions:\n{}",
            outcome.failed,
            outcome.ran,
            outcome.assertions,
            outcome.stdout
        );
    }
}

/// Review Focus 2: `RexxStart` called twice in one process, then from two activities at once,
/// each in an interpreter of its own. Matches the oracle.
#[test]
fn rexx_start_runs_twice_and_from_two_activities_at_once() {
    let tester =
        std::fs::read_to_string(repository().join("ootest/ooRexx/API/oo/INVOCATIONTester.cls"))
            .expect("INVOCATIONTester.cls");
    let stdout = run_program(
        "rexx-start-twice",
        "say .InvocationTester~new~callRexxStart('calc.rex', .array~of(5))\n\
         say .InvocationTester~new~callRexxStart('calc.rex', .array~of(6))\n\
         a = .InvocationTester~new~start('callRexxStart', 'calc.rex', .array~of(3))\n\
         b = .InvocationTester~new~start('callRexxStart', 'calc.rex', .array~of(4))\n\
         say a~result b~result\n\
         ::requires 'INVOCATIONTester.cls'\n",
        &[
            ("calc.rex", "do 100000; end\nreturn arg(1) * 2 arg()\n"),
            ("INVOCATIONTester.cls", &tester),
        ],
    );
    assert_eq!(stdout, "10 1\n12 1\n6 1 8 1\n");
}

/// The instance API from an extension's native method (`INVOCATION`, a second instance nested in
/// the running one) and from the `rexxinstance` driver (`ProcessInvocation`): an instance
/// created, a program called through its thread context with arguments, its result or its
/// condition decoded, and the instance terminated; the call type, the initial environment,
/// direct, redirecting and registered command environments, a classic subcommand handler, the
/// instance's own search path and extensions, and every system exit, as context exits and as
/// registered ones; and `Terminate` after the creating thread detached, from that thread or from
/// one never attached (`detach_root_terminate`), and a context exit's `Throw`
/// (`TestContextExitThrow`, spec: native.calls.throw.exit). The oracle's counts: `INVOCATION` 56 tests and 309 assertions,
/// `ProcessInvocation` 61 and 298, with no failure. `TestLoadLibrary` loads
/// `rxmath`, which this crate runs in Rust. `TestTerminateOnOtherThreadUninitWaitsForGuard` fails
/// here and makes neither of its two assertions: the uninit method it waits for sends to an
/// object of another instance, which this crate refuses (Deviation 85), so that object is never
/// marked.
#[test]
fn the_invocation_group_runs_programs_in_instances() {
    an_invocation_group_runs_programs_in_instances("INVOCATION", 56, 309, &[]);
}

#[test]
fn the_process_invocation_group_runs_programs_in_instances() {
    an_invocation_group_runs_programs_in_instances(
        "ProcessInvocation",
        61,
        296,
        &["TESTTERMINATEONOTHERTHREADUNINITWAITSFORGUARD"],
    );
}

/// `group` runs `ran` tests making `assertions` assertions, and exactly the tests `refused` fail.
fn an_invocation_group_runs_programs_in_instances(
    group: &str,
    ran: usize,
    assertions: usize,
    refused: &[&str],
) {
    let outcome = run_group("API/oo", group, library_path(true));
    let failed: Vec<&str> = outcome.failed.iter().map(String::as_str).collect();
    assert!(
        failed == refused && outcome.ran == ran && outcome.assertions == assertions,
        "{group}: {failed:?} failed, {} ran, {} assertions:\n{}",
        outcome.ran,
        outcome.assertions,
        outcome.stdout
    );
}

/// `provoke_locks`: eight threads create an instance at once, each runs a program that leaves
/// reply activities running, and terminates it, ten rounds over: every instance starts, nothing
/// hangs (the driver's watchdog exits 99) and nothing crashes.
#[test]
fn concurrent_instances_start_run_and_terminate() {
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "300"])
        .arg(testbinaries().join("provoke_locks"))
        .arg(testbinaries().join("provoke_locks.rex"))
        .args(["8", "10", "240"])
        .current_dir(scratch())
        .env("REXX_API_DIR", &api)
        .stdin(Stdio::null())
        .output()
        .expect("provoke_locks runs");
    stop_service(&api);
    let output = bounded::ended_on_its_own(output, "provoke_locks");
    assert!(
        output.status.success(),
        "{:?}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A driver from `tests/classic_api/`, compiled against the staged `librexx.so.4`.
fn driver(name: &str) -> PathBuf {
    driver_linked(name, name, &["-lrexx", "-lrexxapi"])
}

/// The driver `name` from `tests/classic_api/`, built as `out` with `flags` ending the command
/// line (`-l` options in that order), against the staged libraries and this repository's
/// `include/`, with warnings fatal. Tests that share a driver build it at the same time, in
/// threads or in processes, and one can start it while another links it, which fails with
/// ETXTBSY. So each build writes a file of its own and renames it to `out`.
fn driver_linked(name: &str, out: &str, flags: &[&str]) -> PathBuf {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/classic_api/{name}.cpp"));
    compile_driver(&source, out, flags)
}

fn compile_driver(source: &Path, out: &str, flags: &[&str]) -> PathBuf {
    static BUILDS: AtomicUsize = AtomicUsize::new(0);
    let build = BUILDS.fetch_add(1, Ordering::Relaxed);
    let linked = staged().join(format!("{out}.{}.{build}", std::process::id()));
    let out = staged().join(out);
    let api = repository().join("include");
    let output = Command::new("c++")
        .arg("-o")
        .arg(&linked)
        .arg(source)
        .arg(format!("-I{}", api.display()))
        .arg(format!("-I{}", api.join("platform/unix").display()))
        .arg(format!("-L{}", staged().display()))
        .arg(format!("-Wl,-rpath,{}", staged().display()))
        .args(["-Wall", "-Werror", "-pthread"])
        .args(flags)
        .output()
        .expect("c++ runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::rename(&linked, &out).expect("the driver is put in place");
    out
}

/// Runs the driver `name` from a directory holding `files`, with `arguments`.
fn run_driver(name: &str, files: &[(&str, &str)], arguments: &[&str]) -> std::process::Output {
    run_binary(&driver(name), name, files, arguments)
}

/// Runs `binary`, a driver, as `name` from a directory holding `files`, with `arguments`.
/// glibc's allocator fills freed blocks with a pattern (`MALLOC_PERTURB_`), so a driver reading
/// memory the interpreter freed reads that pattern rather than whatever was there before.
fn run_binary(
    binary: &Path,
    name: &str,
    files: &[(&str, &str)],
    arguments: &[&str],
) -> std::process::Output {
    run_binary_with(binary, name, files, arguments, &[], |_| {})
}

/// [`run_binary`], with `env` set, `prepare` run on the driver's directory once `files` are in
/// it, and that directory on `LD_LIBRARY_PATH`, so a library `prepare` builds there is found.
fn run_binary_with(
    binary: &Path,
    name: &str,
    files: &[(&str, &str)],
    arguments: &[&str],
    env: &[(&str, &str)],
    prepare: impl FnOnce(&Path),
) -> std::process::Output {
    let dir = scratch().join(format!("driver-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the driver's directory");
    for (file, text) in files {
        std::fs::write(dir.join(file), text).expect("a program written");
    }
    prepare(&dir);
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "60"])
        .arg(binary)
        .args(arguments)
        .current_dir(&dir)
        .env("LD_LIBRARY_PATH", &dir)
        .envs(env.iter().copied())
        .env("REXX_API_DIR", &api)
        .env("MALLOC_PERTURB_", "165")
        .stdin(Stdio::null())
        .output()
        .expect("the driver runs");
    stop_service(&api);
    output
}

#[test]
fn the_guides_cpp_host_reads_the_greeting_from_the_returned_array() {
    let page = std::fs::read_to_string(repository().join("docs/embedding.md")).expect("the guide");
    let example = guide::block(&page, "## C++ interpreter instance", "cpp");
    let source = scratch().join("greeting.cpp");
    std::fs::write(&source, example).expect("the C++ example");
    let host = compile_driver(&source, "greeting", &["-std=c++11", "-lrexx", "-lrexxapi"]);
    let output = run_binary(&host, "greeting", &[], &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"Hello, Ada\n");
}

/// How many children of the host in `mode` answer, of those `hostforks.cpp` forks.
fn answering_children(mode: &[&str]) -> String {
    // The service starts from `rxapi` on `PATH`.
    let path = std::env::join_paths([bin_dir(), "/usr/bin".into(), "/bin".into()])
        .expect("a PATH")
        .into_string()
        .expect("a PATH in UTF-8");
    let env = [("PATH", path.as_str())];
    let name = format!("hostforks-{}", mode.join("-"));
    let output = run_binary_with(&driver("hostforks"), &name, &[], mode, &env, |_| {});
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{output:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A host forks while another thread of it runs programs: each child has a timer, a connection to
/// the service and the locks it needs, and keeps the function that the host registered.
#[test]
fn a_child_forked_beside_a_running_program_runs_programs() {
    assert_eq!(answering_children(&["programs"]), "100 answered\n");
}

/// A host forks while another thread of it starts commands, which macOS does under a lock.
#[test]
fn a_child_forked_beside_a_command_starts_commands() {
    assert_eq!(answering_children(&["commands"]), "50 answered\n");
}

/// A host forks while another thread of it hashes passwords, which macOS does under a lock.
#[test]
fn a_child_forked_beside_a_password_hash_makes_hashes() {
    assert_eq!(answering_children(&["hashes"]), "50 answered\n");
}

/// A host forks while another thread's program waits to write standard output, and while one waits
/// to read standard input: the child's program uses its own.
#[test]
fn a_child_forked_beside_a_waiting_standard_stream_uses_its_own() {
    for mode in ["output", "input"] {
        assert_eq!(answering_children(&[mode]), "1 answered\n", "{mode}");
    }
}

/// A host forks while the end of another thread's program flushes C's streams, whose locks macOS
/// leaves held in the child.
#[test]
fn a_child_forked_beside_a_flush_of_cs_streams_runs_programs() {
    assert_eq!(answering_children(&["flush"]), "1 answered\n");
}

/// A host forks while another thread of it runs the process's first program, at 100 moments of it:
/// what the process makes once is whole in the child.
#[test]
fn a_child_forked_beside_the_first_program_runs_programs() {
    for microseconds in ["1", "10", "100"] {
        assert_eq!(
            answering_children(&["first", microseconds]),
            "100 answered\n",
            "{microseconds} microseconds later each time"
        );
    }
}

/// A registration with a null entry point, library or procedure name answers 1001, and a query
/// then finds nothing. The oracle answers 0 for the entry point and registers the name, and
/// crashes for the other two.
// spec: native.header.classic-functions.deviation.308
#[test]
fn a_registration_that_names_nothing_to_call_is_refused() {
    // No instance exists here, so the service starts from `rxapi` on `PATH`.
    let path = std::env::join_paths([bin_dir(), "/usr/bin".into(), "/bin".into()])
        .expect("a PATH")
        .into_string()
        .expect("a PATH in UTF-8");
    let env = [("PATH", path.as_str())];
    let output = run_binary_with(&driver("nullentry"), "nullentry", &[], &[], &env, |_| {});
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "function: entry point 1001 30 library 1001 30 procedure 1001 30 none 0 0\n\
         subcommand: entry point 1001 30 library 1001 30 procedure 1001 30 none 0 0\n\
         exit: entry point 1001 30 library 1001 30 procedure 1001 30 none 0 0\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A program linked against `librexxapi.so.4` before `librexx.so.4`, after it, against
/// `librexx.so.4` alone, or against `librexxapi.so.4` alone (finding `RexxStart` in the
/// `librexx.so.4` loaded as its dependency) registers a function with `RexxRegisterFunctionExe`
/// and calls it from a program `RexxStart` runs: `librexx.so.4` owns the one API state and
/// `librexxapi.so.4` forwards to it. The oracle answers as here in both two-library orders; it links neither
/// single-library form (its `librexx.so.4` exports no registration, its `librexxapi.so.4` no
/// `RexxStart`).
#[test]
fn a_registration_reaches_rexx_start_in_every_link_order() {
    for (out, libraries) in [
        ("order-rexx-first", &["-lrexx", "-lrexxapi"][..]),
        ("order-rexxapi-first", &["-lrexxapi", "-lrexx"][..]),
        ("order-rexx-alone", &["-lrexx"][..]),
        (
            "order-rexxapi-alone",
            &["-DFIND_REXXSTART", "-lrexxapi", "-ldl"][..],
        ),
    ] {
        let binary = driver_linked("order", out, libraries);
        let output = run_binary(&binary, out, &[], &[]);
        assert!(output.status.success(), "{out}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "register 0 query 0\ncode 0 result fromC\nderegister 0\n",
            "{out}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Every function `librexxapi` exports, from a driver that links it alone, so each call goes
/// through the library's own entry point. The other drivers link `librexx` too, which defines
/// the same names. Standard output is the oracle's, measured with the same driver linked with
/// its `librexxapi` alone and its `librexx` on the loader's path, without which the oracle
/// translates no macro. In the second run `rxapi` is not found, which is where creating the
/// session queue and deleting it answer differently.
#[test]
fn every_function_of_librexxapi_answers_where_a_program_links_it_alone() {
    let source = include_str!("classic_api/rexxapi_alone.cpp");
    for name in names::LIBREXXAPI {
        assert!(source.contains(name), "the driver does not call {name}");
    }
    let binary = driver_linked("rexxapi_alone", "rexxapi_alone", &["-lrexxapi"]);
    // The API service is found on the path.
    let path = std::env::join_paths([bin_dir(), "/usr/bin".into(), "/bin".into()])
        .expect("a PATH")
        .into_string()
        .expect("a UTF-8 PATH");
    let output = run_binary_with(
        &binary,
        "rexxapi_alone",
        &[("macro.rex", "return 1\n")],
        &[],
        &[("PATH", path.as_str())],
        |_| {},
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        rexxapi_alone_stdout(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output = run_binary_with(
        &binary,
        "rexxapi_alone-unserved",
        &[],
        &["unserved"],
        &[("PATH", "/nonexistent")],
        |_| {},
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "session create 1004 delete 0\n",
        "{output:?}"
    );
}

/// [`REXXAPI_ALONE_STDOUT`] as this target answers it. A user area is two pointers wide, so on
/// a 32-bit target a query copies the first 8 of the 16 bytes the driver registered, and the
/// rest of the driver's buffer keeps its dots.
fn rexxapi_alone_stdout() -> String {
    let mut out = REXXAPI_ALONE_STDOUT.to_owned();
    if cfg!(not(target_pointer_width = "64")) {
        for area in [
            "0123456789abcdef",
            "fedcba9876543210",
            "ghijklmnopqrstuv",
            "vutsrqponmlkjihg",
        ] {
            out = out.replace(area, &format!("{}........", &area[..8]));
        }
    }
    out
}

/// The oracle's standard output on a 64-bit target.
const REXXAPI_ALONE_STDOUT: &str = "\
memory 1 free 0 null 0\n\
function exe 0 again 10 query 0 drop 0 query 30\n\
function dll 0 again 10 query 0 library's name 30 drop 0 drop 0 drop 30\n\
subcom exe 0\n\
\x20 query 0 flag 1 user 0123456789abcdef\n\
\x20 load 0 drop 0 drop 30\n\
\x20 query 30 flag 0 user ................\n\
subcom dll 0\n\
\x20 query 0 flag 1 user fedcba9876543210\n\
\x20 other library 30 flag 0 user ................\n\
\x20 load 30 load none 30 drop other library 30 drop 0\n\
exit exe 0\n\
\x20 query 0 flag 1 user ghijklmnopqrstuv\n\
\x20 as a subcom 30 flag 0 user ................\n\
\x20 drop 0 drop 30\n\
exit dll 0\n\
\x20 query 0 flag 1 user vutsrqponmlkjihg\n\
\x20 other library 30 flag 0 user ................\n\
\x20 drop other library 30 drop 0\n\
macro clear 0 add 0 0 no file 7\n\
\x20 ONE 0 at 1 two 0 at 2 three 2 at 0\n\
\x20 reorder 0 none 2 one 0 at 2\n\
\x20 save all 0 save two 0 drop 0 drop 2\n\
\x20 one 2 at 0 two 0 at 2\n\
\x20 clear 0 load two 0\n\
\x20 one 2 at 0 two 0 at 2\n\
\x20 clear 0 load one of all 0\n\
\x20 one 0 at 2 two 2 at 0\n\
\x20 load no file 5 clear 0 one 2 at 0\n\
queue create 0 name apiqueue flag 0 open 0 existed 1 open other 0 existed 0\n\
\x20 exists 0 none 9 add 0 add 0 front 0 bad order 6 query 0 lines 3 query 0 lines 0\n\
\x20 pull 0 first recent 1 old pull 0 second recent 1 valid 1 longer 0 third line new block 1 free 0 empty 8 old empty 8 bad wait 7\n\
\x20 add 0 clear 0 query 0 lines 0 delete 0 delete 9 other 0 query 9 lines 0\n\
session create 0 add 0 query 0 lines 1 delete 0 query 0 lines 1\n\
shut down 1\n";

/// `RexxCreateInterpreter`'s `REGISTER_LIBRARY` option: the embedder's package table serves a
/// program's `::requires 'mylib' LIBRARY`, and then a program without the directive. An unknown
/// option name ends the list, so an `INITIAL_ADDRESS_ENVIRONMENT` after it is not read, where
/// alone it is. Measured on the oracle with the same driver; ours dropped the library option and
/// raised Error 43.1, and read options past an unknown one.
#[test]
fn an_embedders_registered_library_serves_its_programs() {
    let output = run_driver("reglib", &[("address.rex", "return address()\n")], &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "requires: fromlib\nplain: fromlib\nafter unknown: sh\nknown: ELSEWHERE\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// spec: native.loading.classic-package
/// `RexxRegisterFunctionDll` names a procedure of a library that has a package entry: a typed
/// row's function is not found, however the row is named and whether it was found as spelled or
/// in capitals, so the call raises 43.1, as does a row's name that no function has; a classic
/// row's function and a function the table does not list are called as classic functions.
/// Measured on the oracle with the same driver; ours called the typed routine as a classic
/// handler and crashed.
#[test]
fn a_registered_function_naming_a_typed_routine_is_not_found() {
    // The registrations come before any instance, so the service starts from `rxapi` on `PATH`.
    let path = std::env::join_paths([bin_dir(), "/usr/bin".into(), "/bin".into()])
        .expect("a PATH")
        .into_string()
        .expect("a PATH in UTF-8");
    let env = [("PATH", path.as_str())];
    let output = run_binary_with(&driver("pkgreg"), "pkgreg", &[], &[], &env, |dir| {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/classic_api/pkgreglib.cpp");
        let api = repository().join("include");
        let built = Command::new("c++")
            .args(["-shared", "-fPIC", "-Wall", "-Werror"])
            .arg(format!("-I{}", api.display()))
            .arg(format!("-I{}", api.join("platform/unix").display()))
            .arg(&source)
            .arg("-o")
            .arg(dir.join(format!("libpkgreglib{}", std::env::consts::DLL_SUFFIX)))
            .output()
            .expect("c++ runs");
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    });
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "RegTyped 0 SYNTAX 43.1\nRegTypedListed 0 SYNTAX 43.1\nRegTypedAlias 0 SYNTAX 43.1\n\
         RegTypedCaps 0 SYNTAX 43.1\nRegClassic 0 classic REGCLASSIC 3\n\
         RegClassicListed 0 listed REGCLASSICLISTED 3\nRegClassicAlias 0 SYNTAX 43.1\n\
         RegPlain 0 plain REGPLAIN 3\nRegBoth 0 SYNTAX 43.1\nRegBothLower 0 both REGBOTHLOWER 3\n\
         rexxstart 0\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// spec: env.invocation.heap-limit, env.invocation.heap-limit.raise
/// The C API reads the host's limit. In a later program, the halt exit sees
/// the array assigned by the clause whose collection leaves a 5.0 pending.
#[test]
fn an_embedded_heap_limit_runs_the_halt_exit_before_raising() {
    let output = run_binary_with(
        &driver("heap_limit"),
        "heap_limit",
        &[
            (
                "request.rex",
                "return copies('x', 17 * 1024 * 1024)~length\n",
            ),
            (
                "collect.rex",
                "step = 6 * 1024 * 1024\n\
                 held = .array~of(copies('x', step), copies('y', step), \
                 copies('z', step), gc('force'))\nreturn 0\n",
            ),
        ],
        &[],
        &[(correxxt::HEAP_LIMIT_ENV, "16M")],
        |_| {},
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "request condition 5.0\ncollect condition 5.0\nexit saw assignment 1\n"
    );
}

// spec: native.calls.condition-object
/// A context `SAY` exit that raises `ERROR` from a condition object whose `RC` is an array: a
/// `CALL ON` trap and a `SIGNAL ON` trap each get that array as the condition object's `RC` and
/// as the `RC` variable, and with no trap the array goes to no later condition. Measured on the
/// oracle with the same driver and program.
#[test]
fn an_exit_raises_a_condition_object_with_its_rc_object() {
    let output = run_driver(
        "exit_rc",
        &[(
            "exit_rc.rex",
            "call on error name h\n\
             say 'raise'\n\
             call off error\n\
             say 'raise'\n\
             signal on syntax name t\n\
             x = 1 / 0\n\
             t: say condition('o')~code condition('o')~rc~class~id\n\
             signal on error name s\n\
             say 'raise'\n\
             exit\n\
             h: say 'handler' condition('o')~rc~class~id rc~class~id\n\
             return\n\
             s: say 'signal' condition('o')~rc~class~id rc~class~id\n",
        )],
        &[],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "handler Array Array\n42.3 String\nsignal Array Array\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// spec: instr.trace.setting.commands.options
/// A classic subcommand handler and a command exit report a command's FAILURE in their flags, so
/// under `::OPTIONS FAILURE SYNTAX` the command is traced and sets `.RS` before the SYNTAX error.
/// Measured on the oracle with the same driver and program.
#[test]
fn a_failure_reported_in_flags_is_traced_before_options_syntax() {
    let output = run_driver(
        "status_failure",
        &[(
            "status_failure.rex",
            ".traceoutput~destination(.output)\n\
             call send 'CLS'\n\
             call send 'EXT'\n\
             exit\n\
             send: procedure\n\
             \x20 signal on syntax\n\
             \x20 address value arg(1)\n\
             \x20 'fail'\n\
             \x20 say 'went on' rc .rs\n\
             \x20 return\n\
             syntax: say condition('o')~code rc .rs\n\
             \x20 return\n\
             ::options failure syntax\n",
        )],
        &[],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "     8 *-*   'fail'\n\
         \x20      >>>     \"fail\"\n\
         \x20      +++     \"RC(5)\"\n\
         98.971 98 -1\n\
         \x20    8 *-*   'fail'\n\
         \x20      >>>     \"fail\"\n\
         \x20      +++     \"RC(6)\"\n\
         98.971 98 -1\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The initialization exit reads the arguments of the program or routine that begins, through the
/// variable pool's private `PARM` and `PARM.n`, as the termination exit does: of a program started
/// as a subroutine or as a command, and of a `::ROUTINE`. Measured on the oracle with the same
/// driver and program.
#[test]
fn the_initialization_exit_reads_the_arguments() {
    let output = run_driver(
        "iniparm",
        &[(
            "calls.rex",
            "call sub 'a', , 'c'\ncall sub\nreturn\n::routine sub\nreturn\n",
        )],
        &["calls.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    let run = "\
begins PARM 2 'one' 'two'
begins PARM 3 'a' '' 'c'
ends PARM 3 'a' '' 'c'
begins PARM 0
ends PARM 0
ends PARM 2 'one' 'two'
RexxStart 0
";
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        [run, run].concat(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A native `+` that assigns its receiver's object variable `K` with `SetObjectVariable`, sent
/// from `t.k = t.k + 1` in a method of the same class that exposes `k`: the write takes its tail
/// from `k` as the native left it, so it lands on `t.B` and `t.A` keeps the stem's default.
/// Measured on the oracle with the same driver.
#[test]
fn a_native_operator_that_assigns_the_tail_variable_moves_the_write() {
    let output = run_driver("tailvar", &[], &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ADDER 1 B\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `RexxVariablePool` requests that name environment symbols: named symbolically, a fetch
/// answers `RXSHV_NEWV` with the string value of what the symbol names, `.context`-like names
/// included, and a set and a drop answer the same and change nothing; named directly, and for a
/// number, `RXSHV_BADN`. Measured on the oracle (r14230) with the same driver.
// spec: native.calls.variables.pool
#[test]
fn the_variable_pool_answers_environment_symbols_as_unassigned() {
    let output = run_driver(
        "poolnames",
        &[(
            "names.rex",
            ".local~mine = 'local'\n\
             do name over .array~of('.NIL', '.true', '.Mine', '.none', '.line', '..', '.5', '.E', '.E5', '.5E', '1X', '.')\n\
             say name '|' pool('F', name) '|' pool('S', name) '|' pool('D', name) '|' pool('F', name)\n\
             say '  ' pool('f', name) '|' pool('s', name) '|' pool('d', name)\nend\n\
             say .mine .nil\n\
             ::requires 'poolnames' LIBRARY\n",
        )],
        &["names.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    let mut expected = String::new();
    for (name, value) in [
        (".NIL", "The NIL object"),
        (".true", "1"),
        (".Mine", "local"),
        (".none", ".NONE"),
        (".line", "3"),
        ("..", ".."),
    ] {
        writeln!(
            expected,
            "{name} | 1/1 {value} | 1/1 | 1/1  | 1/1 {value}\n   8/8  | 8/8 | 8/8 "
        )
        .expect("a String takes writes");
    }
    for name in [".5", ".E", ".E5", ".5E", "1X", "."] {
        writeln!(
            expected,
            "{name} | 8/8  | 8/8 | 8/8  | 8/8 \n   8/8  | 8/8 | 8/8 "
        )
        .expect("a String takes writes");
    }
    expected.push_str("local The NIL object\n");
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

/// `RexxVariablePool` requests that name a stem. Named symbolically it is the stem itself, whose
/// value is its default or its name, and which is new only where no use has created it; named
/// directly it is the tail with the empty name. Any of them creates the stem. Measured on the
/// oracle (r14230) with the same driver.
// spec: native.calls.variables.pool.stems
#[test]
fn the_variable_pool_takes_a_stem_named_directly_as_its_empty_tail() {
    let output = run_pool_driver(
        "poolstems",
        "do how over .array~of('unused', 'tail', 'default', 'dropped', 'other')\n\
           do op over .array~of('F', 'S', 'D', 'f', 's', 'd'); call one how, op; end\n\
         end\n\
         exit\n\
         one: procedure\n\
         use arg how, op\n\
         select case how\n\
         when 'tail' then s.k = 'kv'\n\
         when 'default' then s. = 'dv'\n\
         when 'dropped' then do; s. = 'dv'; drop s.; end\n\
         when 'other' then s. = .stem~new('O.')\n\
         otherwise nop\n\
         end\n\
         say how op pool(op, 'S.') '|' symbol('S.') s. '<'s.['']'>' s.k '|' pool('F', 'S.') '|' pool('F', 'S.K')\n\
         return\n\
         ::requires 'poolnames' LIBRARY\n",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "unused F 1/1 S. | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         unused S 1/1 | VAR new <new> new | 0/0 new | 0/0 new\n\
         unused D 1/1  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         unused f 1/1 S. | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         unused s 1/1 | VAR S. <new> S.K | 0/0 S. | 1/1 S.K\n\
         unused d 1/1  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         tail F 0/0 S. | VAR S. <S.> kv | 0/0 S. | 0/0 kv\n\
         tail S 0/0 | VAR new <new> new | 0/0 new | 0/0 new\n\
         tail D 0/0  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         tail f 1/1 S. | VAR S. <S.> kv | 0/0 S. | 0/0 kv\n\
         tail s 1/1 | VAR S. <new> kv | 0/0 S. | 0/0 kv\n\
         tail d 1/1  | VAR S. <S.> kv | 0/0 S. | 0/0 kv\n\
         default F 0/0 dv | VAR dv <dv> dv | 0/0 dv | 0/0 dv\n\
         default S 0/0 | VAR new <new> new | 0/0 new | 0/0 new\n\
         default D 0/0  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         default f 0/0 dv | VAR dv <dv> dv | 0/0 dv | 0/0 dv\n\
         default s 0/0 | VAR dv <new> dv | 0/0 dv | 0/0 dv\n\
         default d 0/0  | VAR dv <S.> dv | 0/0 dv | 0/0 dv\n\
         dropped F 0/0 S. | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         dropped S 0/0 | VAR new <new> new | 0/0 new | 0/0 new\n\
         dropped D 0/0  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         dropped f 1/1 S. | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         dropped s 1/1 | VAR S. <new> S.K | 0/0 S. | 1/1 S.K\n\
         dropped d 1/1  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         other F 0/0 O. | VAR O. <O.> O.K | 0/0 O. | 1/1 O.K\n\
         other S 0/0 | VAR new <new> new | 0/0 new | 0/0 new\n\
         other D 0/0  | VAR S. <S.> S.K | 0/0 S. | 1/1 S.K\n\
         other f 1/1 O. | VAR O. <O.> O.K | 0/0 O. | 1/1 O.K\n\
         other s 1/1 | VAR O. <new> O.K | 0/0 O. | 1/1 O.K\n\
         other d 1/1  | VAR O. <O.> O.K | 0/0 O. | 1/1 O.K\n"
    );
}

/// An `RXSHV_NEXTV` walk over stems answers a default under the name of the stem that the
/// variable holds, then the tails, or, with no tail, the stem's value under the variable's name:
/// a stem that a program only read is one of these. Measured on the oracle (r14230) with the same
/// driver, the answers put in order.
// spec: native.calls.variables.pool.next
#[test]
fn the_variable_pool_walk_answers_every_stem() {
    let output = run_pool_driver(
        "poolwalk",
        "call walk; call held; call simple; exit\n\
         walk: procedure\n\
         a. = 'da'; a.1 = 'x'; b. = 'db'; c.2 = 'y'; d = e. f.3\n\
         say order(pool('n', ''))\n\
         return\n\
         held: procedure\n\
         o. = 'do'; o.4 = 'z'; p. = o.; q. = .stem~new('R.'); t. = q.; t.5 = 'w'; u. = .stem~new('V.')\n\
         say order(pool('n', ''))\n\
         return\n\
         simple: procedure\n\
         x = .stem~new('Z.'); x~put('v', 'K'); y = .stem~new('W.'); y[] = 'dw'; s. = x\n\
         say order(pool('n', ''))\n\
         return\n\
         order: return arg(1)~makeArray(' ')~sort~toString('L', ' ')\n\
         ::requires 'poolnames' LIBRARY\n",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "A.1=x A.=da B.=db B.=db C.2=y D=E. E.=E. F.3 F.=F.\n\
         O.4=z O.=do O.=do P.4=z Q.5=w T.5=w U.=V.\n\
         S.K=v X=Z. Y=dw\n"
    );
}

/// Runs `program` under the driver `poolnames`, built and run as `name`.
fn run_pool_driver(name: &str, program: &str) -> std::process::Output {
    let binary = driver_linked("poolnames", name, &["-lrexx", "-lrexxapi"]);
    run_binary(&binary, name, &[("program.rex", program)], &["program.rex"])
}

/// A C program's stdio output and the output of the programs it runs with `RexxStart` land in
/// the order they were written, with standard output and error sent to files, where stdio holds
/// the C program's lines back until something flushes them. Measured on the oracle with the same
/// driver; ours wrote every C line on standard output after all of Rexx's. (Sent to one file, the
/// oracle also puts a program's `SAY` before its later `.STDERR` line; ours hands a redirected
/// standard output over in blocks, Deviation 40.)
#[test]
fn c_stdio_and_rexx_output_keep_their_order_in_files() {
    let binary = driver("stdio");
    let dir = scratch().join("driver-stdio");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the driver's directory");
    let (out, err) = (dir.join("out.txt"), dir.join("err.txt"));
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let status = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "60"])
        .arg(binary)
        .current_dir(&dir)
        .env("REXX_API_DIR", &api)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&out).expect("the output file"))
        .stderr(std::fs::File::create(&err).expect("the error file"))
        .status()
        .expect("the driver runs");
    stop_service(&api);
    bounded::assert_ended_on_its_own(
        status,
        "the driver",
        &std::fs::read(&out).unwrap_or_default(),
        &std::fs::read(&err).unwrap_or_default(),
    );
    assert!(status.success(), "{status:?}");
    assert_eq!(
        std::fs::read_to_string(&out).expect("the output"),
        "c one\nrexx one\nc two\nrexx two\nrexx three\nc three\nc four\n"
    );
    assert_eq!(
        std::fs::read_to_string(&err).expect("the error output"),
        "c err one\nrexx err one\nrexx err two\n"
    );
}

// spec: instr.say.deviation.40
/// With `REXX_UNBUFFERED` set and standard output not a terminal, what a program wrote lands
/// before what native code writes next, as ooRexx writes it: after `CallProgram`,
/// `SendMessage`, `LoadPackage`, `LoadPackageFromData` and `RexxCallBack` return, and in a
/// native routine, a classic function, a context command handler, a termination exit and a
/// package's loader. A partial line on standard error lands before a classic function's error
/// line. Measured on the oracle with the same driver.
#[test]
fn rexx_output_lands_before_the_native_code_that_follows() {
    let output = run_binary_with(
        &driver("callprogram_stdio"),
        "callprogram_stdio",
        &[
            ("p.rex", "say 'rexx p'\n"),
            (
                "q.rex",
                "say 'rexx before'\ncall cprint\nsay 'rexx after'\n::requires 'clib' LIBRARY\n",
            ),
            (
                "s.rex",
                "say 'rexx classic'\ncall cfunc\nsay 'rexx command'\naddress CENV 'x'\n\
                 call charout 'STDERR', 'e '\ncall cerr\nsay 'rexx hook'\n\
                 p = .package~new('hp', \"::requires 'hooklib' LIBRARY\")\ncall cback\n\
                 say 'rexx end'\nexit\nlbl: say 'rexx callback'; return 0\n",
            ),
            ("lp.rex", "say 'rexx prologue'\n"),
        ],
        &[],
        &[(correxxt::UNBUFFERED_ENV, "1")],
        |dir| {
            let source =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/classic_api/hooklib.cpp");
            let api = repository().join("include");
            let built = Command::new("c++")
                .args(["-shared", "-fPIC", "-Wall", "-Werror"])
                .arg(format!("-I{}", api.display()))
                .arg(format!("-I{}", api.join("platform/unix").display()))
                .arg(&source)
                .arg("-o")
                .arg(dir.join(format!("libhooklib{}", std::env::consts::DLL_SUFFIX)))
                .output()
                .expect("c++ runs");
            assert!(
                built.status.success(),
                "{}",
                String::from_utf8_lossy(&built.stderr)
            );
        },
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "c one\nrexx p\nc two\nrexx before\nc inside\nrexx after\nc three\nrexx send\nc send\n\
         rexx prologue\nc after load\nrexx data prologue\nc after data\nc four\nrexx classic\n\
         c classic\nrexx command\nc command\nrexx hook\nc loader\nc exit\nrexx callback\n\
         c after callback\nrexx end\nc exit\nc after program\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "e c err\n");
}

/// `RexxStart`'s result into a caller's buffer: one exactly the result's length gets a new block
/// and is left untouched, one a byte longer takes the result and its NUL and nothing past them,
/// a shorter one gets a new block. The bytes after each buffer are checked. Measured on the
/// oracle with the same driver.
#[test]
fn rexx_start_writes_a_result_buffer_only_where_it_has_room_for_the_nul() {
    let output = run_driver("resultbuf", &[], &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "size 3: new block length 3 value abc block XXXXXXXX\n\
         size 4: in buffer length 3 value abc block abc0XXXX\n\
         size 2: new block length 3 value abc block XXXXXXXX\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Review Focus 4: a thread the instance never saw attaches, calls a program through the
/// context it is given, and detaches; `Terminate`, called while that thread is attached but
/// idle, returns without waiting for it, and its later `DetachThread` is harmless. The order
/// is the oracle's.
#[test]
fn a_foreign_thread_attaches_and_terminate_does_not_wait_for_it() {
    let output = run_driver(
        "attach",
        &[("double.rex", "parse arg n\nreturn n * 2\n")],
        &["double.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "attach 1 result 42\nterminating\nterminated\ndetaching\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A thread still attached when its instance terminates detaches afterwards, then calls through
/// the instance it was handed, and the creating thread terminates the instance again: the thread
/// context, the instance and the tables they link outlive `Terminate`, with the heap churned
/// between. Before, `Terminate` freed the root context's allocation and its function table, and
/// the late `DetachThread` called through freed memory (SIGSEGV). The output is the oracle's,
/// measured with the same driver.
#[test]
fn an_attached_threads_context_and_instance_outlive_terminate() {
    let output = run_driver(
        "attach_after",
        &[("double.rex", "parse arg n\nreturn n * 2\n")],
        &["double.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "attach 1 result 42\nterminating\nterminated\ndetaching\ndetached\n\
         version through the instance ok\nterminated again\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// spec: bif.index.stream.lifetime
/// Each program and package prologue an embedding runs on an instance's thread context opens
/// its files afresh: a program `CallProgram` runs reads the first line of a file that
/// `LoadPackage`'s prologue, and an earlier `CallProgram`, also read, and a package's prologue
/// reads that line after a `::REQUIRES` prologue of a package that failed to load read it. A
/// program shares its streams with the `::REQUIRES` prologue its install ran (the line that
/// prologue wrote is waiting) and with an external routine it calls (#1615). Measured on the
/// oracle with the same driver and programs; standard output goes a line at a time, as the
/// oracle writes it, so the driver's line falls between the programs' lines.
#[test]
fn each_program_an_embedding_runs_has_its_own_streams() {
    let output = run_binary_with(
        &driver("callprogram_streams"),
        "callprogram_streams",
        &[
            ("in.txt", "one\ntwo\nthree\n"),
            (
                "pkgfail.rex",
                "say 'pkgfail ran'\n::requires 'rin.rex'\n::requires 'missing_zz.rex'\n",
            ),
            ("rin.rex", "say 'rin read:' linein('in.txt')\n"),
            ("pkg.rex", "say 'pkg read:' linein('in.txt')\n"),
            ("prog.rex", "say 'prog read:' linein('in.txt')\n"),
            (
                "req.rex",
                "say 'req' stream('out.tmp','S') stream('out.tmp','C','QUERY SIZE')\n\
                 call charout 'out.tmp'\n::requires 'r1.rex'\n",
            ),
            ("r1.rex", "call charout 'out.tmp', 'A'\n"),
            (
                "caller.rex",
                "call ext\nsay 'caller read:' linein('in.txt')\n",
            ),
            ("ext.rex", "say 'ext read:' linein('in.txt')\n"),
        ],
        &[],
        &[(correxxt::UNBUFFERED_ENV, "1")],
        |_| {},
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "rin read: one\nc load failed\npkg read: one\nprog read: one\nprog read: one\n\
         req READY 1\next read: one\ncaller read: two\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// spec: instr.trace.setting.labels
/// A program `CallProgram` runs is not announced under `TRACE R`, as a program the `rexx` command
/// runs is not: no `>I>` line before its first clause and no `<I<` line after its `EXIT`. A
/// `::ROUTINE` it calls still is. Measured on the oracle with the same driver and programs.
#[test]
fn a_program_callprogram_runs_announces_no_entry() {
    let output = run_driver(
        "callprogram_trace",
        &[
            ("p.rex", "trace r\nsay 'x'\nexit 3\n"),
            (
                "q.rex",
                "trace r\ncall r\nexit\n::routine r\ntrace r\nsay 'in r'\n",
            ),
        ],
        &["p.rex", "q.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "x\nin r\n",
        "{stderr}"
    );
    let lines: Vec<&str> = stderr.lines().map(str::trim_start).collect();
    assert_eq!(
        lines[..4],
        [
            "2 *-* say 'x'",
            ">>>   \"x\"",
            "3 *-* exit 3",
            ">>>   \"3\""
        ],
        "{stderr}"
    );
    assert_eq!(lines[4], "2 *-* call r", "{stderr}");
    assert!(lines[5].starts_with(">I> Routine \"R\""), "{stderr}");
    assert_eq!(
        lines[6..8],
        ["6 *-* say 'in r'", ">>>   \"in r\""],
        "{stderr}"
    );
    assert!(lines[8].starts_with("<I< Routine \"R\""), "{stderr}");
    assert_eq!(lines[9..], ["3 *-* exit"], "{stderr}");
}

/// Under `TRACE R`, a program `RexxStart` runs announces no entry whatever call type the
/// embedding passes, `RXSUBROUTINE` and `RXFUNCTION` as much as `RXCOMMAND`; a `::ROUTINE` it
/// calls still does. Measured on the oracle with the same driver and programs (#1325).
#[test]
fn a_program_rexxstart_runs_announces_no_entry_for_any_call_type() {
    let output = run_driver(
        "rexxstart_trace",
        &[
            ("p.rex", "trace r\nsay 'x'\nexit 3\n"),
            (
                "q.rex",
                "trace r\ncall r\nexit\n::routine r\ntrace r\nsay 'in r'\n",
            ),
        ],
        &["p.rex", "q.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "x\nx\nx\nin r\nin r\nin r\n"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().map(str::trim_start).collect();
    let runs: Vec<&[&str]> = lines
        .split(|line| line.starts_with("-- "))
        .skip(1)
        .collect();
    assert_eq!(runs.len(), 6, "{stderr}");
    for run in &runs[..3] {
        assert_eq!(
            **run,
            [
                "2 *-* say 'x'",
                ">>>   \"x\"",
                "3 *-* exit 3",
                ">>>   \"3\""
            ],
            "{stderr}"
        );
    }
    for run in &runs[3..] {
        assert_eq!(run.len(), 6, "{stderr}");
        assert_eq!(run[0], "2 *-* call r", "{stderr}");
        assert!(run[1].starts_with(">I> Routine \"R\""), "{stderr}");
        assert_eq!(
            run[2..4],
            ["6 *-* say 'in r'", ">>>   \"in r\""],
            "{stderr}"
        );
        assert!(run[4].starts_with("<I< Routine \"R\""), "{stderr}");
        assert_eq!(run[5], "3 *-* exit", "{stderr}");
    }
}

/// Review Focus 5: two instances in one process. `.local` is each instance's own, and so is
/// `.environment` (Deviation 85; the oracle's second instance sees the first's entry), and a
/// SIGINT to the process halts a program running in each.
// spec: env.objects.deviation.85
#[test]
fn two_instances_keep_their_environments_and_both_take_a_halt() {
    let output = run_driver(
        "two",
        &[
            (
                "set.rex",
                ".environment~setEntry('RF5ENV', 'one')\n.local~setEntry('RF5LOCAL', 'one')\n\
                 return .environment~hasEntry('RF5ENV') .local~hasEntry('RF5LOCAL')\n",
            ),
            (
                "see.rex",
                "return .environment~hasEntry('RF5ENV') .local~hasEntry('RF5LOCAL')\n",
            ),
            ("loop.rex", "do forever\n  call SysSleep 0.01\nend\n"),
        ],
        &["set.rex", "see.rex", "loop.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines[..3],
        ["first 1 1", "second 0 0", "first again 1 1"],
        "{stdout}"
    );
    assert_eq!(lines.pop(), Some("done"), "{stdout}");
    let mut loops = lines.split_off(3);
    loops.sort_unstable();
    assert_eq!(
        loops,
        [
            "first loop condition SYNTAX",
            "second loop condition SYNTAX"
        ],
        "{stdout}"
    );
}

/// An object of one instance used in another (Deviation 85): a message sent to it there answers
/// `NULLOBJECT` and raises nothing, and passed to a program there it is an omitted argument, while
/// a string of 3 bytes, which the reference carries, is the same value in both. The instance that
/// made the object still uses it. The oracle, with the same driver built against it, answers
/// `second items 3` and `second program 2 1 1 abc`.
// spec: env.objects.deviation.85
#[test]
fn an_object_of_another_instance_names_nothing_there() {
    let output = run_driver(
        "foreign",
        &[
            ("make.rex", "return .array~of('a', 'b', 'c')\n"),
            ("see.rex", "return arg() arg(1, 'e') arg(2, 'e') arg(2)\n"),
        ],
        &["make.rex", "see.rex"],
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "first items 3\nsecond items (none) condition 0\nsecond program 2 0 1 abc\n\
         first program 2 1 1 abc\ndone\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// Two instances whose heaps are laid out alike (Deviation 85): each runs the same program, which
/// answers an Array that takes the same place in its heap, and the driver keeps both handles past
/// the calls. The handles differ, each names its own Array in its own instance and nothing in the
/// other, where `AT` answers `NULLOBJECT`, and a string of 3 bytes, which the reference carries, is
/// the same value in both. This holds on a 32-bit target as on a 64-bit one; the oracle, with the
/// same driver built against it, answers `handles differ` but `second sees first's a` and
/// `first sees second's x`, because its instances share one space of objects.
// spec: env.objects.deviation.85
#[test]
fn kept_handles_of_instances_laid_out_alike_name_nothing_in_each_other() {
    let output = run_driver(
        "kept_alike",
        &[(
            "make.rex",
            "parse arg list\nreturn .array~of(list~word(1), list~word(2), list~word(3))\n",
        )],
        &["make.rex"],
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "handles differ\nfirst own a\nsecond own x\nsecond sees first's (none)\n\
         first sees second's (none)\nsecond carried 3\ndone\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// The rest of the classic family, from a driver: `RexxGetErrorMessage`,
/// `RexxGetErrorMessageByNumber` and `RexxGetVersionInformation`; `RexxStart`'s leading-blank
/// argument, its emptied result, its `//T` translation, an in-store source's image reused and
/// the macrospace an empty pair names; `RexxTranslateInstoreProgram`, `RexxTranslateProgram`
/// and `RexxCompileProgram` and the images they write run; `RexxSetHalt`, `RexxSetTrace` and
/// `RexxResetTrace` naming the thread a program runs on, from another thread and from a
/// function the program calls. Standard output and error are the oracle's, measured with the
/// same driver built against it.
#[test]
fn the_classic_family_answers_as_the_oracle_does() {
    let output = run_driver(
        "family",
        &[
            (
                "good.rex",
                "say \"good ran\" arg(1)\nreturn \"res\" arg(1)\n",
            ),
            ("bad.rex", "say \"bad\"\nif then\n"),
            ("nores.rex", "say \"noresult\"\n"),
            (
                "loop.rex",
                "signal on halt\ndo forever\n  if time(\"E\") > 5 then return \"not halted\"\nend\n\
                 halt: return \"halted at\" condition(\"D\")\n",
            ),
            (
                "self.rex",
                "signal on halt\nx = selfhalt()\nsay \"after selfhalt\" x\nreturn \"not halted\"\n\
                 halt: return \"halted\" x\n",
            ),
            (
                "trace.rex",
                "x = selftrace()\na = 1 + 1\ny = selftrace(1)\nb = trace()\nreturn x y b\n",
            ),
        ],
        &[],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        expand(FAMILY_STDOUT)
            .replace("<version>", env!("CARGO_PKG_VERSION"))
            .replace(
                "5.3.0 compatible)",
                if correxxt::NIGHTLY {
                    "5.3.0 compatible) (nightly)"
                } else {
                    "5.3.0 compatible)"
                }
            )
    );
    let dir = scratch().join("driver-family");
    assert_eq!(
        system_name::as_recorded(&String::from_utf8_lossy(&output.stderr)),
        expand(&FAMILY_STDERR.replace("{dir}", &dir.display().to_string()))
    );
}

/// `RexxStart`'s short return code reads the program's result as a whole number at the default
/// nine digits, as `rexx -e` reads its status: `5.0`, `1E1` and `-7.00` count, a result that
/// rounds to a whole number at nine digits counts as that number, and one outside a `short`, one
/// that is not whole and one that is not a number give 0. Standard output is the oracle's, measured
/// with the same driver built against it.
#[test]
fn rexxstart_reads_its_short_as_a_whole_number() {
    let output = run_driver(
        "retc",
        &[("ret.rex", "return arg(1)\n")],
        &[
            "5",
            "5.0",
            "1e1",
            "-7.00",
            "1E+2",
            "32767",
            "32768",
            "-32768",
            "-32769",
            "5.5",
            "1.00000000001",
            "abc",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "5: rc=0 short=5\n5.0: rc=0 short=5\n1e1: rc=0 short=10\n-7.00: rc=0 short=-7\n\
         1E+2: rc=0 short=100\n32767: rc=0 short=32767\n32768: rc=0 short=0\n\
         -32768: rc=0 short=-32768\n-32769: rc=0 short=0\n5.5: rc=0 short=0\n\
         1.00000000001: rc=0 short=1\nabc: rc=0 short=0\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `RexxSetHalt` naming the thread a native function runs on, from a thread the function starts
/// and joins, in a program `CallProgram` runs (no `RexxStart`): it answers 0 and the function's
/// activity is halted at its next clause (PR 4 review M6). Before, only a halt naming the calling
/// thread reached a native call, and this one answered 1 and halted nothing. Standard output is
/// the oracle's, measured with the same driver built against it.
#[test]
fn a_halt_from_another_thread_reaches_a_native_calls_activity() {
    let output = run_driver(
        "otherhalt",
        &[(
            "other.rex",
            "signal on halt\nx = otherhalt()\nsay 'after' x\nreturn 'not halted'\n\
             halt: return 'halted' x\n",
        )],
        &[],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt from another thread=0\nresult halted back\n"
    );
}

/// The class of [`a_request_names_the_activity_on_a_thread`]'s activities: `loops` until the
/// activity in `holds` is past its native call, and each reports whether it was halted and its
/// trace setting then.
const NAMED_HALT_WORKER: &str = "\
::class worker
::method init
  expose asked
  use strict arg asked
::method loops unguarded
  expose asked
  signal on halt
  if arg(1, 'e') then call here arg(1)
  do until asked~isposted
    call syssleep .01
  end
  call syssleep .05
  return 'ran on' trace()
halt: return 'halted' trace()
::method holds unguarded
  expose asked
  signal on halt
  call hold arg(1)
  asked~post
  return 'ran on' trace()
halt: asked~post
  return 'halted' trace()
::method names unguarded
  expose asked
  signal on halt
  rc = askhere()
  asked~post
  return rc 'ran on' trace()
halt: asked~post
  return rc 'halted' trace()
";

/// `RexxSetHalt` and `RexxSetTrace` reach the activity on the thread they name and no other: the
/// main one by the thread that called `RexxStart`, one in a native call by the thread the call
/// runs on, from another thread and from the call itself, one whose native code ran on a thread
/// that ran no other's, and the innermost where a native call has called `RexxStart` in turn. A
/// LINEIN of the standard input goes on waiting where another activity is halted.
/// Standard output is the oracle's, measured with the same driver built against it.
// spec: native.threads.named
#[test]
fn a_request_names_the_activity_on_a_thread() {
    let started = "w = .worker~new(.eventsemaphore~new)\nh = w~start('holds', 1)\n\
                   m = w~loops\nreturn 'main' m '/ held' h~result\n";
    let held = "w = .worker~new(.eventsemaphore~new)\nl = w~start('loops')\n\
                m = w~holds(1)\nreturn 'main' m '/ other' l~result\n";
    let third = "w = .worker~new(.eventsemaphore~new)\nh = w~start('holds', 1)\n\
                 call syssleep .2\nl = w~start('loops', 2)\n\
                 m = w~loops\nreturn 'main' m '/ held' h~result '/ third' l~result\n";
    let itself = "w = .worker~new(.eventsemaphore~new)\nh = w~start('names')\n\
                  m = w~loops\nreturn 'main' m '/ itself' h~result\n";
    let reader = "signal on halt\nw = .worker~new(.eventsemaphore~new)\n\
                  h = w~start('holds', 1)\n\
                  do until noted() > 0; call syssleep .01; end\nl = linein()\n\
                  return 'main read' l '/ held' h~result\n\
                  halt: return 'main halted / held' h~result\n";
    let nested = "signal on halt\nn = nested('signal on halt; call hold 1; return ' ||,\n\
                  '\"ran on\"; halt: return \"halted\"')\ndo 3; nop; end\n\
                  return 'main ran on' trace() '/ nested' n\n\
                  halt: return 'main halted / nested' n\n";
    for (name, program, which, what, expected) in [
        (
            "started",
            started,
            "0",
            "halt",
            "asked=0\nmain halted N / held ran on N\n",
        ),
        (
            "started",
            started,
            "1",
            "halt",
            "asked=0\nmain ran on N / held halted N\n",
        ),
        (
            "held",
            held,
            "0",
            "halt",
            "asked=0\nmain halted N / other ran on N\n",
        ),
        (
            "held",
            held,
            "1",
            "halt",
            "asked=0\nmain halted N / other ran on N\n",
        ),
        (
            "third",
            third,
            "2",
            "halt",
            "asked=0\nmain ran on N / held ran on N / third halted N\n",
        ),
        (
            "itself",
            itself,
            "-1",
            "halt",
            "main ran on N / itself 0 halted N\n",
        ),
        (
            "reader",
            reader,
            "1",
            "read",
            "asked=0\nmain read a line / held halted N\n",
        ),
        (
            "nested",
            nested,
            "0",
            "halt",
            "asked=0\nmain ran on N / nested halted\n",
        ),
        (
            "started",
            started,
            "0",
            "trace",
            "asked=0\nmain ran on ?R / held ran on N\n",
        ),
        (
            "started",
            started,
            "1",
            "trace",
            "asked=0\nmain ran on N / held ran on ?R\n",
        ),
        (
            "held",
            held,
            "1",
            "trace",
            "asked=0\nmain ran on ?R / other ran on N\n",
        ),
        (
            "itself",
            itself,
            "-1",
            "trace",
            "main ran on N / itself 0 ran on ?R\n",
        ),
    ] {
        let source = format!("{program}{NAMED_HALT_WORKER}");
        let output = run_driver(
            "namedhalt",
            &[("named.rex", &source)],
            &[
                "named.rex",
                which,
                what,
                if name == "third" { "2" } else { "1" },
            ],
        );
        assert!(output.status.success(), "{name} {which} {what}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{name} {which} {what}"
        );
    }
}

/// The thread of native calls that have returned names each activity that made one there: here
/// two activities note their thread, which is one thread, and both are halted, while the main
/// activity, which made none, runs on. The oracle halts the one that noted the thread last
/// (Deviation 23).
// spec: native.threads.named.deviation.23
#[test]
fn a_thread_that_ran_native_calls_names_each_activity_that_made_one() {
    let program = "w = .worker~new(.eventsemaphore~new)\nh = w~start('holds', 1)\n\
                   call syssleep .2\nf = w~start('loops', 2)\ns = w~start('loops', 2)\n\
                   m = w~loops\nreturn 'main' m '/ held' h~result ||,\n\
                   ' / first' f~result '/ second' s~result\n";
    let source = format!("{program}{NAMED_HALT_WORKER}");
    // A directory of its own, since the test above runs the driver at the same time.
    let output = run_binary(
        &driver("namedhalt"),
        "namedhalt-shared",
        &[("named.rex", &source)],
        &["named.rex", "2", "halt", "3"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "asked=0\nmain ran on N / held ran on N / first halted N / second halted N\n"
    );
}

/// `RexxSetHalt` naming `RexxStart`'s thread, from another thread, while the program waits in
/// CHARS on a named pipe that a writer feeds a second later: the halt ends the wait as a signal's
/// does, CHARS answers 0, and the HALT is taken at the end of that clause; a later read gets the
/// character. The oracle goes on waiting and answers `halted 1 x` (Deviation 10).
// spec: bif.chars.transient
#[test]
fn a_halt_from_rexx_set_halt_ends_a_wait_on_a_pipe() {
    let output = run_driver(
        "latehalt",
        &[(
            "late.rex",
            "address system 'rm -f f; mkfifo f; (sleep 1.5; printf x) > f &'\n\
             signal on halt\nc = 'unset'\nc = chars('f')\n\
             say 'after' c\nreturn 'not halted'\n\
             halt: return 'halted' c charin('f')\n",
        )],
        &["late.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt from another thread=0\nrc=0 result=halted 0 x\n"
    );
}

/// The same halt while the program waits in LINEIN for a line of a named pipe: LINEIN fails as an
/// interrupted read, answers the null string and leaves the state `ERROR`, and the part of the
/// line that had come is kept for the next read. The oracle goes on waiting (Deviation 10).
// spec: bif.linein.transient
#[test]
fn a_halt_from_rexx_set_halt_ends_a_line_wait_on_a_pipe() {
    // A directory of its own, so that it runs beside the CHARS test.
    let output = run_binary(
        &driver("latehalt"),
        "latehalt-line",
        &[(
            "late.rex",
            "address system 'rm -f f; mkfifo f; (printf a; sleep 1.5; printf \"b\\n\") > f &'\n\
             signal on halt\nc = 'unset'\nc = linein('f')\n\
             say 'after' c\nreturn 'not halted'\n\
             halt: return 'halted ['c']' stream('f', 's') '['linein('f')']'\n",
        )],
        &["late.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt from another thread=0\nrc=0 result=halted [] ERROR [ab]\n"
    );
}

/// The same halt while the program waits in CHARIN for characters of a named pipe: CHARIN fails as
/// an interrupted read, answers the null string and leaves the state `ERROR`, and the characters
/// it had taken stay for the next read. The oracle goes on waiting (Deviation 10).
// spec: bif.charin.transient
#[test]
fn a_halt_from_rexx_set_halt_ends_a_character_wait_on_a_pipe() {
    // A directory of its own, so that it runs beside the other two.
    let output = run_binary(
        &driver("latehalt"),
        "latehalt-char",
        &[(
            "late.rex",
            "address system 'rm -f f; mkfifo f; (printf a; sleep 1.5; printf b) > f &'\n\
             signal on halt\nc = 'unset'\nc = charin('f', , 4)\n\
             say 'after' c\nreturn 'not halted'\n\
             halt: return 'halted ['c']' stream('f', 's') '['charin('f', , 2)']'\n",
        )],
        &["late.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt from another thread=0\nrc=0 result=halted [] ERROR [ab]\n"
    );
}

/// The same halt while the program waits in SysFileCopy for a writer of a named pipe: the copy
/// answers 4. The oracle goes on waiting (Deviation 10).
// spec: util.sysfilecopy.deviation.10
#[test]
fn a_halt_from_rexx_set_halt_ends_a_copy_of_a_pipe() {
    // A directory of its own, so that it runs beside the other three.
    let output = run_binary(
        &driver("latehalt"),
        "latehalt-copy",
        &[(
            "late.rex",
            "address system 'rm -f f; mkfifo f; (sleep 1.5; printf x) > f &'\n\
             signal on halt\nc = 'unset'\nc = SysFileCopy('f', 't')\n\
             say 'after' c\nreturn 'not halted'\n\
             halt: return 'halted' c charin('f')\n",
        )],
        &["late.rex"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt from another thread=0\nrc=0 result=halted 4 x\n"
    );
}

/// The `haltclear` driver, built as `out` (a name no other test builds, so that one test does
/// not write it while another runs it), run once for each of `files`: what a program says can
/// reach standard output after the driver's line for the next program. The runs' standard
/// output, in order.
fn halt_clear_runs(out: &str, files: &[(&str, &str)]) -> String {
    let binary = driver_linked("haltclear", out, &["-lrexx", "-lrexxapi"]);
    let mut stdout = String::new();
    for file in files {
        // Unbuffered, so the program's lines and the driver's `clear` come out in the order they
        // happen (Deviation 40), as the oracle's do.
        let output = run_binary_with(
            &binary,
            out,
            &[*file],
            &[file.0],
            &[("REXX_UNBUFFERED", "1")],
            |_| {},
        );
        assert!(output.status.success(), "{output:?}");
        stdout.push_str(&String::from_utf8_lossy(&output.stdout));
    }
    stdout
}

/// A halt the RXHLT exit holds, set once the program assigns `ARM` and held until the exit's
/// clear is called (`haltclear`): a CATCH HALT clause taking it calls the clear, as a trap
/// taking it does, so the clause runs to its end and the program goes on. Standard output is the
/// oracle's (r13624), measured with the same driver built against it.
#[test]
fn a_catch_taking_a_halt_calls_the_halt_exits_clear() {
    // spec: native.calls.halt.clear
    let caught = "do\n  arm = 1\n  do i = 1 to 3; nop; end\n  say 'not halted'\n\
                  catch halt\n  say 'caught' condition('c')\n  do i = 1 to 2; nop; end\nend\n\
                  say 'after'\n";
    let trapped =
        format!("call on halt name trapped\n{caught}exit\ntrapped: say 'trapped'; return\n");
    let stdout = halt_clear_runs(
        "haltclear-catch",
        &[("caught.rex", caught), ("trapped.rex", &trapped)],
    );
    assert_eq!(
        stdout,
        "-- caught.rex\nclear\ncaught HALT\nafter\n-- trapped.rex\nclear\ncaught HALT\nafter\n"
    );
}

/// A halt the RXHLT exit answers at the end of a clause that also queued a `CALL ON` handler
/// (`haltclear`, armed by the clause): where the handler is an internal routine, the halt is
/// raised as the routine starts, at its label, so none of the routine runs untrapped, a
/// `SIGNAL ON HALT` label sees the label's line in `SIGL`, and a `CALL ON HALT` handler runs
/// after the routine's first clause. A handler that is a `::routine` runs whole first. Standard
/// output is the oracle's (r13624), measured with the same driver built against it, apart from
/// `caught.rex`, where ooRexx calls the clear and goes on with the block's next clause without
/// running the CATCH clause (Deviation 193).
#[test]
fn a_halt_after_a_clause_that_queued_a_handler_is_raised_as_the_handler_starts() {
    // spec: cond.halt.raise.handlers
    // spec: cond.halt.deviation.193
    let clause = "x = linein('/nonexistent/zz') || value('ARM', 1)\n";
    let handler = "notready:\n  say 'h1'\n  say 'h2'\n  return\n";
    let untrapped = format!("call on notready\n{clause}say 'after'\nexit\n{handler}");
    let signalled = format!(
        "call on notready\nsignal on halt\n{clause}say 'after'\nexit\n\
         halt: say 'halt label' sigl condition('c'); exit\n{handler}"
    );
    let called = format!(
        "call on notready\ncall on halt name hh\n{clause}say 'after'\nexit\n\
         hh: say 'hh' sigl; return\n{handler}"
    );
    let routine = format!(
        "call on notready name r\n{clause}say 'after'\nexit\n\
         ::routine r\n  say 'r1'\n  say 'r2'\n  return\n"
    );
    let caught = format!(
        "call on notready\ndo\n  {clause}  say 'next in block'\ncatch halt\n\
         say 'caught' condition('c')\nend\nsay 'after'\nexit\n{handler}"
    );
    let stdout = halt_clear_runs(
        "haltclear-handler",
        &[
            ("untrapped.rex", &untrapped),
            ("signalled.rex", &signalled),
            ("called.rex", &called),
            ("routine.rex", &routine),
            ("caught.rex", &caught),
        ],
    );
    assert_eq!(
        stdout,
        "-- untrapped.rex\ncondition 4.1\n\
         -- signalled.rex\nclear\nhalt label 7 HALT\n\
         -- called.rex\nclear\nh1\nhh 8\nh2\nafter\n\
         -- routine.rex\nr1\nr2\ncondition 4.1\n\
         -- caught.rex\nclear\ncaught HALT\nafter\n"
    );
}

/// A halt the RXHLT exit holds (`haltclear`), set by the only clause of an `INTERPRET`'s text:
/// the exit's clear is called as the `CALL ON HALT` trap takes it at that clause's end, and the
/// condition it leaves waiting when the text ends is delivered at the `INTERPRET` clause's end,
/// with `SIGL` that clause's line (Deviation 199). Standard output is the oracle's (r13624),
/// measured with the same driver built against it.
#[test]
fn a_halt_left_waiting_when_an_interpret_ends_is_delivered_at_the_clause() {
    // spec: instr.interpret.deviation.199
    let program = "call on halt name hh\ninterpret \"x = value('ARM', 1)\"\nsay 'after'\nexit\n\
                   hh: say 'hh' sigl; return\n";
    let stdout = halt_clear_runs("haltclear-interpret", &[("left.rex", program)]);
    assert_eq!(stdout, "-- left.rex\nclear\nhh 2\nafter\n");
}

/// A HALT that a SIGINT asks for while the last clause of an `INTERPRET`'s text runs, a clause
/// that owes no handler (`haltexit`, a classic `RexxStart` host): the `CALL ON HALT` handler runs
/// at the `INTERPRET` clause's boundary, with `SIGL` that clause's line, whether or not the host
/// has a halt exit installed, and a halt exit's clear is called as the trap takes it (Deviation
/// 199). In `sleep.rex` the signal ends a `SysSleep` wait; in `command.rex` the command's child
/// sends it. With the exit, standard output is the oracle's, measured with the same driver built
/// against it. With none, ooRexx loses the HALT and prints no `halt` line, as its `rexx` command
/// does.
#[test]
fn a_halt_asked_for_in_an_interpret_texts_last_clause_runs_its_handler() {
    // spec: instr.interpret.deviation.199
    let sleep = "call on halt\naddress system '(sleep 0.2; kill -INT $PPID) >/dev/null 2>&1 &'\n\
                 n = 0\ninterpret 'x = SysSleep(30)'\nn = 1\nsay 'end' n 'sleep answered' x\nexit\n\
                 halt:\n  say 'halt' sigl n\n  return\n";
    let command = "call on halt\nn = 0\ninterpret \"address system 'kill -INT $PPID'\"\nn = 1\n\
                   say 'end' n\nexit\nhalt:\n  say 'halt' sigl n\n  return\n";
    let binary = driver("haltexit");
    let mut stdout = String::new();
    for exits in ["exit", "none"] {
        for file in [("sleep.rex", sleep), ("command.rex", command)] {
            // Unbuffered, so the program's lines and the driver's `clear` come out in the order
            // they happen (Deviation 40), as the oracle's do.
            let output = run_binary_with(
                &binary,
                "haltexit",
                &[file],
                &[exits, file.0],
                &[("REXX_UNBUFFERED", "1")],
                |_| {},
            );
            assert!(output.status.success(), "{output:?}");
            stdout.push_str(&format!("-- {exits} {}\n", file.0));
            stdout.push_str(&String::from_utf8_lossy(&output.stdout));
        }
    }
    assert_eq!(
        stdout,
        "-- exit sleep.rex\nclear\nhalt 4 0\nend 1 sleep answered 4\nrc=0\n\
         -- exit command.rex\nclear\nhalt 3 0\nend 1\nrc=0\n\
         -- none sleep.rex\nhalt 4 0\nend 1 sleep answered 4\nrc=0\n\
         -- none command.rex\nhalt 3 0\nend 1\nrc=0\n"
    );
}

/// A `HALT` that a `RAISE` in a `::routine` or a method offers its caller, taken there by a
/// trap or a CATCH clause, calls the halt exit's clear once, with no halt request pending
/// (`haltclear`, whose flag these programs never arm but one). So does a `RAISE PROPAGATE` of a
/// halt a routine's trap took, a `RAISE` in the routine it called or a halt request, after the
/// clear that trap's taking called. A `HALT` that
/// nothing in the caller takes, a `RAISE` in an internal routine, one two levels down and one the
/// caller's CATCH SYNTAX meets only as error 4.1 call no clear. Standard output is the oracle's
/// (r13624), measured with the same driver built against it.
#[test]
fn a_raised_halt_the_caller_takes_calls_the_halt_exits_clear() {
    // spec: native.calls.halt.clear
    let files: &[(&str, &str)] = &[
        (
            "rcatch.rex",
            "do\n  call r\n  say 'not caught'\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\n::routine r\n  raise halt\n  say 'not here'\n",
        ),
        (
            "rsignal.rex",
            "signal on halt\ncall r\nsay 'no'\nexit\nhalt: say 'signal trap' sigl; exit\n::routine r\n  raise halt\n",
        ),
        (
            "rret.rex",
            "call on halt\nsay r()\nsay 'after'\nexit\nhalt: say 'call trap'; return\n::routine r\n  raise halt return 'RV'\n",
        ),
        (
            "rmethod.rex",
            "do\n  .o~m\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\n::class o\n::method m class\n  raise halt\n",
        ),
        (
            "rany.rex",
            "do\n  call r\ncatch any\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\n::routine r\n  raise halt\n",
        ),
        (
            "rintcaller.rex",
            "signal on halt\ncall i\nsay 'no'\nexit\ni: call r; say 'no2'; return\nhalt: say 'signal trap'; exit\n::routine r\n  raise halt\n",
        ),
        (
            "rprop.rex",
            "do\n  call r\ncatch halt\n  say 'caught' condition('c') .taken\nend\nsay 'after'\nexit\n::routine r\n  signal on halt\n  call s\n  exit\nhalt: .local~taken = 'by r'; raise propagate\n::routine s\n  raise halt\n",
        ),
        (
            "rpropreq.rex",
            "do\n  call r\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\n::routine r\n  signal on halt\n  arm = 1\n  do i = 1 to 3; nop; end\n  exit\nhalt: raise propagate\n",
        ),
        (
            "rnone.rex",
            "call r\nsay 'after'\nexit\n::routine r\n  raise halt\n",
        ),
        (
            "rinternal.rex",
            "do\n  call r\ncatch halt\n  say 'caught'\nend\nsay 'after'\nexit\nr: raise halt\n",
        ),
        (
            "rnested.rex",
            "do\n  call r\ncatch halt\n  say 'caught'\nend\nexit\n::routine r\n  call s\n::routine s\n  raise halt\n",
        ),
        (
            "rsyn.rex",
            "do\n  call r\ncatch syntax\n  say 'caught syntax'\nend\nsay 'after'\nexit\n::routine r\n  raise halt\n",
        ),
    ];
    assert_eq!(
        halt_clear_runs("haltclear-raise", files),
        "-- rcatch.rex\nclear\ncaught HALT\nafter\n-- rsignal.rex\nclear\nsignal trap 2\n-- rret.rex\nclear\nRV\ncall trap\nafter\n-- rmethod.rex\nclear\ncaught HALT\nafter\n-- rany.rex\nclear\ncaught HALT\nafter\n-- rintcaller.rex\nclear\nsignal trap\n-- rprop.rex\nclear\nclear\ncaught HALT by r\nafter\n-- rpropreq.rex\nclear\nclear\ncaught HALT\nafter\n-- rnone.rex\ncondition 4.1\n-- rinternal.rex\ncondition 4.1\n-- rnested.rex\ncondition 4.1\n-- rsyn.rex\ncaught syntax\nafter\n"
    );
}

/// A thrown `HALT` calls the halt exit's clear at each level that takes it, a trap or a CATCH
/// clause: in the same activation, in the caller of an internal routine, a `::routine` or a
/// method, two levels up, and again at the level a `THROW PROPAGATE` or a trap's
/// `RAISE PROPAGATE` passes it to (`haltclear`, whose flag these programs never arm). One that
/// only a `CALL ON HALT` trap or a CATCH SYNTAX clause meets, or that nothing takes, calls none,
/// and the driver sees no condition. One that meets a `SIGNAL ON HALT NAME` trap whose label is
/// missing calls it before the 16.1. Where a program sets `.TAKEN`, it says so after the last
/// clear. Standard output is the oracle's (r13624), measured with the same driver built against
/// it.
#[test]
fn a_thrown_halt_calls_the_halt_exits_clear_where_it_is_taken() {
    // spec: native.calls.halt.clear
    let files: &[(&str, &str)] = &[
        (
            "tcatch.rex",
            "do\n  call r\n  say 'not caught'\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\n::routine r\n  throw halt\n  say 'not here'\n",
        ),
        (
            "tsignal.rex",
            "signal on halt\ncall r\nsay 'no'\nexit\nhalt: say 'signal trap' sigl; exit\n::routine r\n  throw halt\n",
        ),
        (
            "tsame.rex",
            "do\n  throw halt\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\n",
        ),
        (
            "tsamesig.rex",
            "signal on halt\nthrow halt\nsay 'no'\nexit\nhalt: say 'signal trap' sigl; exit\n",
        ),
        (
            "tinternal.rex",
            "do\n  call i\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\ni: throw halt\n",
        ),
        (
            "tnested.rex",
            "do\n  call r\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\n::routine r\n  call s\n::routine s\n  throw halt\n",
        ),
        (
            "tmethod.rex",
            "do\n  .o~m\ncatch halt\n  say 'caught' condition('c')\nend\nsay 'after'\n::class o\n::method m class\n  throw halt\n",
        ),
        (
            "tany.rex",
            "do\n  call r\ncatch any\n  say 'caught' condition('c')\nend\nsay 'after'\nexit\n::routine r\n  throw halt\n",
        ),
        (
            "tprop.rex",
            "do\n  call r\ncatch halt\n  say 'caught' condition('c') .taken\nend\nsay 'after'\nexit\n::routine r\n  do\n    throw halt\n  catch halt\n    .local~taken = 'by r'\n    throw propagate\n  end\n",
        ),
        (
            "tsameprop.rex",
            "do\n  do\n    throw halt\n  catch halt\n    .local~taken = 'inner'\n    throw propagate\n  end\ncatch halt\n  say 'caught' condition('c') .taken\nend\nsay 'after'\n",
        ),
        (
            "tsigprop.rex",
            "do\n  call r\ncatch halt\n  say 'caught' condition('c') .taken\nend\nsay 'after'\nexit\n::routine r\n  signal on halt\n  throw halt\n  exit\nhalt: .local~taken = 'by r'; raise propagate\n",
        ),
        (
            "tcallon.rex",
            "call on halt\ncall r\nsay 'after'\nexit\nhalt: say 'call trap'; return\n::routine r\n  throw halt\n",
        ),
        (
            "tsamecall.rex",
            "call on halt\nthrow halt\nsay 'after'\nexit\nhalt: say 'call trap'; return\n",
        ),
        (
            "tsyn.rex",
            "do\n  throw halt\ncatch syntax\n  say 'caught syntax'\nend\nsay 'after'\n",
        ),
        (
            "tnone.rex",
            "call r\nsay 'after'\nexit\n::routine r\n  throw halt\n",
        ),
        (
            "tnolab.rex",
            "signal on halt name nolab\nthrow halt\nsay 'no'\n",
        ),
        (
            "tnolabr.rex",
            "signal on halt name nolab\ncall r\nsay 'no'\nexit\n::routine r\n  throw halt\n",
        ),
        (
            "tnolabsyn.rex",
            "signal on syntax\nsignal on halt name nolab\nthrow halt\nsay 'no'\nexit\nsyntax: say 'syntax trap' condition('c') rc; exit\n",
        ),
    ];
    assert_eq!(
        halt_clear_runs("haltclear-throw", files),
        "-- tcatch.rex\nclear\ncaught HALT\nafter\n-- tsignal.rex\nclear\nsignal trap 2\n\
         -- tsame.rex\nclear\ncaught HALT\nafter\n-- tsamesig.rex\nclear\nsignal trap 2\n\
         -- tinternal.rex\nclear\ncaught HALT\nafter\n-- tnested.rex\nclear\ncaught HALT\nafter\n\
         -- tmethod.rex\nclear\ncaught HALT\nafter\n-- tany.rex\nclear\ncaught HALT\nafter\n\
         -- tprop.rex\nclear\nclear\ncaught HALT by r\nafter\n\
         -- tsameprop.rex\nclear\nclear\ncaught HALT inner\nafter\n\
         -- tsigprop.rex\nclear\nclear\ncaught HALT by r\nafter\n\
         -- tcallon.rex\ncondition 0.0\n-- tsamecall.rex\ncondition 0.0\n\
         -- tsyn.rex\ncondition 0.0\n-- tnone.rex\ncondition 0.0\n\
         -- tnolab.rex\nclear\ncondition 16.1\n-- tnolabr.rex\nclear\ncondition 16.1\n\
         -- tnolabsyn.rex\nclear\nsyntax trap SYNTAX 16\n"
    );
}

/// `callrexx1`, the classic sample (`samples/api/classic/unix/callrexx`), built against our
/// libraries and run from a copy of its directory with every prompt answered: each `RexxStart`
/// answers as on the oracle -- results the program returns into a null, a large enough and a
/// too-small buffer, arguments, an in-store source and then its image alone -- through the
/// eighth call, which loads a macro. The oracle then ends with SIGSEGV running that macro from
/// the macrospace, where ours runs it and goes on to delete it. The macro is the test's own
/// `macros.rex`, which prints the name it runs under: the one it has in the macrospace, which no
/// file has, and not the path of the file it was loaded from.
#[test]
fn callrexx1_runs_as_on_the_oracle() {
    let sample = repository().join("third_party/ooRexx/samples/api/classic/unix/callrexx");
    let dir = scratch().join("callrexx1");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the sample's directory");
    for entry in std::fs::read_dir(&sample).expect("the sample's sources") {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|extension| extension == "rex") {
            std::fs::copy(&path, dir.join(path.file_name().expect("a name"))).expect("a copy");
        }
    }
    let macro_file = dir.join("macros.rex");
    std::fs::remove_file(&macro_file).expect("the sample's macro");
    std::fs::write(
        &macro_file,
        "parse source . . origin\nsay 'macro started as' origin\n",
    )
    .expect("the test's macro");
    let service = api_socket::private_service();
    let api = service.dir().to_path_buf();
    let mut child = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "120"])
        .arg(testbinaries().join("callrexx1"))
        .current_dir(&dir)
        .env("REXX_API_DIR", &api)
        .env("TERM", "dumb")
        .env(
            "PATH",
            std::env::join_paths([bin_dir(), "/usr/bin".into(), "/bin".into()]).expect("a PATH"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("callrexx1 runs");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().expect("its input");
        let _ = stdin.write_all(&[b'\n'; 20]);
    }
    let output = child.wait_with_output().expect("callrexx1 ends");
    stop_service(&api);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let returned: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("CALLREXX1 - "))
        .collect();
    let oracle: Vec<&str> = CALLREXX1_RETURNS.lines().collect();
    assert_eq!(returned.get(..oracle.len()), Some(&oracle[..]), "{stdout}");
    assert_eq!(returned.len(), oracle.len() + 9, "{stdout}");
    assert!(!dir.join("upload.rex").exists());
    assert!(
        stdout
            .lines()
            .any(|line| line == "macro started as upload.rex"),
        "{stdout}"
    );
}

/// `callrexx1`'s report of each of its first eight `RexxStart` calls on the oracle.
const CALLREXX1_RETURNS: &str = "\
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           8
CALLREXX1 - RESULT-Value:            99999999
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           8
CALLREXX1 - RESULT-Value:            99999999
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           8
CALLREXX1 - RESULT-Value:            99999999
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           1
CALLREXX1 - RESULT-Value:            0
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           1
CALLREXX1 - RESULT-Value:            0
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           0
CALLREXX1 - RESULT-Value:            
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           0
CALLREXX1 - RESULT-Value:            (null)
CALLREXX1 - Back from REXXSTART:  Return Code: 0
CALLREXX1 - RESULT-LENGTH:           0
CALLREXX1 - RESULT-Value:            (null)
";

/// A SIGINT while a classic `RexxStart` runs halts the program and leaves the process running,
/// the handler installed afterwards: an untrapped halt is reported as Error 4.1 and answers -4,
/// a trapped one returns its value. Measured on the oracle with the same driver; ours ended the
/// process (status 130) before `RexxStart` installed the handlers.
#[test]
fn a_sigint_during_rexx_start_halts_the_program_not_the_process() {
    let files = [
        (
            "sleep.rex",
            "say \"sleeping\"\ncall SysSleep 5\nsay \"woke\"\nreturn \"done\"\n",
        ),
        (
            "sleeph.rex",
            "signal on halt\nsay \"sleeping\"\ncall SysSleep 5\nsay \"woke\"\nreturn \"done\"\n\
             halt: return \"halted\"\n",
        ),
    ];
    let output = run_driver("sigint", &files, &["sleep.rex"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\nsleeping\nafter rc=-4 short=-4 result=(null)\nhandler afterwards: default\n"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.ends_with(&expand("Error 4.1:  ⟨4.1¦HALT⟩\n")),
        "{stderr}"
    );
    let output = run_driver("sigint", &files, &["sleeph.rex"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\nsleeping\nafter rc=0 short=0 result=halted\nhandler afterwards: default\n"
    );
}

/// A halting signal that a host's own thread takes, or the thread that called `RexxStart`, ends a
/// SAY that waits for room in a full pipe, as one the interpreter's thread takes does under
/// `rexx`. A handler of the host's own for the signal that breaks the write off is kept and
/// called. One installed with `SA_RESTART` breaks off a write that has written some of the line,
/// which then answers what it wrote, but not one that has written nothing yet, which the system
/// restarts: that SAY keeps waiting, as in ooRexx, and the driver's alarm ends it. Buffered output
/// that waits for room once the program has ended is broken off by the signal too, which no
/// program then takes, so the host's own action for it applies. A halt that the host asks for
/// with `RexxSetHalt` from another thread ends the SAY too, and a trace line that waits for room.
// spec: instr.say.halt bif.charout.std.halt
#[test]
fn a_halting_signal_that_a_hosts_thread_takes_ends_a_waiting_say() {
    let files = [
        (
            "say.rex",
            "signal on halt name h\nsay copies('x', 300000)\nreturn 'ended'\nh: return 'halted'\n",
        ),
        (
            "buffered.rex",
            "do 50; say copies('x', 1000); end\nreturn 'ended'\n",
        ),
        (
            "trace.rex",
            "signal on halt name h\ntrace c\naddress system 'true'\nreturn 'ended'\n\
             h: return 'halted'\n",
        ),
    ];
    for (arguments, expected) in [
        (
            &["say.rex", "host"][..],
            Some("halted, own handler not set\n"),
        ),
        (
            &["say.rex", "caller"][..],
            Some("halted, own handler not set\n"),
        ),
        // Native code's halt ends the write too: a thread of the pool makes it while the
        // activity waits off the baton for it, or for a halt.
        (
            &["say.rex", "sethalt"][..],
            Some("halted, own handler not set\n"),
        ),
        (
            &["trace.rex", "sethalt", "error", "full"][..],
            Some("halted, own handler not set\n"),
        ),
        (
            &["say.rex", "host", "own"][..],
            Some("halted, own handler kept, taken\n"),
        ),
        (
            &["say.rex", "host", "own", "full"][..],
            Some("halted, own handler kept, taken\n"),
        ),
        (
            &["say.rex", "host", "restart"][..],
            Some("halted, own handler kept, taken\n"),
        ),
        (&["say.rex", "host", "restart", "full"][..], None),
        (&["buffered.rex", "host", "none", "full"][..], Some("")),
        (&["buffered.rex", "caller", "none", "full"][..], Some("")),
    ] {
        let output = run_driver("sayhalt", &files, arguments);
        match expected {
            // The host's last write of the program's output, which nobody reads, ends on the
            // signal, which no program takes, so the host's own action for it, the default, ends
            // the host.
            Some("") => assert_eq!(
                output.status.code(),
                Some(128 + 2),
                "{arguments:?}: {output:?}"
            ),
            Some(expected) => {
                assert!(output.status.success(), "{arguments:?}: {output:?}");
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    expected,
                    "{arguments:?}"
                );
            }
            // The runner answers for a driver that SIGALRM ended as a shell does.
            None => assert_eq!(
                output.status.code(),
                Some(128 + 14),
                "{arguments:?}: {output:?}"
            ),
        }
    }
}

/// A halting signal that one instance's program has taken breaks off no later write, of another
/// instance's program, also one created only after it, or of its own: each is written whole, though
/// the stream has no room for a second, and answers so.
// spec: bif.charout.std.halt
#[test]
fn a_signal_that_one_instance_took_leaves_later_writes_whole() {
    for stream in ["error", "output"] {
        let output = run_driver("twostreams", &[], &[stream]);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "first: halted\nsecond: 0 READY\nwhole\nfirst: 0 READY\nwhole\n\
             third: 0 READY\nwhole\n",
            "{stream}: {output:?}"
        );
    }
}

/// A halting signal ends the write of a long report that a host's `DisplayCondition` makes to a
/// standard error that nobody reads: the rest of the report's lines do not wait for room each in
/// turn.
// spec: bif.charout.std.halt
#[test]
fn a_signal_ends_a_report_that_a_host_displays() {
    let output = run_driver("displaylong", &[], &[]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "displayed 42\n",
        "{output:?}"
    );
}

/// The signals of a host whose programs have ended do what the host has them do: its SIGTERM and
/// SIGPIPE end it, the SIGINT it ignores stays ignored, a handler of its own is called, and an
/// action it changed while a program ran stays. A SIGTERM that a program takes as a HALT, trapped
/// or not, spares it. While an instance lives, a signal halts the program it runs, also once a
/// `RexxStart` beside it has ended or a signal has come while it ran none, and SIGTERM ends a host
/// whose instance runs none, one whose program ends before it takes the HALT, and a child forked
/// while a program runs or an instance lives. The oracle keeps its own handlers and an ignored
/// SIGPIPE in every case, the one that replaced the host's handler included, and swallows each
/// signal but the one whose action the host changed while a program ran.
// spec: native.threads.halt, native.threads.signals
// spec: native.threads.signals.deviation.298
#[test]
fn a_hosts_signals_are_its_own_once_its_programs_have_ended() {
    const HANGUP: i32 = 1;
    const INTERRUPT: i32 = 2;
    const PIPE: i32 = 13;
    const TERMINATE: i32 = 15;
    let live = "while the instance lives: installed installed installed ignored\n\
                called: halted\ncalled: halted\n";
    let before = "ignored default default default\n";
    for (case, signal, ends, expected) in [
        ("ended", TERMINATE, true, format!("at the end: {before}")),
        ("ended", HANGUP, true, format!("at the end: {before}")),
        ("ended", PIPE, true, format!("at the end: {before}")),
        (
            "ended",
            INTERRUPT,
            false,
            format!("at the end: {before}alive\n"),
        ),
        (
            "handler",
            TERMINATE,
            false,
            "at the end: ignored own default default\nown handler\nalive\n".to_owned(),
        ),
        (
            "changed",
            TERMINATE,
            false,
            "at the end: ignored own default ignored\nown handler\nalive\n".to_owned(),
        ),
        (
            "idle",
            TERMINATE,
            true,
            format!("{live}at the end: installed installed installed ignored\n"),
        ),
        (
            "idle",
            INTERRUPT,
            false,
            format!("{live}at the end: installed installed installed ignored\nalive\n"),
        ),
        (
            "terminated",
            TERMINATE,
            true,
            format!("{live}at the end: {before}"),
        ),
        (
            "untouched",
            TERMINATE,
            true,
            "at the end: installed installed installed ignored\n".to_owned(),
        ),
        (
            "untouched",
            INTERRUPT,
            false,
            "at the end: installed installed installed ignored\nalive\n".to_owned(),
        ),
        (
            "forks",
            TERMINATE,
            true,
            "a child of a native function: ended\na child beside an idle instance: ended\n\
             called: halted\nat the end: installed installed installed ignored\n"
                .to_owned(),
        ),
        ("fails", TERMINATE, true, String::new()),
        (
            "takes",
            INTERRUPT,
            false,
            format!("trapped: halted\nuntrapped: -4\nat the end: {before}alive\n"),
        ),
    ] {
        let output = run_driver("hostsignals", &[], &[case, &signal.to_string()]);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{case} {signal}: {output:?}"
        );
        // The runner answers for a program that a signal ended as a shell does.
        assert_eq!(
            output.status.code(),
            Some(if ends { 128 + signal } else { 0 }),
            "{case} {signal}"
        );
    }
}

/// The family driver's standard output. The version line is the first line of correxxt's own banner (Deviation 96).
const FAMILY_STDOUT: &str = r#"version correxxt <version> (Open Object Rexx 5.3.0 compatible)
code 3001: ⟨3.1¦&1⟩
code 35929: ⟨35.929⟩
code 40001: ⟨40.1¦&1⟩
code 0: (null)
code 3: (null)
code 99999: (null)
code 999013: ⟨999.13⟩
code 101027: (null)
number 1: (null)
number 200: ⟨3.1¦&1⟩
number 534: ⟨3.901¦&1⟩
number 0: (null)
number 99999: (null)
terminated 1
good ran x
good: rc=0 short=0 result=res x len=5
good ran lead
leading blank: rc=0 short=0 result=res lead len=8
noresult
no result: rc=0 short=0 result=(null) len=0
missing: rc=-3 short=-3 result=preset len=16
//T good: rc=0 short=-99 result=preset len=16
//t bad: rc=-35 short=-99 result=preset len=16
bad: rc=-35 short=-35 result=preset len=16
instore ran a
instore source: rc=0 short=0 result=is a len=4
image filled: yes
instore ran b
instore image: rc=0 short=0 result=is b len=4
macrospace missing: rc=-3 short=-3 result=preset len=16
instore bad: rc=-35 short=-35 result=preset len=16
text as image: rc=-3 short=-3 result=preset len=16
image kept: yes
instore ran d
text as image, with source: rc=0 short=0 result=is d len=4
image replaced: yes
translate instore rc=0 image=yes
instore ran c
translated image: rc=0 short=0 result=is c len=4
translate instore bad rc=-35 image=no
translate rc=0
good ran t
run translated: rc=0 short=0 result=res t len=5
compile encoded rc=0
good ran e
run encoded: rc=0 short=0 result=res e len=5
translate bad rc=-35 exists=0
translate missing rc=-3
translate no output rc=0
idle halt=1 trace=1 reset=1
halt from another thread=0
runner loop.rex: rc=0 short=0 result=halted at 
after the run=1
runner self.rex: rc=0 short=0 result=halted 0
runner trace.rex: rc=0 short=0 result=0 0 O
"#;

/// The family driver's standard error on the oracle, `{dir}` the directory it ran in.
const FAMILY_STDERR: &str = r#"Error 3:  ⟨3⟩
Error 3.901:  ⟨3.901¦nothere.rex⟩
     2 *-* if then
Error 35 running {dir}/bad.rex line 2:  ⟨35⟩
Error 35.929:  ⟨35.929⟩
     2 *-* if then
Error 35 running {dir}/bad.rex line 2:  ⟨35⟩
Error 35.929:  ⟨35.929⟩
Error 3:  ⟨3⟩
Error 3.1:  ⟨3.1¦nores.rex⟩
     1 *-* if then
Error 35 running ibad line 1:  ⟨35⟩
Error 35.929:  ⟨35.929⟩
Error 3:  ⟨3⟩
Error 3.1:  ⟨3.1¦itext⟩
     2 *-* if then
Error 35 running {dir}/bad.rex line 2:  ⟨35⟩
Error 35.929:  ⟨35.929⟩
Error 3:  ⟨3⟩
Error 3.901:  ⟨3.901¦nothere.rex⟩
       +++ "LINUX COMMAND {dir}/trace.rex"
     2 *-* a = 1 + 1
       >>>   "2"
⟨101.5⟩
     3 *-* y = selftrace(1)
       >>>   "0"
"#;

/// The `rxmath` and `rxregexp` extension groups, on this crate's Rust libraries and its own
/// `rxregexp.cls`, with nothing on the library path: the oracle's counts, recorded from the full
/// checkout.
#[test]
fn the_rust_extension_library_groups_match_the_oracles_counts() {
    for (dir, group, ran, assertions) in [
        ("extensions/rxmath", "RxMath", 289, 478),
        ("extensions/rxregexp", "rxregexp", 41, 16551),
    ] {
        let outcome = run_group(dir, group, library_path(false));
        assert_eq!(
            (outcome.ran, outcome.assertions, outcome.failed.len()),
            (ran, assertions, 0),
            "{group}:\n{}",
            outcome.stdout
        );
    }
}

/// The `rxsock` group on this crate's Rust library and its own `socket.cls`: the oracle's
/// counts, recorded from the full checkout. Its
/// client and server activities talk over loopback port 8083.
#[test]
fn the_rxsock_group_matches_the_oracles_counts() {
    let outcome = run_group("extensions/rxsock", "socketClass", library_path(false));
    assert_eq!(
        (outcome.ran, outcome.assertions, outcome.failed.len()),
        (34, 266, 0),
        "{}",
        outcome.stdout
    );
}

/// The `streamSocketClass` group on this crate's own `streamsocket.cls` and `smtp.cls`: the
/// oracle's counts, recorded from the full checkout, but for `TEST_SMTP_CONNECT`, which
/// [`NOT_RUN`] leaves out. Its sockets are loopback pairs on ports the system gives; a long write
/// meets a receive in another activity.
#[test]
fn the_streamsocket_group_matches_the_oracles_counts() {
    let outcome = run_group(
        "extensions/rxsock",
        "streamSocketClass",
        library_path(false),
    );
    assert_eq!(
        (outcome.ran, outcome.assertions, outcome.failed.len()),
        (7, 57, 0),
        "{}",
        outcome.stdout
    );
}

/// `PATH` for a run of an extension group: `rexx`'s directory, then `packages`, then the
/// system's.
fn path_with(packages: &[&str]) -> PathBuf {
    let extensions = repository().join("third_party/ooRexx/extensions");
    std::env::join_paths(
        [bin_dir()]
            .into_iter()
            .chain(packages.iter().map(|dir| extensions.join(dir)))
            .chain(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            )),
    )
    .expect("a PATH")
    .into()
}

/// The groups of the two C++ extensions `scripts/build-extensions.sh` compiles from their own
/// sources against this workspace's libraries, and of this crate's own `logicalwrapper.cls`: the
/// oracle's counts, recorded from the full checkout. The package `ncurses.cls`, which this crate
/// does not ship, is read from its source directory, the file the oracle installs. `hostemu` is
/// this crate's own library here, whose name is found before a file.
#[test]
fn the_built_extension_groups_match_the_oracles_counts() {
    let libraries = std::env::join_paths([extensions()]).expect("a library path");
    assert!(
        extensions().join("liborxncurses.so").is_file(),
        "orxncurses was not built: this host has no ncurses headers"
    );
    for (dir, group, packages, ran, assertions) in [
        ("extensions/hostemu", "hostemu", &[][..], 27, 83),
        (
            "extensions/platform/unix/ncurses",
            "ncurses",
            &["orxncurses"][..],
            1,
            4,
        ),
        (
            "extensions/logicalwrapper",
            "LogicalWrapper",
            &[][..],
            16,
            50,
        ),
    ] {
        let path = path_with(packages);
        let outcome = run_group_in(dir, group, libraries.clone(), &[("PATH", &path)]);
        assert_eq!(
            (outcome.ran, outcome.assertions, outcome.failed.len()),
            (ran, assertions, 0),
            "{group}:\n{}",
            outcome.stdout
        );
    }
}

/// `hostemu` as built from ooRexx's sources, under a name this crate has no library of. Its
/// loader registers a classic subcommand handler, `TEST_HI` halts the program from it through
/// `RexxSetHalt` on its own thread, and `EXECIO` uses the variable pool and the session queue.
#[test]
fn the_built_hostemu_matches_the_oracles_counts() {
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
    let library = |name: &str| extensions().join(format!("{DLL_PREFIX}{name}{DLL_SUFFIX}"));
    std::fs::copy(library("hostemu"), library("hostemuc")).expect("the library is copied");
    let outcome = run_edited_group(
        "extensions/hostemu",
        "hostemu",
        std::env::join_paths([extensions()]).expect("a library path"),
        &[("PATH", &path_with(&[]))],
        |group| {
            let text = std::fs::read(group).expect("the group");
            let text = String::from_utf8_lossy(&text);
            let edited = text.replace("\"hostemu\" LIBRARY", "\"hostemuc\" LIBRARY");
            assert_ne!(text, edited);
            std::fs::write(group, edited).expect("the group is written");
        },
    );
    assert_eq!(
        (outcome.ran, outcome.assertions, outcome.failed.len()),
        (27, 83, 0),
        "{}",
        outcome.stdout
    );
}

/// Review Focus 5: the build's check refuses an extension whose `librexx.so.4` the loader finds
/// in the oracle's `lib` directory, first on `LD_LIBRARY_PATH`, rather than passing against
/// C++. A build of its own has its `librexx.so.4` removed after, so the loader, finding nothing
/// on the recorded search path, goes on to `LD_LIBRARY_PATH`; the same check of the intact
/// build under the same environment passes, the recorded search path winning.
#[test]
fn the_extension_check_refuses_the_oracles_librexx() {
    let oracle_lib = repository().join("third_party/oracle/lib");
    let script = |arguments: &[&std::ffi::OsStr]| {
        Command::new(repository().join("scripts/build-extensions.sh"))
            .args(arguments)
            .env("LD_LIBRARY_PATH", &oracle_lib)
            .output()
            .expect("the build script runs")
    };
    let passing = script(&[
        "--check-only".as_ref(),
        "--out".as_ref(),
        extensions().as_os_str(),
    ]);
    assert!(passing.status.success(), "{passing:?}");
    let deps = cdylibs::libs_dir(scratch());
    let out = scratch().join("extensions-without-librexx");
    let _ = std::fs::remove_dir_all(&out);
    let built = script(&[
        "--libs".as_ref(),
        deps.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    assert!(built.status.success(), "{built:?}");
    for name in ["librexx.so.4", "librexx.so"] {
        std::fs::remove_file(out.join(name)).expect("the library is removed");
    }
    let refused = script(&["--check-only".as_ref(), "--out".as_ref(), out.as_os_str()]);
    let _ = std::fs::remove_dir_all(&out);
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{refused:?}");
    assert!(
        stderr.contains("resolves librexx.so.4 outside")
            && stderr.contains(&oracle_lib.join("librexx.so.4").display().to_string()),
        "{stderr}"
    );
}

/// The `rxunixsys` group on this crate's Rust library: the oracle's counts and failing tests,
/// recorded from the full checkout. An oracle built without a crypt library fails
/// `TEST_SYSCRYPT`, for want of `SysCrypt`. The six `TEST_SYSSTAT_*` failures are
/// the group's `socket` constant, `$XDG_RUNTIME_DIR/.ooRexx-...service`: the oracle's `rxapi`
/// socket, which this crate's service, under `REXX_API_DIR`, does not create. The run is given
/// an empty `XDG_RUNTIME_DIR` so that the path is absent whatever the host runs; with a socket
/// there both engines pass those six. `TEST_WORDEXP` passes on the oracle and fails here, where
/// `SysWordexp("*")` is refused (Deviation 90).
#[test]
fn the_rxunixsys_group_matches_the_oracle_but_for_the_refused_wordexp() {
    let runtime = scratch().join("rxunixsys-runtime");
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::create_dir_all(&runtime).expect("a runtime directory");
    let outcome = run_group_in(
        "extensions/platform/unix/rxunixsys",
        "SysUnix",
        library_path(false),
        &[("XDG_RUNTIME_DIR", &runtime)],
    );
    let failed: Vec<&str> = outcome.failed.iter().map(String::as_str).collect();
    assert_eq!(
        (outcome.ran, outcome.assertions, failed),
        (
            31,
            164,
            vec![
                "TEST_SYSSTAT_DEVICE",
                "TEST_SYSSTAT_IDS",
                "TEST_SYSSTAT_INODE",
                "TEST_SYSSTAT_NUMBERLINKS",
                "TEST_SYSSTAT_PERMISSIONS",
                "TEST_SYSSTAT_SIZE",
                "TEST_WORDEXP",
            ]
        ),
        "{}",
        outcome.stdout
    );
}

/// `METHODPackage.cls`, the class ooTest's `API/oo/METHOD` group binds `orxmethod`'s methods in.
fn method_package() -> String {
    std::fs::read_to_string(repository().join("ootest/ooRexx/API/oo/METHODPackage.cls"))
        .expect("METHODPackage.cls is readable")
}

/// `CallRoutine` runs its routine on a fresh activation stack, as the oracle does for a
/// dispatcher: the routine has no Rexx caller. A non-SYNTAX condition it `RAISE`s untrapped is
/// kept for the native caller's `CheckCondition` and `GetConditionInfo` and goes no further; a
/// native routine's frame has no context and its caller's variables do not exist; a condition
/// object `GetConditionInfo` answers has the frames of the levels it left, which a later error
/// does not inherit. The expected output is the oracle's.
#[test]
fn call_routine_runs_without_a_rexx_caller() {
    let stdout = run_program(
        "call-routine",
        include_str!("classic_api/call_routine.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        "ending []\n\
         \x20 alone: result The NIL object raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 own trap: result The NIL object raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 passed on: result The NIL object raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 internal: result The NIL object raised 1 USER FLOOD / rising / The NIL object\n\
         ending [additional ('north')]\n\
         \x20 alone: result The NIL object raised 1 USER FLOOD / rising / north\n\
         \x20 own trap: result The NIL object raised 1 USER FLOOD / rising / north\n\
         \x20 passed on: result The NIL object raised 1 USER FLOOD / rising / north\n\
         \x20 internal: result The NIL object raised 1 USER FLOOD / rising / north\n\
         ending [return 'sandbags']\n\
         \x20 alone: result sandbags raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 own trap: result sandbags raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 passed on: result sandbags raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 internal: result dry raised 0 The NIL object / The NIL object / The NIL object\n\
         ending [exit 'evacuated']\n\
         \x20 alone: result evacuated raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 own trap: result evacuated raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 passed on: result evacuated raised 1 USER FLOOD / rising / The NIL object\n\
         \x20 internal: result evacuated raised 1 USER FLOOD / rising / The NIL object\n\
         SYNTAX 88.907 with 3 frames\n\
         \x20 0 ROUTINE without a context of the routine\n\
         \x20 1 METHOD without a context\n\
         \x20 2 PROGRAM at 19\n\
         SYNTAX 41.1 with 3 frames\n\
         \x20 0 ROUTINE at 2 of the routine\n\
         \x20 1 METHOD without a context\n\
         \x20 2 PROGRAM at 19\n\
         the Rexx one is at 2 of gauge\n\
         variables: The NIL object The NIL object The NIL object 0 0 0 144 mine\n\
         syntax: 36 1\n"
    );
}

/// `DecodeConditionInfo` as the oracle decodes it: only a `SYNTAX` condition has a code, the
/// `RC` of `ERROR` and `FAILURE` is given where it is a whole number, and the description and
/// additional information only where they are a string and an array; the condition object has
/// the string value of `RAISE`'s description (r[instr.raise.description]), so an Array
/// description is reported as its items. The expected output is the oracle's.
#[test]
fn decode_condition_info_gives_what_the_structure_declares() {
    let stdout = run_program(
        "decode-condition",
        include_str!("classic_api/decode_condition.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        "SYNTAX | 41001 | 41 |  | array of 1 | 0\n\
         FAILURE | 0 | -9 |  | The NIL object | 0\n\
         ERROR | 0 | 0 |  | The NIL object | 0\n\
         ERROR | 0 | 255 |  | The NIL object | 0\n\
         ERROR | 0 | 0 |  | The NIL object | 0\n\
         ERROR | 0 | -40 |  | The NIL object | 0\n\
         ERROR | 0 | 3 |  | The NIL object | 0\n\
         USER JAM | 0 | 0 | 42 | The NIL object | 0\n\
         USER JAM | 0 | 0 | top | The NIL object | 0\n\
         USER JAM | 0 | 0 |  | array of 3 | 0\n\
         NOTREADY | 0 | 0 | no paper | The NIL object | 0\n\
         USER JAM | 0 | 0 | stuck | The NIL object | 0\n"
    );
}

/// `DecodeConditionInfo` over a directory whose DESCRIPTION is a number (Deviation 173,
/// r[native.calls.deviation.173]): a number an operator made and the literal `12` are reported
/// here and not by the oracle, which reports none (`The NIL object`) for those two. The other
/// rows are the oracle's.
#[test]
fn decode_condition_info_reports_a_number_description_the_oracle_leaves_out() {
    let stdout = run_program(
        "decode-number-description",
        include_str!("classic_api/decode_number_description.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        "1 | USER | 5 | 0\n\
         2 | USER | 12 | 0\n\
         3 | USER | abc | 0\n\
         4 | USER | 3.5 | 0\n\
         5 | USER | The NIL object | 0\n"
    );
}

/// An `ERROR` that native code raises with `RaiseConditionObject` and an `RC` that is not a
/// string is matched by a CATCH clause through `==` on the object, also where a `CALL ON ERROR`
/// trap is in force, and not by a code that is its string value
/// (`r[instr.catch.code.object]`). The expected output is the oracle's.
#[test]
fn a_native_error_with_an_object_rc_is_caught_by_that_object() {
    let stdout = run_program(
        "catch-native-object-rc",
        include_str!("classic_api/catch_native_object_rc.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(stdout, "plain: object code\ncall on: object code\nend\n");
}

/// `RaiseCondition` and `RaiseConditionObject` as the oracle raises them: an untrapped `HALT`
/// or `NOMETHOD` is an error, `SYNTAX` cannot be raised by name, the call answers the
/// condition's `RESULT` or else its own return value, the object raised is a copy of the one
/// given with its `RC` and what a `SYNTAX` code implies, the caller's `::OPTIONS ERROR SYNTAX`
/// applies, and an object that describes no condition is 93.983. The expected output is the
/// oracle's.
#[test]
fn raise_condition_and_raise_condition_object_raise_as_the_oracle_does() {
    let stdout = run_program(
        "raise-condition",
        include_str!("classic_api/raise_condition.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        expand(
            "- RaiseCondition, the condition trapped\n\
             \x20 HALT at The NIL object traceback List description=the bell rang propagated=0\n\
             \x20 NOMETHOD at The NIL object traceback List description= propagated=0\n\
             \x20 ERROR at The NIL object traceback List description=ring twice propagated=0\n\
             - only SYNTAX trapped\n\
             \x20 SYNTAX at The NIL object traceback List code=4.1 rc=4 description= additional=1 from HALT propagated=0 errortext=⟨4⟩ message=⟨4.1¦HALT⟩\n\
             \x20 SYNTAX at The NIL object traceback List code=97.5 rc=97 description= additional=no items propagated=0 errortext=⟨97⟩ message=⟨97.5⟩\n\
             \x20 SYNTAX at The NIL object traceback List code=97.1 rc=97 description= additional=2 from  propagated=0 errortext=⟨97⟩ message=⟨97.1¦an Array¦SWIM⟩\n\
             \x20 nothing for USER IGNORED\n\
             \x20 went on after the raise: 1\n\
             \x20 SYNTAX at 81 traceback List code=93.984 rc=93 description= additional=no items propagated=1 errortext=⟨93⟩ message=⟨93.984⟩\n\
             - the answer of the call\n\
             \x20 untrapped 0\n\
             \x20 untrapped, with a result a parcel\n\
             \x20 trapped 0\n\
             \x20 the postman came for USER POST\n\
             \x20 trapped, with a result a parcel\n\
             \x20 the postman came for USER POST\n\
             - RaiseConditionObject, an object that a trap got\n\
             \x20 SYNTAX at 94 traceback List code=40.1 rc=40 description=cannot sail additional=1 from FERRY propagated=1 errortext=⟨40⟩ message=⟨40.1¦FERRY⟩\n\
             \x20 the same object 0 the same ADDITIONAL 1\n\
             \x20 ERROR at 2 traceback List rc=127 description=ring twice propagated=0\n\
             \x20 HALT at 2 traceback List description=the bell rang propagated=0\n\
             \x20 SYNTAX at The NIL object traceback List code=4.1 rc=4 description= additional=1 from HALT propagated=0 errortext=⟨4⟩ message=⟨4.1¦HALT⟩\n\
             \x20 NOMETHOD at 2 traceback List description=SWIM additional=a Set propagated=0\n\
             \x20 SYNTAX at The NIL object traceback List code=97.1 rc=97 description= additional=2 from a Set propagated=0 errortext=⟨97⟩ message=⟨97.1¦a Set¦SWIM⟩\n\
             - a directory made by hand\n\
             \x20 USER NOTE at The NIL object traceback List description=written by hand propagated=0\n\
             \x20 SYNTAX at 94 traceback List code=40.1 rc=40 description= additional=1 from PENCIL propagated=1 errortext=⟨40⟩ message=⟨40.1¦PENCIL⟩\n\
             \x20 SYNTAX at 94 traceback List code=93.983 rc=93 description= additional=2 from ADDITIONAL propagated=1 errortext=⟨93⟩ message=⟨93.983¦ADDITIONAL¦an array for a SYNTAX condition⟩\n\
             \x20 SYNTAX at 94 traceback List code=93.983 rc=93 description= additional=2 from CODE propagated=1 errortext=⟨93⟩ message=⟨93.983¦CODE¦an error code from 1 to 99.999⟩\n\
             \x20 SYNTAX at 94 traceback List code=93.983 rc=93 description= additional=2 from CODE propagated=1 errortext=⟨93⟩ message=⟨93.983¦CODE¦an error code from 1 to 99.999⟩\n\
             \x20 SYNTAX at 94 traceback List code=93.983 rc=93 description= additional=2 from CODE propagated=1 errortext=⟨93⟩ message=⟨93.983¦CODE¦an error code from 1 to 99.999⟩\n\
             \x20 SYNTAX at 94 traceback List code=93.983 rc=93 description= additional=2 from CONDITION propagated=1 errortext=⟨93⟩ message=⟨93.983¦CONDITION¦a string⟩\n\
             \x20 SYNTAX at 94 traceback List code=93.948 rc=93 description= additional=2 from 1 propagated=1 errortext=⟨93⟩ message=⟨93.948¦1¦Directory⟩\n\
             \x20 SYNTAX at 93 traceback List code=93.911 rc=93 description= additional=1 from 1 propagated=1 errortext=⟨93⟩ message=⟨93.911¦1⟩\n\
             - ::OPTIONS ERROR SYNTAX in the caller\n\
             \x20 SYNTAX at 1 traceback List code=98.970 rc=98 description= additional=2 from ring twice propagated=1 errortext=⟨98⟩ message=⟨98.970¦ring twice¦⟩\n\
             \x20 the trap took ERROR and rc 127\n\
             \x20 nothing\n"
        )
    );
}

/// `NewArray` with a size above the largest array is 93.959, where
/// it sent `NEW` to `Array` and raised what that raises for the size. The expected output is
/// the oracle's.
// A 32-bit `size_t` holds at most 4294967295, below the largest array's 10^17 items, so there
// `NewArray` is never handed a size past it: each of these sizes fails the method's `size_t`
// argument first.
#[cfg(target_pointer_width = "64")]
#[test]
fn new_array_refuses_a_size_above_the_largest_array() {
    let stdout = run_program(
        "new-array",
        include_str!("classic_api/new_array.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        expand(
            "2305843009213693953 93.959 ⟨93.959¦100000000000000000⟩\n\
         2305843009213693952 93.959 ⟨93.959¦100000000000000000⟩\n\
         18446744073709551615 93.959 ⟨93.959¦100000000000000000⟩\n\
         5 ok 5\n"
        )
    );
}

/// A package `LoadPackageFromData` loads is in the instance's `::REQUIRES` cache under its
/// name, as the oracle adds it: a `::REQUIRES` of the name finds it with no file of that
/// name, and a second load answers it without running anything. The expected output is the
/// oracle's.
#[test]
fn load_package_from_data_is_found_by_requires() {
    let stdout = run_program(
        "package-from-data",
        include_str!("classic_api/package_from_data.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        "the pantry opens\n\
         Package pantry-of-the-day.cls 1\n\
         breakfast thick\n\
         lunch thick\n\
         supper thick\n\
         pantry-of-the-day.cls 1\n\
         the cellar opens\n\
         cellar.cls 0\n"
    );
}

/// `LoadPackage` and `LoadPackageFromData` of a package whose prologue another activity runs,
/// called by a library's method, answer once the prologue has ended: a third activity sets the
/// flag it waits for only after the load has had time to answer. The package answered is the one
/// the other activity's load answers.
// spec: env.search.required
#[test]
fn load_package_answers_once_another_activitys_prologue_has_ended() {
    let stdout = run_program_within(
        "60",
        "load-package-prologue",
        include_str!("classic_api/load_package_prologue.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        "TestLoadPackage ended\n\
         TestLoadPackage 1\n\
         TestLoadPackageFromData ended\n\
         TestLoadPackageFromData 1\n"
    );
}

fn function_package() -> String {
    std::fs::read_to_string(repository().join("ootest/ooRexx/API/oo/FUNCTIONPackage.cls"))
        .expect("FUNCTIONPackage.cls is readable")
}

/// `::OPTIONS ERROR SYNTAX` turns only an `ERROR` a command handler raises into 98.970, as the
/// oracle tests it: any other condition the handler raises is raised as itself, trapped or
/// ignored, and meets only its own `::OPTIONS` -- `NOTREADY SYNTAX` makes a handler's
/// `NOTREADY` 98.974. The expected output is the oracle's.
#[test]
fn error_syntax_escalates_only_a_handler_error() {
    let stdout = run_program(
        "handler-condition-options",
        include_str!("classic_api/handler_condition_options.rex"),
        &[("FUNCTIONPackage.cls", &function_package())],
    );
    assert_eq!(
        stdout,
        "USER STORM\n\
         \x20 []\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard USER STORM USER STORM\n\
         \x20   trap [signal on]: left 7, heard USER STORM USER STORM\n\
         \x20 [error syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard USER STORM USER STORM\n\
         \x20   trap [signal on]: left 7, heard USER STORM USER STORM\n\
         \x20 [failure syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard USER STORM USER STORM\n\
         \x20   trap [signal on]: left 7, heard USER STORM USER STORM\n\
         \x20 [notready syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard USER STORM USER STORM\n\
         \x20   trap [signal on]: left 7, heard USER STORM USER STORM\n\
         NOTREADY\n\
         \x20 []\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard NOTREADY NOTREADY\n\
         \x20   trap [signal on]: left 7, heard NOTREADY NOTREADY\n\
         \x20 [error syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard NOTREADY NOTREADY\n\
         \x20   trap [signal on]: left 7, heard NOTREADY NOTREADY\n\
         \x20 [failure syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard NOTREADY NOTREADY\n\
         \x20   trap [signal on]: left 7, heard NOTREADY NOTREADY\n\
         \x20 [notready syntax]\n\
         \x20   trap []: SYNTAX 98.974, no handler\n\
         \x20   trap [call on]: went on 7, heard NOTREADY NOTREADY\n\
         \x20   trap [signal on]: left 7, heard NOTREADY NOTREADY\n\
         ERROR\n\
         \x20 []\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard ERROR ERROR\n\
         \x20   trap [signal on]: left 7, heard ERROR ERROR\n\
         \x20 [error syntax]\n\
         \x20   trap []: SYNTAX 98.970, no handler\n\
         \x20   trap [call on]: went on 7, heard ERROR ERROR\n\
         \x20   trap [signal on]: left 7, heard ERROR ERROR\n\
         \x20 [failure syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard ERROR ERROR\n\
         \x20   trap [signal on]: left 7, heard ERROR ERROR\n\
         \x20 [notready syntax]\n\
         \x20   trap []: went on 7, no handler\n\
         \x20   trap [call on]: went on 7, heard ERROR ERROR\n\
         \x20   trap [signal on]: left 7, heard ERROR ERROR\n"
    );
}

/// A matching CATCH clause takes a condition a native command handler raises ahead of the
/// `::OPTIONS` that would make a SYNTAX error of it (`r[instr.catch.options]`); a clause that
/// does not match, or none, leaves the option to act. The expected output is the oracle's.
#[test]
fn catch_takes_a_handler_condition_ahead_of_options_syntax() {
    let stdout = run_program(
        "handler-condition-catch",
        include_str!("classic_api/handler_condition_catch.rex"),
        &[("FUNCTIONPackage.cls", &function_package())],
    );
    assert_eq!(
        stdout,
        "ERROR catch: caught 7\n\
         ERROR catch any: caught 7\n\
         ERROR catch user: SYNTAX 98.970\n\
         ERROR none: SYNTAX 98.970\n\
         FAILURE catch: caught 7\n\
         FAILURE catch any: caught 7\n\
         FAILURE catch user: SYNTAX 98.971\n\
         FAILURE none: SYNTAX 98.971\n\
         LOSTDIGITS catch: caught 7\n\
         LOSTDIGITS catch any: caught 7\n\
         LOSTDIGITS catch user: SYNTAX 98.972\n\
         LOSTDIGITS none: SYNTAX 98.972\n\
         NOSTRING catch: caught 7\n\
         NOSTRING catch any: caught 7\n\
         NOSTRING catch user: SYNTAX 98.973\n\
         NOSTRING none: SYNTAX 98.973\n\
         NOTREADY catch: caught 7\n\
         NOTREADY catch any: caught 7\n\
         NOTREADY catch user: SYNTAX 98.974\n\
         NOTREADY none: SYNTAX 98.974\n\
         FAILURE catch error: caught 7\n\
         ERROR catch error 7: caught 7\n\
         ERROR catch error 8: SYNTAX 98.970\n"
    );
}

/// A native method that runs in the frame a command handler ran in before it still meets
/// `::OPTIONS NOTREADY SYNTAX` when it raises NOTREADY: the frame no longer counts as a
/// handler's, whose condition the command would escalate instead. The expected output is the
/// oracle's.
#[test]
fn a_native_call_after_a_handler_meets_its_options_syntax() {
    let stdout = run_program(
        "native-frame-after-handler",
        include_str!("classic_api/native_frame_after_handler.rex"),
        &[
            ("FUNCTIONPackage.cls", &function_package()),
            ("METHODPackage.cls", &method_package()),
        ],
    );
    assert_eq!(
        stdout,
        "before: SYNTAX 98.974\n\
         after a handler: SYNTAX 98.974\n"
    );
}

/// A matching CATCH clause takes a condition a native method raises ahead of the `::OPTIONS`
/// that would make a SYNTAX error of it, for each of the five conditions those options name
/// (`r[instr.catch.options]`); a clause that does not match, or none, leaves the option to act.
/// A `RaiseCondition` ERROR carries no return code, so a clause with a code does not match it;
/// a `RaiseConditionObject` ERROR's code is its `RC` entry, compared by `==` where it is not a
/// string, and a condition that `==` raises is raised in place of the ERROR
/// (`r[instr.catch.code.object]`). The expected output follows the rule;
/// the oracle's differs where a clause with a code does not match: it goes on after the block,
/// neither caught nor escalated. That is an oracle defect, not followed (owner ruling on #1745,
/// oracle-defects list entry `native-condition-coded-catch-falls-through`).
#[test]
fn catch_takes_a_native_condition_ahead_of_options_syntax() {
    let stdout = run_program(
        "native-condition-catch",
        include_str!("classic_api/native_condition_catch.rex"),
        &[("METHODPackage.cls", &method_package())],
    );
    assert_eq!(
        stdout,
        "ERROR catch: caught ERROR\n\
         ERROR catch any: caught ERROR\n\
         ERROR catch user: SYNTAX 98.970\n\
         ERROR none: SYNTAX 98.970\n\
         FAILURE catch: caught FAILURE\n\
         FAILURE catch any: caught FAILURE\n\
         FAILURE catch user: SYNTAX 98.971\n\
         FAILURE none: SYNTAX 98.971\n\
         LOSTDIGITS catch: caught LOSTDIGITS\n\
         LOSTDIGITS catch any: caught LOSTDIGITS\n\
         LOSTDIGITS catch user: SYNTAX 98.972\n\
         LOSTDIGITS none: SYNTAX 98.972\n\
         NOSTRING catch: caught NOSTRING\n\
         NOSTRING catch any: caught NOSTRING\n\
         NOSTRING catch user: SYNTAX 98.973\n\
         NOSTRING none: SYNTAX 98.973\n\
         NOTREADY catch: caught NOTREADY\n\
         NOTREADY catch any: caught NOTREADY\n\
         NOTREADY catch user: SYNTAX 98.974\n\
         NOTREADY none: SYNTAX 98.974\n\
         FAILURE catch error: SYNTAX 98.971\n\
         ERROR catch error 7: SYNTAX 98.970\n\
         object catch error 7: caught 7\n\
         object catch error 8: SYNTAX 98.970\n\
         array catch error code: caught Array\n\
         array catch error 7: SYNTAX 98.970\n\
         array catch error by a failing ==: SYNTAX 42.3\n\
         internal call: caught\n"
    );
}

/// A host's attached threads that detach in a destructor that runs as each thread ends, of a
/// POSIX key made before or after the instance or of a `thread_local` object made before or after
/// the thread attaches, are detached, also after a call through the context there: the call is
/// made, as on ooRexx r14385, in all eight.
// spec: native.threads.attach
#[test]
fn a_thread_detaches_in_a_destructor_that_runs_as_it_ends() {
    for how in ["key", "local"] {
        for order in ["early", "late"] {
            for (what, call) in [("detach", ""), ("call", "call made\n")] {
                let output = run_driver("hostexit", &[], &[how, order, what]);
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    format!("{call}detached\n{call}detached\n{call}detached\njoined\nterminated\n"),
                    "{how} {order} {what}: {output:?}"
                );
                assert!(output.status.success(), "{how} {order} {what}: {output:?}");
                assert!(output.stderr.is_empty(), "{how} {order} {what}: {output:?}");
            }
        }
    }
}
