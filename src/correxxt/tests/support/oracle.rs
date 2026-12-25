//! Running a Rexx program through the built C++ interpreter, and comparing
//! its three observable channels against this crate's own.

// This module is pulled in by `mod support;` in more than one integration
// test binary, and each one links only the part of it that binary uses. A
// helper used by one harness and not another is therefore "dead" from the
// other's point of view, which is a fact about Cargo's test-target model
// rather than about this code. `tests/owners.rs` carries the same attribute
// for the same reason.
#![allow(dead_code)]
#![expect(
    clippy::disallowed_methods,
    reason = "this harness times or bounds real runs"
)]

use correxxt_cast::CastTruncate;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

mod process;
#[allow(unused_imports)]
pub use process::write_and_wait;
use process::{wait_with_deadline, write_stdin};

use correxxt::Outcome;

/// Address-space ceiling imposed on every oracle invocation, in KiB. 1 GiB:
/// a named constant rather than a magic number in the format string.
pub const ORACLE_MEMORY_LIMIT_KIB: u64 = 1_048_576;

/// How long [`wait_with_deadline`] waits for the direct child before killing
/// it, and separately, how long it then waits for the two output pipes to
/// finish reading -- so one oracle invocation is bounded at up to **twice**
/// this, not once: `wait_with_deadline`'s own doc has the reason the read
/// needs a budget of its own rather than sharing the wait's. 10 seconds is
/// the figure `timeout -s KILL 10` fixes by hand around every oracle
/// invocation this project runs outside the suite, which bounds only the
/// process, not a descriptor it hands to one of its own -- the harness's
/// doubled bound is what closes that gap, not a mismatch with the by-hand
/// figure.
pub const ORACLE_DEADLINE: Duration = Duration::from_secs(10);

/// The bound on one in-process run of this crate: a program's end waits for
/// an activity nothing can wake, as the oracle's does.
pub const RUN_DEADLINE: Duration = Duration::from_secs(60);

/// How often [`wait_with_deadline`] polls [`Child::try_wait`] while a run is
/// still outstanding.
const POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Root of the built C++ oracle. See the module doc for why this is
/// hardcoded rather than read from an env var.
pub fn oracle_root() -> PathBuf {
    PathBuf::from(env!("REXX_ORACLE_ROOT"))
}

/// The oracle binary, the library directory it needs on `LD_LIBRARY_PATH`,
/// and how many programs have been run through it.
pub struct Oracle {
    binary: PathBuf,
    lib_dir: PathBuf,
    invocations: AtomicUsize,
}

/// How an oracle-side run ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Termination {
    /// The process ran to completion and returned this status.
    Exited(i32),
    /// The process died from a signal nobody here sent -- a crash, not a
    /// timeout.
    Signaled,
    /// [`wait_with_deadline`] killed the process because it was still
    /// running at [`ORACLE_DEADLINE`].
    TimedOut,
}

/// Classifies a wait's result into a [`Termination`], from the two plain
/// values -- `code: Option<i32>` and `deadline_exceeded: bool` -- that
/// [`wait_with_deadline`] already has in hand, rather than from a live
/// `ExitStatus`. `ExitStatus` has no portable public constructor
/// (`ExitStatus::from_raw` is Unix-only and still needs a real wait status
/// from the kernel), so a signal-death test could not build one to call this
/// on; taking the two primitives it would otherwise be inspected for keeps
/// both failing arms plain unit tests instead.
pub fn classify_termination(code: Option<i32>, deadline_exceeded: bool) -> Termination {
    match (code, deadline_exceeded) {
        (Some(status), _) => Termination::Exited(status),
        (None, true) => Termination::TimedOut,
        (None, false) => Termination::Signaled,
    }
}

/// Whether an oracle run ended some way other than a normal exit -- the
/// check a caller makes before treating a run as a structural failure rather
/// than a pair of bytes to diff: whatever `stdout`/`stderr` a killed or
/// crashed process left behind is wherever it happened to be interrupted,
/// not a completed answer to compare against. Tested on
/// [`CppOutcome::termination`] directly, never on a synthesised exit
/// code, since [`classify_termination`]'s two failing arms both carry `code:
/// None` and nothing about the exit code distinguishes them. Private: a caller
/// asks [`unfinished`], whose answer carries what the run printed.
fn did_not_finish(outcome: &CppOutcome) -> bool {
    !matches!(outcome.termination, Termination::Exited(_))
}

/// What a run that did not exit printed, as the message of a check that fails
/// it, naming `what`, the run: `None` for a run that exited. A run stopped
/// at its deadline may have printed some or all of the expected answer
/// before it stopped, so its output shows where it stopped and is never an
/// answer. This is how a caller learns that a run did not exit, so that every
/// check failing one shows its output, not its termination alone.
pub fn unfinished(outcome: &CppOutcome, what: &str) -> Option<String> {
    did_not_finish(outcome).then(|| {
        format!(
            "{what} did not finish: {:?}\n{}",
            outcome.termination,
            process::output_tails(&outcome.stdout, &outcome.stderr)
        )
    })
}

