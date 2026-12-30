//! The embedding entry points over safe values: the classic `RexxStart` and the instance
//! API's `RexxCreateInterpreter`. The `librexx` exports read the caller's C structures and
//! write the answers back.

use std::io::IsTerminal;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::compiled::{Restore, restore};
use crate::invocation::{ProgramInput, Sinks, StartType};
use crate::scheduler::{ActivityId, MAIN, Named};
use crate::standard_streams::{write_error, write_output_until_halted};
use crate::{Invocation, launcher, run_program_named};

/// What `RexxStart` runs: the program `name`, or the in-store pair `instore`.
pub struct Start {
    pub name: Vec<u8>,
    /// `RexxStart`'s `instore` array, where the caller passed one.
    pub instore: Option<Instore>,
    pub arguments: Vec<Option<Vec<u8>>>,
    pub environment: Option<Vec<u8>>,
    pub start: StartType,
    /// The system exits, each a function code and the name of a registered exit handler.
    pub exits: Vec<(std::ffi::c_int, Vec<u8>)>,
}

/// `RexxStart`'s `instore` pair: the source, its image from an earlier call, both, or neither
/// -- which runs the macro `name` names.
#[derive(Default)]
pub struct Instore {
    pub source: Option<Vec<u8>>,
    pub image: Option<Vec<u8>>,
}

/// What `RexxStart` answers: its return code, negative an error number, the result string, its
/// value as a `short` (`None` leaves the caller's untouched), and the image of an in-store
/// source it translated, for `instore[1]`.
#[derive(Debug, PartialEq, Eq)]
pub struct Started {
    pub code: i32,
    pub result: Option<Vec<u8>>,
    pub short: Option<i16>,
    pub image: Option<Vec<u8>>,
}

/// `Error_Program_unreadable`, negated as `RexxStart` answers it.
const UNREADABLE: i32 = -3;

/// `RexxGetVersionInformation`'s text, the banner `rexx -v` writes.
pub fn version_information() -> Vec<u8> {
    launcher::version_banner()
}

/// Each message of `correxxt_inventory::errors::MESSAGES` as a C string, in its order; built once
/// and kept, since `RexxGetErrorMessage` answers a pointer the caller never frees.
fn message_texts() -> &'static [std::ffi::CString] {
    #[cfg(unix)]
    crate::signal::watch_forks();
    static TEXTS: std::sync::OnceLock<Vec<std::ffi::CString>> = std::sync::OnceLock::new();
    let texts: &Vec<_> = correxxt_api::once::once(&TEXTS, || {
        correxxt_inventory::errors::MESSAGES
            .iter()
            .map(|message| std::ffi::CString::new(message.text).unwrap_or_default())
            .collect()
    });
    texts
}

/// The text of the message whose code (major times 1000 plus minor) is
/// `code`. correxxt's own messages are not ooRexx's codes, so none is found.
pub fn error_message(code: i32) -> Option<&'static std::ffi::CStr> {
    let at = correxxt_inventory::errors::MESSAGES
        .iter()
        .position(|message| {
            message.number != correxxt_inventory::errors::OWN_MESSAGE_NUMBER
                && i32::from(message.major) * 1000 + i32::from(message.sub) == code
        })?;
    message_texts().get(at).map(std::ffi::CString::as_c_str)
}

/// The text of the message the message number `number` maps to.
pub fn error_message_by_number(number: i32) -> Option<&'static std::ffi::CStr> {
    let message = crate::builtin::rexxutil::messages::mapped_message(number)?;
    error_message(i32::from(message.major) * 1000 + i32::from(message.sub))
}

/// A program `RexxStart` or a translation reads: its name, its text, and whether the text is
/// an in-store source whose image the caller is given back.
struct Loaded {
    path: Vec<u8>,
    text: Vec<u8>,
    image_wanted: bool,
}

