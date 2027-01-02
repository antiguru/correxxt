//! **Attached threads** (`r[native.threads.attach]`). The extension
//! `tests/attached_threads/attach.cpp`, compiled with `g++` against this worktree's `include/` and
//! staged in each test's own directory, starts threads that attach to the interpreter through the
//! instance a call's thread context links, send messages, and detach. The programs beside it start
//! them and run Rexx code, waiting with `SysSleep` until every thread has detached, then print what
//! the messages did. Each expectation is literal. Under `REXX_CORPUS_GATE` the oracle runs the same
//! program from the same directory and must print the same.

#![cfg(target_os = "linux")]

mod support;

#[path = "../../capi-rxapi/tests/support/cdylibs.rs"]
mod cdylibs;

use std::fmt::Write as _;
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

/// The address-space limit in KiB each run is under, which `bounded-run -v` sets.
const MEMORY_LIMIT_KIB: &str = "4194304";

/// The seconds `bounded-run` gives each run before it kills it, so a run that deadlocks fails
/// instead of hanging. An oracle run whose output is compared gets the same.
const SECONDS: &str = "120";

/// The exit status a run answers: its exit code, or 128 plus the signal that killed it, as a
/// shell reports it. A run killed by SIGKILL reads 137, whether `bounded-run` sent the signal or
/// the test did.
const KILLED: i32 = 137;

/// The `rxapi` service binary beside `rexx`, which `rexx` starts for an API call that needs it.
fn rxapi() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_rexx")).with_file_name("rxapi")
}

/// Fails a test that needs the `rxapi` service when the binary is missing. Cargo builds it only
/// for a workspace build, and a per-package build leaves it out, so the test fails here instead
/// of as an error from the first `RxFuncAdd`.
fn assert_rxapi() {
    let path = rxapi();
    assert!(
        path.is_file(),
        "the `rxapi` binary is missing beside `rexx` ({}): build it with `cargo build --workspace` \
         or `cargo build -p correxxt-rxapi` before running these tests",
        path.display()
    );
}

/// A command that runs its arguments under [`MEMORY_LIMIT_KIB`] of address space, killed by
/// `bounded-run` after `seconds`.
fn capped(seconds: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command.args(["-v", MEMORY_LIMIT_KIB, "-s", "KILL", seconds]);
    command
}

/// The processes below `pid`, children first.
fn descendants(pid: u32) -> Vec<u32> {
    let children =
        fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
    let mut found = Vec::new();
    for child in children.split_whitespace() {
        let child: u32 = child.parse().expect("a process id");
        found.push(child);
        found.extend(descendants(child));
    }
    found
}

/// The command name of the process `pid`, while it lives.
fn process_name(pid: u32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|name| name.trim_end().to_owned())
}

/// `status` as a shell reports it: the exit code, or 128 plus the signal that ended the process.
fn exit_status(status: ExitStatus) -> i32 {
    status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .unwrap_or(-1)
}

/// `g++` compiling the fixture `source` against this worktree's `include/`, with `arguments` after
/// the source.
fn compile(source: &str, arguments: &[&str]) -> Command {
    let include = worktree().join("include");
    let mut command = Command::new("g++");
    command
        .arg(format!("-I{}", include.display()))
        .arg(format!("-I{}", include.join("platform/unix").display()))
        .arg(fixture(source))
        .args(arguments);
    command
}

const GATE_ENV: &str = "REXX_CORPUS_GATE";

fn gate_mode() -> bool {
    std::env::var(GATE_ENV).is_ok_and(|value| !value.is_empty() && value != "0")
}

fn worktree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/attached_threads")
        .join(name)
}

/// A fresh directory of this run's own, named for `name`. Its name is new within the process too,
/// so tests that run the same fixture in parallel under `cargo test` do not share it. The API
/// service's directory is not in it ([`support::api_socket::api_dir`]), so the socket path does not
/// depend on the checkout.
fn fresh_dir(name: &str) -> PathBuf {
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}-{:x}-{made:x}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a directory of this run's own");
    dir
}

/// Stages the extension in this run's private directory. Nextest compiles it once per run,
/// against the checkout in which the tests run; copying (rather than linking to the shared
/// file) preserves each test's independent extension path. Plain Cargo test compiles it here.
fn stage_attach(dir: &Path) {
    let library = dir.join("libattach.so");
    if let Some(prebuilt) = std::env::var_os("CORREXXT_TEST_ATTACH_LIBRARY") {
        fs::copy(prebuilt, &library).expect("nextest's prebuilt attach library is copied");
        return;
    }
    let built = compile(
        "attach.cpp",
        &[
            "-shared",
            "-fPIC",
            "-O1",
            "-static-libstdc++",
            "-pthread",
            "-o",
        ],
    )
    .arg(library)
    .status()
    .expect("g++ runs, which this test needs to build its fixture");
    assert!(built.success(), "the fixture did not build");
}

/// A fresh directory of this run's own ([`fresh_dir`]), named for `name`, holding the extension
/// `attach`.
fn build(name: &str) -> PathBuf {
    let dir = fresh_dir(name);
    stage_attach(&dir);
    dir
}

/// What a run answered: stdout, stderr and the exit status.
type Answer = (String, String, i32);

/// Runs the fixture program `program` under `rexx`, memory-capped ([`capped`]) and limited in time
/// by `bounded-run`, from a directory holding the extension, answering its stdout, stderr and exit
/// status. Under `REXX_CORPUS_GATE` the oracle runs the same program from the same directory and
/// must answer the same.
fn run(name: &str, program: &str) -> Answer {
    run_timed(name, program).0
}

/// [`run`], answering besides how long our run took, from its start to its exit.
fn run_timed(name: &str, program: &str) -> (Answer, std::time::Duration) {
    let asked = if gate_mode() {
        Oracle::Whole
    } else {
        Oracle::Not
    };
    run_against(name, program, asked, SECONDS, &[])
}

/// [`run`] where the oracle is not asked even under `REXX_CORPUS_GATE`: it aborts the program,
/// or what the program reports is a property of our memory use that the oracle does not share.
fn run_ours(name: &str, program: &str) -> Answer {
    run_against(name, program, Oracle::Not, SECONDS, &[]).0
}

/// [`run_ours`] with no thread left for a wait and the main program in a comparator
/// (`crowd.cls`), so that a message an attached thread sends stops it. The oracle is not asked: it
/// cannot start the crowd's threads under [`MEMORY_LIMIT_KIB`].
fn run_crowded(name: &str, program: &str) -> Answer {
    run_against(name, program, Oracle::Not, SECONDS, &[("CROWD", "1")]).0
}

/// [`run`], which [`run_crowded`] must answer the same.
fn run_both_ways(name: &str, program: &str) -> Answer {
    let answer = run(name, program);
    assert_eq!(run_crowded(name, program), answer, "with a crowd");
    answer
}

/// [`run_ours`], killed after `seconds` rather than [`SECONDS`]: the program waits for ever.
fn run_ours_for(name: &str, program: &str, seconds: &str) -> Answer {
    run_against(name, program, Oracle::Not, seconds, &[]).0
}

/// [`run`] where the oracle, under `REXX_CORPUS_GATE`, must answer the same stdout only: its
/// stderr and exit status differ as a Deviation says.
fn run_agreeing_on_stdout(name: &str, program: &str) -> Answer {
    let asked = if gate_mode() {
        Oracle::Stdout
    } else {
        Oracle::Not
    };
    run_against(name, program, asked, SECONDS, &[]).0
}

/// [`run`] of a program that our run ends with the refusal of a wait nothing can end, where the
/// oracle, under `REXX_CORPUS_GATE`, waits for ever: it must print the same up to that refusal and
/// still be running when it is killed.
fn run_up_to_refusal(name: &str, program: &str) -> Answer {
    let asked = if gate_mode() {
        Oracle::UpToRefusal
    } else {
        Oracle::Not
    };
    run_against(name, program, asked, SECONDS, &[]).0
}

/// What of a run the oracle is asked to answer the same.
#[derive(Clone, Copy, PartialEq)]
enum Oracle {
    Not,
    Whole,
    Stdout,
    /// Everything our run printed before the refusal of a wait nothing can end, the oracle having
    /// waited for ever instead.
    UpToRefusal,
}

/// [`run_timed`], asking the oracle as `oracle` says, our run killed after `seconds`, both runs
/// given the environment variables `environment` besides. Each comparison of stderr with the
/// oracle's cuts the message texts of both sides ([`support::error_text::cut_error_texts`]).
fn run_against(
    name: &str,
    program: &str,
    oracle: Oracle,
    seconds: &str,
    environment: &[(&str, &str)],
) -> (Answer, std::time::Duration) {
    let dir = build(name);
    let answer = run_in(&dir, program, oracle, seconds, environment);
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
    answer
}

/// [`run_ours`] of `program` from `dir`, which [`build`] made and the caller removes, so that a
/// test running the program many times builds the extension once.
fn run_built(dir: &Path, program: &str) -> Answer {
    run_in(dir, program, Oracle::Not, SECONDS, &[]).0
}

/// [`run_against`] from `dir`, which [`build`] made and the caller removes.
#[expect(
    clippy::disallowed_methods,
    reason = "the run's wall time is what an idle thread must not stretch"
)]
fn run_in(
    dir: &Path,
    program: &str,
    oracle: Oracle,
    seconds: &str,
    environment: &[(&str, &str)],
) -> (Answer, std::time::Duration) {
    let program = fixture(program);
    let began = std::time::Instant::now();
    let output = capped(seconds)
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .current_dir(dir)
        .env("LD_LIBRARY_PATH", dir)
        .env("REXX_API_DIR", support::api_socket::api_dir(dir))
        .envs(environment.iter().copied())
        .stdin(Stdio::null())
        .output()
        .expect("the capped run spawns");
    let took = began.elapsed();
    let _ = Command::new(rxapi())
        .arg("--stop")
        .env("REXX_API_DIR", support::api_socket::api_dir(dir))
        .output();
    support::api_socket::end_api_dir(dir);
    let ours = (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        exit_status(output.status),
    );
    if oracle != Oracle::Not {
        let located = support::oracle::locate();
        let library_path = format!("{}:{}", located.lib_dir().display(), dir.display());
        // A run whose output is compared must end, so the oracle gets the bound our run gets,
        // which some programs here need past the oracle's usual one. A run that must still be
        // waiting keeps the usual bound.
        let deadline = if oracle == Oracle::UpToRefusal {
            support::oracle::ORACLE_DEADLINE
        } else {
            std::time::Duration::from_secs(seconds.parse().expect("a whole number of seconds"))
        };
        let mut theirs_environment = vec![("LD_LIBRARY_PATH", library_path.as_str())];
        theirs_environment.extend(environment.iter().copied());
        // The oracle also gets our run's address space: a program here may start more threads
        // than the oracle's usual limit leaves room to reserve stacks for, and its start of a
        // thread then fails with `Error 48.1`.
        let memory = MEMORY_LIMIT_KIB.parse().expect("a whole number of KiB");
        let theirs =
            located.run_in_under(&program, dir, &theirs_environment, None, deadline, memory);
        let cut = |stderr: &str| {
            String::from_utf8_lossy(&support::error_text::cut_error_texts(stderr.as_bytes()))
                .into_owned()
        };
        if oracle == Oracle::UpToRefusal {
            assert!(
                support::oracle::unfinished(&theirs, "the oracle").is_some(),
                "the oracle ended its wait, rc {}:\n{}{}",
                theirs.exit_code(),
                String::from_utf8_lossy(&theirs.stdout),
                String::from_utf8_lossy(&theirs.stderr)
            );
            let before = ours
                .1
                .strip_suffix(UNENDING_WAIT)
                .unwrap_or_else(|| panic!("our run did not end with the refusal: {}", ours.1));
            assert_eq!(
                (
                    String::from_utf8_lossy(&theirs.stdout).as_ref(),
                    cut(&String::from_utf8_lossy(&theirs.stderr))
                ),
                (ours.0.as_str(), cut(before)),
                "the oracle, up to the refusal"
            );
            return (ours, took);
        }
        let theirs = (
            String::from_utf8_lossy(&theirs.stdout).into_owned(),
            String::from_utf8_lossy(&theirs.stderr).into_owned(),
            theirs.exit_code(),
        );
        match oracle {
            Oracle::Whole => assert_eq!(
                (&theirs.0, cut(&theirs.1), theirs.2),
                (&ours.0, cut(&ours.1), ours.2),
                "the oracle"
            ),
            Oracle::Stdout => assert_eq!(theirs.0, ours.0, "the oracle's stdout"),
            Oracle::Not | Oracle::UpToRefusal => {}
        }
    }
    (ours, took)
}

/// The embedding driver `name` from `tests/attached_threads/`, built into a fresh directory of
/// this run's own against this workspace's `librexx.so.4` and `librexxapi.so.4`, which it holds
/// beside the driver.
fn build_driver(name: &str) -> (PathBuf, PathBuf) {
    let dir = fresh_dir(name);
    for (source, library) in [
        (cdylibs::librexx(), "librexx"),
        (cdylibs::librexxapi(), "librexxapi"),
    ] {
        fs::copy(&source, dir.join(format!("{library}.so.4"))).expect("a copy of the library");
        std::os::unix::fs::symlink(format!("{library}.so.4"), dir.join(format!("{library}.so")))
            .expect("the library's link");
    }
    let binary = link_driver(name, &dir, &dir);
    (dir, binary)
}

fn link_driver(name: &str, dir: &Path, libraries: &Path) -> PathBuf {
    let binary = dir.join(name);
    let built = compile(&format!("{name}.cpp"), &["-o"])
        .arg(&binary)
        .arg(format!("-L{}", libraries.display()))
        .arg(format!("-Wl,-rpath,{}", libraries.display()))
        .args(["-pthread", "-lrexx", "-lrexxapi"])
        .status()
        .expect("g++ runs, which this test needs to build its driver");
    assert!(built.success(), "the driver did not build");
    binary
}

/// Runs the embedding driver `name` with `arguments`, memory-capped and limited in time as
/// [`run`] is, answering its stdout, stderr and exit status.
fn run_driver(name: &str, arguments: &[&str]) -> Answer {
    run_driver_for(name, arguments, SECONDS)
}

/// [`run_driver`], killed after `seconds` rather than [`SECONDS`]: the driver waits for ever.
fn run_driver_for(name: &str, arguments: &[&str], seconds: &str) -> Answer {
    run_driver_with(name, arguments, seconds, false)
}