/// Fails, with [`unfinished`]'s message, where `outcome` did not exit.
pub fn assert_finished(outcome: &CppOutcome, what: &str) {
    if let Some(message) = unfinished(outcome, what) {
        panic!("{message}");
    }
}

/// What one oracle run produced. Deliberately not [`correxxt::Outcome`]:
/// that type carries a `stack: StackSpan` field this process never measures,
/// and reusing it would invite comparing a field that was never filled in.
///
/// How the run ended is private: a check learns that a run did not exit
/// through [`unfinished`] or [`assert_finished`], whose message carries what
/// the run printed, and [`CppOutcome::exit_code`] fails such a run with that
/// message, so no check outside this module can fail an oracle hang naming
/// its termination alone.
pub struct CppOutcome {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    termination: Termination,
}

impl CppOutcome {
    /// A run that printed `stdout` and `stderr` and ended as `termination`.
    pub fn new(stdout: Vec<u8>, stderr: Vec<u8>, termination: Termination) -> CppOutcome {
        CppOutcome {
            stdout,
            stderr,
            termination,
        }
    }

    /// Whether this run and `other` ended the same way, for a comparison of
    /// two runs as wholes.
    pub fn ended_as(&self, other: &CppOutcome) -> bool {
        self.termination == other.termination
    }

    /// Whether the harness stopped this run at its deadline, as opposed to a
    /// signal nobody here sent: for the checks of that classification
    /// itself. A check that fails a run for not finishing uses
    /// [`unfinished`].
    pub fn timed_out(&self) -> bool {
        self.termination == Termination::TimedOut
    }

    /// The process's own exit status. A run that did not exit fails the
    /// check, with [`unfinished`]'s message, so a hang never fails one
    /// without what it printed.
    pub fn exit_code(&self) -> i32 {
        match self.termination {
            Termination::Exited(code) => code,
            _ => panic!("{}", unfinished(self, "the run").unwrap_or_default()),
        }
    }

    /// What the run printed on each channel, and its exit status, `None`
    /// where it did not exit: for a caller that records an unfinished run
    /// with its output rather than failing it.
    pub fn into_parts(self) -> (Vec<u8>, Vec<u8>, Option<i32>) {
        let status = match self.termination {
            Termination::Exited(code) => Some(code),
            _ => None,
        };
        (self.stdout, self.stderr, status)
    }
}

/// Locates the oracle, or fails the test naming exactly what is missing.
pub fn locate() -> Oracle {
    let root = oracle_root();
    let binary = root.join("bin/rexx");
    let lib_dir = root.join("lib");
    assert!(
        binary.is_file(),
        "the oracle binary is missing at {}. This test compares the executor \
         against a built ooRexx C++ interpreter; without it there is nothing \
         to compare against, and a machine reporting \"0 of 0 matching\" here \
         would look identical to one where every program actually passed. \
         Build ooRexx there first.",
        binary.display()
    );
    Oracle {
        binary,
        lib_dir,
        invocations: AtomicUsize::new(0),
    }
}

impl Oracle {
    /// The directory holding the oracle's own libraries, its extensions
    /// among them.
    pub fn lib_dir(&self) -> &Path {
        &self.lib_dir
    }

    /// The directory holding the oracle binary, where its bundled `.cls`
    /// libraries (`rxregexp.cls` among them) are found.
    pub fn bin_dir(&self) -> &Path {
        self.binary.parent().unwrap_or(Path::new("."))
    }

    /// Runs `path` through the oracle under the memory limit, from `path`'s
    /// own directory. See the module doc for the mechanism and how it was
    /// verified.
    pub fn run(&self, path: &Path) -> CppOutcome {
        self.run_with(path, &[], None)
    }

    /// [`Oracle::run`], with command-line words after the program path and a
    /// choice of standard input.
    pub fn run_with(&self, path: &Path, args: &[&str], stdin: Option<&[u8]>) -> CppOutcome {
        self.run_within(path, args, stdin, ORACLE_DEADLINE)
    }

    /// [`Oracle::run_with`] under `deadline` instead of [`ORACLE_DEADLINE`].
    pub fn run_within(
        &self,
        path: &Path,
        args: &[&str],
        stdin: Option<&[u8]>,
        deadline: Duration,
    ) -> CppOutcome {
        self.run_within_env(path, args, stdin, deadline, &[])
    }

