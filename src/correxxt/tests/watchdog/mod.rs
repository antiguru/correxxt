//! The outer bound on one in-process run, so that a program which does not
//! terminate reddens its own row instead of stalling a sweep.

#![allow(dead_code)]

use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use correxxt::{DEADLINE_EXIT, Invocation, Outcome, Sinks, run_program};

/// The file criterion 6's runs append each run's sharing counts to, one
/// line each: the path, then the bootstrap's objects and shared objects, then
/// the program's.
#[cfg(feature = "sharing")]
pub const SHARING_LOG_ENV: &str = "REXX_SHARING_LOG";

/// Appends `outcome`'s sharing counts to the file [`SHARING_LOG_ENV`] names.
#[cfg(feature = "sharing")]
pub fn log_sharing(path: &str, outcome: &Outcome) {
    use std::io::Write as _;
    let Some(log) = std::env::var_os(SHARING_LOG_ENV) else {
        return;
    };
    let correxxt::SharingReport { bootstrap, program } = outcome.sharing;
    let line = format!(
        "{path}\t{}\t{}\t{}\t{}\n",
        bootstrap.objects, bootstrap.shared, program.objects, program.shared
    );
    std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(log)
        .and_then(|mut file| file.write_all(line.as_bytes()))
        .expect("the sharing log is writable");
}

/// Layer 1's bound on one sweep row.
pub const ROW_DEADLINE: Duration = Duration::from_secs(60);

/// Layer 2's bound on the wait for one sweep row.
pub const ROW_ABANDON: Duration = Duration::from_secs(90);

/// [`run_program`], bounded both ways. A run stopped at either bound comes back
/// as an outcome [`did_not_finish`] reads, for a caller that records it; one
/// that reads the run's output as its answer takes [`run_to_its_end`].
pub fn run_bounded(path: &str, text: Vec<u8>, invocation: Invocation) -> Outcome {
    run_bounded_with(
        path,
        text,
        invocation.with_deadline(ROW_DEADLINE),
        ROW_ABANDON,
    )
}