/// Reads the program `name` and `instore` give: a file, an image from an earlier call (its
/// source, where given too, is not read again), an in-store source, or, with neither, the
/// macro `name`. An image without an image's tag is never run: the source runs in its place,
/// and with no source the program is unreadable. A refusal is the report written and the
/// negated error.
fn load(name: &[u8], instore: Option<Instore>) -> Result<Loaded, (Vec<u8>, i32)> {
    let Some(instore) = instore else {
        return match launcher::load(name) {
            Ok((found, text)) => Ok(Loaded {
                path: found.into_os_string().into_encoded_bytes(),
                text,
                image_wanted: false,
            }),
            Err((report, _)) => Err((report, UNREADABLE)),
        };
    };
    let unreadable = || (launcher::program_unreadable(name).0, UNREADABLE);
    match instore {
        Instore {
            image: Some(image), ..
        } if restore(&image) != Restore::Source => Ok(Loaded {
            path: name.to_vec(),
            text: image,
            image_wanted: false,
        }),
        Instore {
            source: Some(source),
            ..
        } => Ok(Loaded {
            path: name.to_vec(),
            text: source,
            image_wanted: true,
        }),
        // The host named an image, so no macro is looked for either.
        Instore {
            source: None,
            image: Some(_),
        } => Err(unreadable()),
        // Asked before the run's interpreter exists, so no activity of it waits
        // on the request. A native call of another interpreter that starts this
        // run has left that interpreter's baton wherever another of its
        // activities is alive (`r[native.threads.blocking]`).
        Instore {
            source: None,
            image: None,
        } => match crate::builtin::rexxutil::macros::macro_image(name) {
            Some(text) => Ok(Loaded {
                path: name.to_vec(),
                text,
                image_wanted: false,
            }),
            None => Err(unreadable()),
        },
    }
}

/// Writes a run's output to this process's standard output and error, after what the C
/// program wrote through stdio. A halting signal breaks off the write to standard output where it
/// waits for room, as it does a program's own, so a host whose output nobody reads does not hang
/// there.
fn write_outcome(outcome: &crate::Outcome) {
    crate::signal::flush_c_streams();
    let _ = write_output_until_halted(&outcome.stdout);
    let _ = write_error(&outcome.stderr);
}

/// Runs `start` in an interpreter of its own, its output on this process's standard output
/// and error, and answers as `RexxStart` does: 0, the result and, where it is a whole
/// number a `short` holds, its value; or the negated error number of the condition that
/// ended it. A single command argument with a leading blank loses it, and a single command
/// argument `//T` translates the program without running it, leaving the `short` alone.
pub fn rexx_start(start: Start) -> Started {
    // The interpreter takes the halting signals, so a SIGINT during the run halts the program
    // rather than ending the process: `RexxStart` of `call SysSleep 5` answers -4 with Error 4.1
    // reported, or the trapped halt's result. The host has its own actions back once it returns.
    let _signals = crate::timer::install_signals();
    let Start {
        name,
        instore,
        mut arguments,
        environment,
        start,
        exits,
    } = start;
    let command = start == StartType::Command;
    let translate_only =
        command && matches!(&arguments[..], [Some(only)] if only.eq_ignore_ascii_case(b"//T"));
    let loaded = match load(&name, instore) {
        Ok(loaded) => loaded,
        Err((report, code)) => {
            let _ = write_error(&report);
            return Started {
                code,
                result: None,
                short: (!translate_only).then(|| i16::try_from(code).unwrap_or(0)),
                image: None,
            };
        }
    };
    // An in-store source's image is saved once it has translated, before it
    // runs, so a run that fails still leaves it.
    let image = if loaded.image_wanted {
        crate::translate_program_with_image(&loaded.path, loaded.text.clone(), Some(false)).1
    } else {
        None
    };
    if translate_only {
        let outcome = crate::translate_program(&loaded.path, loaded.text);
        write_outcome(&outcome);
        let code = outcome.error.map_or(0, |number| -number);
        return Started {
            code,
            result: None,
            short: None,
            image: image.filter(|_| code == 0),
        };
    }
    if command
        && let [Some(only)] = &mut arguments[..]
        && only.len() > 1
        && only[0] == b' '
    {
        only.remove(0);
    }
    let mut invocation = Invocation::none()
        .with_input(ProgramInput::Stdin)
        .with_sinks(Sinks {
            // After what the C program wrote through stdio, in that order.
            stdout: Box::new(|bytes| {
                crate::signal::flush_c_streams();
                crate::standard_streams::write_output_until_halted(bytes)
            }),
            stderr: Box::new(|bytes| {
                crate::signal::flush_c_streams();
                write_error(bytes)
            }),
            stdout_terminal: std::io::stdout().is_terminal(),
            unbuffered: crate::unbuffered_requested(),
            own_descriptors: true,
        })
        .with_arguments(arguments)
        .with_start(start)
        .with_exits(exits)
        .with_classic_thread(crate::signal::current_thread())
        .with_outside_host();
    if let Some(environment) = environment {
        invocation = invocation.with_address(environment);
    }
    let outcome = run_program_named(&loaded.path, loaded.text, invocation);
    write_outcome(&outcome);
    if let Some(number) = outcome.error {
        // The `rc` is the negated error number too.
        return Started {
            code: -number,
            result: None,
            short: Some(i16::try_from(-number).unwrap_or(0)),
            image,
        };
    }
    // The result read as a Rexx whole number, as `rexx -e` reads it, so `5.0`
    // and `1E1` count. One outside a `short` is 0.
    let short = launcher::short_code(&outcome);
    Started {
        code: 0,
        result: outcome.result,
        short: Some(short),
        image,
    }
}