    /// [`Oracle::run_within`] with `env` set in the oracle's environment.
    pub fn run_within_env(
        &self,
        path: &Path,
        args: &[&str],
        stdin: Option<&[u8]>,
        deadline: Duration,
        env: &[(&str, std::ffi::OsString)],
    ) -> CppOutcome {
        self.invocations.fetch_add(1, Ordering::Relaxed);
        let mut command = self.wrapped(path, args);
        command.envs(env.iter().map(|(name, value)| (*name, value)));
        command
            .stdin(match stdin {
                None => Stdio::null(),
                Some(_) => Stdio::piped(),
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn the oracle for {}: {e}", path.display()));
        if let Some(bytes) = stdin {
            // A write failure is ignored deliberately -- see
            // `write_and_wait`'s doc for why an `EPIPE` here is a legitimate
            // outcome to compare rather than a harness error.
            write_stdin(&mut child, bytes);
        }
        let (stdout, stderr, termination) = wait_with_deadline(child, path, deadline);
        CppOutcome {
            stdout,
            stderr,
            termination,
        }
    }

    /// [`Oracle::run_with`], given a **descriptor** for standard input instead
    /// of bytes to feed down a pipe.
    pub fn run_with_stdin(&self, path: &Path, args: &[&str], stdin: Stdio) -> CppOutcome {
        self.invocations.fetch_add(1, Ordering::Relaxed);
        let mut child = self
            .wrapped(path, args)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn the oracle for {}: {e}", path.display()));
        // A no-op for the `File`-backed `Stdio` `input_oracle.rs`'s
        // `an_unreadable_console_is_end_of_input` passes, and for
        // `Stdio::null()`, since neither hands back a `child.stdin` to
        // take. It matters for `Stdio::piped()`, which the signature also
        // accepts: this method never writes to a piped stdin, so without
        // this a caller passing one would get a child waiting on input that
        // never arrives -- killed at `ORACLE_DEADLINE` and reported
        // `TimedOut`, a ten-second wait for what closing the pipe here
        // would have answered at once. `run_with`'s bytes path avoids the
        // same trap by dropping its own `sink` after writing.
        drop(child.stdin.take());
        let (stdout, stderr, termination) = wait_with_deadline(child, path, ORACLE_DEADLINE);
        CppOutcome {
            stdout,
            stderr,
            termination,
        }
    }

    /// [`Oracle::run`] with `TZ` set, for a caller asking whether a program's
    /// answer depends on the clock and zone it is read under.
    pub fn run_in_zone(&self, path: &Path, zone: &str) -> CppOutcome {
        self.invocations.fetch_add(1, Ordering::Relaxed);
        let child = self
            .wrapped(path, &[])
            .env("TZ", zone)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn the oracle for {}: {e}", path.display()));
        let (stdout, stderr, termination) = wait_with_deadline(child, path, ORACLE_DEADLINE);
        CppOutcome {
            stdout,
            stderr,
            termination,
        }
    }

    /// [`Oracle::run`] from a chosen working directory and with chosen
    /// environment entries, for a caller asking a question about how the
    /// interpreter finds a *second* file.
    pub fn run_in(&self, path: &Path, cwd: &Path, environment: &[(&str, &str)]) -> CppOutcome {
        self.run_in_with(path, cwd, environment, None)
    }

    /// [`Oracle::run_in`] with standard input as well, for a program whose
    /// answer depends on what it reads.
    pub fn run_in_with(
        &self,
        path: &Path,
        cwd: &Path,
        environment: &[(&str, &str)],
        stdin: Option<&[u8]>,
    ) -> CppOutcome {
        self.run_in_within(path, cwd, environment, stdin, ORACLE_DEADLINE)
    }

    /// [`Oracle::run_in_with`] under `deadline` instead of [`ORACLE_DEADLINE`],
    /// for a program that by design runs longer.
    pub fn run_in_within(
        &self,
        path: &Path,
        cwd: &Path,
        environment: &[(&str, &str)],
        stdin: Option<&[u8]>,
        deadline: Duration,
    ) -> CppOutcome {
        self.run_in_under(
            path,
            cwd,
            environment,
            stdin,
            deadline,
            ORACLE_MEMORY_LIMIT_KIB,
        )
    }

    /// [`Oracle::run_in_within`] under an address-space limit of
    /// `address_space_kib` instead of [`ORACLE_MEMORY_LIMIT_KIB`], for a
    /// program compared with a crate run that has a larger one: a program
    /// that starts many threads reserves a stack for each, and is refused a
    /// thread under a limit its resident set is far below.
    pub fn run_in_under(
        &self,
        path: &Path,
        cwd: &Path,
        environment: &[(&str, &str)],
        stdin: Option<&[u8]>,
        deadline: Duration,
        address_space_kib: u64,
    ) -> CppOutcome {
        self.invocations.fetch_add(1, Ordering::Relaxed);
        let mut command = self.wrapped_under(path, &[], address_space_kib);
        command.current_dir(cwd);
        for (name, value) in environment {
            command.env(name, value);
        }
        let mut child = command
            .stdin(match stdin {
                None => Stdio::null(),
                Some(_) => Stdio::piped(),
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn the oracle for {}: {e}", path.display()));
        if let Some(bytes) = stdin {
            write_stdin(&mut child, bytes);
        }
        let (stdout, stderr, termination) = wait_with_deadline(child, path, deadline);
        CppOutcome {
            stdout,
            stderr,
            termination,
        }
    }

    /// The `sh -c 'ulimit … && exec "$0" "$@"'` invocation, the library path
    /// and the working directory, with standard input left for the caller.
    fn wrapped(&self, path: &Path, args: &[&str]) -> Command {
        self.wrapped_under(path, args, ORACLE_MEMORY_LIMIT_KIB)
    }

    /// [`Oracle::wrapped`] under `address_space_kib` of address space.
    fn wrapped_under(&self, path: &Path, args: &[&str], address_space_kib: u64) -> Command {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!(
                "ulimit -v {address_space_kib} && exec \"$0\" \"$@\""
            ))
            .arg(&self.binary)
            .arg(path)
            .args(args)
            .current_dir(path.parent().unwrap_or(Path::new(".")))
            .env("LD_LIBRARY_PATH", &self.lib_dir)
            .env("XDG_RUNTIME_DIR", super::oracle_runtime::dir())
            // The zone a comparison reads under is part of the comparison, so
            // it is the one the crate side is given (`super::PINNED_ZONE`),
            // not the developer's. A caller that asks about another zone
            // sets `TZ` after this and wins.
            .env("TZ", super::PINNED_ZONE)
            // This crate's hash seed, which a comparison leaves to each run.
            .env_remove(correxxt::HASH_SEED_ENV);
        command
    }

    /// How many programs this instance has actually run. See the module
    /// doc's "Why the invocation count is a field".
    pub fn invocations(&self) -> usize {
        self.invocations.load(Ordering::Relaxed)
    }
}

/// Truncates an in-process exit code to the single byte a real process's
/// status would carry.
pub fn wrapped_exit_code(code: i32) -> i32 {
    i32::from(u8::cast_truncate(code.cast_unsigned()))
}

/// How `stderr` is compared: [`descriptor_diffs`]'s DEVIATION 0 normalisation
/// (the default every corpus program gets unless it opts out), or raw bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StderrComparison {
    /// DEVIATION 0: both sides' `stderr` run through [`super::normalize_stderr`]
    /// first. The default.
    Normalized,
    /// Byte-for-byte, except that library line numbers and levels are
    /// normalised, as `r[cond.information.library]` leaves them unspecified.
    Raw,
    /// Byte-for-byte after sorting each side's lines: DEVIATION 7's licence,
    /// for a program whose trace lines are written by two threads whose
    /// interleaving is not a specified observable.
    Multiset,
}

/// How `stdout` is compared: byte-for-byte, as a sorted multiset of lines, or
/// with the cut `stderr` gets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StdoutComparison {
    /// Byte-for-byte. The default.
    Raw,
    /// Byte-for-byte after sorting each side's lines.
    Multiset,
    /// Byte-for-byte after [`super::error_text::cut_announcement_texts`], for
    /// a program whose trace output, announcements included, is written to
    /// standard output: only an announcement's flag is specified
    /// (`r[instr.trace.tags]`), not its text. Every other line, an error
    /// report or a traceback level included, is compared whole.
    TraceCut,
}

/// One side's `stdout` in the form [`StdoutComparison::Multiset`] compares.
pub fn stdout_multiset(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut lines: Vec<&str> = text.split('\n').collect();
    lines.sort_unstable();
    lines.join("\n")
}

/// One side's `stderr` in the form [`StderrComparison::Multiset`] compares,
/// exposed so the licence has one implementation and one control.
pub fn stderr_multiset(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(&super::normalize_library_lines(bytes)).into_owned();
    let mut lines: Vec<&str> = text.split('\n').collect();
    lines.sort_unstable();
    lines.join("\n")
}

/// Which of the three observable channels disagree, in a fixed order.
/// Empty means the two interpreters agree.
pub fn descriptor_diffs(rust: &Outcome, cpp: &CppOutcome) -> Vec<&'static str> {
    descriptor_diffs_with(rust, cpp, StderrComparison::Normalized)
}