/// [`run_bounded`] over durations of the caller's choosing, and with layer 1
/// left to whatever `invocation` already says. The run hands its output over
/// as it writes it, through sinks of this function's own, so a run this side
/// gives up on still comes back with what it printed so far. An `invocation`
/// that carries sinks is refused, since these would replace them.
pub fn run_bounded_with(
    path: &str,
    text: Vec<u8>,
    invocation: Invocation,
    abandon: Duration,
) -> Outcome {
    assert!(
        !invocation.has_sinks(),
        "run_bounded_with({path}): the invocation carries sinks, which the watchdog's own \
         would replace; run it with run_program instead"
    );
    let printed = Printed::default();
    let invocation = invocation.with_sinks(printed.sinks());
    let (sender, receiver) = mpsc::channel();
    let owned = path.to_string();
    std::thread::Builder::new()
        .name("rexx-watchdog".to_string())
        .spawn(move || {
            let outcome = run_program(&owned, text, invocation);
            // The receiver is gone for a run this side already gave up on,
            // and that send is the one that is allowed to fail.
            let _ = sender.send(outcome);
        })
        .expect("spawning the watchdog thread");
    match receiver.recv_timeout(abandon) {
        Ok(mut outcome) => {
            // What the sinks took comes before what was left in the run's
            // buffers at its end.
            let (stdout, stderr) = printed.so_far();
            outcome.stdout = [stdout, std::mem::take(&mut outcome.stdout)].concat();
            outcome.stderr = [stderr, std::mem::take(&mut outcome.stderr)].concat();
            #[cfg(feature = "sharing")]
            log_sharing(path, &outcome);
            outcome
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let (stdout, stderr) = printed.so_far();
            let given_up = abandoned(path, abandon);
            Outcome::new(
                given_up.exit_code,
                stdout,
                [given_up.stderr, stderr].concat(),
            )
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => panic!(
            "the interpreter thread running {path} panicked; its own message is above this one"
        ),
    }
}

/// What a run has handed its sinks on each channel, shared between the run's
/// thread and the one waiting for it.
#[derive(Clone, Default)]
struct Printed {
    stdout: Arc<Mutex<Vec<u8>>>,
    stderr: Arc<Mutex<Vec<u8>>>,
}

impl Printed {
    /// Sinks that append to these buffers, each write as it is made, and that
    /// do not write this process's own descriptors, so a run behaves as one
    /// without sinks does.
    fn sinks(&self) -> Sinks {
        let (stdout, stderr) = (Arc::clone(&self.stdout), Arc::clone(&self.stderr));
        Sinks {
            stdout: Box::new(move |bytes| {
                lock(&stdout).extend_from_slice(bytes);
                Ok(())
            }),
            stderr: Box::new(move |bytes| {
                lock(&stderr).extend_from_slice(bytes);
                Ok(())
            }),
            stdout_terminal: false,
            unbuffered: true,
            own_descriptors: false,
        }
    }

    /// A copy of what the run has printed on each channel so far.
    fn so_far(&self) -> (Vec<u8>, Vec<u8>) {
        (lock(&self.stdout).clone(), lock(&self.stderr).clone())
    }
}

/// `buffer` locked; a thread that panicked holding it left whole writes in it.
fn lock(buffer: &Mutex<Vec<u8>>) -> std::sync::MutexGuard<'_, Vec<u8>> {
    buffer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The outcome of a run this harness gave up waiting for.
pub fn abandoned(path: &str, after: Duration) -> Outcome {
    Outcome::new(
        DEADLINE_EXIT,
        Vec::new(),
        format!("rexx-watchdog: {path} was abandoned after {after:?}\n").into_bytes(),
    )
}

/// Whether `outcome` is a run that did not finish -- either layer's.
pub fn did_not_finish(outcome: &Outcome) -> bool {
    outcome.stderr.ends_with(correxxt::DEADLINE_REPORT)
        || outcome.stderr.starts_with(b"rexx-watchdog: ")
}

/// What a run that did not finish printed, as the message of a check that
/// fails it, naming `what`: `None` for a run that finished. A run stopped at
/// its bound may have printed some or all of the expected answer before it
/// stopped, so its output is evidence of where it stopped, never an answer.
pub fn unfinished(outcome: &Outcome, what: &str) -> Option<String> {
    did_not_finish(outcome).then(|| {
        format!(
            "{what} did not end on its own: rc {}\n--- stdout\n{}\n--- stderr\n{}",
            outcome.exit_code,
            String::from_utf8_lossy(&outcome.stdout),
            String::from_utf8_lossy(&outcome.stderr)
        )
    })
}

/// Fails, with [`unfinished`]'s message, where `outcome` is a run that did not
/// finish; hands it back otherwise. Every in-process run whose output a test
/// reads as an answer goes through here.
pub fn finished(outcome: Outcome, what: &str) -> Outcome {
    if let Some(message) = unfinished(&outcome, what) {
        panic!("{message}");
    }
    outcome
}

/// [`run_bounded`], failing where the run did not finish.
pub fn run_to_its_end(path: &str, text: Vec<u8>, invocation: Invocation) -> Outcome {
    finished(run_bounded(path, text, invocation), path)
}

/// Whether `text` names `SysSetPriority`, in any case. Such a program changes
/// the priority of the whole process (`r[util.syssetpriority.deviation.156]`),
/// which an unprivileged process cannot raise again, so a harness that runs
/// programs in its own process runs this one in a `rexx` process of its own
/// ([`run_bounded_child`]): every program the test runs after it would
/// otherwise run at the lowered priority. Naming the routine is enough, so a
/// program that only builds the call, such as through `INTERPRET`, is caught
/// too.
pub fn changes_priority(text: &[u8]) -> bool {
    const NAME: &[u8] = b"syssetpriority";
    text.windows(NAME.len())
        .any(|window| window.eq_ignore_ascii_case(NAME))
}

/// The address-space limit in KiB of a [`run_bounded_child`] run.
const CHILD_MEMORY_LIMIT_KIB: &str = "8388608";

/// `program` run by `rexx` in a process of its own, from `directory`, with
/// `environment` in place of this process's and `input` on its standard
/// input, under `bounded-run`'s address-space limit and killed at
/// [`ROW_DEADLINE`], as [`run_bounded`] bounds a run in this process. A run
/// killed at the bound comes back as an outcome [`did_not_finish`] reads.
pub fn run_bounded_child(
    program: &Path,
    directory: &Path,
    environment: Vec<(Vec<u8>, Vec<u8>)>,
    input: &[u8],
) -> Outcome {
    let rexx = Path::new(env!("CARGO_BIN_EXE_rexx"));
    run_bounded_child_of(rexx, program, directory, environment, input)
}

/// [`run_bounded_child`] with the `rexx` at a path of the caller's.
pub fn run_bounded_child_of(
    rexx: &Path,
    program: &Path,
    directory: &Path,
    environment: Vec<(Vec<u8>, Vec<u8>)>,
    input: &[u8],
) -> Outcome {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command
        .args(["-v", CHILD_MEMORY_LIMIT_KIB, "-s", "KILL"])
        .arg(ROW_DEADLINE.as_secs().to_string())
        .arg(rexx)
        .arg(program)
        .current_dir(directory)
        .env_clear()
        .envs(environment.into_iter().map(|(name, value)| {
            (
                String::from_utf8_lossy(&name).into_owned(),
                os_string(value),
            )
        }))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("bounded-run starts rexx");
    let mut stdin = child.stdin.take().expect("the child's standard input");
    let input = input.to_vec();
    // Written on a thread of its own, so a program that reads none of its
    // input does not hold the wait below behind a full pipe.
    let writer = std::thread::spawn(move || {
        // A program that ends before it reads its input closes the pipe,
        // and that write is the one allowed to fail.
        let _ = stdin.write_all(&input);
    });
    let output = child.wait_with_output().expect("the child is waited for");
    writer.join().expect("the input writer");
    let path = program.display().to_string();
    match output.status.code() {
        Some(code) if code == 124 || code == 137 => {
            let given_up = abandoned(&path, ROW_DEADLINE);
            Outcome::new(
                given_up.exit_code,
                output.stdout,
                [given_up.stderr, output.stderr].concat(),
            )
        }
        Some(code) => Outcome::new(code, output.stdout, output.stderr),
        None => panic!(
            "bounded-run running {path} ended on a signal: {}",
            output.status
        ),
    }
}

/// `bytes` as an environment value.
#[cfg(unix)]
fn os_string(bytes: Vec<u8>) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt as _;
    std::ffi::OsString::from_vec(bytes)
}

/// `bytes` as an environment value.
#[cfg(not(unix))]
fn os_string(bytes: Vec<u8>) -> std::ffi::OsString {
    String::from_utf8_lossy(&bytes).into_owned().into()
}

/// This process's niceness, where the system has one, for a harness to check
/// that no program it ran in this process changed it, as a program that
/// [`changes_priority`] does: every program run after it would inherit it.
#[cfg(unix)]
pub fn niceness() -> Option<i32> {
    Some(rustix::process::getpriority_process(None).expect("this process's niceness"))
}

/// This process's niceness, where the system has one: none here.
#[cfg(not(unix))]
pub fn niceness() -> Option<i32> {
    None
}