/// Runs the same embedding driver linked against the oracle's libraries.
fn run_oracle_driver(name: &str, arguments: &[&str], seconds: &str) -> Answer {
    let oracle = support::oracle::locate();
    let dir = fresh_dir(name);
    let binary = link_driver(name, &dir, oracle.lib_dir());
    let path = std::env::join_paths(std::iter::once(oracle.bin_dir().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("a PATH with the oracle's binaries");
    let output = capped(seconds)
        .arg(binary)
        .args(arguments)
        .current_dir(&dir)
        .env("LD_LIBRARY_PATH", oracle.lib_dir())
        .env("XDG_RUNTIME_DIR", support::oracle_runtime::dir())
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .expect("the capped oracle driver spawns");
    fs::remove_dir_all(&dir).expect("the oracle driver's directory is removable");
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        exit_status(output.status),
    )
}

/// [`run_driver_for`], with the extension `attach` built beside the driver and on the library
/// path where `extension`, for a program the driver runs to load.
fn run_driver_with(name: &str, arguments: &[&str], seconds: &str, extension: bool) -> Answer {
    let (dir, binary) = build_driver(name);
    if extension {
        stage_attach(&dir);
    }
    let output = capped(seconds)
        .arg(&binary)
        .args(arguments)
        .current_dir(&dir)
        .env("LD_LIBRARY_PATH", &dir)
        .env("REXX_API_DIR", support::api_socket::api_dir(&dir))
        .stdin(Stdio::null())
        .output()
        .expect("the capped run spawns");
    let _ = Command::new(rxapi())
        .arg("--stop")
        .env("REXX_API_DIR", support::api_socket::api_dir(&dir))
        .output();
    support::api_socket::end_api_dir(&dir);
    let answer = (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        exit_status(output.status),
    );
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
    answer
}

/// A thread that attaches sends `TICK` while the main program runs Rexx code, which sleeps until
/// the thread has detached: the message runs, and the program ends normally.
// spec: native.threads.attach
#[test]
fn an_attached_thread_sends_while_main_runs_rexx() {
    assert_eq!(
        run("attach-send", "send.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// The message an attached thread sends runs as an activity of its own: `.context~thread` in it
/// is not the main program's.
// spec: native.threads.attach
#[test]
fn an_attached_callback_has_its_own_thread_number() {
    assert_eq!(
        run("attach-thread", "thread.rex"),
        ("differs\n".to_owned(), String::new(), 0)
    );
}

/// Two threads attached at once each send `TICK` to one object five times while the main program
/// sleeps: every message runs. A `TICK` that arrives while the other thread's runs is held until
/// that one returns, so it never waits for the guard that one holds.
// spec: native.threads.attach
#[test]
fn two_attached_threads_call_back_concurrently() {
    assert_eq!(
        run("attach-two", "two.rex"),
        ("ticked 10\n".to_owned(), String::new(), 0)
    );
}

/// [`two_attached_threads_call_back_concurrently`]'s program, run ten times in a row: every run
/// ticks ten times, however the two threads' messages meet.
// spec: native.threads.attach
#[test]
fn two_attached_threads_call_back_concurrently_every_time() {
    call_back_concurrently(10);
}

/// [`two_attached_threads_call_back_concurrently_every_time`] with two hundred runs. The
/// simulation mode refuses a callback from a thread running none of the interpreter's native
/// calls, so it cannot vary how the two threads' messages meet, and this many real runs stand in
/// for its seeds. CI runs it in a job of its own.
// spec: native.threads.attach
#[test]
#[ignore = "two hundred runs; CI runs it with --run-ignored ignored-only"]
fn two_attached_threads_call_back_concurrently_two_hundred_times() {
    call_back_concurrently(200);
}

/// Runs [`two_attached_threads_call_back_concurrently`]'s program `runs` times in a row, each
/// expected to tick ten times.
fn call_back_concurrently(runs: usize) {
    let dir = build("attach-two-stress");
    for run in 0..runs {
        assert_eq!(
            run_built(&dir, "two.rex"),
            ("ticked 10\n".to_owned(), String::new(), 0),
            "run {run}"
        );
    }
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
}

/// A second attached thread's `TICK` arrives while the first thread's message runs Rexx code in a
/// guarded method of the same object: it is held until that message has returned, then runs.
// spec: native.threads.attach
#[test]
fn a_callback_arriving_inside_another_is_held_until_it_returns() {
    assert_eq!(
        run("attach-busy", "busy.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// A second attached thread's `LATER` arrives while the first thread's message runs Rexx code in a
/// guarded method of an object, and `LATER` sends `TICK` to that object from inside its own method:
/// the `TICK` runs once the first message has returned. With no thread left, `LATER` is held until
/// then. Served on top of the first message instead, its `TICK` would wait, in the middle of its
/// message, for a guard only the stopped message can release.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callback_that_needs_a_guard_a_running_one_holds_gets_it_after_it() {
    assert_eq!(
        run_both_ways("attach-busylater", "busylater.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// A second attached thread's `TICK` arrives while the first thread's message sleeps in a guarded
/// method of the same object: the `TICK` runs on top of the sleeping message, finds the guard
/// held, gives the interpreter back, and runs once the first message has returned.
// spec: native.threads.attach
#[test]
fn a_callback_waiting_for_a_guard_a_sleeping_callback_holds_runs_after_it() {
    assert_eq!(
        run("attach-sleepy", "sleepy.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// A message an attached thread sends raises SYNTAX 40: the thread finds the condition with
/// `CheckCondition`, clears it, and its next message runs.
// spec: native.threads.attach
#[test]
fn a_raising_callback_leaves_the_attachment_usable() {
    assert_eq!(
        run("attach-raise", "raise.rex"),
        (
            "checked 1 cleared 0\nticked 1\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A string an attached thread makes with `NewStringFromAsciiz` is a local reference of its
/// attachment: a later `SendMessage1` passes it, after a `TICK` between, and the method says it.
// spec: native.threads.attach
#[test]
fn a_local_reference_survives_between_callbacks() {
    assert_eq!(
        run("attach-local", "local.rex"),
        ("shown kept\nticked 1\n".to_owned(), String::new(), 0)
    );
}

/// The address `StringData` answers on an attached thread stays readable after a later callback
/// of the attachment: the thread reads the bytes after a `TICK`.
// spec: native.threads.attach
#[test]
fn string_data_on_an_attached_thread_outlives_its_callback() {
    assert_eq!(
        run("attach-string", "string.rex"),
        ("string abc\nticked 1\n".to_owned(), String::new(), 0)
    );
}

/// A buffer string an attached thread makes with `NewBufferString` is written through the
/// address a later `BufferStringData` answers, finished at three of its four bytes, and passed to
/// a method, which says it. `BufferStringLength` then answers the finished length.
// spec: native.threads.attach
#[test]
fn a_buffer_string_on_an_attached_thread_is_written_and_finished() {
    assert_eq!(
        run("attach-buffer", "buffer.rex"),
        ("shown abc\nbuffer 3\n".to_owned(), String::new(), 0)
    );
}

/// A native call starts a thread that attaches and detaches, and joins it before it returns:
/// the attach answers, with the only activity in that call, and the call answers 1.
// spec: native.threads.attach
#[test]
fn a_thread_a_native_call_joins_attaches_and_detaches() {
    assert_eq!(
        run("attach-join", "join.rex"),
        ("1\n".to_owned(), String::new(), 0)
    );
}

/// A thread a native call of an external library starts, attached to nothing, sends a message
/// through that call's own thread context while the call joins it: the send runs nothing, and the
/// call raises 98.983 once it returns. The call has left the baton free as it waits, so the send
/// takes it and asks the call whether it holds it, from a thread other than the call's. The oracle
/// aborts the process, so it is not asked.
// spec: native.threads.context.deviation.19
#[test]
fn a_send_through_a_joining_calls_context_from_its_thread_raises_98_983() {
    assert_eq!(
        run_ours("attach-foreign", "foreign.rex"),
        ("trapped 98.983\n".to_owned(), String::new(), 0)
    );
}

/// A thread a native call of an external library starts, attached to nothing, calls each throw
/// member through that call's own context, a routine's and a method's, while the call joins it:
/// the member returns to the thread having done nothing, where it once aborted the process, and
/// the call raises 98.983 once it returns. The oracle aborts the process, so it is not asked.
// spec: native.threads.context.deviation.19
#[test]
fn a_throw_through_a_joining_calls_context_from_its_thread_raises_98_983() {
    let trapped = "trapped 98.983 trapped 98.983";
    let expected: String = (0..6)
        .map(|member| format!("{member} {trapped}\n"))
        .collect();
    assert_eq!(
        run_ours("throw-foreign", "foreignthrow.rex"),
        (expected, String::new(), 0)
    );
}

/// A native call of a started activity starts a thread that attaches, makes a string through the
/// context its attach answered and reads it back, and joins it: the thread attaches to an activity
/// of its own, whether or not the main activity has made a native call (`joinstarted.rex`, where
/// it has, and `joinregistered.rex`, where only the started activity calls a routine `RxFuncAdd`
/// registered).
// spec: native.threads.attach
#[test]
fn a_thread_a_started_activitys_native_call_joins_attaches_to_an_activity_of_its_own() {
    assert_eq!(
        run("join-str", "joinstarted.rex"),
        ("main 0\nx\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run("join-str-rxf", "joinregistered.rex"),
        ("x\n".to_owned(), String::new(), 0)
    );
}

/// A native call of a started activity starts a thread, attached to nothing, that adds a command
/// environment through the instance, and joins it: the environment is added, and a command to it
/// from the started activity sets `RC` to what its handler answered, whether or not the main
/// activity has made a native call.
// spec: native.threads.attach
#[test]
fn a_thread_a_started_activitys_native_call_joins_adds_a_command_environment() {
    assert_eq!(
        run("join-cmd", "joincommand.rex"),
        ("main 0\n7\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run("join-cmd-rxf", "joincommandregistered.rex"),
        ("7\n".to_owned(), String::new(), 0)
    );
}

/// A native call starts a thread that attaches, sends `TICK` and detaches, and joins it before it
/// returns: the message runs while the call blocks, with main's the only activity, and the program
/// says the count after the call.
// spec: native.threads.attach
#[test]
fn a_callback_while_main_blocks_in_a_native_call() {
    assert_eq!(
        run("attach-block", "block.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's message calls the routine that starts a second thread and joins it, a
/// call made while a callback runs and so pinned: the second thread's `TICK` runs while that call
/// blocks.
// spec: native.threads.attach
#[test]
fn a_callback_while_a_pinned_native_call_blocks() {
    assert_eq!(
        run("attach-pinned", "pinned.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// A thread that has sent its message and stays attached, idle, for two seconds does not hold the
/// program's end: the run exits 0 well inside the thread's idle time. The oracle takes 0.28 s.
// spec: native.threads.end
#[test]
fn an_idle_attached_thread_does_not_hold_program_end() {
    let (answer, took) = run_timed("attach-idle", "idle.rex");
    assert_eq!(answer, ("main ends\n".to_owned(), String::new(), 0));
    assert!(
        took < std::time::Duration::from_secs(1),
        "the run took {took:?}"
    );
}

/// A message an attached thread sent before the main program ends, still running when it does,
/// holds the program's end until it finishes, and the program ends with rc 0.
// spec: native.threads.end, native.threads.attach
#[test]
fn a_running_callback_holds_program_end() {
    assert_eq!(
        run("attach-slow", "slow.rex"),
        ("main ends\nslow done\n".to_owned(), String::new(), 0)
    );
}

/// After the main program has ended, while the end waits for a started activity that naps, a
/// message an attached thread sent waits, parked, on an event semaphore that a second thread posts
/// after the nap: the parked message holds the program's end as a running one does, and says it
/// saw the post. The oracle agrees under the gate.
// spec: native.threads.end
#[test]
fn a_parked_callback_holds_program_end() {
    assert_eq!(
        run("attach-parkedend", "parkedend.rex"),
        ("main ends\nsem seen\n".to_owned(), String::new(), 0)
    );
}

/// [`a_running_callback_holds_program_end`]'s program a hundred times in a row. Program end ends
/// the attached thread's message and returns while the thread is still leaving the extension, so
/// the extension stays mapped after the last instance has ended, or a run can crash in it (#683).
// spec: native.threads.end, native.loading.static
#[test]
#[ignore = "a hundred runs; CI runs it with --run-ignored ignored-only"]
fn a_running_callback_holds_program_end_a_hundred_times() {
    let dir = build("attach-slow-stress");
    for run in 0..100 {
        assert_eq!(
            run_built(&dir, "slow.rex"),
            ("main ends\nslow done\n".to_owned(), String::new(), 0),
            "run {run}"
        );
    }
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
}

/// A message an attached thread sent sleeps a second while the main program loops on
/// `SysSleep 0.05`: the main program goes on meanwhile, and counts at least five sleeps.
// spec: native.threads.attach
#[test]
fn a_callback_runs_while_main_runs_rexx() {
    assert_eq!(
        run("attach-nap", "nap.rex"),
        ("main ran\n".to_owned(), String::new(), 0)
    );
}

/// A message an attached thread sends while the main program is in a call into the extension,
/// which blocks for a second, runs during the call and sleeps two seconds. The main program goes
/// on as the call returns, before the message ends.
// spec: native.threads.attach
#[test]
fn a_callback_during_a_native_call_does_not_hold_its_return() {
    assert_eq!(
        run("attach-pause", "pause.rex"),
        ("main returned\nslow done\n".to_owned(), String::new(), 0)
    );
}

/// A message an attached thread sends while the main program waits on an event semaphore runs
/// during the wait and posts the semaphore, then sleeps a second. The main program wakes at the
/// post, before the message ends.
// spec: native.threads.attach
#[test]
fn a_callback_during_a_wait_does_not_hold_its_wake() {
    assert_eq!(
        run("attach-semwait", "semwait.rex"),
        ("sem seen\ncallback ends\n".to_owned(), String::new(), 0)
    );
}

/// A callback sent again is granted its guard while another runs Rexx code between two slices: it
/// begins once that one has ended, as it may need a guard that one holds. Served on top of it, it
/// would wait for ever.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callback_granted_its_guard_while_another_runs_begins_after_it() {
    assert_eq!(
        run_both_ways("attach-grantrun", "grantrun.rex"),
        (
            "outer ends\nvisit\npoke ends\ndone\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// An attached thread's message loops in Rexx clauses, without a wait, until a second thread's
/// message sets a flag: the second begins while the first runs. So it does where the main program
/// waits, and nothing but the first is ready.
// spec: native.threads.attach
#[test]
fn a_callback_begins_while_another_loops_until_it_has_run() {
    for waits in ["0", "1"] {
        let asked = if gate_mode() {
            Oracle::Whole
        } else {
            Oracle::Not
        };
        let environment = [("WAITS", waits)];
        assert_eq!(
            run_against(
                "attach-busyflag",
                "busyflag.rex",
                asked,
                SECONDS,
                &environment
            )
            .0,
            ("flag set\nflag seen\ndone\n".to_owned(), String::new(), 0),
            "WAITS={waits}"
        );
    }
}

/// Forty attached threads' messages wait at once for a flag the main program sets once all of them
/// have begun: each runs beside the others and beside the main program.
// spec: native.threads.attach
#[test]
fn many_callbacks_wait_at_once_beside_the_main_program() {
    assert_eq!(
        run("attach-together", "together.rex"),
        ("all begun\nall ended\n".to_owned(), String::new(), 0)
    );
}

/// A second attached thread's message is sent once the first's has started, which waits for it to
/// start, then sleeps a second, while the second sleeps two. The two run side by side, so the
/// first's sleep ends before the second's does, and they finish `a b`. Both waits are on the other
/// message's start, not on a time, so the overlap holds on a loaded machine (#1100).
// spec: native.threads.attach
#[test]
fn callbacks_run_side_by_side() {
    assert_eq!(
        run("attach-lifo", "lifo.rex"),
        ("a b\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's `TICK` needs the guard of an object whose guarded method the main program
/// runs, the method that started the thread: it runs once the method has returned. With no thread
/// left and the main program in a comparator, the message stops the main program, so the `TICK`
/// gives the interpreter back before it runs anything, and is sent again.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callback_waiting_for_a_guard_the_main_program_holds_runs_after_it() {
    assert_eq!(
        run_both_ways("attach-guard", "guard.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// [`a_callback_waiting_for_a_guard_the_main_program_holds_runs_after_it`] with the package traced:
/// the `TICK` that gives the interpreter back and runs again announces its method once, with one
/// `>I>` and one `<I<`, as the oracle's single run does.
// spec: native.threads.attach
#[test]
fn a_callback_that_runs_again_for_a_guard_is_traced_once() {
    let (stdout, stderr, status) = run("attach-traced", "traced.rex");
    assert_eq!((stdout.as_str(), status), ("ticked 1\n", 0));
    for line in [">I> Method \"TICK\"", "<I< Method \"TICK\""] {
        assert_eq!(stderr.matches(line).count(), 1, "stderr: {stderr}");
    }
}

/// A started activity holds an object's guard while it sleeps, and the main program waits for it.
/// An attached thread's guarded `POKE` arrives during that wait and queues behind the main
/// program: `g` runs, then `POKE`. With no thread left and the main program in a comparator, the
/// message stops the main program: the release grants it the guard, but it runs only once `POKE`'s
/// message has ended, so `POKE` gives the interpreter back and is sent again behind it.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_guard_granted_to_the_activity_a_callback_stopped_sends_the_callback_again_behind_it() {
    assert_eq!(
        run_both_ways("attach-handoff", "handoff.rex"),
        ("hold\ng\npoke\n".to_owned(), String::new(), 0)
    );
}

/// [`a_guard_granted_to_the_activity_a_callback_stopped_sends_the_callback_again_behind_it`] with
/// a third activity queued for the guard after the main program: the guard goes to the main
/// program, then to the third activity, and `POKE`, sent again, comes last, as the order of the
/// queue says.
// spec: native.threads.attach
#[test]
fn a_callback_sent_again_for_a_guard_queues_behind_the_activities_already_waiting() {
    assert_eq!(
        run("attach-handoffthird", "handoffthird.rex"),
        ("hold\ng\nt\npoke\n".to_owned(), String::new(), 0)
    );
}

/// The main program holds an object's guard while two started activities queue for it, and an
/// attached thread's guarded `POKE` arrives while the main program runs. `POKE` is sent again
/// from the place its wait took, behind the two, so they get the guard first, as in the oracle,
/// which agrees under the gate. A retry that went ahead of the queue would run before them.
// spec: native.threads.attach
#[test]
fn a_callback_sent_again_for_a_guard_does_not_pass_the_activities_queued_before_it() {
    assert_eq!(
        run_both_ways("attach-handoffqueued", "handoffqueued.rex"),
        ("hold\nA\nB\npoke\n".to_owned(), String::new(), 0)
    );
}

/// [`a_guard_granted_to_the_activity_a_callback_stopped_sends_the_callback_again_behind_it`] with
/// two started activities that queue for the guard after `POKE` has arrived. `POKE`, sent again
/// once the main program has the guard, keeps the place its wait took when it arrived, ahead of
/// them, so it gets the guard before them. A retry that joined the back of the
/// queue would run after them.
// spec: native.threads.attach
#[test]
fn a_callback_sent_again_once_its_lender_has_the_guard_keeps_its_place_ahead_of_later_waiters() {
    assert_eq!(
        run_both_ways("attach-handoffbehind", "handoffbehind.rex"),
        ("hold\ng\npoke\nM\nN\n".to_owned(), String::new(), 0)
    );
}

/// Two started activities take turns with an object's guard, so that it is never free while both
/// run, until an attached thread's guarded `POKE` has run, or each has taken the guard five
/// hundred times. `POKE`, sent again, gets its turn in the queue while they take theirs, and each
/// loop ends because it ran: a retry that waited for the guard to be free would run only once
/// both loops had ended. The oracle agrees under the gate.
// spec: native.threads.attach
#[test]
fn a_callback_sent_again_for_a_guard_others_keep_taking_runs_before_they_stop() {
    assert_eq!(
        run_both_ways("attach-handoffturn", "handoffturn.rex"),
        (
            "poke\nended by poke\nended by poke\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// An attached thread's guarded `POKE` is served while the main program's guarded method waits in a
/// call into the extension, so no activity runs as the thread becomes the second one, and the lock
/// the method took before counts all the same: `POKE` waits for the method's end.
// spec: native.threads.attach
#[test]
fn a_callback_served_during_a_call_waits_for_a_guard_the_caller_holds() {
    assert_eq!(
        run_both_ways("attach-callguard", "callguard.rex"),
        (
            "hold ends\npoke, held is 0\ndone\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Two activities call the extension from inside a comparator at the same time, and each call then
/// calls a routine that sleeps. Each routine goes on once its sleep is over, above the call that
/// made it, and both calls return.
#[test]
fn a_callback_of_a_call_made_inside_a_comparator_ends_its_wait() {
    assert_eq!(
        run("attach-pausewait", "pausewait.rex"),
        ("slept slept\ndone\n".to_owned(), String::new(), 0)
    );
}

/// Two activities' calls into the extension run a routine each, on two threads, and one post ends
/// both waits. The first routine, which stopped the second activity, returns first. The second
/// activity then goes on in its routine, on the other thread, and not in the call it was stopped in.
#[test]
fn an_activity_a_callback_stopped_goes_on_in_its_own_callback() {
    assert_eq!(
        run("attach-release", "release.rex"),
        ("both released\ndone\n".to_owned(), String::new(), 0)
    );
}

/// A guarded library method sends its own object a guarded message after another activity took the
/// object's lock. The message waits, and the activity, which was asleep as the message was sent,
/// goes on beside it and gives the lock up.
// spec: native.threads.blocking
#[test]
fn a_callback_waits_for_a_lock_that_a_sleeping_activity_holds() {
    assert_eq!(
        run("attach-tellself", "tellself.rex"),
        ("tell\ndone\nheld\n".to_owned(), String::new(), 0)
    );
}

/// An activity that is asleep as a call's callback begins wakes and runs while a library call that
/// the callback makes blocks.
// spec: native.threads.blocking
#[test]
fn a_sleeping_activity_goes_on_while_a_callbacks_own_call_blocks() {
    assert_eq!(
        run("attach-sleeper", "sleeper.rex"),
        (
            "woke while the callback blocked: 1\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Two activities whose callbacks send a guarded message to one object, whose method makes a
/// library call that blocks: the call of the first goes on once it has returned, while the callback
/// of the second waits for the lock.
// spec: native.threads.blocking
#[test]
fn two_callbacks_share_a_guarded_method_that_calls_the_library() {
    assert_eq!(
        run("attach-callbackpair", "callbackpair.rex"),
        ("done done\n".to_owned(), String::new(), 0)
    );
}

/// A callback waits for a lock that the main program holds while it runs clauses, as the callback
/// begins and after: the main program goes on and gives the lock up.
// spec: native.threads.blocking
#[test]
fn a_callback_waits_for_a_lock_that_a_running_activity_holds() {
    assert_eq!(
        run("attach-callbackbusy", "callbackbusy.rex"),
        ("held\nquick\n".to_owned(), String::new(), 0)
    );
}

/// A callback waits for a lock whose holder is in a library call made in a nested construct, while
/// the main program is in one too: the holder goes on once its call has returned.
// spec: native.threads.blocking
#[test]
fn a_callback_waits_for_a_lock_held_across_a_library_call() {
    assert_eq!(
        run("attach-callbackincall", "callbackincall.rex"),
        ("held quick\n".to_owned(), String::new(), 0)
    );
}

/// A second callback begins while the first waits for a lock, and waits for the same one: the first
/// gets the lock first and goes on, while the second still waits.
// spec: native.threads.blocking
#[test]
fn two_callbacks_wait_in_turn_for_one_lock() {
    assert_eq!(
        run("attach-callbackqueue", "callbackqueue.rex"),
        ("held first second\n".to_owned(), String::new(), 0)
    );
}

/// A callback that comes at the same time as one of the lock's holder, which makes calls that call
/// back at once, waits for the lock, and the holder goes on; in 40 rounds, as the two rarely come
/// together.
// spec: native.threads.blocking
#[test]
fn a_callback_served_with_one_of_the_lock_holders_own_waits_for_the_lock() {
    assert_eq!(
        run("attach-callbackbatch", "callbackbatch.rex"),
        ("done\n".to_owned(), String::new(), 0)
    );
}

/// Twelve activities call a library whose callbacks need the lock that 36 others take: more of
/// the callbacks want it at once than strands may be set aside under [`MEMORY_LIMIT_KIB`], so that
/// some are held back until others have returned, and each still gets the lock. The oracle runs
/// under the same limit, since under its usual one it cannot start the program's threads.
// spec: native.threads.blocking.deviation.235
#[test]
fn more_callbacks_than_strands_get_a_lock_in_turn() {
    assert_eq!(
        run("attach-callbackmany", "callbackmany.rex"),
        ("total 5760\n".to_owned(), String::new(), 0)
    );
}

/// Forty library calls block at once under [`MEMORY_LIMIT_KIB`], each on a thread of its own: the
/// threads' stacks and the arenas that the C library's allocator keeps for them fit.
// spec: native.threads.blocking.deviation.235
#[test]
fn forty_blocked_calls_fit_in_a_limited_address_space() {
    assert_eq!(
        run("attach-gather", "gather.rex"),
        ("40 at once\n".to_owned(), String::new(), 0)
    );
}

/// A callback held back for want of strands begins all the same once none under way has returned for
/// a second, though they keep running: here they run until it has set a flag.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_callback_held_back_begins_after_a_second() {
    let (answer, took) = run_timed("attach-callbackspin", "callbackspin.rex");
    assert_eq!(answer, ("done\n".to_owned(), String::new(), 0));
    assert!(took > std::time::Duration::from_secs(1), "{took:?}");
}

/// A callback is not held back where the ones under way wait for a lock that its call's activity
/// holds: fifteen of them would otherwise take a second each.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_callback_that_the_ones_under_way_wait_for_is_not_held_back() {
    let (answer, took) = run_timed("attach-callbackowner", "callbackowner.rex");
    assert_eq!(answer, ("done\n".to_owned(), String::new(), 0));
    assert!(took < std::time::Duration::from_secs(10), "{took:?}");
}

/// An activity's refusal while a library call that a callback makes blocks reaches the main
/// program, which waits for that activity's result: the program ends with it.
#[test]
fn a_refusal_beside_a_blocked_callback_ends_the_program() {
    assert_eq!(
        run_ours("attach-lostrefusal", "lostrefusal.rex"),
        (
            String::new(),
            "correxxt: OBJECTNAME= on a String is refused because a String is value-based (Deviation 36)\n"
                .to_owned(),
            120
        )
    );
}

/// A guarded method of the extension takes its lock at its first use of an object variable or where
/// it asks for it, holds it until it gives it up, and does not take it for a name no variable can
/// have. The first message starts the program's second activity, while the call holds the lock.
// spec: native.calls.guard
#[test]
fn a_guarded_library_method_takes_its_lock_at_its_first_use_of_a_variable() {
    let held = |steps: &str| format!("{steps}: free held\n");
    let uses: String = (["svs", "sps", "sds", "srs", "sSs", "scs", "s+s"].map(held)).concat();
    assert_eq!(
        run("attach-guarduse", "guarduse.rex"),
        (
            format!(
                "vs-s: held free\n{uses}-svs: free held\nv-vs: free\n\
                 names a variable cannot have: free\na declared CSELF: held\n"
            ),
            String::new(),
            0
        )
    );
}

/// A library method whose lock another activity holds runs until it uses an object variable, waits
/// there and goes on once the lock is free, while other activities run.
// spec: native.calls.guard
#[test]
fn a_library_method_waits_for_its_lock_where_it_uses_a_variable() {
    assert_eq!(
        run("attach-guardwait", "guardwait.rex"),
        (
            "second 1\nmain goes on\nfirst 7\nsecond 3\ndone\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Three activities use one object's guarded library method from inside a comparator, where the
/// holder's messages sleep while the others wait: the holds take turns.
// spec: native.calls.guard
#[test]
fn library_methods_that_wait_for_a_lock_take_turns() {
    assert_eq!(
        run("attach-guardturns", "guardturns.rex"),
        ("done 1\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's message arrives during the main program's call into the extension and makes
/// a longer one. The main program goes on as its call returns, and takes the guard that the message
/// needs once its own call has returned: the message waits for it.
// spec: native.threads.attach
#[test]
fn a_callbacks_own_call_does_not_keep_the_main_program_waiting() {
    assert_eq!(
        run("attach-callcalls", "callcalls.rex"),
        (
            "message begins\nmain goes on\nhold ends\nguarded\nmessage ends\ndone\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// [`a_callback_sent_again_for_a_guard_others_keep_taking_runs_before_they_stop`] while a third
/// activity's calls, which outlast a slice, have another thread run the two that take turns: the
/// guard is released there to the activity that `POKE` stopped. The oracle agrees under the gate.
// spec: native.threads.attach, native.threads.blocking
#[test]
fn a_callback_waiting_for_a_guard_is_sent_again_where_another_thread_releases_it() {
    assert_eq!(
        run_both_ways("attach-handoffserved", "handoffserved.rex"),
        (
            "poke\nended by poke\nended by poke\npaused until poke\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// [`a_guard_granted_to_the_activity_a_callback_stopped_sends_the_callback_again_behind_it`] where
/// a thread of the extension calls `Halt` through the instance while `POKE` waits: the started
/// activity and the main program each trap their HALT, and `POKE`, sent again, runs. The oracle
/// agrees under the gate.
// spec: native.threads.attach, native.threads.halt
#[test]
fn a_halt_while_a_callback_waits_for_a_guard_its_lender_is_granted_ends_the_program() {
    assert_eq!(
        run_both_ways("attach-handoffhalt", "handoffhalt.rex"),
        ("hold halted\ng halted\npoke\n".to_owned(), String::new(), 0)
    );
}

/// [`a_guard_granted_to_the_activity_a_callback_stopped_sends_the_callback_again_behind_it`] where
/// the guarded `POKE` is sent from inside the attached thread's unguarded message, after it has
/// said a line. `POKE` runs after `g`. With no thread left, the release grants the guard to the main
/// program, which the message stopped, and the wait is refused as an inverted wait.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callbacks_wait_within_its_message_for_a_guard_its_lender_is_granted_is_refused() {
    assert_eq!(
        run("attach-handofflater", "handofflater.rex"),
        ("later\nhold\ng\npoke\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run_crowded("attach-handofflatercrowd", "handofflater.rex"),
        ("later\nhold\ng\n".to_owned(), inverted_wait("a guard"), 120)
    );
}

/// Two started activities take turns with an object's guard, sleeping while they hold it and
/// between turns, while an attached thread's guarded `POKE` needs it, a hundred runs in a row.
/// Whichever activity `POKE`'s message stops, and whenever the guard is granted to it, `POKE` runs
/// once and every run ends. CI runs it in a job of its own.
// spec: native.threads.attach
#[test]
#[ignore = "a hundred runs; CI runs it with --run-ignored ignored-only"]
fn a_callback_contending_with_two_activities_for_a_guard_runs_a_hundred_times() {
    let dir = build("attach-handoffstress");
    for run in 0..100 {
        assert_eq!(
            run_built(&dir, "handoffstress.rex"),
            ("poke\n".to_owned(), String::new(), 0),
            "run {run}"
        );
    }
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
}

/// An attached thread's unguarded message sends `TICK` to an object whose guarded method the main
/// program runs: the `TICK` runs once that method has returned. With no thread left and the main
/// program in a comparator, the message stops the main program, and as the `TICK`'s wait comes
/// after its message has begun, the message cannot give the interpreter back: the wait is refused
/// at once as an inverted wait.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callback_waiting_within_its_message_for_a_guard_the_main_program_holds_gets_it() {
    assert_eq!(
        run("attach-later", "later.rex"),
        ("ticked 1\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run_crowded("attach-latercrowd", "later.rex"),
        ("ticked 0\n".to_owned(), inverted_wait("a guard"), 120)
    );
}

/// An attached thread's unguarded message says a line, then reads an attribute through its guarded
/// getter while the main program runs a guarded method of the same object: the read waits for that
/// method. With no thread left and the main program in a comparator, the message stops the main
/// program, and it cannot give the interpreter back and send again, which would say the line twice:
/// the wait is refused as an inverted wait, and the line is said once.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callback_reading_a_guarded_attribute_within_its_message_runs_it_once() {
    assert_eq!(
        run("attach-getter", "getter.rex"),
        ("getlater runs\ndone\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run_crowded("attach-gettercrowd", "getter.rex"),
        (
            "getlater runs\ndone\n".to_owned(),
            inverted_wait("a guard"),
            120
        )
    );
}

/// An attached thread calls a routine through `CallRoutine` that says a line, then reads an
/// attribute through its guarded getter while the main program runs a guarded method of the same
/// object: the read waits for that method, and the thread's next send, a `TICK` to a second object,
/// runs once. With no thread left and the main program in a comparator, the call stops the main
/// program, and as only a send gives the interpreter back and sends again, the read is refused as
/// an inverted wait, with the line said once.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_routine_an_attached_thread_calls_runs_once_and_so_does_its_next_send() {
    assert_eq!(
        run("attach-call", "call.rex"),
        ("routine runs\nticked 1\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run_crowded("attach-callcrowd", "call.rex"),
        (
            "routine runs\nticked 1\n".to_owned(),
            inverted_wait("a guard"),
            120
        )
    );
}

/// An attached thread puts an item through `ArrayPut` into an array whose class defines a
/// guarded `PUT` that says it runs, while the main program, stopped by the put, runs a guarded
/// method of the same array. `ArrayPut` stores into the array without sending `PUT`, so the
/// method neither runs nor waits for the guard, and the thread's next send, a `TICK` to a second
/// object, runs once.
// spec: native.threads.attach, native.threads.members
#[test]
fn an_array_put_from_an_attached_thread_stores_without_a_send() {
    assert_eq!(
        run("attach-put", "put.rex"),
        ("ticked 1 items 1\n".to_owned(), String::new(), 0)
    );
}

/// [`an_array_put_from_an_attached_thread_stores_without_a_send`] with the main program asleep in
/// an unguarded method of the array: the array's `PUT`, which nothing keeps from running, does not
/// run either.
// spec: native.threads.attach, native.threads.members
#[test]
fn an_array_put_from_an_attached_thread_runs_no_put_method() {
    assert_eq!(
        run("attach-putfree", "putfree.rex"),
        ("ticked 1 items 1\n".to_owned(), String::new(), 0)
    );
}

/// The members of the thread interface that store into or fetch from an array, a stem, a supplier,
/// a directory or a string table, ask an object `IsInstanceOf` or `HasMethod`, or ask a package,
/// a routine or a method for what it holds, act on the object itself: a method its class defines
/// under the name of the matching message, which says that it runs, is never sent to. The
/// program's own `a~items` afterwards is a message, so that method says it runs.
// spec: native.threads.members
#[test]
fn thread_interface_members_send_no_message_a_subclass_redefines() {
    let expected = "\
ArrayAt v
ArrayAt null
ArrayAppend 2
ArrayAppendString 3
ArraySize 3
ArrayItems 3
ArrayDimension 1
GetStemElement v
GetStemElement null
GetStemArrayElement w
GetAllStemElements present
GetStemArrayElement null
GetStemValue S.
SupplierAvailable 1
SupplierItem i1
SupplierIndex x1
SupplierAvailable 0
DirectoryAt v
DirectoryRemove v
StringTableAt v
StringTableRemove v
IsInstanceOf 1
HasMethod 0
FindPackageClass null
GetPackageRoutines present
GetPackagePublicRoutines present
GetPackageClasses present
GetPackagePublicClasses present
GetPackageMethods present
GetRoutinePackage present
GetMethodPackage present
ITEMS runs
array 3 directory 0 table 0
";
    assert_eq!(
        run("attach-members", "members.rex"),
        (expected.to_owned(), String::new(), 0)
    );
}

/// `DirectoryAt` skips the receiver's `AT` override. Reading a computed entry still runs
/// its body, including the body's own send to the receiver's `ENTRY` override.
// spec: native.threads.members
#[test]
fn directory_at_runs_a_computed_entry_that_sends_an_overridden_message() {
    let expected = "\
ENTRY runs BASE
native seed
AT runs
ENTRY runs BASE
message seed
";
    assert_eq!(
        run("attach-directory-at", "directory_at.rex"),
        (expected.to_owned(), String::new(), 0)
    );
}

/// [`thread_interface_members_send_no_message_a_subclass_redefines`] on instances of the built-in
/// classes themselves, each given methods of its own under the names of the matching messages with
/// `setMethod` and the scope `OBJECT`: none of those methods runs.
// spec: native.threads.members
#[test]
fn thread_interface_members_run_no_method_an_object_sets_on_itself() {
    let expected = "\
Array Stem Supplier Object Package Routine Method
ITEMS runs
direct: fake
ArrayAt v
ArrayAt null
ArrayAppend 2
ArrayAppendString 3
ArraySize 3
ArrayItems 3
ArrayDimension 1
GetStemElement v
GetStemElement null
GetStemArrayElement w
GetAllStemElements present
GetStemArrayElement null
GetStemValue S.
SupplierAvailable 1
SupplierItem i1
SupplierIndex x1
SupplierAvailable 0
DirectoryAt v
DirectoryRemove v
StringTableAt v
StringTableRemove v
IsInstanceOf 1
HasMethod 0
FindPackageClass null
GetPackageRoutines present
GetPackagePublicRoutines present
GetPackageClasses present
GetPackagePublicClasses present
GetPackageMethods present
GetRoutinePackage present
GetMethodPackage present
";
    assert_eq!(
        run("attach-objm", "objm.rex"),
        (expected.to_owned(), String::new(), 0)
    );
}

/// [`thread_interface_members_send_no_message_a_subclass_redefines`] for `IsInstanceOf` and
/// `HasMethod` on an instance of a class of the program that inherits `Comparable`, a mixin class
/// of the interpreter's own library, and then a mixin class of the program that redefines the
/// methods of those names. `Comparable` comes ahead of that mixin in the instance's class order,
/// and the redefinitions do not run either.
// spec: native.threads.members
#[test]
fn thread_interface_members_send_no_message_a_mixin_behind_a_library_mixin_redefines() {
    assert_eq!(
        run("attach-mixin", "mixin.rex"),
        ("IsInstanceOf 1\nHasMethod 0\n".to_owned(), String::new(), 0)
    );
}

/// [`thread_interface_members_send_no_message_a_subclass_redefines`] for `IsInstanceOf` and
/// `HasMethod` on an instance of a subclass of a class that `Class~new` made, which takes the
/// package of the interpreter's own library and was given methods of those names with `define`:
/// those methods do not run either.
// spec: native.threads.members
#[test]
fn thread_interface_members_send_no_message_a_class_new_made_redefines() {
    assert_eq!(
        run("attach-cnew", "cnew.rex"),
        (
            "The M class\nISINSTANCEOF runs\n1\nIsInstanceOf 1\nHasMethod 0\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// The supplier members of the thread interface on the supplier a stream answers, whose class is
/// a subclass of `Supplier` the interpreter's own library defines: that subclass's methods answer,
/// so the members read the stream's lines. Not asked of the oracle, which ends this program with a
/// segmentation fault.
// spec: native.threads.members
#[test]
fn thread_interface_supplier_members_run_a_library_subclass_s_own_methods() {
    let expected = "\
StreamSupplier 1 line1 1
SupplierAvailable 1
SupplierItem line1
SupplierIndex 1
SupplierAvailable 1
after: 1 line2
";
    assert_eq!(
        run_ours("attach-ssup", "ssup.rex"),
        (expected.to_owned(), String::new(), 0)
    );
}

/// [`thread_interface_supplier_members_run_a_library_subclass_s_own_methods`] where the library
/// methods that run send a message a program's class redefines: `next` reads with the `lineIn` of a
/// program's subclass of `Stream`, and a program's subclass of `StreamSupplier` whose `init` never
/// ran is named in the 98.901 its entry methods raise by the `defaultName` it redefines. Those
/// sends use ordinary method lookup, so each override runs. Not asked of the oracle, which ends any
/// program that gives these members the supplier a stream answers with a segmentation fault
/// (`corpus/oracle-crashes.txt` entry 77).
// spec: native.threads.members
#[test]
fn a_library_method_a_supplier_member_runs_sends_its_messages_by_ordinary_lookup() {
    let expected = "\
Streamy lineIn 1
StreamSupplier 1 line1 1
Streamy lineIn 2
SupplierAvailable 1
SupplierItem line1
SupplierIndex 1
SupplierAvailable 1
after: 1 line2
syntax 98.901 Initialization of object \"a bare supplier\" is incomplete.
";
    assert_eq!(
        run_ours("attach-ssupsends", "ssupsends.rex"),
        (expected.to_owned(), String::new(), 0)
    );
}

/// An attached thread's message waits on an event semaphore that a started activity, asleep
/// when the message arrives, posts once its sleep of seven seconds ends. The sleep may end the
/// wait, so stderr says nothing of it however long it takes.
// spec: native.threads.attach
#[test]
fn a_callback_waiting_for_a_sleeping_activitys_post_is_not_reported() {
    assert_eq!(
        run("attach-latepost", "latepost.rex"),
        ("sem seen\ndone\n".to_owned(), String::new(), 0)
    );
}

/// [`a_callback_waiting_for_a_sleeping_activitys_post_is_not_reported`] with the started activity
/// in a call into the extension, which blocks for seven seconds, instead of asleep. The call may
/// end the wait, so the wait is neither refused nor reported, and the post ends it.
// spec: native.threads.attach
#[test]
fn a_callback_waiting_for_a_post_after_a_native_call_is_not_refused() {
    assert_eq!(
        run("attach-latecall", "latecall.rex"),
        ("sem seen\ndone\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's message waits with `GUARD OFF WHEN` for a flag the main program sets once
/// the message is about to wait: the main program goes on beside the message, so the wait ends.
// spec: native.threads.attach
#[test]
fn a_callback_waiting_for_a_flag_the_main_program_sets_sees_it() {
    assert_eq!(
        run("attach-flag", "flag.rex"),
        ("flag seen\ndone\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's message waits with `GUARD OFF WHEN` for a flag, with no thread left. It
/// arrives while the main program sleeps in a comparator for an hour before it sets the flag, and
/// stops it, so the sleep cannot end the wait. Stderr says so after five seconds, and the wait goes
/// on until the run is killed.
// spec: conc.locks.deviation.14
#[test]
fn a_callback_waiting_for_a_flag_a_sleeping_main_program_sets_is_reported() {
    let (stdout, stderr, status) = run_ours_for("attach-flagsleep", "flagsleep.rex", "10");
    assert_eq!((stdout.as_str(), status), ("", KILLED));
    assert_stalled_on_flag(&stderr);
}

/// [`a_callback_waiting_for_a_flag_a_sleeping_main_program_sets_is_reported`] with a started
/// activity that, half a second into the message's wait, waits in a comparator on an event
/// semaphore nothing posts. The message stops the main program where it is parked, and that
/// pinned wait, no callback's, leaves the message's watch in place, so stderr still names the
/// callback's wait for the flag after five seconds.
// spec: conc.locks.deviation.14
#[test]
fn a_callback_waiting_for_a_flag_is_reported_past_a_pinned_wait_in_its_loop() {
    let (stdout, stderr, status) = run_ours_for("attach-flagpinned", "flagpinned.rex", "10");
    assert_eq!((stdout.as_str(), status), ("", KILLED));
    assert_stalled_on_flag(&stderr);
}

/// [`a_callback_waiting_for_a_flag_is_reported_past_a_pinned_wait_in_its_loop`] where a second
/// message, fifteen seconds in, ends the started activity's pinned wait. The callback's wait for
/// the flag was reported while the pinned wait went on, and stderr does not report it a second
/// time once that wait ends. The line names a wait shorter than the time to that message, so a
/// run too late to have been reported during the pinned wait fails instead of passing.
// spec: conc.locks.deviation.14
#[test]
fn a_callback_wait_reported_during_a_pinned_wait_in_its_loop_is_reported_once() {
    let (stdout, stderr, status) = run_ours_for("attach-flagrelease", "flagrelease.rex", "20");
    assert_eq!(
        (stdout.as_str(), status),
        ("release sent\npinner released\n", KILLED),
        "stderr: {stderr}"
    );
    let waited = assert_stalled_on_flag(&stderr);
    assert!(waited < RELEASE_SECONDS, "stderr: {stderr}");
    assert_eq!(stderr.matches("correxxt: ").count(), 1, "stderr: {stderr}");
}

/// Asserts that `stderr` begins with the line that reports a callback's wait for a `GUARD WHEN`
/// while the main program it stopped makes no progress, written once the wait was five seconds
/// old ([`STALL_SECONDS`]), and returns the seconds it says.
fn assert_stalled_on_flag(stderr: &str) -> u64 {
    let waited = stderr
        .strip_prefix("correxxt: a callback has waited ")
        .and_then(|rest| rest.split_once(" s for a guard's WHEN while the main program, "))
        .filter(|(_, rest)| rest.starts_with("which it stopped, makes no progress\n"))
        .and_then(|(seconds, _)| seconds.parse::<u64>().ok());
    let seconds = waited.unwrap_or(0);
    assert!(STALL_SECONDS.contains(&seconds), "stderr: {stderr}");
    seconds
}

/// An attached thread's message waits for the result of the message whose send the main program
/// runs: the main program goes on and gives it. With no thread left and the main program in a
/// comparator, the message stops it, and the wait is refused at once as an inverted wait.
// spec: native.threads.attach, conc.locks.deviation.14
#[test]
fn a_callback_waiting_for_a_result_the_main_program_gives_gets_it() {
    assert_eq!(
        run("attach-reply", "reply.rex"),
        ("got served\ndone\n".to_owned(), String::new(), 0)
    );
    assert_eq!(
        run_crowded("attach-replycrowd", "reply.rex"),
        (
            "done\n".to_owned(),
            inverted_wait("a message's completion"),
            120
        )
    );
}

/// A thread of the extension attaches and sends a message while the main program runs Rexx clauses
/// until a flag is set. The method waits on an event semaphore that a thread of the extension
/// attaches and posts a second later, and then sets the flag.
// spec: native.threads.attach
#[test]
fn a_callbacks_wait_beside_a_looping_main_program_ends_at_a_later_post() {
    assert_eq!(
        run("attach-pausecall", "pausecall.rex"),
        (
            "main saw done, result posted\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// [`a_callbacks_wait_beside_a_looping_main_program_ends_at_a_later_post`] with no thread left and
/// the main program in a comparator, so that the message stops it, and the post fifteen seconds
/// after the wait begins. The wait is inverted, but with an external library loaded it goes on
/// (Deviation 14). After five seconds stderr says that the callback waits while the main program it
/// stopped makes no progress, and the post then ends the wait.
// spec: conc.locks.deviation.14
#[test]
fn an_inverted_wait_that_goes_on_is_reported_and_a_later_post_ends_it() {
    let (stdout, stderr, status) = run_ours("attach-pausestall", "pausestall.rex");
    assert_eq!(
        (stdout.as_str(), status),
        ("main saw done, result posted\n", 0)
    );
    assert_stalled(
        &stderr,
        "a callback",
        "a semaphore",
        "the main program, which it stopped",
    );
}

/// [`an_inverted_wait_that_goes_on_is_reported_and_a_later_post_ends_it`] with the method
/// waiting for a command that another process ends twelve seconds in, or for a connection
/// another process makes then to a listening socket, with no timeout. The wait is on something
/// outside the process, so it goes on (Deviation 14); after five seconds stderr says that the
/// callback waits while the main program it stopped makes no progress, and the other process then
/// ends the wait.
// spec: conc.locks.deviation.14
#[test]
fn a_callbacks_outside_wait_is_reported_and_the_other_process_ends_it() {
    for (name, program, what, result) in [
        (
            "attach-pausecmd",
            "pausecmd.rex",
            "a command's end",
            "ended",
        ),
        (
            "attach-pausesock",
            "pausesock.rex",
            "a socket",
            "accepted 1",
        ),
    ] {
        let (stdout, stderr, status) = run_ours(name, program);
        assert_eq!(
            (stdout, status),
            (format!("main saw done, result {result}\n"), 0),
            "{program}: {stderr}"
        );
        assert_stalled(
            &stderr,
            "a callback",
            what,
            "the main program, which it stopped",
        );
    }
}

/// The method of a message sent as in
/// [`an_inverted_wait_that_goes_on_is_reported_and_a_later_post_ends_it`] waits on an
/// event semaphore nothing posts, while the main program runs Rexx clauses for ever. The inverted
/// wait goes on and is reported, and fifteen seconds in a thread of the extension attaches and
/// sends a message that calls `Halt` through the instance: the HALT still ends the wait, the
/// method traps it, and the main program traps its own. The oracle leaves such a wait waiting for
/// ever (Deviation 10), so it is not asked.
// spec: conc.locks.deviation.14, conc.halt.signal
#[test]
fn a_halt_ends_an_inverted_wait_that_goes_on() {
    let (stdout, stderr, status) = run_ours_for("attach-pausehalt", "pausehalt.rex", "30");
    assert_eq!(
        (stdout.as_str(), status),
        ("main halted\nwaiter halted\n", 0)
    );
    assert_stalled(
        &stderr,
        "a callback",
        "a semaphore",
        "the main program, which it stopped",
    );
}

/// The waits [`an_inverted_wait_that_goes_on_is_reported_and_a_later_post_ends_it`]'s method
/// makes in place of its event semaphore's, each of which a thread of the extension wakes `STEAL`
/// milliseconds in with nothing for it to take, so that it re-tests and waits again, and another
/// thread ends `GIVE` milliseconds in. Each is `(program, what the stall line names, stdout)`:
/// an untimed `SysWaitEventSem` whose post is reset at once, a `MutexSemaphore~acquire` whose
/// release the releasing activity follows with an acquire of its own, a session queue `lineIn`
/// whose line is read back at once, and one whose queue moves to the API service as a command
/// starts.
const RETESTED_WAITS: [(&str, &str, &str); 4] = [
    (
        "retestsem.rex",
        "a semaphore",
        "main saw done, result posted 0\n",
    ),
    (
        "retestmutex.rex",
        "a semaphore",
        "main saw done, result acquired\nholder released\n",
    ),
    (
        "retestqueue.rex",
        "a queue's line",
        "main saw done, result read fed\n",
    ),
    (
        "retestshare.rex",
        "a queue's line",
        "main saw done, result read fed\n",
    ),
];

/// Runs [`RETESTED_WAITS`]' program `index` with the re-test `steal` seconds and the end `give`
/// seconds after the wait begins, and asserts that it ends as the run without a re-test would,
/// and that stderr is the one stall line, which names five or six seconds: it is written five
/// seconds after the wait began, whenever it re-tested. Under `REXX_CORPUS_GATE` the program also
/// runs with threads left, where the main program goes on beside the wait and stderr says nothing,
/// as in the oracle.
fn assert_retested_wait_reported_once(index: usize, steal: u64, give: u64) {
    let (program, what, expected) = RETESTED_WAITS[index];
    if gate_mode() {
        let (steal, give) = ((steal * 1000).to_string(), (give * 1000).to_string());
        let name = format!("attach-free-{}", program.trim_end_matches(".rex"));
        let environment = [("STEAL", steal.as_str()), ("GIVE", give.as_str())];
        assert_eq!(
            run_against(&name, program, Oracle::Whole, SECONDS, &environment).0,
            (expected.to_owned(), String::new(), 0),
            "{program} with threads left"
        );
    }
    assert_reported_once(
        (program, expected, steal, give),
        &format!(
            "correxxt: a callback has waited {{}} s for {what} while the main program, which it \
             stopped, makes no progress\n"
        ),
    );
}

/// The waits of [`RETESTED_WAITS`] made with no callback: as in `setaside.rex`, a started
/// activity waits in a comparator above the main program, which waits in a comparator of its own
/// for a message the activity sent and is set aside, so the wait is a pinned one, not a
/// callback's. Each is `(program, what the stall line names, stdout)`: the untimed
/// `SysWaitEventSem` whose post is reset at once, and the session queue `lineIn` whose line is
/// read back at once.
const ASIDE_RETESTED_WAITS: [(&str, &str, &str); 2] = [
    (
        "asideretestsem.rex",
        "a semaphore",
        "main got 3\nmain sorted\nrun posted\n",
    ),
    (
        "asideretestqueue.rex",
        "a queue's line",
        "main got 3\nmain sorted\nrun read\n",
    ),
];

/// [`assert_retested_wait_reported_once`] for [`ASIDE_RETESTED_WAITS`]' program `index`, whose
/// stall line is a pinned wait's that names the main program as the activity it keeps from
/// running.
fn assert_aside_retested_wait_reported_once(index: usize, steal: u64, give: u64) {
    let (program, what, expected) = ASIDE_RETESTED_WAITS[index];
    assert_reported_once(
        (program, expected, steal, give),
        &format!(
            "correxxt: a pinned wait has waited {{}} s for {what} while the main program, which it \
             keeps from running, makes no progress\n"
        ),
    );
}

/// Runs `program` with the re-test `steal` seconds and the end `give` seconds after its wait
/// begins, and asserts that it prints `expected` and ends with 0, and that stderr is `line` once,
/// with five or six seconds in place of its `{}`. The oracle is not asked: more activities wait
/// first than it, which gives each a thread, can start under [`MEMORY_LIMIT_KIB`].
fn assert_reported_once((program, expected, steal, give): (&str, &str, u64, u64), line: &str) {
    let (steal, give) = ((steal * 1000).to_string(), (give * 1000).to_string());
    let ((stdout, stderr, status), _) = run_against(
        &format!("attach-{}", program.trim_end_matches(".rex")),
        program,
        Oracle::Not,
        SECONDS,
        &[("STEAL", &steal), ("GIVE", &give), ("CROWD", "1")],
    );
    assert_eq!(
        (stdout.as_str(), status),
        (expected, 0),
        "{program}: {stderr}"
    );
    let (before, after) = line
        .split_once("{}")
        .expect("the line has a place for the seconds");
    let waited = stderr
        .strip_prefix(before)
        .and_then(|rest| rest.strip_suffix(after))
        .and_then(|seconds| seconds.parse::<u64>().ok());
    assert!(
        waited.is_some_and(|seconds| (5..7).contains(&seconds)),
        "{program}: {stderr}"
    );
}

/// [`an_inverted_wait_that_goes_on_is_reported_and_a_later_post_ends_it`] where the waiting
/// callback's untimed event semaphore wait by handle wakes three seconds in to find its post
/// already reset, and waits again until a post seven seconds in: the stall line still comes five
/// seconds after the wait began, not after the re-test, so it is written before the post.
// spec: conc.locks.deviation.14
#[test]
fn a_handle_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start() {
    assert_retested_wait_reported_once(0, 3, 7);
}

/// [`a_handle_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start`] with the
/// re-test six seconds in, after the line, and the post thirteen seconds in: the wait is reported
/// once, not again once it waits again.
// spec: conc.locks.deviation.14
#[test]
fn a_handle_semaphore_wait_retested_after_its_stall_line_is_reported_once() {
    assert_retested_wait_reported_once(0, 6, 13);
}

/// [`a_handle_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start`] for a
/// mutex semaphore's untimed acquire, which a release three seconds in wakes only for the
/// releasing activity to acquire the mutex again before it runs.
// spec: conc.locks.deviation.14
#[test]
fn a_mutex_wait_retested_before_its_stall_line_is_reported_from_its_start() {
    assert_retested_wait_reported_once(1, 3, 7);
}

/// [`a_handle_semaphore_wait_retested_after_its_stall_line_is_reported_once`] for the mutex
/// semaphore's acquire.
// spec: conc.locks.deviation.14
#[test]
fn a_mutex_wait_retested_after_its_stall_line_is_reported_once() {
    assert_retested_wait_reported_once(1, 6, 13);
}

/// [`a_handle_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start`] for a
/// read of the session queue, whose line queued three seconds in is read back by the thread that
/// queued it before the wait runs.
// spec: conc.locks.deviation.14
#[test]
fn a_queue_wait_retested_before_its_stall_line_is_reported_from_its_start() {
    assert_retested_wait_reported_once(2, 3, 7);
}

/// [`a_handle_semaphore_wait_retested_after_its_stall_line_is_reported_once`] for the read of the
/// session queue.
// spec: conc.locks.deviation.14
#[test]
fn a_queue_wait_retested_after_its_stall_line_is_reported_once() {
    assert_retested_wait_reported_once(2, 6, 13);
}

/// [`a_queue_wait_retested_before_its_stall_line_is_reported_from_its_start`] where what wakes the
/// read three seconds in is the session queue's move to the API service as a command starts: the
/// wait goes on as a wait for the service.
// spec: conc.locks.deviation.14
#[test]
fn a_queue_wait_moved_to_the_service_before_its_stall_line_is_reported_from_its_start() {
    assert_retested_wait_reported_once(3, 3, 7);
}

/// [`a_queue_wait_retested_after_its_stall_line_is_reported_once`] where the queue moves to the
/// API service six seconds in.
// spec: conc.locks.deviation.14
#[test]
fn a_queue_wait_moved_to_the_service_after_its_stall_line_is_reported_once() {
    assert_retested_wait_reported_once(3, 6, 13);
}

/// [`a_handle_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start`] where the
/// wait is no callback's but a pinned one above the main program, which is set aside as no thread
/// is left for it: the line still comes five seconds after the wait began, before the post seven
/// seconds in.
// spec: conc.locks.deviation.14
#[test]
fn a_pinned_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start() {
    assert_aside_retested_wait_reported_once(0, 3, 7);
}

/// [`a_pinned_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start`] with the
/// re-test six seconds in, after the line, and the post thirteen seconds in: the wait is reported
/// once.
// spec: conc.locks.deviation.14
#[test]
fn a_pinned_semaphore_wait_retested_after_its_stall_line_is_reported_once() {
    assert_aside_retested_wait_reported_once(0, 6, 13);
}

/// [`a_pinned_semaphore_wait_retested_before_its_stall_line_is_reported_from_its_start`] for a
/// read of the session queue, whose line queued three seconds in is read back before the wait
/// runs.
// spec: conc.locks.deviation.14
#[test]
fn a_pinned_queue_wait_retested_before_its_stall_line_is_reported_from_its_start() {
    assert_aside_retested_wait_reported_once(1, 3, 7);
}

/// [`a_pinned_semaphore_wait_retested_after_its_stall_line_is_reported_once`] for the read of the
/// session queue.
// spec: conc.locks.deviation.14
#[test]
fn a_pinned_queue_wait_retested_after_its_stall_line_is_reported_once() {
    assert_aside_retested_wait_reported_once(1, 6, 13);
}

/// The main program waits in a comparator for a message a started activity sends. The activity
/// then waits on an event semaphore in a comparator of its own, which the main program posts once
/// its sort is over: it goes on while the activity waits, though a library is loaded, and stderr
/// says nothing. The oracle prints the same stdout.
// spec: conc.activities.waiting
#[test]
fn an_activity_goes_on_while_another_waits_nested_with_a_library_loaded() {
    let (stdout, stderr, status) = run_agreeing_on_stdout("attach-setaside", "setaside.rex");
    assert_eq!(
        (stdout.as_str(), stderr.as_str(), status),
        ("main got 3\nmain sorted\nrun posted\n", "", 0)
    );
}

/// A trace line's destination, whose guarded `LINEOUT` holds its guard while a started activity
/// is ready, loops until a thread of the extension that never attaches raises a flag seven
/// seconds after delivery begins. The started activity observes the delivery and runs before
/// the flag is raised; stderr says nothing. The oracle prints the same stdout.
// spec: instr.trace.delivery.others
#[test]
fn a_trace_delivery_that_holds_a_guard_lets_the_others_run_with_a_library_loaded() {
    let (stdout, stderr, status) = run_agreeing_on_stdout("attach-traceflag", "traceflag.rex");
    assert_eq!(
        (stdout.as_str(), stderr.as_str(), status),
        ("start\ndone set\n", "", 0)
    );
}

/// The example of `conc.locks.trace.deviation.14` with the extension loaded: the destination's
/// guarded `LINEOUT` loops in a method that `run` runs until a thread of the extension that never
/// attaches raises a flag twenty seconds in. The delivery goes on (Deviation 14), stderr says once
/// that it holds the others back, and the flag ends it. The oracle prints the same stdout.
// spec: conc.locks.trace.deviation.14
#[test]
fn a_nested_trace_delivery_that_holds_a_guard_goes_on_with_a_library_loaded() {
    let (stdout, stderr, status) = run_agreeing_on_stdout("attach-tracenested", "tracenested.rex");
    assert_eq!(
        (stdout.as_str(), stderr.as_str(), status),
        ("start\ndone set\n", TRACE_HELD, 0)
    );
}

/// [`a_trace_delivery_that_holds_a_guard_lets_the_others_run_with_a_library_loaded`] with a
/// destination that loops for ever, and a thread of the extension that calls `Halt` through the
/// instance seven seconds after delivery begins: the HALT reaches it once, as part of the
/// activity that wrote the line, and ends its loop, which traps it; the traced code then goes on.
// spec: instr.trace.delivery.owner, conc.halt.signal
#[test]
fn a_halt_ends_a_trace_delivery_once() {
    let (stdout, stderr, status) = run_agreeing_on_stdout("attach-tracehalt", "tracehalt.rex");
    assert_eq!(
        (stdout.as_str(), stderr.as_str(), status),
        ("start\ndone, halted 1\n", "", 0)
    );
}

/// The line on stderr that says a trace line's delivery holding a guard keeps the others from
/// running.
const TRACE_HELD: &str = "correxxt: a trace line's delivery holds a guard and has kept the \
                          activities ready to run from running for several seconds\n";

/// The seconds a stall line may say its wait has gone on: at least the five after which it is
/// written, and below [`SECONDS`], after which the run is killed, so a loaded machine that writes
/// it late still passes.
const STALL_SECONDS: std::ops::Range<u64> = 5..120;

/// The seconds after which `flagrelease.rex` ends the pinned wait.
const RELEASE_SECONDS: u64 = 15;

/// Asserts that `stderr` is the one line that reports `waiter`'s wait for `what` while `stopped`
/// makes no progress, written once the wait was five seconds old ([`STALL_SECONDS`]).
fn assert_stalled(stderr: &str, waiter: &str, what: &str, stopped: &str) {
    let waited = stderr
        .strip_prefix(&format!("correxxt: {waiter} has waited "))
        .and_then(|rest| rest.split_once(&format!(" s for {what} while {stopped}, ")))
        .filter(|(_, rest)| *rest == "makes no progress\n")
        .and_then(|(seconds, _)| seconds.parse::<u64>().ok());
    assert!(
        waited.is_some_and(|seconds| STALL_SECONDS.contains(&seconds)),
        "stderr: {stderr}"
    );
}

/// One attached thread waits on an event semaphore and a second posts it. The
/// second sends its message once the waiting callback has started, without
/// depending on a delay between the two native threads.
// spec: native.threads.attach
#[test]
fn attached_callbacks_wait_for_each_other() {
    assert_eq!(
        run("attach-coord", "coord.rex"),
        ("sem seen\ndone\n".to_owned(), String::new(), 0)
    );
}

/// The line on stderr that refuses a pinned wait for `what` as an inverted wait.
fn inverted_wait(what: &str) -> String {
    format!(
        "correxxt: a pinned wait for {what} that only an activity pinned below it can end is \
         not implemented\n"
    )
}

/// `LoadPackage` and `LoadPackageFromData` of a package whose prologue another activity runs answer
/// the package once the prologue has ended, whether a library routine's call makes them or an
/// attached thread, and no prologue runs twice.
// spec: env.search.required
#[test]
fn a_native_load_waits_for_another_activitys_prologue() {
    let expected: String = ["call-file", "call-data", "thread-file", "thread-data"]
        .map(|name| format!("{name}.cls starts\n{name}.cls ends\nloaded\nthe same package: 1\n"))
        .concat();
    assert_eq!(run("attach-load", "load.rex"), (expected, String::new(), 0));
}

/// A native load of a package from inside its own prologue, on the activity that runs it, answers
/// at once. One on an activity whose message's result the prologue waits for would close a ring of
/// waits, and raises 98.905.
// spec: env.search.required, conc.locks.deadlock
#[test]
fn a_native_load_does_not_wait_for_a_prologue_that_waits_for_it() {
    assert_eq!(
        run("attach-loadring", "loadring.rex"),
        (
            "prologue loads ring.cls\nmessage raises 98.905\nprologue ends\nloaded ring.cls\n"
                .to_owned(),
            String::new(),
            0
        )
    );
}

/// The prologue of a package sleeps while native code loads the package: the load answers once the
/// prologue has ended. With no thread left for the prologue's sleep, a library routine's call still
/// waits so, on the thread it was given. An attached thread's load stops the prologue instead, so
/// its wait could not end, and is refused.
// spec: env.search.required, conc.locks.deviation.14
#[test]
fn a_native_load_waits_for_a_prologue_it_stopped_only_where_a_thread_is_left() {
    let loaded = |answered: &str| {
        format!(
            "prologue starts\nprologue ends\nloaded buried.cls\nthe native load answered {answered}\n"
        )
    };
    for (loader, crowd) in [
        ("call", "0"),
        ("call", "1"),
        ("thread", "0"),
        ("thread", "1"),
    ] {
        let asked = if gate_mode() && crowd == "0" {
            Oracle::Whole
        } else {
            Oracle::Not
        };
        let environment = [("LOADER", loader), ("CROWD", crowd)];
        let expected = if (loader, crowd) == ("thread", "1") {
            (
                loaded("nothing"),
                inverted_wait("a package's prologue"),
                120,
            )
        } else {
            (loaded("buried.cls ended 1"), String::new(), 0)
        };
        assert_eq!(
            run_against(
                "attach-loadburied",
                "loadburied.rex",
                asked,
                SECONDS,
                &environment
            )
            .0,
            expected,
            "LOADER={loader} CROWD={crowd}"
        );
    }
}

/// One thread attaches, sends `TICK` and detaches ten thousand times: every message runs, and
/// the contexts its attaches answer are no more than two distinct ones, as an attach takes the
/// context the last detach freed. The oracle answers a new context to each attach, so it is not
/// asked.
// spec: native.threads.attach
#[test]
fn attach_detach_cycles_stay_bounded() {
    assert_eq!(
        run_ours("attach-cycles", "cycles.rex"),
        (
            "ticks 10000\ncontexts bounded\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A `DetachThread` from a thread not attached to the context, and a second `DetachThread` from
/// the one that was, do nothing: the attachment's second message, sent between them, runs. The
/// oracle aborts the process (rc 134), so it is not asked.
// spec: native.threads.attach, native.threads.attach.deviation.177
#[test]
fn detach_from_the_wrong_thread_or_twice_does_nothing() {
    assert_eq!(
        run_ours("attach-wrong", "wrong.rex"),
        (
            "first answered second answered\nticked 2\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A message sent through a thread context after its thread detached from it answers nothing
/// and does not run, where it aborted the process before. The oracle aborts the process
/// (rc 134), so it is not asked.
// spec: native.threads.context.deviation.19
#[test]
fn a_callback_after_detach_is_refused() {
    assert_eq!(
        run_ours("attach-late", "late.rex"),
        (
            "first answered late null\nticked 1\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A thread detaches from inside a message it sent through its attachment, from a native call
/// that message makes: the attached activity ends once the send returns, so the thread's next
/// attach is answered the same context, and its message runs. The oracle answers a new context
/// to each attach, so it is not asked.
// spec: native.threads.attach
#[test]
fn a_detach_inside_a_callback_ends_the_activity_after_it() {
    assert_eq!(
        run_ours("attach-inner", "inner.rex"),
        ("reused ticked 1\n".to_owned(), String::new(), 0)
    );
}

/// One attachment makes, writes, finishes and releases thirty thousand buffer strings of 100000
/// bytes: each answers its own area and its length, and the areas of the released ones, which
/// would hold three gigabytes, are dropped, so the run stays under its memory cap.
// spec: native.threads.attach
#[test]
fn buffer_strings_released_on_one_attachment_do_not_pile_up() {
    assert_eq!(
        run("attach-buffers", "buffers.rex"),
        ("buffers 30000\n".to_owned(), String::new(), 0)
    );
}

/// An embedding's thread, attached and idle when the creating thread calls `Terminate`, sends a
/// message afterwards: the send answers nothing, `DetachThread` returns, and nothing aborts or
/// hangs. The oracle, with the same driver, still runs the message (`after answered`).
// spec: native.threads.end, native.threads.end.deviation.176
#[test]
fn a_callback_after_terminate_is_refused() {
    assert_eq!(
        run_driver("embed", &[]),
        (
            "before 3\nterminated\nafter null\ndetached\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A host ends 1,600 instances one after the other: its memory stays level, and a thread attached
/// to the first of them still finds it ended and detaches. The oracle, with the same driver,
/// stays level too and answers a string to the attached thread.
// spec: native.threads.end.deviation.176
#[test]
fn an_embedding_host_that_ends_many_instances_stays_level() {
    assert_eq!(
        run_driver("hostmany", &[]),
        (
            "attached 1\nsent nothing\nlevel\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// The address `StringData` gave an attached thread stays valid until the thread detaches, also
/// where another thread terminates the instance first.
// spec: native.threads.attach
#[test]
fn a_string_an_attached_thread_holds_outlives_the_instance_until_it_detaches() {
    let text = "the string an attached thread holds, long enough for the heap";
    assert_eq!(
        run_driver("hostterm", &[]),
        (format!("before: {text}\nafter: {text}\n"), String::new(), 0)
    );
}

/// A host that calls a package's prolog through `CallRoutine` with no Rexx code running runs it,
/// from the thread that made the instance and from an attached thread alike.
// spec: native.threads.attach
#[test]
fn a_prolog_runs_from_a_thread_that_runs_no_rexx_code() {
    assert_eq!(
        run_driver("hostprolog", &[]),
        (
            "creating prolog creating 0\nattached prolog attached 0\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A host that goes on using a terminated instance and its thread contexts, the creating thread's
/// and that of a thread that ended without detaching, is refused at each call: right away, and
/// after 600 more instances have ended, when what the contexts led to is freed.
// spec: native.threads.end, native.threads.end.deviation.176
#[test]
fn an_ended_instance_is_refused_however_many_ended_since() {
    for more in ["0", "600"] {
        assert_eq!(
            run_driver("hoststale", &[more]),
            (
                "before made\ncreated string none\ncreated condition 0\ncreated detached\n\
                 left string none\nleft condition 0\nleft detached\nattached 0\nversion 1\n"
                    .to_owned(),
                String::new(),
                0
            ),
            "{more} more"
        );
    }
}

/// A condition that an embedding host's own call leaves with no Rexx code running names no program,
/// package or line, and the host is no level of a stack: on the thread that created the instance
/// as on one that attached. One that a native routine holds names the routine's package, and the
/// message that ran the routine is a level of it. One with which a native routine returns to the
/// host names nothing either.
// spec: cond.information.object.unpositioned
// spec: native.calls.condition-object.place
#[test]
fn an_embedding_host_is_no_level_of_a_condition() {
    let calls = "\
CallProgram: 3.901 PROGRAM [] POSITION none PACKAGE none, frames 0
LoadPackage: 43.901 PROGRAM [] POSITION none PACKAGE none, frames 0
SendMessage: 97.1 PROGRAM [] POSITION none PACKAGE none, frames 0
RaiseException: 88.0 PROGRAM [] POSITION none PACKAGE none, frames 0
CallRoutine: 42.3 PROGRAM [fails] POSITION 2 PACKAGE given, frames 1
RAISE PROPAGATE: 42.3 PROGRAM [none] POSITION none PACKAGE none, frames 1
in Rexx message 2 1
in Rexx message 3 2
in Rexx 2
message below a native routine: 97.1 PROGRAM [inner] POSITION 3 PACKAGE given, frames 3
  held: 97.1 PROGRAM [natives] POSITION none PACKAGE given, frames 1
CallRoutine of a native routine: 97.1 PROGRAM [] POSITION none PACKAGE none, frames 1
  held: 97.1 PROGRAM [natives] POSITION none PACKAGE given, frames 2
CALL of a native routine: 97.1 PROGRAM [] POSITION none PACKAGE none, frames 2
  held: 97.1 PROGRAM [natives] POSITION none PACKAGE given, frames 3
SENDS: 97.1 PROGRAM [caller] POSITION 3 PACKAGE given, frames 3
  held: 97.1 PROGRAM [natives] POSITION none PACKAGE given, frames 5
  nested: 97.1 PROGRAM [caller] POSITION 3 PACKAGE given, frames 5
RAISES: 88.0 PROGRAM [caller] POSITION 3 PACKAGE given, frames 3
  nested: 88.0 PROGRAM [caller] POSITION 3 PACKAGE given, frames 5
";
    let expected = (format!("{calls}attached\n{calls}"), String::new(), 0);
    assert_eq!(run_driver("hostcondition", &[]), expected);
    if gate_mode() {
        assert_eq!(run_oracle_driver("hostcondition", &[], SECONDS), expected);
    }
}

/// What native code holds of a condition raised by name where no Rexx code is its caller. A host
/// that raises one itself holds it until it clears it, where ooRexx drops all but the SYNTAX
/// (Deviation 297). A native routine that the host calls, or native code that Rexx code called,
/// leaves the caller a HALT and a NOMETHOD as the errors they are untrapped, and of the others the
/// answer: no trap of the Rexx code takes them. The object of a SYNTAX that such a routine returns
/// to the host with has a `PROGRAM`, the null string, where ooRexx's has none (Deviation 296).
// spec: native.calls.condition.native-caller, native.calls.condition.deviation.297
// spec: cond.information.object.unpositioned.deviation.296
#[test]
fn a_condition_raised_for_native_code_is_held_by_it() {
    let expected = |host: [&str; 4], program: &str| {
        let [halt, nomethod, user, novalue] = host;
        let mut text = format!(
            "\
host HALT holds {halt}
host NOMETHOD holds {nomethod}
host USER MINE holds {user}
host NOVALUE holds {novalue}
host SYNTAX holds SYNTAX 88.0 [] PROGRAM []
routine HALT holds SYNTAX 4.1 [] PROGRAM [natives]
routine NOMETHOD holds SYNTAX 97.5 [] PROGRAM [natives]
routine USER MINE answers its holds nothing
routine NOVALUE answers its holds nothing
routine SYNTAX holds SYNTAX 88.0 [] PROGRAM [{program}]
"
        );
        for trap in ["signal", "call"] {
            for (name, held) in [
                ("HALT", "holds SYNTAX 4.1 []"),
                ("NOMETHOD", "holds SYNTAX 97.5 []"),
                ("USER MINE", "answers its holds nothing"),
                ("NOVALUE", "answers its holds nothing"),
                ("SYNTAX", "holds SYNTAX 88.0 []"),
            ] {
                let _ = writeln!(text, "{trap} on, routine {name} {held}\n  untrapped");
            }
        }
        (text, String::new(), 0)
    };
    let held = |name: &str| format!("{name} none [text] PROGRAM []");
    let names = ["HALT", "NOMETHOD", "USER MINE", "NOVALUE"].map(held);
    assert_eq!(
        run_driver("hostraise", &[]),
        expected(names.each_ref().map(String::as_str), "")
    );
    if gate_mode() {
        assert_eq!(
            run_oracle_driver("hostraise", &[], SECONDS),
            expected(["nothing"; 4], "none")
        );
    }
}

/// A Rexx routine or program called through the host API offers an untrapped USER condition
/// to the host's native base, not to a synthetic Rexx activation, on either context.
// spec: native.calls.condition.native-caller
#[test]
fn a_host_retains_a_condition_raised_by_called_rexx_code() {
    let expected = (
        "creating routine exit USER BOOM d\ncreating routine return USER BOOM r\n\
         creating program exit USER BOOM d\ncreating program return USER BOOM r\n\
         attached routine exit USER BOOM d\nattached routine return USER BOOM r\n\
         attached program exit USER BOOM d\nattached program return USER BOOM r\n"
            .to_owned(),
        String::new(),
        0,
    );
    assert_eq!(run_driver("hostguestcondition", &[]), expected);
    if gate_mode() {
        assert_eq!(
            run_oracle_driver("hostguestcondition", &[], SECONDS),
            expected
        );
    }
}

/// An unused instance needs no worker to wait for its host. Its root context and a context
/// attached by another thread still answer as soon as the host calls them.
/// Root data and guest calls need no worker; started activities still progress while the host is idle.
#[cfg(target_os = "linux")]
#[test]
fn an_idle_embedding_instance_has_no_pool_worker() {
    assert_eq!(
        run_driver("hostidle", &[]),
        (
            "idle instance has no pool worker\nroot context answers without a pool worker\nstarted activity progresses while host is idle\nattached context answers\n"
                .to_owned(),
            String::new(),
            0,
        )
    );
}

/// A builtin plan can take a plain string locally. The same plan must send
/// an object's conversion to a worker. A label still shadows the builtin,
/// even inside another builtin call.
// spec: native.threads.start
#[test]
fn started_builtins_check_the_current_argument_before_using_the_host() {
    let expected = "\
literal 3 caller alone
heap 40 caller alone
number 4 caller alone
inline ABC caller alone
count 2 caller alone
spaced one two three caller alone
hex 000102FEFF caller alone
decoded 12345678 caller alone
bits 10100111 caller alone
packed CCCCCCCC caller alone
trimmed AB CDEFGH caller alone
measured 40 caller alone
digits 21 caller alone
binary 00FF6142090080FE caller alone
nested OTHER caller
makeString other
converted 10 caller
shadow other caller
callback other 0 caller
";
    let program = fixture("builtin.rex");
    let program = program.to_str().expect("the fixture's path is UTF-8");
    for entry in ["RexxStart", "CallProgram"] {
        assert_eq!(
            run_driver("hostidle", &[entry, program]),
            (expected.to_owned(), String::new(), 0),
            "{entry}"
        );
    }
}

/// Constant and conditional local returns need no pool thread. A call on
/// the other branch, a replacement and a completion observer all run the
/// registered function off the host thread.
// spec: native.threads.start
#[test]
fn a_started_leaf_needs_no_worker_until_it_can_call_the_host() {
    let expected = "\
leaf 1 caller alone
local 1 caller alone
wide ABCDEFGHI caller alone
literal 9876543210 caller alone
native other 0 caller
replacement other caller
notification other
";
    let program = fixture("affinity.rex");
    let program = program.to_str().expect("the fixture's path is UTF-8");
    for entry in ["RexxStart", "CallProgram"] {
        assert_eq!(
            run_driver("hostidle", &[entry, program]),
            (expected.to_owned(), String::new(), 0),
            "{entry}"
        );
    }
}

/// An embedding root has no stream table of its own. A host-called routine or
/// program shares its table with nested external calls, but consecutive calls
/// from the host begin with fresh read positions.
#[test]
fn host_routines_share_streams_with_their_callees_but_not_other_host_calls() {
    let ours = run_driver("hoststreams", &[]);
    assert_eq!(
        ours,
        (
            "routine first second\nprogram first second\n\
             routine first second\nprogram first second\n\
             attached routine first second\nattached program first second\n\
             attached routine first second\nattached program first second\n"
                .to_owned(),
            String::new(),
            0
        )
    );
    if gate_mode() {
        assert_eq!(run_oracle_driver("hoststreams", &[], SECONDS), ours);
    }
}

/// Root buffer copies have the lifetime of the ordinary native base,
/// including while a global reference outlives a released local handle.
#[test]
fn root_buffer_copies_outlive_individual_api_callbacks() {
    assert_eq!(
        run_driver_for("hostrootpool", &[], "15"),
        (
            "root buffer survived callbacks and release\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// The embedding root must not be reclaimed under an admitted callback.
#[test]
fn foreign_termination_drains_the_root_native_entry() {
    assert_eq!(
        run_driver_for("hostrootclose", &[], "15"),
        (
            "Terminate waited for admitted root callback\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A wrong-thread call on an idle root leaves the ordinary native
/// condition. During a busy callback it leaves the persistent sticky
/// condition; a later lexical API Room must not lose that condition.
#[test]
fn root_conditions_survive_idle_and_busy_invalid_thread_calls() {
    assert_eq!(
        run_driver_for("hostrootsticky", &["idle"], "15"),
        (
            "idle refused 1, condition 98983\nafter clear 0\n".to_owned(),
            String::new(),
            0
        )
    );
    assert_eq!(
        run_driver_for("hostrootsticky", &[], "15"),
        (
            "ready 1, refused 1, answer 1, condition 1\nafter clear 1\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// The root context of another live instance cannot be reached under the
/// wrong instance's baton; the running native call gets the refusal.
#[test]
fn a_foreign_root_is_rejected_without_reading_its_active_call() {
    assert_eq!(
        run_driver_for("hostrootcross", &[], "15"),
        (
            "foreign callback rejected on A; B remained intact\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// An embedding host's program waits on an event semaphore that only a thread of the host posts,
/// after it attaches: the host holds the instance, so the wait is not refused, and the routine
/// answers once the thread has posted.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_an_embedding_hosts_thread_ends_is_not_refused() {
    assert_eq!(
        run_driver("hostwait", &["instance"]),
        ("routine posted\n".to_owned(), String::new(), 0)
    );
}

/// An embedding host's routine starts an activity that waits on an event semaphore nothing posts,
/// and the host calls `Terminate`: the end of the run is not refused, and it waits for the
/// activity for ever, as the oracle's does. The run is killed.
// spec: conc.activities.deviation.20
#[test]
fn an_embedding_hosts_terminate_waits_for_a_wait_nothing_ends() {
    // The host may still end the wait, so the end does not refuse it.
    let (stdout, stderr, status) = run_driver_for("hostwait", &["terminate"], "3");
    assert_eq!(
        (stdout.as_str(), status),
        ("routine started\n", KILLED),
        "{stderr}"
    );
    assert!(!stderr.contains(UNENDING_WAIT), "{stderr}");
}

/// A host ends its instance from another thread while the thread that created it runs Rexx code
/// through the instance's own context: `Terminate` answers once that call has answered, which
/// gets its routine's answer. The call's activation lived on the interpreter's thread, and ended
/// under the running call before.
// spec: native.threads.end.root
#[test]
fn terminate_from_another_thread_waits_for_a_call_through_the_root_context() {
    assert_eq!(
        run_driver("hostended", &[]),
        (
            "answered an object\nterminated\nend\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Two threads call `Terminate` while the creating thread's call through the root context runs:
/// neither returns before the call has answered.
// spec: native.threads.end.root
#[test]
fn a_second_terminate_waits_for_a_call_through_the_root_context_too() {
    assert_eq!(
        run_driver("hostended", &["2"]),
        (
            "answered an object\nterminated\nterminated\nend\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Calls through the creating thread's context from the moment its call through the root context
/// has answered until `Terminate` returns are refused, also while the interpreter is still ending,
/// with one thread calling `Terminate` and with two.
// spec: native.threads.end.deviation.176
#[test]
fn the_root_context_is_refused_while_terminate_ends_the_instance() {
    for enders in ["1", "2"] {
        let terminated = "terminated\n".repeat(enders.parse().expect("a count"));
        assert_eq!(
            run_driver("hostended", &[enders, "check"]),
            (
                format!("answered an object\n{terminated}end\nrefused\n"),
                String::new(),
                0
            ),
            "{enders} ending threads"
        );
    }
}

/// A native function that an attached thread runs calls through the creating thread's context
/// after the root call has ended, while `Terminate` waits for that function: each call is refused.
// spec: native.threads.end.deviation.176
#[test]
fn the_root_context_is_refused_to_another_thread_while_terminate_waits() {
    assert_eq!(
        run_driver("hostended", &["1", "attached"]),
        (
            "answered an object\nreach refused 10\nterminated\nend\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Once `Terminate` has returned, the creating thread's own context makes no routine.
// spec: native.threads.end.deviation.176
#[test]
fn the_root_context_is_refused_after_terminate() {
    assert_eq!(
        run_driver("hostended", &["1", "again"]),
        (
            "answered an object\nterminated\nend\nagain nothing\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// Four instances of one host run a program that requires a package, whose file has other text of
/// the same length by the fourth: that one runs the new text, and the class each finds is its own.
// spec: dir.requires.create
#[test]
fn an_embedding_hosts_next_instance_reads_a_changed_package() {
    assert_eq!(
        run_driver("hostagain", &["package"]),
        (
            "1 first 2\n2 first 2\n3 first 2\n4 other 2\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// One host loads identical package bytes at distinct paths across four
/// instances. The second activates external trace in a native call; the
/// third uses the retained parse under the other path. Constants, class
/// state, condition locations, and remapped INTERPRET slots must still be
/// those of the instance running the code, not of the earlier one.
// spec: env.objects.deviation.85, native.threads.trace
#[test]
fn retained_compiler_artifacts_keep_instance_identity_and_trace() {
    let (output, trace, status) = run_driver("hostsharedcompiler", &[]);
    assert_eq!(status, 0, "{output}\n{trace}");
    // The embedding's printf and the interpreter's held standard output
    // are flushed independently. Assert both streams, not their interleaving.
    let (conditions, lines): (Vec<_>, Vec<_>) = output
        .lines()
        .partition(|line| line.starts_with("CONDITION "));
    let mut next = 0;
    for folder in ["A", "A", "B", "B"] {
        for (prefix, name) in [
            ("DRIVER ", "driver.rex"),
            ("PACKAGE-SOURCE ", "same.cls"),
            ("PACKAGE-NAME ", "same.cls"),
        ] {
            let line = lines[next];
            assert!(
                line.starts_with(prefix) && line.ends_with(&format!("/{folder}/{name}")),
                "{line:?}"
            );
            next += 1;
        }
        for expected in [
            "CLASS-STATE 1",
            "CONSTANT a literal too long to be inline",
            "FRAGMENT 13 ab cd",
        ] {
            assert_eq!(lines[next], expected);
            next += 1;
        }
    }
    assert_eq!(lines.len(), next);
    assert_eq!(conditions.len(), 2);
    for (line, folder) in conditions.into_iter().zip(["A", "B"]) {
        assert!(
            line.starts_with("CONDITION 42003 12 ")
                && line.ends_with(&format!("/{folder}/same.cls")),
            "{line:?}"
        );
    }
    assert!(
        trace.contains("/A/same.cls") && !trace.contains("/B/same.cls"),
        "{trace}"
    );
    assert!(
        trace.contains("parse value 'ab cd' with xx yy") && trace.contains("\"13\""),
        "{trace}"
    );
}

/// An instance finds nothing of what a program left in an earlier one, also where it starts from
/// the copy that the process keeps of the installed library: twelve instances, some of them live at
/// once, answer the same. With the same driver, the oracle's find the changed class and what is in
/// `.environment`.
// spec: env.objects.deviation.85
#[test]
fn an_embedding_hosts_instances_find_nothing_of_earlier_ones() {
    let answer = "The Array class 0 0 57 0 1 left: a changed class left left";
    let expected: String = (1..=12).map(|run| format!("{run} {answer}\n")).collect();
    assert_eq!(
        run_driver("hostcopies", &[&fixture("left.rex").display().to_string()]),
        (expected, String::new(), 0)
    );
}

/// The copy of the built-in library with a complete canonical .local graph
/// leaves fresh stream, monitor, queue wrapper and argument objects in every
/// instance, even beside other instances and when one is terminated first.
// spec: env.objects.deviation.85
#[test]
fn embedding_hosts_have_independent_canonical_local_objects() {
    assert_eq!(
        run_driver(
            "hostlocal",
            &[&fixture("local-isolation.rex").display().to_string()]
        ),
        (
            "independent canonical local objects: 18 pairs passed\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A program runs with the rights of the thread that calls `RexxStart`, not with those of a thread
/// that ran one before: a thread that may not gain rights, and as root one that gave its user up.
#[test]
fn a_program_has_the_rights_of_the_hosts_thread_that_starts_it() {
    let output = Command::new("id").arg("-u").output().expect("`id` runs");
    let user = String::from_utf8(output.stdout).expect("a number");
    let user = user.trim_end();
    let given_up = if user == "0" { "65534" } else { user };
    let first = format!("NoNewPrivs:\t0\n{user}\n");
    let expected = format!("{}NoNewPrivs:\t1\n{given_up}\n{first}", first.repeat(3));
    assert_eq!(run_driver("hostrights", &[]), (expected, String::new(), 0));
}

/// A host forks 200 children, each right after an interpreter of its own ended: programs run in
/// every child. The oracle, with the same driver, does the same.
#[test]
fn a_forked_child_of_a_host_runs_programs() {
    assert_eq!(
        run_driver("hostfork", &[]),
        ("200 of 200\n".to_owned(), String::new(), 0)
    );
}

/// A host fork inherits handles but not the parent's embedding runtime.
// spec: native.threads.fork, native.threads.fork.deviation.331
#[test]
fn a_forked_host_uses_its_own_embedding_instance() {
    for args in [&[][..], &["stale"][..], &["active"][..]] {
        assert_eq!(
            run_driver("hostrootfork", args),
            (
                "fresh child and original parent both answered\n".to_owned(),
                String::new(),
                0
            )
        );
    }
}

/// Even a foreign host thread can fork while a callback is admitted on
/// the parent's root. The child never reaches the parent's native locks.
// spec: native.threads.fork, native.threads.fork.deviation.331
#[test]
fn a_foreign_host_fork_does_not_enter_an_active_parent() {
    for args in [&[][..], &["stale"][..]] {
        assert_eq!(
            run_driver("hostrootforkactive", args),
            (
                "active fork: fresh child and blocked parent's native call both answered\n"
                    .to_owned(),
                String::new(),
                0
            )
        );
    }
}

/// The child of a CLI SysFork continues the original Rexx interpreter,
/// including its already-created native thread context.
// spec: native.threads.fork, util.sysfork.answer
#[test]
fn a_sysfork_child_can_reuse_its_native_context() {
    assert_eq!(
        run_ours("fork-native", "forknative.rex"),
        ("native ok\nnative ok\n7\n".to_owned(), String::new(), 0)
    );
}

/// SysFork raises 48.1 in a program that a host runs, started or called: a program that traps it
/// goes on, one that doesn't gives the host the error, and no child of the host is there. The
/// oracle makes the children, so it is not asked.
// spec: util.sysfork.deviation.42
#[test]
fn a_program_that_a_host_runs_cannot_fork() {
    let (stdout, stderr, status) = run_driver("hostsysfork", &[]);
    assert_eq!(
        (stdout.as_str(), status),
        (
            "trapped 48.1\nchild -1\nstarted 0\nstarted -48\n\
             trapped 48.1\nchild -1\ncalled 2 0\ncalled null 48001\nends\n",
            0
        ),
        "{stderr}"
    );
    assert_eq!(stderr.matches("Error 48.1:").count(), 1, "{stderr}");
}

/// A host gets the answer of a routine whose work runs on a thread of the interpreter's own, with no
/// Rexx code below the call: a copy of a long file, a move of one to another file system, and
/// SysWait.
// spec: util.sysfilecopy.apart, util.sysfilemove.answer, util.syswait.waiting
#[test]
fn a_host_gets_the_answer_of_a_routine_that_waits_for_a_thread() {
    let ours = run_driver("hostroutine", &[]);
    assert_eq!(
        ours,
        (
            "copy 0 0\ncopied 1\nmove 0 0\nmoved 1\nwait 3 0\nends\n".to_owned(),
            String::new(),
            0
        )
    );
    if gate_mode() {
        assert_eq!(run_oracle_driver("hostroutine", &[], SECONDS), ours);
    }
}

/// An embedding host lowers the limit on its stack after its first call: a call that recurses
/// without end is refused with 11.1 within the new limit. The oracle, with the same driver,
/// overflows the stack and dies.
// spec: native.threads.attach
#[test]
fn an_embedding_host_that_lowers_its_stack_limit_is_held_to_it() {
    assert_eq!(
        run_driver("hostagain", &["limit"]),
        ("called\ncode 11001\n".to_owned(), String::new(), 0)
    );
}

/// A host registers a native library of its own, whose routines and methods a program calls. They
/// reach the members of the interface that no other test does.
// spec: native.calls.send.scope
#[test]
fn a_program_calls_the_library_its_host_registers() {
    let expected = "\
registered 1
again 0
types 1 1 1 0 0
pointer 1
40.1 for refuse()
displayed 0 93 40
scoped second first
93.957 for sendScoped(a, \"who\", .second)
93.957 for sendScoped(b, \"who\", .string)
no method WHO for sendScoped(b, \"who\", .object)
93.957 for sendScoped(b, \"who\", 5)
93.957 for sendScoped(.third~new, \"who\", .string)
text one one none
text two one none
";
    let check = |(stdout, stderr, status): Answer| {
        assert_eq!(stdout, expected, "{stderr}");
        assert_eq!(status, 0, "{stderr}");
        // What `DisplayCondition` wrote, but for the wording and the traceback.
        let codes: Vec<&str> = stderr
            .lines()
            .filter_map(|line| line.strip_prefix("Error "))
            .filter_map(|line| line.split([' ', ':']).next())
            .collect();
        assert_eq!(codes, ["93", "93.900", "40", "40.1"], "{stderr}");
    };
    check(run_driver("hostlibrary", &[]));
    if gate_mode() {
        check(run_oracle_driver("hostlibrary", &[], SECONDS));
    }
}

/// The exit handlers, the registered functions and the command handler that the main program of a
/// `RexxStart` calls run on the thread that called it, in a nested run too, also while other
/// activities block in the host's functions, which run on other threads.
// spec: native.threads.start
#[test]
fn rexx_start_runs_its_main_program_on_the_calling_thread() {
    let expected = (
        "\
caller: exit 9
caller: main caller
caller: caller set
caller: command run
caller: exit 9
caller: nested caller
caller: exit 10
status 0
caller: caller
caller: exit 10
status 0
caller: exit 9
caller: main caller
caller: main caller
caller: main caller
caller: main ends
caller: exit 10
other: activity other
status 0
caller: exit 9
caller: worked other
caller: result caller
caller: held caller
caller: lock caller
caller: sleep caller
caller: exit 10
status 0
caller: exit 9
caller: compare caller
caller: 1 caller
caller: exit 10
status 0
"
        .to_owned(),
        String::new(),
        0,
    );
    assert_eq!(run_driver("startthread", &[]), expected);
    if gate_mode() {
        assert_eq!(run_oracle_driver("startthread", &[], SECONDS), expected);
    }
}

/// The error report of a program that doesn't come to run goes to the host's `RXSIO` exit, on the
/// calling thread, and to standard error where that leaves it. The first program does run, and calls
/// the `RXINI` exit; the others call no exit but that one.
// spec: native.calls.report.unrun
#[test]
fn the_report_of_a_program_that_does_not_load_goes_to_the_exit() {
    let expected = (
        "\
exit 9
caller:      1 *-* x = 1 / 0
caller: Error 42
caller: Error 42.3
runs: -42 -42
caller:      2 *-* if then
caller: Error 35
caller: Error 35.929
does not translate: -35 -35
caller:      2 *-* ::options nonesuch
caller: Error 25
caller: Error 25.924
a directive does not translate: -25 -25
caller: Error 3
caller: Error 3.901
not found: -3 -3
caller: Error 3
caller: Error 3.1
no such macro: -3 -3
caller:      1 *-* if then
caller: Error 35
caller: Error 35.929
only translated: -35 77
caller: Error 3
caller: Error 3.901
only translated, not found: -3 77
caller:      1 *-* if then
caller: Error 35
caller: Error 35.929
translated file: -35
caller: Error 3
caller: Error 3.902
translated to nowhere: -3
caller: Error 3
caller: Error 3.901
translated, not found: -3
caller:      1 *-* if then
caller: Error 35
caller: Error 35.929
left to the interpreter: -35 -35
"
        .to_owned(),
        "     1 *-* if then\nError 35 running bad line 1:  Invalid expression.\n\
         Error 35.929:  Missing expression in logical expression list.\n"
            .to_owned(),
        0,
    );
    assert_eq!(run_driver("loadreport", &[]), expected);
    if gate_mode() {
        assert_eq!(run_oracle_driver("loadreport", &[], SECONDS), expected);
    }
}

/// `RexxStart` runs a program on a thread with a small stack, also one that nests its blocks deeper
/// than a call for each would allow, and one whose stack has no room for a program. A recursion
/// that uses the stack up raises 11.1, which the program traps.
// spec: native.threads.start
#[test]
fn rexx_start_runs_on_a_thread_with_a_small_stack() {
    let expected = (
        format!(
            "512 KiB: 3000\nstatus 0\n512 KiB: 3000\nstatus 0\n128 KiB: 3\nstatus 0\n{}",
            "11.1\nstatus 0\n".repeat(6)
        ),
        String::new(),
        0,
    );
    assert_eq!(run_driver("smallstack", &[]), expected);
    if gate_mode() {
        assert_eq!(run_oracle_driver("smallstack", &[], SECONDS), expected);
    }
}

/// A routine that a host calls through a thread context, on a thread with a stack of 1 MiB, runs a
/// fragment of 20,000 nested blocks of each kind: their nesting takes no stack.
// spec: native.threads.attach
#[test]
fn a_host_thread_runs_deeply_nested_blocks() {
    let expected = ("do\nif\nselect\n".to_owned(), String::new(), 0);
    assert_eq!(run_driver("deepblocks", &[]), expected);
    if gate_mode() {
        assert_eq!(run_oracle_driver("deepblocks", &[], SECONDS), expected);
    }
}

/// `RexxStart` returns from a program that a Deviation refuses while a started activity is in a
/// call of the host's: what is left of the interpreter waits for the call on a thread of its own.
// spec: conc.halt.deviation.21
#[test]
fn rexx_start_of_a_refused_program_returns_before_a_call_in_flight() {
    let (stdout, stderr, code) = run_driver("abandonedcall", &[]);
    assert_eq!(
        stdout, "status 0\nthe call ends once the host lets it\nthe next program runs\nstatus 0\n",
        "{stderr}"
    );
    assert_eq!(code, 0);
}

/// A program `RexxStart` runs waits on an event semaphore nothing in it posts: the wait is not
/// refused, and the halt the host sends later ends it.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_in_a_program_rexx_start_runs_is_not_refused() {
    // The host may still end the wait, so it is not refused.
    let program = fixture("hostwait.rex");
    let program = program.to_str().expect("the fixture's path is UTF-8");
    assert_eq!(
        run_driver("hostwait", &["start", program]),
        ("rc 0 result halted\n".to_owned(), String::new(), 0)
    );
}

/// A classic function in the embedding host calls RexxStart twice from the
/// outer program. Each invocation has an independent local environment.
#[test]
fn a_nested_rexx_start_has_its_own_local_environment() {
    let outer = fixture("nestedstart-outer.rex");
    let inner = fixture("nestedstart-inner.rex");
    let arguments = [
        outer.to_str().expect("the outer program's path is UTF-8"),
        inner.to_str().expect("the inner program's path is UTF-8"),
    ];
    let ours = run_driver("nestedstart", &arguments);
    assert_eq!(
        ours,
        (
            "inner saw marker 0\ninner saw marker 0\nouter code 0 result outer\n".to_owned(),
            String::new(),
            0,
        )
    );
    if gate_mode() {
        assert_eq!(run_oracle_driver("nestedstart", &arguments, SECONDS), ours);
    }
}

/// The inner program can also wait for native code outside the interpreter.
/// Nothing posts its semaphore here, so it parks until the driver is killed.
// spec: conc.activities.deviation.20
#[test]
fn a_nested_rexx_start_waits_under_a_classic_host_function() {
    let outer = fixture("nestedstart-outer.rex");
    let inner = fixture("nestedstart-wait.rex");
    let arguments = [
        outer.to_str().expect("the outer program's path is UTF-8"),
        inner.to_str().expect("the inner program's path is UTF-8"),
    ];
    let ours = run_driver_for("nestedstart", &arguments, "10");
    assert_eq!(ours, (String::new(), "inner waiting\n".to_owned(), KILLED));
    if gate_mode() {
        assert_eq!(run_oracle_driver("nestedstart", &arguments, "10"), ours);
    }
}

/// A thread of the extension that a program `RexxStart` runs started calls `AttachThread` once the
/// program has ended and `RexxStart` has returned: the interpreter has ended, though nothing
/// called `Terminate`, so the attach gets nothing.
// spec: native.threads.end
#[test]
fn an_attach_after_rexx_start_has_returned_gets_nothing() {
    let program = fixture("afterend.rex");
    let program = program.to_str().expect("the fixture's path is UTF-8");
    assert_eq!(
        run_driver_with("hostwait", &["late", program], SECONDS, true),
        (
            "rc 0 result returned\nlate attach 0\nhost done\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// The line on stderr of a wait refused because nothing left to run can end it (Deviation 20).
const UNENDING_WAIT: &str =
    "correxxt: a wait that nothing left to run can end is not implemented\n";

/// A program that loaded only libraries built into the interpreter, RexxUtil and rxmath, waits on
/// an event semaphore that nothing posts: the wait is refused, rc 120, as no thread of an
/// external library can attach and post it. The oracle waits for ever, so it is not asked.
// spec: conc.activities.deviation.20, util.syseventsem.deviation.20
#[test]
fn a_deadlock_with_only_builtin_libraries_is_refused() {
    assert_eq!(
        run_ours("attach-builtins", "builtins.rex"),
        ("2\nwaiting\n".to_owned(), UNENDING_WAIT.to_owned(), 120)
    );
}

/// After the extension's library loaded, a started method waits for its own message's result
/// before it replies, while the main program has lines left to print: the main program prints them
/// all, and the wait is then refused, rc 120. Under the gate the oracle prints the same and waits
/// for ever.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_is_refused_after_the_others_ran() {
    assert_eq!(
        run_up_to_refusal("attach-early", "early.rex"),
        (
            "in run\nmain 1\nmain 2\nmain 3\nmain done\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            120
        )
    );
}

/// After the extension's library loaded, a started method waits for its own message's result
/// before it replies, and the main program then raises error 41: the error is reported, and the
/// wait is then refused, rc 120. Under the gate the oracle prints the same and waits for ever.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_leaves_the_others_errors_reported() {
    let (stdout, stderr, status) = run_up_to_refusal("attach-early2", "early2.rex");
    assert_eq!(
        (stdout.as_str(), status),
        ("in run\nmain 1\n", 120),
        "{stderr}"
    );
    let error = stderr
        .strip_suffix(UNENDING_WAIT)
        .unwrap_or_else(|| panic!("the run did not end with the refusal: {stderr}"));
    assert!(
        error.starts_with("    10 *-* x = 1 + 'a'\nError 41 running ")
            && error.ends_with(
                "Error 41.1:  Non-numeric value (\"a\") used in arithmetic operation.\n"
            ),
        "{stderr}"
    );
}

/// A program `RexxStart` runs starts a method that waits for its own message's result before it
/// replies, and the main program goes on to its end: the wait is refused once nothing else can
/// run, before the halt the host sends later.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_is_refused_under_a_host() {
    // A host turns off the refusal of other waits, but no native code can end this one.
    let program = fixture("hostself.rex");
    let program = program.to_str().expect("the fixture's path is UTF-8");
    let (stdout, stderr, status) = run_driver("hostwait", &["start", program]);
    assert_eq!(
        (stdout.as_str(), stderr.as_str(), status),
        ("in run\nmain done\nrc 0 result main\n", UNENDING_WAIT, 0)
    );
}

/// An embedding host calls a routine on an instance it created, and the routine sends a message
/// whose method waits for that message's own result before it replies: the wait is refused, the
/// call answers no result with a condition pending, and the refusal is reported once the host
/// calls `Terminate`.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_in_a_hosts_call_is_refused() {
    // The call runs as a callback of the host's thread, and no later callback can end this wait.
    assert_eq!(
        run_driver("hostwait", &["self"]),
        (
            "routine (none) condition 1 ran 1\nterminated\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            0
        )
    );
}

/// As in the hosts-call case, but the thread that created the instance clears the condition
/// before it calls `Terminate`: a refusal is not a Rexx condition, so the refusal is still
/// reported at `Terminate`.
// spec: conc.activities.deviation.20
#[test]
fn a_refusal_the_creating_thread_cleared_is_still_reported_at_terminate() {
    assert_eq!(
        run_driver("hostwait", &["selfclear"]),
        (
            "routine (none) condition 1 ran 1\ncleared condition 0\nterminated\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            0
        )
    );
}

/// A callback an attached thread makes on an instance waits for an event semaphore another
/// attached thread posts only after more than the stall bound, while the thread that created the
/// instance is outside any call: that thread's root call waits for `Terminate` whatever the
/// callback does, so stderr does not report it as stopped.
// spec: native.threads.attach
#[test]
fn a_callback_wait_is_not_reported_as_stalling_the_instances_root_call() {
    let (stdout, stderr, status) = run_driver_for("hostwait", &["stall", "7000"], "60");
    assert_eq!(
        (stdout.as_str(), stderr.as_str(), status),
        ("waiter posted\nterminated\n", "", 0)
    );
}

/// A thread of an embedding host attaches and calls a routine that runs Rexx clauses for two
/// seconds and then waits a second. Meanwhile the thread that created the instance calls a routine
/// that waits on an event semaphore, which the attached thread posts only once its call answers.
/// The host's call is held while the other runs clauses, then runs beside the other's wait without
/// stopping it: the attached thread's call answers, and its post ends the host's wait.
// spec: native.threads.blocking
#[test]
fn the_hosts_held_call_runs_beside_the_activity_that_answers_it() {
    assert_eq!(
        run_driver("hostwait", &["held"]),
        (
            "thread routine 0\nroutine posted\nterminated\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A thread of an embedding host attaches to an instance the host created and calls a routine that
/// sends a message whose method waits for that message's own result before it replies, while the
/// thread that created the instance is outside any call: the wait is refused, the call answers no
/// result with a condition pending, and the refusal is reported once the host calls `Terminate`.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_in_an_attached_hosts_call_is_refused() {
    // The instance's root call stays in flight until `Terminate`, and its end resumes nothing
    // before the callback returns, so it does not hold the refusal back.
    // The host reads `.environment~ran` once the call has returned, where a `SAY` of the method
    // would reach stdout only once the interpreter's thread idles, so every line keeps its order.
    assert_eq!(
        run_driver("hostwait", &["attached"]),
        (
            "thread routine (none) condition 1 ran 1\njoined\nterminated\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            0
        )
    );
}

/// As in the attached case, but while the thread that created the instance is inside a routine
/// that waits on an event semaphore, and the attached thread calls only once that routine has
/// begun: the wait is refused, and the call answers no result with a condition pending. The
/// thread then clears the condition and posts the semaphore, so the host's routine answers, and
/// the refusal is still reported once the host calls `Terminate`.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_in_a_call_nested_in_a_hosts_call_is_refused() {
    // Two lends are out, the host's and the attached thread's, and the root call is counted below
    // them once.
    assert_eq!(
        run_driver("hostwait", &["nested"]),
        (
            "thread routine (none) condition 1 ran 1\nroutine posted\nterminated\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            0
        )
    );
}

/// After the extension's library loaded, an attached thread sends `SEND` to a message whose method
/// waits for that message's own result before it replies, while the main program waits for the
/// method to post that it runs: the main program runs to its end, and the wait is refused, rc 120.
/// Under the gate the oracle prints the same and waits for ever.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_in_an_attached_callback_is_refused() {
    // The wait runs in the attached thread's callback, and no later callback can end it.
    assert_eq!(
        run_up_to_refusal("attach-selfsend", "selfsend.rex"),
        (
            "in run\nmain done\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            120
        )
    );
}

/// As above, but the main program is inside a call of the extension until the method waits, so the
/// wait is refused only while the main program ends: the refusal is reported all the same.
// spec: conc.activities.deviation.20
#[test]
fn a_wait_on_the_activitys_own_message_met_before_the_main_program_ends_is_refused() {
    assert_eq!(
        run_up_to_refusal("attach-selfsendcall", "selfsendcall.rex"),
        (
            "in run\nmain done\n".to_owned(),
            UNENDING_WAIT.to_owned(),
            120
        )
    );
}

/// After the extension's library loaded, a method that has replied waits with `result` and `wait`
/// on the message whose send ran it: the reply settled the result, so both answer at once. The
/// oracle agrees under the gate.
// spec: conc.activities.deviation.20
#[test]
fn a_replied_methods_wait_on_its_own_message_answers() {
    assert_eq!(
        run("attach-replied", "replied.rex"),
        ("result r\nwaited\nsent r\n".to_owned(), String::new(), 0)
    );
}

/// The main program waits on an event semaphore before the thread that posts it has attached:
/// after the extension's library loaded, the wait is not refused, and it ends once the thread's
/// message posts.
// spec: conc.activities.deviation.20, native.threads.attach
#[test]
fn a_wait_ended_by_a_thread_that_attaches_later_succeeds() {
    assert_eq!(
        run("attach-postlater", "postlater.rex"),
        ("sem seen\nposted\n".to_owned(), String::new(), 0)
    );
}

/// `GUARD WHEN` and `Message~result` wait, each before the thread that ends the wait has
/// attached, as a semaphore's wait does: the variable the thread's message sets ends the first,
/// and the message the second thread's message sends ends the second.
// spec: conc.activities.deviation.20, conc.locks.deviation.20
#[test]
fn guard_when_and_message_result_follow_the_switch() {
    assert_eq!(
        run("attach-whenlater", "whenlater.rex"),
        ("flag seen\nanswered\n".to_owned(), String::new(), 0)
    );
}

/// After `RxFuncAdd` loaded a classic library and `RxFuncDrop` dropped its function, a wait that
/// nothing ends is not refused: the run is still going after two seconds, with nothing on stderr,
/// and is killed. A classic library could have started a thread, so dropping it does not bring
/// the refusal back. The oracle waits for ever too, and is not asked.
// spec: conc.activities.deviation.20
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the run must still be going after a while"
)]
fn the_switch_survives_rxfuncdrop() {
    let dir = build("attach-classic");
    let built = compile("classic.cpp", &["-shared", "-fPIC", "-O1", "-o"])
        .arg(dir.join("libattachclassic.so"))
        .status()
        .expect("g++ runs, which this test needs to build its fixture");
    assert!(built.success(), "the classic fixture did not build");
    assert_rxapi();
    let mut child = capped(SECONDS)
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(fixture("classic.rex"))
        .current_dir(&dir)
        .env("LD_LIBRARY_PATH", &dir)
        .env("REXX_API_DIR", support::api_socket::api_dir(&dir))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the capped run spawns");
    std::thread::sleep(std::time::Duration::from_secs(2));
    let still_running = child.try_wait().expect("the run's status").is_none();
    // `bounded-run` runs `rexx` as its child: killing `rexx`, wherever it is below the spawned
    // process, ends them both.
    for rexx in descendants(child.id())
        .into_iter()
        .filter(|pid| process_name(*pid).as_deref() == Some("rexx"))
    {
        let _ = Command::new("kill")
            .args(["-KILL", &rexx.to_string()])
            .status();
    }
    let output = child.wait_with_output().expect("the run's output");
    let _ = Command::new(rxapi())
        .arg("--stop")
        .env("REXX_API_DIR", support::api_socket::api_dir(&dir))
        .output();
    support::api_socket::end_api_dir(&dir);
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        still_running,
        "the wait ended: {:?} stdout {stdout:?} stderr {stderr:?}",
        output.status
    );
    assert_eq!(stdout, "0\n1\n0\nwaiting\n");
    assert!(!stderr.contains(UNENDING_WAIT), "stderr {stderr:?}");
}

/// An attached thread's message loops for ever while the main program is in a call into the
/// extension, which calls `Halt` through the instance once the message has started: the message
/// takes the HALT condition, which it does not trap, so the thread's `CheckCondition` finds SYNTAX
/// 4.1, and the main program traps its own HALT once the call returns.
// spec: native.threads.halt
#[test]
fn halt_reaches_a_running_attached_callback() {
    assert_eq!(
        run("halt-running", "haltrun.rex"),
        (
            "main halted\ncondition SYNTAX 4.1\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A thread of the extension calls `Halt` through the instance while an `UNINIT` runs Rexx clauses
/// in the program's termination: the `UNINIT` traps the HALT, as the oracle's does under the gate.
// spec: native.threads.halt
#[test]
fn a_halt_through_the_instance_reaches_an_uninit_at_termination() {
    assert_eq!(
        run("halt-uninit", "uninithalt.rex"),
        ("main ends\nuninit halted\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's message calls `HaltThread` on its attachment's thread context, from the
/// thread running the message: the message takes the HALT condition at its next clause, and the
/// thread finds SYNTAX 4.1, while the main program, which was not asked, runs on to `main done`.
// spec: native.threads.halt
#[test]
fn halt_thread_halts_only_its_attached_activity() {
    assert_eq!(
        run("halt-thread", "haltself.rex"),
        (
            "condition SYNTAX 4.1\nmain done\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// A thread attaches and stays idle while the main program calls `Halt` through the instance, then
/// sends a method of three clauses: the halt asked nothing of the idle activity, as the oracle
/// shows, so the method runs to its end and leaves no condition.
// spec: native.threads.halt
#[test]
fn an_idle_attached_activity_drops_a_halt_per_the_probe() {
    assert_eq!(
        run("halt-idle", "idlehalt.rex"),
        (
            "main halted\none\ntwo\nthree\nno condition\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// [`an_idle_attached_activity_drops_a_halt_per_the_probe`] with `SetTrace(1)` instead of `Halt`:
/// the method runs untraced, as the oracle shows, so no trace line names `ticks.cls`.
// spec: native.threads.trace
#[test]
fn an_idle_attached_activity_is_not_traced_per_the_probe() {
    let (stdout, stderr, code) = run("trace-idle", "idletrace.rex");
    assert_eq!(
        (stdout.as_str(), code),
        ("one\ntwo\nthree\nno condition\n", 0),
        "{stderr}"
    );
    assert!(stderr.contains("call AtOpen"), "main is traced: {stderr}");
    assert!(
        !stderr.contains("say 'one'"),
        "the method is traced: {stderr}"
    );
}

/// A thread that attaches in the simulation mode is refused, whose timing is real, and the run
/// fails at the next clause boundary. Not asked of the oracle, which has no simulation mode.
// spec: native.threads.attach
#[test]
fn attach_from_a_foreign_thread_is_refused_in_simulation() {
    let ((stdout, stderr, code), _) = run_against(
        "sim-attach",
        "simattach.rex",
        Oracle::Not,
        SECONDS,
        &[("REXX_SWITCH_MODE", "sim")],
    );
    assert!(
        stderr.contains("attaching a thread in the simulation mode is not implemented"),
        "stdout {stdout:?} stderr {stderr:?}"
    );
    assert_ne!(code, 0, "stdout {stdout:?} stderr {stderr:?}");
    assert!(!stdout.contains("ticked"), "stdout {stdout:?}");
}

/// `HaltThread` and `SetThreadTrace`, called on an idle attached thread's context from the main
/// program's call into the extension, return and do nothing: the thread's later message runs to
/// its end untraced, and the main program is not halted. The oracle hangs, so it is not asked.
// spec: native.threads.attach.deviation.177
#[test]
fn halt_and_trace_from_another_thread_on_an_idle_attachment_do_nothing() {
    assert_eq!(
        run_ours("misuse-idle", "misidle.rex"),
        (
            "one\ntwo\nthree\nno condition\nmain done\n".to_owned(),
            String::new(),
            0
        )
    );
}

/// `HaltThread`, `SetThreadTrace` and `DetachThread`, called on an attached thread's context from
/// the main program's call into the extension while that thread's message loops in Rexx, must
/// return to end the loop. The message runs to its end untraced and leaves no condition. The oracle
/// hangs, so it is not asked.
// spec: native.threads.attach.deviation.177
#[test]
fn halt_trace_and_detach_from_another_thread_on_a_running_attachment_return_at_once() {
    assert_eq!(
        run_ours_for("misuse-running", "misrun.rex", "60"),
        ("long done\nno condition\n".to_owned(), String::new(), 0)
    );
}

/// An attached thread's message waits in a call into the extension for the main program's call to
/// let it go on, which that call does only once its `HaltThread`, `SetThreadTrace` and
/// `DetachThread` on the thread's context have returned. They return at once, so neither waits
/// for the other. The oracle hangs, so it is not asked.
// spec: native.threads.attach.deviation.177
#[test]
fn halt_trace_and_detach_from_the_thread_a_message_waits_on_do_not_hang() {
    assert_eq!(
        run_ours_for("misuse-waiting", "miswait.rex", "30"),
        ("released\nno condition\n".to_owned(), String::new(), 0)
    );
}

/// A call into the extension keeps the program's first thread while the main activity forks, so
/// that each child goes on with main on another thread and without the first one's stack. It ends
/// as the program would on its own thread: through EXIT, at its last line, with an error, with an
/// activity it started still to run, after a child of its own, and in a wait that nothing can end.
/// The oracle's children never end, so it is not asked.
// spec: util.sysfork.end
#[test]
fn a_child_forked_away_from_the_first_thread_ends_as_the_program() {
    let expected = "\
rexx-pool
exit 4
end 0
error 214
a late activity of the child
starts 5
forks 7
waits 120
sorted
";
    let (stdout, stderr, status) = run_ours_for("fork-elsewhere", "forkelsewhere.rex", "60");
    assert_eq!((stdout.as_str(), status), (expected, 0), "{stderr}");
    assert!(stderr.contains("Error 42.3:"), "{stderr}");
    assert!(
        stderr.contains("a wait that nothing left to run can end"),
        "{stderr}"
    );
}

/// Native-created methods, routines and packages retain their own executable
/// names, class state, prologue, conditions and trace when the same source
/// survives the first two calls in the process cache.
// spec: env.objects.deviation.85, native.threads.trace
#[test]
fn native_buffer_cache_preserves_embedding_semantics() {
    let (output, trace, status) = run_driver("hostnativecache", &[]);
    assert_eq!(status, 0, "{output}\n{trace}");
    assert_eq!(output, "native buffer semantics ok\n");
    assert_eq!(trace.matches("return 7").count(), 1, "{trace}");
    assert_eq!(trace.matches("return 11").count(), 2, "{trace}");
    for name in ["trace-one", "trace-two"] {
        let entry = format!(">I> Routine \"{name}\", package \"{name}\".");
        assert_eq!(trace.matches(&entry).count(), 1, "{trace}");
    }
}