/// Which of the three observable channels disagree, one field each.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct DescriptorDiff {
    pub stdout: bool,
    pub stderr: bool,
    pub exit_code: bool,
}

impl DescriptorDiff {
    /// Whether the two sides disagreed at all.
    pub fn any(self) -> bool {
        self.stdout || self.stderr || self.exit_code
    }

    /// The differing channels' names, in a fixed order, for a report.
    pub fn labels(self) -> Vec<&'static str> {
        let mut labels = Vec::new();
        if self.stdout {
            labels.push("stdout");
        }
        if self.stderr {
            labels.push("stderr");
        }
        if self.exit_code {
            labels.push("exit code");
        }
        labels
    }
}

/// The three-channel comparison itself, with the caller choosing how `stderr`
/// is compared. See [`StderrComparison`] for the two modes and why raw is
/// opt-in rather than the default.
pub fn descriptor_diff_with(
    rust: &Outcome,
    cpp: &CppOutcome,
    stderr_mode: StderrComparison,
) -> DescriptorDiff {
    descriptor_diff_modes(rust, cpp, StdoutComparison::Raw, stderr_mode)
}

/// [`descriptor_diff_with`] with `stdout`'s comparison chosen as well.
pub fn descriptor_diff_modes(
    rust: &Outcome,
    cpp: &CppOutcome,
    stdout_mode: StdoutComparison,
    stderr_mode: StderrComparison,
) -> DescriptorDiff {
    // The message text of an error report is not specified, so each side's
    // error lines on stderr are cut to their code and subcode before any mode
    // compares the channel (`r[conv.error.text]`). Standard output is
    // compared whole unless `stdout_mode` says otherwise.
    let (rust_stdout, cpp_stdout) = (&rust.stdout, &cpp.stdout);
    let (rust_stderr, cpp_stderr) = (
        super::error_text::cut_error_texts(&rust.stderr),
        super::error_text::cut_error_texts(&cpp.stderr),
    );
    DescriptorDiff {
        stdout: match stdout_mode {
            StdoutComparison::Raw => rust_stdout != cpp_stdout,
            StdoutComparison::Multiset => {
                stdout_multiset(rust_stdout) != stdout_multiset(cpp_stdout)
            }
            StdoutComparison::TraceCut => {
                super::error_text::cut_announcement_texts(rust_stdout)
                    != super::error_text::cut_announcement_texts(cpp_stdout)
            }
        },
        stderr: match stderr_mode {
            StderrComparison::Normalized => {
                super::normalize_stderr(&rust_stderr) != super::normalize_stderr(&cpp_stderr)
            }
            StderrComparison::Raw => {
                super::normalize_library_lines(&rust_stderr)
                    != super::normalize_library_lines(&cpp_stderr)
            }
            StderrComparison::Multiset => {
                stderr_multiset(&rust_stderr) != stderr_multiset(&cpp_stderr)
            }
        },
        exit_code: wrapped_exit_code(rust.exit_code) != cpp.exit_code(),
    }
}