/// `RexxTranslateProgram` and `RexxCompileProgram`: the program file `input` translated and,
/// where `output` names a file, its image written there, encoded as `encode` says. An error
/// is reported and answers its negated number.
pub fn translate_file(input: &[u8], output: Option<&[u8]>, encode: bool) -> i32 {
    #[cfg(unix)]
    crate::signal::watch_forks();
    let loaded = match load(input, None) {
        Ok(loaded) => loaded,
        Err((report, code)) => {
            let _ = write_error(&report);
            return code;
        }
    };
    let (outcome, image) =
        crate::translate_program_with_image(&loaded.path, loaded.text, output.map(|_| encode));
    write_outcome(&outcome);
    if let Some(number) = outcome.error {
        return -number;
    }
    let Some(output) = output else {
        return 0;
    };
    let path = crate::paths::os_path(output);
    if std::fs::write(
        path,
        image.expect("successful output translation yields an image"),
    )
    .is_err()
    {
        let _ = std::fs::remove_file(path);
        let (report, _) = launcher::output_unwritable(output);
        let _ = write_error(&report);
        return UNREADABLE;
    }
    0
}

/// `RexxTranslateInstoreProgram`: `source`, named `name`, translated, and its image; an error
/// is reported nowhere and answers its negated number.
pub fn translate_instore(name: &[u8], source: Vec<u8>) -> Result<Vec<u8>, i32> {
    #[cfg(unix)]
    crate::signal::watch_forks();
    let (outcome, image) = crate::translate_program_with_image(name, source, Some(false));
    match outcome.error {
        Some(number) => Err(-number),
        None => Ok(image.expect("successful in-store translation yields an image")),
    }
}

/// The `RexxStart` runs in flight, each with the thread that called it, in the order they
/// began.
fn classic_runs() -> std::sync::MutexGuard<'static, Vec<(usize, ClassicInbox)>> {
    #[cfg(unix)]
    crate::signal::watch_forks();
    static RUNS: std::sync::Mutex<Vec<(usize, ClassicInbox)>> = std::sync::Mutex::new(Vec::new());
    RUNS.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

type ClassicInbox = std::sync::Arc<crate::timer::Inbox<crate::timer::Posted>>;

/// A `RexxStart` run registered as reachable by `RexxSetHalt` and `RexxSetTrace`, until this
/// is dropped.
pub(crate) struct ClassicRun(ClassicInbox);

impl ClassicRun {
    /// Registers the run whose inbox is `inbox` under the thread `RexxStart` was called on. Its
    /// handlers run on others, which [`OtherRun`] registers.
    pub(crate) fn register(caller: usize, inbox: ClassicInbox) -> ClassicRun {
        classic_runs().push((caller, Arc::clone(&inbox)));
        ClassicRun(inbox)
    }
}

impl Drop for ClassicRun {
    fn drop(&mut self) {
        classic_runs().retain(|(_, inbox)| !Arc::ptr_eq(inbox, &self.0));
    }
}

/// The inbox of the last `RexxStart` run called on `thread`, if one is in flight. A run called
/// from a native call of another is innermost on the thread, which waits in it.
fn classic_inbox(thread: usize) -> Option<ClassicInbox> {
    classic_runs()
        .iter()
        .rfind(|(caller, _)| *caller == thread)
        .map(|(_, inbox)| Arc::clone(inbox))
}