/// [`descriptor_diff_with`] rendered as its labels, for the callers that print
/// them or test the list for emptiness.
pub fn descriptor_diffs_with(
    rust: &Outcome,
    cpp: &CppOutcome,
    stderr_mode: StderrComparison,
) -> Vec<&'static str> {
    descriptor_diff_with(rust, cpp, stderr_mode).labels()
}

/// [`descriptor_diff_modes`] rendered as its labels.
pub fn descriptor_diffs_modes(
    rust: &Outcome,
    cpp: &CppOutcome,
    stdout_mode: StdoutComparison,
    stderr_mode: StderrComparison,
) -> Vec<&'static str> {
    descriptor_diff_modes(rust, cpp, stdout_mode, stderr_mode).labels()
}

#[cfg(test)]
mod tests {
    use super::{
        CppOutcome, DescriptorDiff, StderrComparison, StdoutComparison, Termination,
        classify_termination, descriptor_diffs_modes, descriptor_diffs_with, did_not_finish,
        stdout_multiset, unfinished,
    };
    use correxxt::Outcome;
    use correxxt_inventory::errors::expand;

    /// [`DescriptorDiff::labels`] names exactly the channels whose field is
    /// set, over every combination of the three.
    #[test]
    fn labels_name_exactly_the_channels_that_differ() {
        for stdout in [false, true] {
            for stderr in [false, true] {
                for exit_code in [false, true] {
                    let diff = DescriptorDiff {
                        stdout,
                        stderr,
                        exit_code,
                    };
                    let labels = diff.labels();
                    assert_eq!(labels.contains(&"stdout"), stdout, "{diff:?}");
                    assert_eq!(labels.contains(&"stderr"), stderr, "{diff:?}");
                    assert_eq!(labels.contains(&"exit code"), exit_code, "{diff:?}");
                    assert_eq!(
                        labels.len(),
                        usize::from(stdout) + usize::from(stderr) + usize::from(exit_code),
                        "{diff:?} rendered a label for a channel that did not differ, or \
                         rendered one channel twice"
                    );
                    assert_eq!(diff.any(), !labels.is_empty(), "{diff:?}");
                }
            }
        }
    }

    fn outcome(stderr: &[u8]) -> Outcome {
        Outcome::new(0, Vec::new(), stderr.to_vec())
    }

    fn cpp_outcome(stderr: &[u8]) -> CppOutcome {
        CppOutcome {
            stdout: Vec::new(),
            stderr: stderr.to_vec(),
            termination: Termination::Exited(0),
        }
    }

    /// The raw mode still normalises what `r[cond.information.library]` leaves
    /// unspecified, and nothing else: a library line number is no difference,
    /// a user line number is.
    #[test]
    fn raw_ignores_a_library_line_number_and_not_a_user_line_number() {
        let frame = |n: &str| {
            expand(&format!(
                "{n:>6} *-* ⟨101.24¦UNKNOWN¦Monitor¦REXX⟩\n     2 *-* x = 1\nError 4 running REXX line {n}:  Halt\n"
            ))
        };
        let same = descriptor_diffs_with(
            &outcome(frame("1459").as_bytes()),
            &cpp_outcome(frame("88").as_bytes()),
            StderrComparison::Raw,
        );
        assert!(same.is_empty(), "{same:?}");
        let user = frame("1459").replace("     2 *-*", "     3 *-*");
        let differs = descriptor_diffs_with(
            &outcome(frame("1459").as_bytes()),
            &cpp_outcome(user.as_bytes()),
            StderrComparison::Raw,
        );
        assert_eq!(differs, vec!["stderr"]);
    }

    /// The two lines of an error report, with `text` after the
    /// colons of both.
    fn report(code: &str, sub: &str, text: &str) -> Vec<u8> {
        format!(
            "     2 *-* say 1/0\nError {code} running /t/x.rex line 2:  {text}\nError {code}.{sub}:  {text}\n"
        )
        .into_bytes()
    }

    /// Two error reports on stderr that differ only in message text are no
    /// difference in any mode, and a different code or subcode is one
    /// (`r[conv.error.text]`); on stdout either is one.
    #[test]
    fn error_reports_compare_by_code_and_subcode_not_by_text() {
        let modes = [
            StderrComparison::Normalized,
            StderrComparison::Raw,
            StderrComparison::Multiset,
        ];
        let ours = report("42", "3", "One wording of it.");
        for mode in modes {
            let same_code = descriptor_diffs_with(
                &outcome(&ours),
                &cpp_outcome(&report("42", "3", "Another wording: of it.")),
                mode,
            );
            assert!(same_code.is_empty(), "{mode:?}: {same_code:?}");
            for other in [
                report("43", "3", "One wording of it."),
                report("42", "4", "One wording of it."),
            ] {
                let differs = descriptor_diffs_with(&outcome(&ours), &cpp_outcome(&other), mode);
                assert_eq!(differs, vec!["stderr"], "{mode:?}");
            }
        }
        // Standard output is compared whole: a report redirected there that
        // differs in wording is a difference.
        for stdout_mode in [StdoutComparison::Raw, StdoutComparison::Multiset] {
            let reworded = descriptor_diffs_modes(
                &stdout_outcome(&ours),
                &cpp_stdout_outcome(&report("42", "3", "Another wording: of it.")),
                stdout_mode,
                StderrComparison::Normalized,
            );
            assert_eq!(reworded, vec!["stdout"], "{stdout_mode:?}");
            let differs = descriptor_diffs_modes(
                &stdout_outcome(&ours),
                &cpp_stdout_outcome(&report("42", "4", "One wording of it.")),
                stdout_mode,
                StderrComparison::Normalized,
            );
            assert_eq!(differs, vec!["stdout"], "{stdout_mode:?}");
            // So is a line a program says that has the shape of a stop line,
            // an announcement or a built-in level.
            for (one, other) in [
                (&b"+++ total 3\n"[..], &b"+++ total 4\n"[..]),
                (b"       >I> one\n", b"       >I> two\n"),
                (b"       *-* Words \"R\".\nx\n", b"x\n"),
            ] {
                let said = descriptor_diffs_modes(
                    &stdout_outcome(one),
                    &cpp_stdout_outcome(other),
                    stdout_mode,
                    StderrComparison::Normalized,
                );
                assert_eq!(said, vec!["stdout"], "{stdout_mode:?}");
            }
        }
    }

    /// Both directions of [`StderrComparison`], on a transcript pair whose
    /// only difference is two columns of trace indent -- exactly the shape
    /// DEVIATION 0 exists to absorb (`tests/support/mod.rs`'s own
    /// `two_clause_lines_differing_only_in_indent_width_normalise_equal`
    /// pins the same pair through `normalize_stderr` directly). Both directions are
    /// needed or the mode is unwitnessed: a mode
    /// that only ever fails, or only ever passes, would not distinguish
    /// "wired in" from "inert".
    #[test]
    fn raw_fails_where_normalized_passes_on_a_two_column_indent_difference() {
        let rust = outcome(b"     4 *-* say 1/0\n");
        let oracle = cpp_outcome(b"     4 *-*   say 1/0\n");

        let raw = descriptor_diffs_with(&rust, &oracle, StderrComparison::Raw);
        assert_eq!(
            raw,
            vec!["stderr"],
            "raw comparison must FAIL (report a stderr diff) on a two-column \
             indent difference -- that is the whole point of adding a mode \
             DEVIATION 0 does not apply to"
        );

        let normalized = descriptor_diffs_with(&rust, &oracle, StderrComparison::Normalized);
        assert!(
            normalized.is_empty(),
            "normalized comparison (the default) must PASS on the identical \
             pair, or this is not demonstrating two different modes at all: \
             got {normalized:?}"
        );
    }

    fn stdout_outcome(stdout: &[u8]) -> Outcome {
        Outcome::new(0, stdout.to_vec(), Vec::new())
    }

    fn cpp_stdout_outcome(stdout: &[u8]) -> CppOutcome {
        CppOutcome {
            stdout: stdout.to_vec(),
            stderr: Vec::new(),
            termination: Termination::Exited(0),
        }
    }