/// One interpreter's native calls on one thread: whether any is in flight, whose the innermost
/// of them is and when it was entered.
///
/// Only the thread the entry is for writes it, so entering and leaving a call costs no
/// read-modify-write and takes no lock; another thread reads it only to halt the call, which
/// races with the call ending however it is read.
struct OtherEntry {
    inbox: ClassicInbox,
    /// The calls in flight.
    in_flight: AtomicUsize,
    /// The thread's [`OtherLocal::entered`] count when the innermost call in flight was
    /// entered, which orders this interpreter's calls against the other interpreters' on the
    /// thread.
    entered: AtomicU64,
    /// The [`ActivityId`] whose call the innermost in flight is.
    activity: AtomicU32,
}

impl OtherEntry {
    /// Whether the interpreter is gone, whose inbox only the entries of threads then hold.
    fn gone(&self) -> bool {
        self.in_flight.load(Ordering::Relaxed) == 0 && Arc::strong_count(&self.inbox) == 1
    }
}

/// The [`OtherEntry`]s of one thread, reachable by `RexxSetHalt` from any thread while the
/// thread lives.
struct OtherThread {
    thread: usize,
    entries: std::sync::Mutex<Vec<Arc<OtherEntry>>>,
}

/// Every live thread that has made a native call, with its entries.
fn other_threads() -> std::sync::MutexGuard<'static, Vec<Arc<OtherThread>>> {
    static THREADS: std::sync::Mutex<Vec<Arc<OtherThread>>> = std::sync::Mutex::new(Vec::new());
    THREADS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// This thread's side of its [`OtherThread`]: the entries without the lock, and the count
/// that orders its calls. Dropped when the thread ends, which takes the thread off the list.
struct OtherLocal {
    shared: Arc<OtherThread>,
    entries: std::cell::RefCell<Vec<Arc<OtherEntry>>>,
    entered: std::cell::Cell<u64>,
}

impl OtherLocal {
    fn new() -> OtherLocal {
        let shared = Arc::new(OtherThread {
            thread: crate::signal::current_thread(),
            entries: std::sync::Mutex::new(Vec::new()),
        });
        other_threads().push(Arc::clone(&shared));
        OtherLocal {
            shared,
            entries: std::cell::RefCell::new(Vec::new()),
            entered: std::cell::Cell::new(0),
        }
    }

    /// The index of the entry for `inbox`'s interpreter, made where this thread has none.
    /// A new entry takes the place of one whose interpreter is gone, whose inbox only the
    /// entry holds, so the list stays as long as the interpreters this thread calls for; an
    /// entry with a call in flight keeps its place.
    fn entry(&self, inbox: &ClassicInbox) -> usize {
        let mut entries = self.entries.borrow_mut();
        if let Some(at) = entries
            .iter()
            .position(|entry| Arc::ptr_eq(&entry.inbox, inbox))
        {
            return at;
        }
        let entry = Arc::new(OtherEntry {
            inbox: Arc::clone(inbox),
            in_flight: AtomicUsize::new(0),
            entered: AtomicU64::new(0),
            activity: AtomicU32::new(0),
        });
        let mut shared = self
            .shared
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        shared.retain(|entry| !entry.gone());
        shared.push(Arc::clone(&entry));
        match entries.iter().position(|entry| entry.gone()) {
            Some(at) => {
                entries[at] = entry;
                at
            }
            None => {
                entries.push(entry);
                entries.len() - 1
            }
        }
    }
}

impl Drop for OtherLocal {
    fn drop(&mut self) {
        other_threads().retain(|thread| !Arc::ptr_eq(thread, &self.shared));
    }
}

thread_local! {
    static OTHER_LOCAL: OtherLocal = OtherLocal::new();
}

/// A native call in flight on this thread, reachable by `RexxSetHalt` from another thread
/// until this is dropped, which is on this thread.
pub(crate) struct OtherRun {
    /// The place of this thread's entry for the call's interpreter, which keeps it while a
    /// call is in flight; `None` where the thread is ending and has no list.
    entry: Option<usize>,
    /// The entry's `entered` and `activity` before this call, which its end puts back.
    outer: (u64, u32),
    /// Dropped on the thread that made it, whose list `entry` indexes.
    _thread: std::marker::PhantomData<*const ()>,
}

impl OtherRun {
    /// Registers the native call of `activity` this thread is entering, of the interpreter
    /// whose inbox is `inbox`.
    pub(crate) fn enter(inbox: &ClassicInbox, activity: ActivityId) -> OtherRun {
        let entered = OTHER_LOCAL.try_with(|local| {
            let at = local.entry(inbox);
            let entered = local.entered.get() + 1;
            local.entered.set(entered);
            let entries = local.entries.borrow();
            let held = &entries[at];
            let outer = (
                held.entered.load(Ordering::Relaxed),
                held.activity.load(Ordering::Relaxed),
            );
            held.activity.store(activity.0, Ordering::Relaxed);
            held.entered.store(entered, Ordering::Relaxed);
            let in_flight = held.in_flight.load(Ordering::Relaxed);
            held.in_flight.store(in_flight + 1, Ordering::Release);
            (at, outer)
        });
        OtherRun {
            entry: entered.as_ref().ok().map(|(at, _)| *at),
            outer: entered.map_or((0, 0), |(_, outer)| outer),
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for OtherRun {
    fn drop(&mut self) {
        let Some(at) = self.entry else {
            return;
        };
        let _ = OTHER_LOCAL.try_with(|local| {
            let entries = local.entries.borrow();
            let held = &entries[at];
            held.activity.store(self.outer.1, Ordering::Relaxed);
            held.entered.store(self.outer.0, Ordering::Relaxed);
            let in_flight = held.in_flight.load(Ordering::Relaxed);
            held.in_flight.store(in_flight - 1, Ordering::Release);
        });
    }
}

/// The interpreters whose native code `thread` runs or has run, each by its inbox and the
/// activities the thread stands for there: the one whose call is innermost on it, or where
/// none is in flight, every one that is live.
fn other_named(thread: usize) -> Vec<(ClassicInbox, Named)> {
    let threads = other_threads();
    let Some(on) = threads.iter().find(|on| on.thread == thread) else {
        return Vec::new();
    };
    let entries = on
        .entries
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let innermost = entries
        .iter()
        .filter(|entry| entry.in_flight.load(Ordering::Acquire) != 0)
        .max_by_key(|entry| entry.entered.load(Ordering::Relaxed));
    if let Some(entry) = innermost {
        let activity = ActivityId(entry.activity.load(Ordering::Relaxed));
        return vec![(
            Arc::clone(&entry.inbox),
            Named::Running { activity, thread },
        )];
    }
    entries
        .iter()
        .filter(|entry| !entry.inbox.is_closed())
        .map(|entry| (Arc::clone(&entry.inbox), Named::Ran { thread }))
        .collect()
}

/// The interpreters `thread` names and the activities it stands for in each
/// (`r[native.threads.named]`), empty where no interpreter's code runs there.
fn named(thread: usize) -> Vec<(ClassicInbox, Named)> {
    let Some(mut innermost) = classic_inbox(thread) else {
        return other_named(thread);
    };
    // A run whose main activity waits in a native call that called `RexxStart` in turn has that
    // run innermost, though its caller is a thread of the interpreter's own.
    while let Some(nested) = nested_run(&innermost) {
        innermost = nested;
    }
    vec![(innermost, Named::Main)]
}

/// The inbox of the `RexxStart` run called from the native call that the main activity of the
/// interpreter with `inbox` is in, if one is in flight.
fn nested_run(inbox: &ClassicInbox) -> Option<ClassicInbox> {
    let callers: Vec<usize> = classic_runs().iter().map(|(caller, _)| *caller).collect();
    callers.into_iter().rev().find_map(|caller| {
        let calls = other_named(caller);
        let from_main = calls.iter().any(|(calling, named)| {
            Arc::ptr_eq(calling, inbox)
                && matches!(named, Named::Running { activity, .. } if *activity == MAIN)
        });
        from_main.then(|| classic_inbox(caller)).flatten()
    })
}

/// `RexxSetHalt`: the activity on `thread` halted at its next clause (`r[native.threads.named]`);
/// `false` where the thread runs none. The calling thread names the activity whose native call
/// it runs, as a command handler does (hostemu's `HI`).
pub fn classic_halt(thread: usize) -> bool {
    if thread == crate::signal::current_thread() && correxxt_api::ffi::classic::halt_calling() {
        return true;
    }
    let named = named(thread);
    for (inbox, activities) in &named {
        inbox.post_halt_named(*activities);
    }
    !named.is_empty()
}

/// `RexxSetTrace` and `RexxResetTrace`: the external trace of the activity on `thread`, on or
/// off, found as [`classic_halt`] finds it; `false` where the thread runs none.
pub fn classic_trace(thread: usize, on: bool) -> bool {
    if thread == crate::signal::current_thread() && correxxt_api::ffi::classic::trace_calling(on) {
        return true;
    }
    let named = named(thread);
    for (inbox, activities) in &named {
        inbox.post_trace_named(*activities, on);
    }
    !named.is_empty()
}

/// What `RexxCreateInterpreter`'s options set up, read from the caller's
/// `RexxOption` list.
#[derive(Default)]
pub struct InstanceOptions {
    /// `INITIAL_ADDRESS_ENVIRONMENT`.
    pub initial_address: Option<Vec<u8>>,
    /// `APPLICATION_DATA`, the instance's `applicationData`.
    pub application_data: usize,
    /// `DIRECT_ENVIRONMENTS` and `REDIRECTING_ENVIRONMENTS`.
    pub command_handlers: Vec<(Vec<u8>, correxxt_api::load::SentCommandHandler)>,
    /// `REGISTERED_ENVIRONMENTS`: an environment name and the classic
    /// subcommand handler registered under the second name that serves it.
    pub registered_environments: Vec<(Vec<u8>, Vec<u8>)>,
    /// `LOAD_REQUIRED_LIBRARY`.
    pub load_libraries: Vec<Vec<u8>>,
    /// `REGISTER_LIBRARY`: each a package name and its table, registered before any
    /// `LOAD_REQUIRED_LIBRARY` is loaded.
    pub registered_libraries: Vec<(Vec<u8>, correxxt_api::load::SentPackage)>,
    /// `EXTERNAL_CALL_PATH`: searched after the current directory.
    pub external_call_path: Option<Vec<u8>>,
    /// `EXTERNAL_CALL_EXTENSIONS`, split at its commas: tried before the
    /// default extensions.
    pub external_call_extensions: Vec<Vec<u8>>,
    /// `REGISTERED_EXITS`: each a function code and the name of a registered exit handler.
    pub registered_exits: Vec<(std::ffi::c_int, Vec<u8>)>,
    /// `DIRECT_EXITS`: each a function code and its context handler.
    pub context_exits: Vec<(std::ffi::c_int, correxxt_api::load::ContextExit)>,
}

/// Where an instance has got to, under [`Shared::state`].
#[derive(Default)]
struct State {
    /// The root thread context, once the root activity waits in it.
    context: Option<usize>,
    /// `Terminate` was called.
    terminating: bool,
    /// The interpreter thread has ended.
    ended: bool,
}

/// One instance, as the threads that use it share it.
#[derive(Default)]
struct Shared {
    state: std::sync::Mutex<State>,
    changed: std::sync::Condvar,
    inbox: std::sync::OnceLock<crate::sync::Arc<crate::timer::Inbox<crate::timer::Posted>>>,
    /// The address of the interpreter's instance, which the instance members
    /// name it by.
    instance: std::sync::OnceLock<usize>,
    /// What the interpreter thread left unwritten, once it has ended.
    outcome: std::sync::Mutex<Option<crate::Outcome>>,
    /// The signal handlers, until the instance has ended.
    signals: std::sync::Mutex<Option<crate::signal::Installed>>,
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn wait<'a>(
        &self,
        state: std::sync::MutexGuard<'a, State>,
    ) -> std::sync::MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The live instances, by instance address.
static INSTANCES: std::sync::Mutex<Vec<(usize, std::sync::Arc<Shared>)>> =
    std::sync::Mutex::new(Vec::new());

fn instances() -> std::sync::MutexGuard<'static, Vec<(usize, std::sync::Arc<Shared>)>> {
    #[cfg(unix)]
    crate::signal::watch_forks();
    INSTANCES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn instance(address: usize) -> Option<std::sync::Arc<Shared>> {
    instances()
        .iter()
        .find(|(at, _)| *at == address)
        .map(|(_, shared)| std::sync::Arc::clone(shared))
}

/// Instances not yet waiting in their root call, by the interpreter thread's
/// id, which [`wait_in_root`] finds its own in.
static STARTING: std::sync::Mutex<Vec<(usize, std::sync::Arc<Shared>)>> =
    std::sync::Mutex::new(Vec::new());

fn starting() -> std::sync::MutexGuard<'static, Vec<(usize, std::sync::Arc<Shared>)>> {
    STARTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The locks of this module's records, held over a fork ([`crate::forks::hold`]).
#[cfg(unix)]
pub(crate) struct Held {
    _instances: std::sync::MutexGuard<'static, Vec<(usize, std::sync::Arc<Shared>)>>,
    _starting: std::sync::MutexGuard<'static, Vec<(usize, std::sync::Arc<Shared>)>>,
    _runs: std::sync::MutexGuard<'static, Vec<(usize, ClassicInbox)>>,
    _threads: std::sync::MutexGuard<'static, Vec<Arc<OtherThread>>>,
}

/// Locks this module's records.
#[cfg(unix)]
pub(crate) fn hold() -> Held {
    Held {
        _instances: instances(),
        _starting: starting(),
        _runs: classic_runs(),
        _threads: other_threads(),
    }
}

/// Holds an instance's [`State::ended`] to be set when it drops, as the
/// interpreter thread leaves its body, normally or by unwinding.
struct Ending(std::sync::Arc<Shared>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.state().ended = true;
        self.0.changed.notify_all();
    }
}

/// Has the root call of each instance panic once `Terminate` has woken it.
#[cfg(test)]
static PANIC_IN_ROOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `RexxCreateInterpreter`: an interpreter of its own on a thread of its own,
/// whose root activity waits in a native call that the calling thread, now
/// attached to it, acts as; answers the root thread context's address, or
/// `None` where the interpreter did not start.
pub fn create_instance(options: InstanceOptions) -> Option<usize> {
    correxxt_api::ffi::set_embedder(&EMBEDDER);
    // The instance takes the halting signals until it ends, which reach every
    // live interpreter; the caller's mask is its own.
    let shared = std::sync::Arc::new(Shared {
        signals: std::sync::Mutex::new(Some(crate::timer::install_signals())),
        ..Shared::default()
    });
    let starting = std::sync::Arc::clone(&shared);
    // Marks the instance ended however the thread leaves, a panic included:
    // the panic is reported by the hook, and `Terminate` returns.
    let ending = Ending(std::sync::Arc::clone(&shared));
    // This thread waits for the instance to start, so the instance must not
    // wait for a library hook this thread is running.
    let lineage = crate::libraries::lineage();
    let spawned = std::thread::Builder::new()
        .name("rexx-interp".to_string())
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(correxxt_rxapi::threads::counted(move || {
            crate::libraries::adopt(lineage);
            crate::signal::receive();
            let (outcome, kept) = crate::run_instance(
                options,
                Box::new(move |context, instance, inbox| {
                    let _ = starting.inbox.set(inbox);
                    let _ = starting.instance.set(instance);
                    self::starting().push((context, starting));
                }),
            );
            *ending
                .0
                .outcome
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(outcome);
            drop(ending);
            if let Some(interp) = kept {
                interp.wind_down();
            }
        }))
        .ok()?;
    drop(spawned);
    let mut state = shared.state();
    while state.context.is_none() && !state.ended {
        state = shared.wait(state);
    }
    let context = state.context;
    drop(state);
    match context {
        Some(context) => {
            correxxt_api::ffi::attach_current_thread(context);
            Some(context)
        }
        None => {
            end(&shared);
            None
        }
    }
}

/// The root call's body, on the thread running it: the instance is live until
/// `Terminate`. A thread attached and idle is not waited for, as `terminate`
/// removes inactive activities. Answers whether `context` was a root's; the API
/// library then waits for the callbacks through the root context from other
/// threads, such as the one that created the instance, before the call ends.
pub(crate) fn wait_in_root(context: usize) -> bool {
    let shared = {
        let mut starting = starting();
        let Some(at) = starting.iter().position(|(at, _)| *at == context) else {
            return false;
        };
        starting.remove(at).1
    };
    let address = *shared
        .instance
        .get()
        .expect("the interpreter thread sets the instance before its root waits here");
    instances().push((address, std::sync::Arc::clone(&shared)));
    let mut state = shared.state();
    state.context = Some(context);
    shared.changed.notify_all();
    while !state.terminating {
        state = shared.wait(state);
    }
    drop(state);
    #[cfg(test)]
    if PANIC_IN_ROOT.load(std::sync::atomic::Ordering::SeqCst) {
        panic!("the instance's root call panicked");
    }
    true
}

/// Waits for the instance's interpreter thread to end its run, and writes
/// what it left unwritten. A call still in flight then is served on that
/// thread, which ends after it.
fn end(shared: &Shared) {
    let mut state = shared.state();
    while !state.ended {
        state = shared.wait(state);
    }
    drop(state);
    let outcome = shared
        .outcome
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(outcome) = outcome {
        let _ = write_output_until_halted(&outcome.stdout);
        let _ = write_error(&outcome.stderr);
    }
    shared
        .signals
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
}

/// The [`correxxt_api::ffi::Embedder`] the instance members reach.
struct Embedder;

static EMBEDDER: Embedder = Embedder;

impl correxxt_api::ffi::Embedder for Embedder {
    fn terminate(&self, address: usize) -> bool {
        let Some(shared) = instance(address) else {
            return false;
        };
        {
            let mut state = shared.state();
            if state.terminating {
                // A later `Terminate` from another thread waits, as the first
                // does, for the root call and the callbacks it lets finish.
                // A thread running a call of the instance never gets here, so
                // this cannot wait for itself.
                drop(state);
                end(&shared);
                return false;
            }
            state.terminating = true;
            shared.changed.notify_all();
        }
        end(&shared);
        instances().retain(|(at, _)| *at != address);
        true
    }

    fn halt(&self, address: usize) -> bool {
        let Some(shared) = instance(address) else {
            return false;
        };
        if let Some(inbox) = shared.inbox.get() {
            inbox.post_halt();
        }
        true
    }

    fn set_trace(&self, address: usize, on: bool) -> bool {
        let Some(shared) = instance(address) else {
            return false;
        };
        if let Some(inbox) = shared.inbox.get() {
            inbox.post_trace_all(on);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use correxxt_api::ffi::Embedder as _;

    /// An instance a host created, live in the process, leaves the refusal of a wait nothing can
    /// end on in another interpreter of the same process, which no host runs (Deviation 20).
    #[test]
    fn an_instance_leaves_the_refusal_on_in_another_interpreter() {
        // The instance installs the signal handlers, which stay for the
        // process, and holds the round while it lives.
        if !crate::test_process::alone(
            "embedding::tests::an_instance_leaves_the_refusal_on_in_another_interpreter",
        ) {
            return;
        }
        assert!(super::create_instance(super::InstanceOptions::default()).is_some());
        let outcome = crate::run_program(
            "refused.rex",
            b"say 'waits'\nsay .message~new(.object~new, 'string')~result\n".to_vec(),
            // A bound, so that a wait not refused fails the test rather than hanging it.
            crate::Invocation::none().with_deadline(std::time::Duration::from_secs(10)),
        );
        let address = super::instances()
            .first()
            .map(|(address, _)| *address)
            .expect("the instance is live while the other interpreter runs");
        assert!(super::EMBEDDER.terminate(address));
        assert_eq!(
            (
                outcome.exit_code,
                String::from_utf8_lossy(&outcome.stdout).into_owned(),
                String::from_utf8_lossy(&outcome.stderr).into_owned(),
            ),
            (
                120,
                "waits\n".to_owned(),
                "correxxt: a wait that nothing left to run can end is not implemented\n".to_owned(),
            )
        );
    }

    /// A panic on an instance's interpreter thread ends the instance: `Terminate` returns, rather
    /// than waiting for ever for a thread that has gone (#810).
    #[test]
    fn terminate_returns_when_the_interpreter_thread_panics() {
        if !crate::test_process::alone(
            "embedding::tests::terminate_returns_when_the_interpreter_thread_panics",
        ) {
            return;
        }
        super::PANIC_IN_ROOT.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(super::create_instance(super::InstanceOptions::default()).is_some());
        let address = super::instances()
            .first()
            .map(|(address, _)| *address)
            .expect("the instance is live");
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(super::EMBEDDER.terminate(address));
        });
        // A bound, so that a Terminate that waits for ever fails the test rather than hanging it;
        // the process ends with the waiting thread when the test does.
        let terminated = receiver
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("Terminate returns after the interpreter thread panicked");
        assert!(terminated);
        assert!(super::instances().is_empty());
    }
}