    /// The transcript the multiset mode's controls mutate, and its reordering.
    const LINES: &[u8] = b"alpha\nbravo\ncharlie\n";
    const REORDERED: &[u8] = b"charlie\nalpha\nbravo\n";

    /// [`stdout_multiset`] discards ORDERING and
    /// nothing else.
    #[test]
    fn the_stdout_multiset_comparison_discards_ordering_and_nothing_else() {
        assert_eq!(
            stdout_multiset(LINES),
            stdout_multiset(REORDERED),
            "sorting must accept a pure reordering, or the mode accepts nothing"
        );
        for (what, mutated) in [
            ("a changed line", b"alpha\nBRAVO\ncharlie\n".as_slice()),
            ("a missing line", b"alpha\ncharlie\n".as_slice()),
            (
                "an added line",
                b"alpha\nbravo\ncharlie\ndelta\n".as_slice(),
            ),
            (
                "a duplicated line",
                b"alpha\nbravo\nbravo\ncharlie\n".as_slice(),
            ),
            ("a lost final newline", b"alpha\nbravo\ncharlie".as_slice()),
        ] {
            assert_ne!(
                stdout_multiset(LINES),
                stdout_multiset(mutated),
                "sorting must still catch {what}, which is not an ordering difference"
            );
        }
    }

    /// The trace-cut mode ignores the text of an announcement on stdout and
    /// nothing else: its flag, a clause line and the order still count, and
    /// the raw mode still compares the text.
    #[test]
    fn only_the_trace_cut_stdout_mode_ignores_announcement_text() {
        const OURS: &[u8] = b"    38 *-* x = 1\n       <I< Routine \"R\", package \"p\".\n97.1\n";
        let compare = |theirs: &[u8], mode| {
            descriptor_diffs_modes(
                &stdout_outcome(OURS),
                &cpp_stdout_outcome(theirs),
                mode,
                StderrComparison::Normalized,
            )
        };
        let reworded: &[u8] =
            b"    38 *-* x = 1\n       <I< Routine \"R\" in package \"p\".\n97.1\n";
        assert!(compare(reworded, StdoutComparison::TraceCut).is_empty());
        assert_eq!(compare(reworded, StdoutComparison::Raw), vec!["stdout"]);
        for other in [
            &b"    38 *-* x = 1\n       >I> Routine \"R\", package \"p\".\n97.1\n"[..],
            b"    38 *-* x = 2\n       <I< Routine \"R\", package \"p\".\n97.1\n",
            b"       <I< Routine \"R\", package \"p\".\n    38 *-* x = 1\n97.1\n",
            b"    38 *-* x = 1\n       <I< Routine \"R\", package \"p\".\n97.2\n",
        ] {
            assert_eq!(
                compare(other, StdoutComparison::TraceCut),
                vec!["stdout"],
                "{}",
                String::from_utf8_lossy(other)
            );
        }
    }

    /// The trace-cut mode cuts announcements only: an error report, a
    /// built-in traceback level or a `+++` line on stdout that differs
    /// between the sides, in text or by being there at all, still fails the
    /// comparison.
    #[test]
    fn the_trace_cut_stdout_mode_compares_error_like_lines_whole() {
        const OURS: &[u8] = b"       <I< Routine \"R\".\nError 97 running /t/x.rex line 3:  Ours.\nError 97.1:  Ours.\n       *-* Words \"LINEOUT\".\n+++ Words.  Error 42:  Ours.\n97.1\n";
        let compare = |theirs: &[u8]| {
            descriptor_diffs_modes(
                &stdout_outcome(OURS),
                &cpp_stdout_outcome(theirs),
                StdoutComparison::TraceCut,
                StderrComparison::Normalized,
            )
        };
        assert!(
            compare(b"       <I< Other words.\nError 97 running /t/x.rex line 3:  Ours.\nError 97.1:  Ours.\n       *-* Words \"LINEOUT\".\n+++ Words.  Error 42:  Ours.\n97.1\n").is_empty()
        );
        for theirs in [
            &b"       <I< Routine \"R\".\nError 97 running /t/x.rex line 3:  Theirs.\nError 97.1:  Ours.\n       *-* Words \"LINEOUT\".\n+++ Words.  Error 42:  Ours.\n97.1\n"[..],
            b"       <I< Routine \"R\".\nError 97 running /t/x.rex line 3:  Ours.\nError 97.1:  Theirs.\n       *-* Words \"LINEOUT\".\n+++ Words.  Error 42:  Ours.\n97.1\n",
            b"       <I< Routine \"R\".\nError 97 running /t/x.rex line 3:  Ours.\nError 97.1:  Ours.\n       *-* Other \"LINEOUT\".\n+++ Words.  Error 42:  Ours.\n97.1\n",
            b"       <I< Routine \"R\".\nError 97 running /t/x.rex line 3:  Ours.\nError 97.1:  Ours.\n+++ Words.  Error 42:  Ours.\n97.1\n",
            b"       <I< Routine \"R\".\nError 97 running /t/x.rex line 3:  Ours.\nError 97.1:  Ours.\n       *-* Words \"LINEOUT\".\n+++ Words.  Error 42:  Theirs.\n97.1\n",
        ] {
            assert_eq!(
                compare(theirs),
                vec!["stdout"],
                "{}",
                String::from_utf8_lossy(theirs)
            );
        }
    }

    /// Only the multiset mode ignores stdout ordering, so the raw mode cannot
    /// leak it.
    #[test]
    fn only_the_multiset_stdout_mode_ignores_ordering() {
        let rust = stdout_outcome(REORDERED);
        let oracle = cpp_stdout_outcome(LINES);

        let raw = descriptor_diffs_modes(
            &rust,
            &oracle,
            StdoutComparison::Raw,
            StderrComparison::Normalized,
        );
        assert_eq!(
            raw,
            vec!["stdout"],
            "the raw mode must report a stdout difference on a pure reordering, \
             or the multiset relaxation is in force for every program"
        );

        let sorted = descriptor_diffs_modes(
            &rust,
            &oracle,
            StdoutComparison::Multiset,
            StderrComparison::Normalized,
        );
        assert!(
            sorted.is_empty(),
            "the multiset mode must accept the same reordering, or the two modes \
             are not being told apart at all: got {sorted:?}"
        );
    }

    /// A run that exited normally is `Exited`, whatever `deadline_exceeded`
    /// says -- a completed process cannot also have been killed for running
    /// too long. Pairs with the two failing-arm tests below rather than
    /// standing alone: without it, the two below could be pinning
    /// `deadline_exceeded` to the classification's whole answer instead of
    /// to the tiebreak it only is when `code` is `None`.
    #[test]
    fn classify_termination_reports_a_normal_exit_regardless_of_the_deadline_flag() {
        assert_eq!(classify_termination(Some(0), false), Termination::Exited(0));
        assert_eq!(classify_termination(Some(1), true), Termination::Exited(1));
    }

    /// `(None, true)`: [`wait_with_deadline`] is the one that ended the run.
    #[test]
    fn classify_termination_reports_timed_out_when_the_harness_killed_it() {
        assert_eq!(classify_termination(None, true), Termination::TimedOut);
    }

    /// `(None, false)`: the process died from a signal nobody here sent -- a
    /// crash, distinguished from `TimedOut` only by which side of the `if`
    /// in [`wait_with_deadline`] produced the `None`.
    #[test]
    fn classify_termination_reports_signaled_when_nothing_here_killed_it() {
        assert_eq!(classify_termination(None, false), Termination::Signaled);
    }

    /// [`did_not_finish`] reads the status, not a number: both failing arms
    /// answer `true` even though neither carries an exit code to compare.
    #[test]
    fn did_not_finish_is_true_for_both_failing_arms_and_false_for_a_normal_exit() {
        let finished = cpp_outcome(b"");
        assert!(!did_not_finish(&finished));

        let timed_out = CppOutcome {
            termination: Termination::TimedOut,
            ..cpp_outcome(b"")
        };
        assert!(did_not_finish(&timed_out));

        let signaled = CppOutcome {
            termination: Termination::Signaled,
            ..cpp_outcome(b"")
        };
        assert!(did_not_finish(&signaled));
    }

    /// [`unfinished`] answers nothing for a run that exited, and for one that
    /// did not, a message naming the check and the termination with what the
    /// run printed on each channel.
    #[test]
    fn unfinished_shows_what_a_run_that_did_not_finish_printed() {
        assert_eq!(unfinished(&cpp_outcome(b"said"), "the run"), None);
        for termination in [Termination::TimedOut, Termination::Signaled] {
            let run = CppOutcome {
                stdout: b"half an answer".to_vec(),
                stderr: b"a complaint".to_vec(),
                termination,
            };
            assert_eq!(
                unfinished(&run, "the run").as_deref(),
                Some(
                    format!(
                        "the run did not finish: {termination:?}\n--- stdout\n\
                         half an answer\n--- stderr\na complaint"
                    )
                    .as_str()
                )
            );
        }
    }

    /// [`CppOutcome::exit_code`] answers a run's own status, and fails a run
    /// that hung or died with [`unfinished`]'s message, so that a check on
    /// the status alone still shows what the run printed.
    #[test]
    fn exit_code_fails_a_run_that_did_not_exit_with_its_output() {
        assert_eq!(cpp_outcome(b"").exit_code(), 0);
        for termination in [Termination::TimedOut, Termination::Signaled] {
            let run = CppOutcome {
                stdout: b"half an answer".to_vec(),
                stderr: b"a complaint".to_vec(),
                termination,
            };
            let failure = std::panic::catch_unwind(|| run.exit_code())
                .expect_err("a run that did not exit has no exit code");
            let message = failure
                .downcast_ref::<String>()
                .expect("a formatted message");
            assert_eq!(
                Some(message.as_str()),
                unfinished(&run, "the run").as_deref()
            );
            assert!(message.contains("half an answer") && message.contains("a complaint"));
        }
    }
}
