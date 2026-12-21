Warning: truncated output (original token count: 62370)
Total output lines: 5798

//! The executor: the interpreter that runs Rexx and Open Object Rexx
//! programs, and the library half of the `rexx`, `rexxc` and `rexx-ir`
//! commands.
//!
//! A Rust program that runs Rexx starts here. The other `correxxt-*` crates
//! are this crate's parts ([below](#the-other-crates)), and a program that
//! only runs Rexx does not need them.
//!
//! # Running a program
//!
//! [`run_program`] runs a program's source text on an interpreter of its own
//! and answers an [`Outcome`]: the exit code, the result string, the error
//! the program ended on, and what it wrote to standard output and standard
//! error. An [`Invocation`] says what a command line would supply: the
//! argument string ([`Invocation::with_argument`]), standard input
//! ([`ProgramInput`]), the environment, the working directory, and bounds on
//! time and memory. [`join_command_line`] makes the argument string from
//! command-line words as `rexx` does, and [`StartType`] says whether the
//! program runs as a command, a subroutine or a function.
//!
//! ```
//! use correxxt::{Invocation, run_program};
//!
//! let text = b"parse arg who\nsay 'Hello,' who\nreturn 42\n".to_vec();
//! let invocation = Invocation::with_argument(b"Ada".to_vec());
//! let outcome = run_program("hello.rex", text, invocation);
//! assert_eq!(outcome.stdout, b"Hello, Ada\n");
//! assert_eq!(outcome.result.as_deref(), Some(&b"42"[..]));
//! assert_eq!(outcome.error, None);
//! ```
//!
//! Without [`Invocation::with_sinks`], standard output and standard error,
//! a command's included, are collected in the [`Outcome`] rather than written
//! to this process's own streams; [`Sinks`] hands them over as the run goes.
//! Each run has its own `.environment` and objects. [`Outcome::stack`]
//! reports the stack the run's calls took, as a [`StackSpan`].
//!
//! * [`run_program_named`] takes a program name that is not UTF-8.
//! * [`translate_program`] checks a program without running it, and
//!   [`translate_program_with_image`] also writes the image `rexxc` makes;
//!   [`compiled`] reads such an image back.
//! * [`install_signal_handlers`] installs the SIGINT, SIGTERM and SIGHUP
//!   handlers that halt every running program. A host that does not call it
//!   keeps its own dispositions.
//! * [`flush_c_streams`] writes out what native code left in C's standard
//!   streams, for a sink to call before it writes.
//! * [`INTERPRETER_STACK_BYTES`] is the stack each interpreter thread asks
//!   for.
//!
//! # Embedding through the C API
//!
//! A host written in C or C++, and an extension written for ooRexx, use the C
//! API instead: the headers in `include/` and the `librexx` library the
//! `correxxt-capi` crate builds ([what it promises][compatibility]). The
//! [`embedding`] module (`RexxStart`, `RexxCreateInterpreter`) and the
//! [`capi`] module (external queues, registrations and the macrospace) are
//! the safe code behind those exports, in the C API's shapes.
//!
//! # The rest of the crate root
//!
//! * The environment variables a run reads: [`UNBUFFERED_ENV`],
//!   [`HEAP_LIMIT_ENV`] and [`HASH_SEED_ENV`], with [`unbuffered_requested`],
//!   [`parse_heap_limit`] and [`parse_hash_seed`] to read them as a run does.
//! * The exit codes a run can end with besides the program's own:
//!   [`NOT_IMPLEMENTED_EXIT`], and [`DEADLINE_EXIT`] with its message
//!   [`DEADLINE_REPORT`] for a run past [`Invocation::with_deadline`].
//! * [`sim`]: the deterministic thread switching the tests run under, and the
//!   [`sim::SimReport`] a simulated run answers.
//!
//! Items hidden from these pages, such as the library half of the `rexx`,
//! `rexxc` and `rexx-ir` commands, serve this repository's own commands and
//! tests.
//!
//! # What stays the same between releases
//!
//! [The user guide][compatibility] promises the items these pages show, built
//! with the default features, except the [`sim`] module. Hidden items,
//! [`sim`], what a non-default feature adds, and the other crates, which are
//! this crate's parts, can change in any release.
//!
//! # The other crates
//!
//! | crate | holds |
//! |---|---|
//! | [`correxxt_num`] | decimal arithmetic under `NUMERIC DIGITS`, `FUZZ` and `FORM` |
//! | [`correxxt_core`] | object handles, the heap and its collector, register frames |
//! | [`correxxt_parse`] | the scanner, the clause splitter and the grammar; the syntax tree |
//! | [`correxxt_classes`] | the class and method-dictionary model |
//! | [`correxxt_lib`] | the interpreter's own Rexx-written class library |
//! | [`correxxt_inventory`] | the builtin function and error message tables |
//! | [`correxxt_api`] | the native API boundary and the loading of libraries |
//! | [`correxxt_rxapi`] | the API service: external queues, registrations, the macrospace |
//! | [`correxxt_cast`] | numeric conversions that say what they keep |
//! | `correxxt-capi` | `librexx`: the C API's entry points |
//! | `correxxt-capi-rxapi` | `librexxapi`: the classic API's names, forwarded to `librexx` |
//! | `correxxt-names` | the file names of the two libraries on each host |
//! | `correxxt-upstream` | the tables derived from the pinned ooRexx sources |
//!
//! [compatibility]: https://github.com/antiguru/correxxt/blob/main/docs/user-guide.md#what-stays-the-same-between-releases

// Under `--cfg loom` only `tests/loom.rs` runs: the unit tests would meet
// `loom`'s primitives outside a model (`sync.rs`).
#![cfg(not(all(loom, test)))]

use correxxt_cast::CastLossy;
use correxxt_classes::MethodId;
use correxxt_core::{Heap, NameMap, ObjRef, RootSet, SlotRef};
use correxxt_num::Settings;
use correxxt_parse::{
    CodeBody, ExprView, InstructionKind, Operator, Program, SymbolId, SymbolTable, compound_parts,
    parse_known_program,
};
use rustc_hash::FxHashMap;
use std::rc::Rc;

// `pinned!` and `park_point!`, ahead of every module that uses them.
#[macro_use]
mod pinning;

/// `$body`, a read the program does not make (a debug-only check), with the
/// sharing instrument's touches paused.
macro_rules! unshared {
    ($interp:expr, $body:expr) => {{
        #[cfg(feature = "sharing")]
        $interp.heap.sharing_pause(true);
        let answer = $body;
        #[cfg(feature = "sharing")]
        $interp.heap.sharing_pause(false);
        answer
    }};
}
// Hidden from the documentation: for this repository's own tools and tests,
// outside the API the user guide promises.
#[doc(hidden)]
pub use correxxt_parse::NIGHTLY;
#[cfg(feature = "pinning")]
pub use pinning::{ParkKind, PinKind, PinReport};

// The value model: `text`/`number`/`to_text`/`to_number` on `Interp`, and the
// two rules D15 exists to enforce (a number's rendering is fixed at creation,
// and a `SmallInt` is admissible only within the DIGITS that produced it).
mod value;

// Stems and compound variables: tail resolution, the tombstone rule,
// and the "replace the object, mutate a tail in place" split.
mod stem;

// The in-process external data queue (I15) `PUSH`/`QUEUE` write to and
// `PULL`/`PARSE PULL` read back.
mod queue;
use queue::Queue;

// The process's connection to the API service.
mod rxapi_client;
#[doc(hidden)]
pub use rxapi_client::use_api_service;
pub mod capi;
mod classic;
pub mod embedding;
mod exits;

// What a command line supplies to a top-level program: the one argument string
// it can carry, how a list of words becomes that string, and where `.input`
// reads from.
mod invocation;
#[doc(hidden)]
pub use correxxt_core::FrameBlock;
pub use invocation::{Invocation, ProgramInput, Sinks, StartType, join_command_line};
#[doc(hidden)]
pub use regexp::exercise as exercise_regexp;
// The simulation mode's types, documented in `sim`; these paths stay for the
// code written against them.
#[doc(hidden)]
pub use invocation::SwitchMode;
#[doc(hidden)]
pub use sim::{
    ClockOrigin, Decision, Knobs, Order, Policy, Replay, SIM_CHILD_ENV, SimConfig, SimReport,
};

// `.input`: one line position, shared by every construct that reads a line,
// and the queue-first rule `PULL` follows on top of it.
mod input;
mod lines;
use input::Input;

// The per-body resolution plan: `Plan`, `BodyKey`, `ProgramId`, the
// plan cache, and the full name-resolution order (plan, then `extra`, then
// growth).
mod plan;
use plan::{BodyKey, BodyKind, ClassPackage, CompoundName, Package, Plan, ProgramId};

// One activation: everything about the frame currently executing.
mod activation;
use activation::{Activation, ActivationId, CallType, InstanceVar};
mod activity;
use activity::Activity;

// `Raised` (the payload of a real Rexx condition) and `Failure` (either a
// `Loud` not-implemented marker or a `Raised` condition, the one type
// `step` and everything above it propagate).
mod error;
use error::{ClauseSite, Failure, FailureSite, Raised};

// The operators, the symbol reads and the value trace lines the compiled ops
// share, and the call-level count behind `StackSpan`.
mod eval;

// The builtin functions: the name set (read from `correxxt_inventory`, never
// copied), the per-name arity, and the `dispatch` a call reaches for a name
// `resolve_call` answered `Resolved::Builtin` for.
pub(crate) mod builtin;

// The instruction loop: `Flow`, and `step` and its two
// callers, together with the borrow discipline `run_activation` is written
// down to prove.
mod clause;
mod run;
use run::Ended;

// The scheduler seam and the activity table.
mod scheduler;

// The guard locks and the deadlock check.
mod guards;

// The semaphore classes' and the unnamed `Sys*Sem` routines' state.
mod semaphores;

// The live-interpreter registry, the timer thread and the inbox.
mod timer;

// The deterministic simulation mode: seed, streams and the clock seam.
pub mod sim;

// The signal handlers (D-U3).
#[cfg_attr(windows, path = "signal_windows.rs")]
mod signal;

// The baton, and the synchronisation shim it, the inbox and the timer use.
mod baton;
mod sync;

// The interpreter's state on another OS thread (D-U2).
mod island;

// The `PARSE` template engine: the movement cursor (source-independent, one
// struct, unit-tested against recorded bytes) and the driver that evaluates
// trigger operands, traces, and assigns the targets.
mod parse_template;

// The interpreter's version string, platform name and line terminator:
// what `PARSE VERSION`, `PARSE SOURCE`, `.ENDOFLINE` and `RexxInfo` answer.
mod version;

// `TRACE`: the mode, the nine reachable prefixes' own byte formatting,
// and the classification a `TRACE`/`TRACE VALUE` setting goes through to
// become one. The `Op::Clause` region, its loop drivers and the trace ops own
// *when* to call into this module; this module owns only the bytes.
mod trace;
use trace::ChunkTrace;

// The register-based instruction stream: `Op`, `Chunk`, and
// `compile`, the one pass that turns a body into a `Chunk`. `Interp::chunk_for`
// (`plan.rs`, beside `plan_for`) is the cache that makes compiling a body once
// rather than once per entry.
mod ir;

// Native code for hot flat loops, behind the `jit` feature.
#[cfg(feature = "jit")]
mod jit;

// Message dispatch: the object model a send resolves against, the
// `resolve`/`invoke` pair, and the one security chokepoint (D12).
mod dispatch;

// `.environment`, `.local`, `.context` and `.methods` as objects, the order a
// `.NAME` is resolved in, and the one directory chokepoint (D12).
mod environment;

// `::OPTIONS`: the numeric, trace and condition settings a file's
// directives leave on its own package, and which every activation of that
// package's code starts from.
mod options;
use options::PackageOptions;

// The `rexx` and `rexxc` command lines' library half.
#[doc(hidden)]
pub mod launcher;

// The compiled program image `rexxc` writes.
pub mod compiled;

// `::REQUIRES`: the routes a required file's name is searched over
// and the extensions appended to it.
mod require;

// Command clauses: the handler an `ADDRESS` environment names, the
// child it runs, and the return code that becomes `RC`, `.RS` and a
// condition.
mod command;

// What differs from one host system to the next, behind one interface per
// concern, with an implementation for each host.
#[cfg_attr(windows, path = "host_windows.rs")]
mod host;

// The condition object `CONDITION('O')` answers: the Directory a
// raise builds, whose indexes depend on the condition's own kind.
mod condition;

/// `ADDRESS ... WITH`: the permanent per-environment configuration, and the
/// per-command context that says where one command's three streams go.
mod redirect;

// The security manager (D12): the manager a package carries, and the one
// send each checkpoint makes to it.
mod security;

// The libraries a name has been resolved to, in a module of their own so
// that the map is private to the rule that a resolved name is never given up.
mod libraries;
use libraries::Libraries;

// What a program's directives say before any of them is installed.
mod directives;
use directives::{accessor_setter_name, accessor_variable, delegate_variable};

// Variable storage and reads: a slot's own storage, what an `EXPOSE` bound it
// to, and the scope pools.
mod variables;

// Experimental, typed integer IR and verifier; not linked into the driver.
#[allow(
    dead_code,
    reason = "a diagnostic-only boundary, with no production caller"
)]
pub(crate) mod vm_ir;

// Installing a program's directives, and the libraries and executable records
// they bind.
mod install;

// The rows filed per method identity.
mod method_rows;

// The fields a `Package` object holds.
mod package_state;

// Which instance methods of the library's Rexx-written classes use their
// object's state, and the scope check on entering one.
mod library_checks;

/// The exit code for a construct this crate does not implement.
pub const NOT_IMPLEMENTED_EXIT: i32 = 120;

/// The status a run abandoned at its own deadline exits with
/// ([`Invocation::with_deadline`]).
pub const DEADLINE_EXIT: i32 = 121;

/// The stderr line a run abandoned at its deadline leaves behind.
pub const DEADLINE_REPORT: &[u8] = b"correxxt: the run exceeded its deadline\n";

/// The name the interpreter's own package answers to -- `PackageClass::
/// getProgramName`'s answer for internal code.
pub(crate) const LIBRARY_PACKAGE_NAME: &[u8] = b"REXX";

/// [`correxxt_num::DEFAULT_DIGITS`] as the precision argument the conversions take.
pub(crate) const DEFAULT_DIGITS: usize = 9;
const _: () =
    assert!(correxxt_cast::u64_from_usize(DEFAULT_DIGITS) == correxxt_num::DEFAULT_DIGITS);

/// The interpreter thread's stack, in bytes.
#[cfg(target_pointer_width = "64")]
pub const INTERPRETER_STACK_BYTES: usize = 512 * 1024 * 1024;

/// The interpreter thread's stack on a 32-bit target, in bytes: half the
/// 64-bit stack, whose frames hold pointers half as wide, so that more than a
/// handful of interpreter and pool threads fit in the address space.
#[cfg(not(target_pointer_width = "64"))]
pub const INTERPRETER_STACK_BYTES: usize = 256 * 1024 * 1024;

/// A new interpreter's pool.
#[cfg(not(test))]
fn new_pool() -> crate::scheduler::Pool {
    crate::scheduler::Pool::new(
        crate::scheduler::POOL_STACK_BYTES,
        crate::scheduler::POOL_BOUND,
    )
}

#[cfg(test)]
thread_local! {
    /// The pool stack size and bound a test sets for the interpreters this
    /// thread makes.
    static POOL_SHAPE: std::cell::Cell<(Option<usize>, Option<usize>)> =
        const { std::cell::Cell::new((None, None)) };
}

#[cfg(test)]
fn new_pool() -> crate::scheduler::Pool {
    let (stack, bound) = POOL_SHAPE.with(std::cell::Cell::get);
    let pool = crate::scheduler::Pool::new(
        stack.unwrap_or(crate::scheduler::POOL_STACK_BYTES),
        bound.unwrap_or(crate::scheduler::POOL_BOUND),
    );
    if POOL_FIXED.with(std::cell::Cell::get) {
        pool.fix_at_bound();
    }
    pool.refuse(POOL_REFUSALS.with(std::cell::Cell::get));
    pool
}

#[cfg(test)]
thread_local! {
    /// How many reservations the pools of interpreters this thread makes
    /// refuse first.
    static POOL_REFUSALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Has the pools of interpreters this thread makes refuse their first
/// `reservations` reservations, as where the system refuses a thread.
#[cfg(test)]
pub(crate) fn set_pool_refusals(reservations: usize) {
    POOL_REFUSALS.with(|refusals| refusals.set(reservations));
}

#[cfg(test)]
thread_local! {
    /// Whether the pools of interpreters this thread makes stop at their
    /// bound.
    static POOL_FIXED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has the pools of interpreters this thread makes spawn no thread beyond
/// their bound, so a call that finds every thread busy runs on the baton.
#[cfg(test)]
pub(crate) fn set_pool_fixed() {
    POOL_FIXED.with(|fixed| fixed.set(true));
}

/// Gives the pool threads of interpreters this thread makes `bytes` of stack.
#[cfg(test)]
pub(crate) fn set_pool_stack(bytes: usize) {
    POOL_SHAPE.with(|shape| shape.set((Some(bytes), shape.get().1)));
}

/// Bounds the pools of interpreters this thread makes at `threads`.
#[cfg(test)]
pub(crate) fn set_pool_bound(threads: usize) {
    POOL_SHAPE.with(|shape| shape.set((shape.get().0, Some(threads))));
}

#[cfg(test)]
thread_local! {
    /// [`Interp::panic_at_call_end`] for the interpreters this thread makes.
    static PANIC_AT_CALL_END: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Has a pool thread of each interpreter this thread makes append `end` to
/// `path` and panic at a native call's end, under the lend.
#[cfg(test)]
pub(crate) fn set_panic_at_call_end(path: std::path::PathBuf) {
    PANIC_AT_CALL_END.with(|panics| *panics.borrow_mut() = Some(path));
}

#[cfg(test)]
thread_local! {
    /// What [`run_program_inspected`] reads from the interpreter once its
    /// program has ended, before the interpreter is dropped.
    static AT_RUN_END: std::cell::RefCell<Option<Box<dyn FnOnce(&mut Interp)>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// [`Interp::fail_native_wait`] for the interpreters this thread makes.
    static FAIL_NATIVE_WAIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has each interpreter this thread makes answer main's first wait for a
/// native call with Error 11.1, which abandons the call.
#[cfg(test)]
pub(crate) fn set_fail_native_wait() {
    FAIL_NATIVE_WAIT.with(|fail| fail.set(true));
}

#[cfg(test)]
thread_local! {
    /// [`Interp::refuse_socket_reactor`] for the interpreters this thread makes.
    static REFUSE_SOCKET_REACTOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has each interpreter this thread makes wait for its sockets as where the
/// platform has no reactor.
#[cfg(test)]
pub(crate) fn set_refuse_socket_reactor() {
    REFUSE_SOCKET_REACTOR.with(|refuse| refuse.set(true));
}

#[cfg(test)]
thread_local! {
    /// [`Interp::lapse_socket_helper`] for the interpreters this thread makes.
    static LAPSE_SOCKET_HELPER: std::cell::Cell<Option<std::time::Duration>> =
        const { std::cell::Cell::new(None) };
}

/// Has each interpreter this thread makes end its first socket wait's
/// reactor or pool-thread wait `lapse` after it starts, as if the sockets
/// had stirred, and start none after it, so that a socket wait that goes on
/// switches to polling its sockets on a short sleep.
#[cfg(test)]
pub(crate) fn set_lapse_socket_helper(lapse: std::time::Duration) {
    LAPSE_SOCKET_HELPER.with(|cell| cell.set(Some(lapse)));
}

#[cfg(test)]
thread_local! {
    /// [`Interp::replace_lapsed_socket_helper`] for the interpreters this
    /// thread makes.
    static REPLACE_LAPSED_SOCKET_HELPER: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// [`set_lapse_socket_helper`], where the socket wait that goes on starts a
/// reactor or pool-thread wait again in place of the one cut short, so that
/// it is a wait off the baton throughout.
#[cfg(test)]
pub(crate) fn set_lapse_socket_helper_replaced(lapse: std::time::Duration) {
    set_lapse_socket_helper(lapse);
    REPLACE_LAPSED_SOCKET_HELPER.with(|cell| cell.set(true));
}

/// The arena size below which no ordinary run ever collects, and the floor
/// every later growth allowance is raised to (see `Interp::collect_at`).
const COLLECT_FLOOR: usize = 65_536;

/// The body bytes allocated since a collection below which no ordinary run
/// collects on bytes, and the floor every later byte allowance is raised to
/// (see `Interp::bytes_due`).
const COLLECT_BYTES_FLOOR: usize = 32 << 20;

/// [`Interp::admit_bytes`] for a heap limit read out ahead, for a caller that
/// holds a borrow of the interpreter.
pub(crate) fn admit_within(heap_limit: Option<usize>, bytes: usize) -> Result<(), Raised> {
    match heap_limit {
        Some(limit) if bytes > limit => Err(Raised::system_resources()),
        _ => Ok(()),
    }
}

/// The least step of a heap limit (see [`heap_limit_step`]), so that a heap
/// at a tiny limit does not collect at every allocation.
const HEAP_LIMIT_STEP_FLOOR: usize = 64 << 10;

/// How far past a heap limit of `limit` the heap may grow before the next
/// collection, and how much further than the last raise it must grow before
/// it is raised again: a sixteenth of the limit, and no less than
/// [`HEAP_LIMIT_STEP_FLOOR`] (r[env.invocation.heap-limit.raise]).
fn heap_limit_step(limit: usize) -> usize {
    (limit / 16).max(HEAP_LIMIT_STEP_FLOOR)
}

/// The bytes a loaded program is charged toward the next collection, with
/// [`PROGRAM_BYTES_PER_SOURCE_BYTE`] for each byte of its source. Measured on
/// `Package~new` before any collection: about 30 kB for a one-line program,
/// and 83 kB more for 2100 more bytes of source.
const PROGRAM_BYTES: usize = 24 << 10;
const PROGRAM_BYTES_PER_SOURCE_BYTE: usize = 40;

/// The bytes a program's package object is charged toward the next
/// collection. Measured on `Package~copy` before any collection: about 3 kB.
pub(crate) const PACKAGE_BYTES: usize = 3 << 10;

/// The buffered output past which a sink takes it whatever it ends with, so
/// a long-running program's output stays bounded and reaches its reader.
const OUTPUT_BOUND: usize = 64 << 10;

/// Whether a write ends a line for a line-buffered sink: it holds a newline
/// or a carriage return, Python's own test.
fn ends_a_line(bytes: &[u8]) -> bool {
    bytes.iter().any(|&byte| byte == b'\n' || byte == b'\r')
}

/// What one interpreter run produced.
///
/// Marked `#[non_exhaustive]` so that a release can add a field without
/// breaking code that reads it; build one outside this crate with
/// [`Outcome::new`]:
///
/// ```compile_fail,E0639
/// let base = correxxt::Outcome::new(0, Vec::new(), Vec::new());
/// let outcome = correxxt::Outcome { exit_code: 1, ..base };
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct Outcome {
    pub exit_code: i32,
    /// The string the program returned or exited with, `None` for none.
    pub result: Option<Vec<u8>>,
    /// The error number of the condition the program ended on untrapped, or
    /// `None` where it ended otherwise.
    pub error: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// What the run cost in stack; see `StackSpan`.
    pub stack: StackSpan,
    /// How many times `Heap::collect` ran during this program.
    #[doc(hidden)]
    pub collections: u64,
    /// `Heap::peak_body_bytes` at the end of the run, for this crate's tests.
    #[cfg(test)]
    pub peak_body_bytes: usize,
    /// How many objects copies of the failure levels pushed as temps during
    /// the run, for this crate's tests.
    #[cfg(test)]
    pub failure_level_roots: usize,
    /// How many times the compiler refused a body as its own defect, which
    /// ends the run with a loud refusal (`Loud::chunk_refused`): it emitted
    /// an op naming a register outside its chunk's register count, or met a
    /// body shape the parser and the image decoder never build. A body or
    /// clause past a width of its compiled form raises `SYNTAX 5` instead and
    /// is not counted.
    #[doc(hidden)]
    pub chunks_refused: usize,
    /// The simulation mode's report, for a run in it.
    #[doc(hidden)]
    pub sim: Option<SimReport>,
    /// The would-be park points the run reached.
    #[cfg(feature = "pinning")]
    pub pinning: PinReport,
    #[cfg(feature = "sharing")]
    pub sharing: SharingReport,
}

/// The sharing fraction's counts: objects touched means resolved through
/// the heap's accessors, or made.
#[cfg(feature = "sharing")]
#[derive(Copy, Clone, Debug, Default)]
pub struct SharingReport {
    /// The objects the interpreter and its library bootstrap made.
    pub bootstrap: SharingCount,
    /// The objects made after the bootstrap.
    pub program: SharingCount,
}

#[cfg(feature = "sharing")]
pub use correxxt_core::SharingCount;

impl Outcome {
    /// The outcome of a run that ended with `exit_code` and wrote `stdout`
    /// and `stderr`, returning nothing, with every count empty: what a host
    /// that ends a run itself answers, such as a watchdog that stops waiting
    /// for one.
    ///
    /// ```
    /// let outcome = correxxt::Outcome::new(124, Vec::new(), b"gave up\n".to_vec());
    /// assert_eq!(outcome.exit_code, 124);
    /// assert_eq!(outcome.result, None);
    /// assert_eq!(outcome.stack.max_depth, 0);
    /// ```
    pub fn new(exit_code: i32, stdout: Vec<u8>, stderr: Vec<u8>) -> Outcome {
        Outcome {
            exit_code,
            result: None,
            error: None,
            stdout,
            stderr,
            stack: StackSpan::default(),
            collections: 0,
            #[cfg(test)]
            peak_body_bytes: 0,
            #[cfg(test)]
            failure_level_roots: 0,
            chunks_refused: 0,
            sim: None,
            #[cfg(feature = "pinning")]
            pinning: PinReport::default(),
            #[cfg(feature = "sharing")]
            sharing: SharingReport::default(),
        }
    }
}

/// How many call and send levels were in flight at once, at most, and how
/// much stack the chain that reached that many took.
///
/// Marked `#[non_exhaustive]` so that a release can add a measure without
/// breaking code that reads these; outside this crate, start from
/// `StackSpan::default()`:
///
/// ```compile_fail,E0639
/// let span = correxxt::StackSpan { max_depth: 0, bytes: 0 };
/// ```
#[derive(Copy, Clone, Debug, Default)]
#[non_exhaustive]
pub struct StackSpan {
    /// The most call and send levels the run had in flight at once.
    pub max_depth: usize,
    /// Stack bytes between the first level and the deepest one, both on the
    /// chain that reached `max_depth`. Meaningless unless `max_depth` is
    /// above 1, which is what `bytes_per_frame` checks before dividing.
    pub bytes: usize,
}

impl StackSpan {
    /// Stack bytes one further call level costs, or `None` when the run never
    /// nested a call and there is nothing to divide by.
    pub fn bytes_per_frame(self) -> Option<f64> {
        (self.max_depth > 1)
            .then(|| f64::cast_lossy(self.bytes) / f64::cast_lossy(self.max_depth - 1))
    }
}

/// A construct this crate does not implement, on its way to becoming an exit
/// code and a line on stderr.
#[derive(Clone, Debug)]
struct Loud {
    message: String,
}

impl Loud {
    /// An instruction handed to a site its caller routes elsewhere -- an
    /// internal inconsistency, never a program error: every variant executes.
    /// `keyword()` is `None`
    /// for the clause shapes no keyword introduces, and their names come from
    /// the shape rather than from a keyword table.
    fn instruction(kind: &InstructionKind) -> Loud {
        let name = match kind {
            // The four clause shapes no keyword introduces.
            InstructionKind::Assignment { .. } => "an assignment",
            InstructionKind::Label { .. } => "a label",
            InstructionKind::Message { .. } => "a message send",
            InstructionKind::Command { .. } => "a command",
            // Everything else is named by the keyword that introduced it.
            InstructionKind::Address { .. }
            | InstructionKind::Arg { .. }
            | InstructionKind::Call { .. }
            | InstructionKind::Catch(_)
            | InstructionKind::Finally { .. }
            | InstructionKind::Do { .. }
            | InstructionKind::Drop { .. }
            | InstructionKind::Else { .. }
            | InstructionKind::End { .. }
            | InstructionKind::Exit { .. }
            | InstructionKind::Expose { .. }
            | InstructionKind::Forward { .. }
            | InstructionKind::Guard { .. }
            | InstructionKind::If { .. }
            | InstructionKind::Interpret { .. }
            | InstructionKind::Iterate { .. }
            | InstructionKind::Leave { .. }
            | InstructionKind::Loop { .. }
            | InstructionKind::Nop
            | InstructionKind::Numeric { .. }
            | InstructionKind::Options { .. }
            | InstructionKind::Otherwise
            | InstructionKind::Parse { .. }
            | InstructionKind::Procedure { .. }
            | InstructionKind::Pull { .. }
            | InstructionKind::Push { .. }
            | InstructionKind::Queue { .. }
            | InstructionKind::Raise { .. }
            | InstructionKind::Throw { .. }
            | InstructionKind::Reply { .. }
            | InstructionKind::Return { .. }
            | InstructionKind::Say { .. }
            | InstructionKind::Select { .. }
            | InstructionKind::Signal { .. }
            | InstructionKind::Then
            | InstructionKind::Trace { .. }
            | InstructionKind::Use { .. }
            | InstructionKind::When { .. }
            | InstructionKind::WhenCase { .. } => kind.keyword().unwrap_or("an instruction"),
        };
        Loud {
            message: owned_message(name),
        }
    }

    /// An expression form handed to a site its caller routes elsewhere -- an
    /// internal inconsistency, never a program error: every form evaluates.
    fn expression(expr: ExprView<'_>) -> Loud {
        Loud {
            message: owned_message(&form_name(expr)),
        }
    }

    /// A binary operator that no family of `Interp::apply_binary` claims -- an
    /// internal inconsistency, never a program error.
    fn binary_operator(op: Operator) -> Loud {
        Loud {
            message: format!("binary operator {op:?} has no implementation"),
        }
    }

    /// A call that resolved to a **builtin this crate runs nothing for**.
    fn unresolved_call(name: &[u8]) -> Loud {
        const LIMIT: usize = 128;
        let shown = if name.len() > LIMIT {
            format!("{}...", String::from_utf8_lossy(&name[..LIMIT]))
        } else {
            String::from_utf8_lossy(name).into_owned()
        };
        Loud {
            message: owned_message(&format!("routine \"{shown}\"")),
        }
    }

    /// A call that resolved to a routine one of the internal packages exports
    /// and this crate has no body for. Distinct from [`Loud::unresolved_call`]
    /// only in where the name comes from; the message a program sees is the
    /// same shape.
    fn internal_routine(name: &[u8]) -> Loud {
        let shown = String::from_utf8_lossy(name).into_owned();
        Loud {
            message: owned_message(&format!("routine \"{shown}\"")),
        }
    }

    /// A `Sys*Sem` routine given a name: on Unix a named semaphore is a POSIX
    /// semaphore from `sem_open`, shared between processes and outliving them.
    /// Not supported (Deviation 43).
    #[cold]
    fn named_semaphore(name: &[u8]) -> Loud {
        let shown = String::from_utf8_lossy(name).to_ascii_uppercase();
        Loud {
            message: format!(
                "routine \"{shown}\" with a named semaphore, a POSIX sem_open semaphore \
                 shared between processes, is not supported (Deviation 43)"
            ),
        }
    }

    /// `SysFork`: a forked child holds the calling thread only, and every run
    /// has a timer thread and a joining main thread beside it, so the child
    /// cannot continue the program.
    /// Not supported (Deviation 42).
    #[cold]
    #[cfg(unix)]
    fn fork_child(name: &[u8]) -> Loud {
        let shown = String::from_utf8_lossy(name).to_ascii_uppercase();
        Loud {
            message: format!(
                "routine \"{shown}\", whose forked child cannot continue without the timer \
                 thread and the joining main thread, is not supported (Deviation 42)"
            ),
        }
    }

    /// A native method meeting an object of a class it does not read: a
    /// metaclass `NEW` answer that is not a class, or a `.ROUTINES` entry that
    /// is not a routine (Deviation 28). A receiver of the wrong kind raises
    /// `SYNTAX 98.907` instead ([`Raised::receiver_kind`]).
    #[cold]
    fn receiver_class(kind: &str) -> Loud {
        Loud {
            message: owned_message(&format!("a message send to {kind}")),
        }
    }

    /// A metaclass `NEW` answering a class that `Class~new` did not build, or
    /// one an earlier `~subclass` already rewired, which is not rewired into a
    /// subclass in place here (Deviation 32).
    #[cold]
    fn metaclass_new_reused_class() -> Loud {
        Loud {
            message: owned_message(
                "a metaclass NEW answering a class Class~new did not build or a subclass already took",
            ),
        }
    }

    /// `OBJECTNAME=` on a value-based value, which carries no per-object
    /// state (Deviation 36).
    #[cold]
    fn object_name_of_a_value() -> Loud {
        Loud {
            message: "OBJECTNAME= on a String is refused because a String is value-based \
                      (Deviation 36)"
                .to_string(),
        }
    }

    /// A receiver or argument no program holds: a handle whose object is gone,
    /// a kind `receiver_kind` has no arm for, a `Method` object or routine
    /// context this crate did not build. No program reaches it.
    #[cold]
    fn unknown_receiver(kind: &str) -> Loud {
        Loud {
            message: owned_message(&format!("a message send to {kind}")),
        }
    }

    /// An operator whose **left** operand is an object that answers no
    /// operator message. No program reaches it.
    fn operator_operand(op: &str, kind: &str) -> Loud {
        Loud {
            message: owned_message(&format!("the operator `{op}` applied to {kind}")),
        }
    }

    /// A `.NAME` `.environment` or `.local` answers and this crate builds nothing for:
    /// an entry the library bootstrap fills, or `.STREAM` before the library
    /// program installs it. No program reaches it.
    fn environment_symbol(name: &[u8]) -> Loud {
        let shown = String::from_utf8_lossy(name);
        Loud {
            message: owned_message(&format!("environment symbol \"{shown}\"")),
        }
    }

    /// A directory index `.environment` or `.local` has an entry for and this
    /// crate builds nothing for: an entry the library bootstrap fills, which no
    /// program reaches, by the probes [`Loud::environment_symbol`] names.
    fn environment_entry(index: &[u8]) -> Loud {
        let shown = String::from_utf8_lossy(index);
        Loud {
            message: owned_message(&format!("directory entry \"{shown}\"")),
        }
    }

    /// A message that **resolved** to a method no table holds code for. No
    /// program reaches it: the probes behind `refusals.tsv`'s `dispatch.rs`
    /// row sent every documented method with its required arguments, and
    /// every scope override, and each resolved method answered.
    #[cold]
    fn unbound_method(name: &[u8], scope: &str) -> Loud {
        let shown = String::from_utf8_lossy(name);
        Loud {
            message: owned_message(&format!("method \"{shown}\" of class \"{scope}\"")),
        }
    }

    /// A hash collection method sent to an instance of `class` that has no
    /// store, which only `Class~new` sent with `.Class` as the scope builds,
    /// and which the reference run answers by dying (oracle defect,
    /// `corpus/oracle-crashes.txt` entry 50).
    #[cold]
    fn hash_collection_without_store(method: &[u8], class: &str) -> Loud {
        let shown = String::from_utf8_lossy(method);
        Loud {
            message: owned_message(&format!(
                "method \"{shown}\" of a \"{class}\" built without its store"
            )),
        }
    }

    /// `StackFrame~executable` on a frame built with no executable: a package
    /// hook's, one built from a failure's site rather than from an
    /// activation, and one whose activation answered none. No program reaches
    /// it: `refusals.tsv`'s `context.rs` row found only a library routine's
    /// frame, which answers.
    #[cold]
    fn frame_without_executable() -> Loud {
        Loud {
            message: owned_message("the executable of a stack frame built without one"),
        }
    }

    /// A `receiver~NAME=` entry-method send that carried no value argument,
    /// which is stored as whatever the evaluation stack holds (Deviation 29).
    fn entry_method_without_a_value(index: &[u8]) -> Loud {
        let shown = String::from_utf8_lossy(index);
        Loud {
            message: owned_message(&format!(
                "an entry-method assignment to \"{shown}\" with no value"
            )),
        }
    }

    /// A collection this crate can name but cannot read: one whose entries
    /// exist and this crate answers per name through
    /// [`Loud::environment_entry`] instead of building: one holding an entry
    /// the library bootstrap fills, which no program reaches.
    fn unreadable_collection() -> Loud {
        Loud {
            message: owned_message("a directory whose entries this crate does not fill"),
        }
    }

    /// A library procedure that resolved when it was bound and no longer
    /// does -- an internal inconsistency, never a program error: a held
    /// library is never released.
    fn library_procedure_gone() -> Loud {
        Loud {
            message: "a library procedure that resolved when it was bound no longer resolves"
                .to_string(),
        }
    }

    /// A `SETMETHOD` or `UNSETMETHOD` whose receiver is neither an instance
    /// nor a class object, the two kinds that hold methods of their own here.
    /// No program reaches it: the routes tried are `SETMETHOD` sent to an
    /// `Array` and a `String` (private, 97.2 on both engines),
    /// a `define` or `inherit` on `.Object` and `.String` (98.985), and a
    /// borrowed `Object` `SETMETHOD` row a `Directory`'s own method sends to
    /// that `Directory` (88.901, the entry method arrives with no arguments).
    fn object_method(what: &str) -> Loud {
        Loud {
            message: owned_message(what),
        }
    }

    /// One of the interpreter's own embedded sources will not parse. `site` is
    /// where, as file and line, and the error's code: never source text. No
    /// program reaches it: `correxxt-lib` pins each file's sha256 and checks
    /// each program it builds, and every probe runs past the library
    /// bootstrap.
    fn library_source(site: &str) -> Loud {
        Loud {
            message: owned_message(&format!("does not parse here: {site}")),
        }
    }

    /// One of the two methods put on `.Class` for the image build and later
    /// deleted, given something it cannot use. No program reaches it:
    /// `b_define_class_method_setup` and `b_inherit_instance_methods` are 97.1
    /// on both engines.
    fn setup_method(what: &str) -> Loud {
        Loud {
            message: owned_message(what),
        }
    }

    /// `EXPOSE`, or a generated accessor, in a method whose receiver is
    /// neither an instance nor a class object, the two kinds that hold
    /// variable pools here. No program reaches it, by the routes
    /// [`Loud::object_method`] names: a method body runs on such a receiver
    /// only through a dictionary no program can add to.
    fn expose_receiver() -> Loud {
        Loud {
            message: owned_message("EXPOSE on an object with no variable pool"),
        }
    }

    /// `NUMERIC FORM VALUE` with no expression, which the parser rejects
    /// (35.917) -- an internal inconsistency, never a program error.
    fn numeric_form_without_expression() -> Loud {
        Loud {
            message: "NUMERIC FORM VALUE with no expression".to_string(),
        }
    }

    /// A native conversion that raised, which both callers of
    /// `Interp::refusal` answer before reaching it. No program reaches it:
    /// `c_native_raised` (an argument whose `STRING` raises, passed to
    /// `RxCalcSqrt`) raises the callee's condition on both engines.
    fn conversion_raised() -> Loud {
        Loud {
            message: owned_message("the interpreter raised a condition while converting"),
        }
    }

    /// An extension's local handle used after its object was collected,
    /// which the API does not define (Deviation 95).
    fn stale_handle() -> Loud {
        Loud {
            message: owned_message("a handle naming no live object"),
        }
    }

    /// A call to a `ROUTINE_CLASSIC_STYLE` row of a loaded package's routine
    /// table. No library this crate loads on Linux carries one: only a
    /// Windows-only extension declares one.
    fn classic_style_routine() -> Loud {
        Loud {
            message: owned_message("a call to a ROUTINE_CLASSIC_STYLE routine"),
        }
    }

    /// An interface member `entry` an extension reached that its table still
    /// holds a refusing stub for. No populated table holds one: correxxt-api's
    /// `no_populated_table_member_refuses` compares every member of every
    /// populated table with its stub.
    fn unfilled_slot(entry: &str) -> Loud {
        Loud {
            message: owned_message(entry),
        }
    }

    /// A `PARSE` template trigger that needs an operand and has none -- a
    /// parser guarantee, never a program error.
    fn parse_trigger_operand() -> Loud {
        Loud {
            message: "a PARSE template trigger carries no position operand".to_string(),
        }
    }

    /// An activation's body selector named something that is not a routine
    /// body -- an internal inconsistency, never a program error.
    #[cold]
    #[inline(never)]
    fn missing_body() -> Loud {
        Loud {
            message: "an activation's body selector names no routine body".to_string(),
        }
    }

    /// A class the `REXX` package defines that it does not hold: an internal
    /// inconsistency, never a program error.
    #[cold]
    #[inline(never)]
    fn missing_rexx_class(name: &str) -> Loud {
        Loud {
            message: format!("the REXX package holds no class {name}"),
        }
    }

    /// A `Method` or `Routine` object with no executable record. Each one is
    /// recorded where it is built and its record goes only with it, so this
    /// is an internal inconsistency, never a program error.
    #[cold]
    #[inline(never)]
    fn unrecorded_executable() -> Loud {
        Loud {
            message: "a Method or Routine object with no executable record".to_string(),
        }
    }

    /// A chunk's instruction map is shorter than the body it was compiled
    /// from -- an internal inconsistency, never a program error.
    fn chunk_map_too_short() -> Loud {
        Loud {
            message: "a compiled chunk has no op for an instruction of its own body".to_string(),
        }
    }

    /// A body the compiler refused as its own defect (`Refused::Operand`):
    /// an op names a register outside its register count, or the body holds
    /// a shape the parser and the image decoder never build.
    fn chunk_refused() -> Loud {
        Loud {
            message: "a compiled body names a register outside its register count or holds a \
                      shape the parser never builds"
                .to_string(),
        }
    }

    /// A step function looked up the value region of an expression slot the
    /// compiler built none for -- a gap in the compiler, never a program
    /// error.
    fn value_region_missing() -> Loud {
        Loud {
            message: "a compiled body has no value region for an expression a step function \
                      evaluates"
                .to_string(),
        }
    }

    /// An `ADDRESS ... WITH` op found no command its clause opened, or no
    /// value for an expression of the instruction's own `WITH` -- the
    /// compiler emits `CommandOpen`, then one `Redirect` per stream after the
    /// ops that evaluate its expression, then `ExecWith`, so this is a gap in
    /// the compiler, never a program error.
    fn command_not_opened() -> Loud {
        Loud {
            message: "an ADDRESS ... WITH op found no command its clause opened".to_string(),
        }
    }

    /// The template engine reached a `PARSE` pattern operand it does not
    /// read in place, or a message-term target, both of which the compiled
    /// walk takes -- a gap in the compiler, never a program error.
    fn parse_part_not_walked() -> Loud {
        Loud {
            message: "the template engine reached a PARSE operand or target that the compiled \
                      walk takes"
                .to_string(),
        }
    }

    /// A loop's `WHILE` or `UNTIL` test reached the side table for a condition
    /// the compiler kept out of it, so in the loop's test region -- a gap in
    /// the compiler, never a program error.
    fn loop_condition_uncompiled() -> Loud {
        Loud {
            message: "a loop's WHILE or UNTIL test found no compiled condition for it".to_string(),
        }
    }

    /// A compiled `GUARD ... WHEN` test found no run of that `GUARD` open on
    /// its activity -- an internal inconsistency, never a program error.
    fn guard_test_unopened() -> Loud {
        Loud {
            message: "a compiled GUARD test found no run of its GUARD open".to_string(),
        }
    }

    /// The driver reached an op it has no arm for.
    fn op_not_driven(what: &'static str) -> Loud {
        Loud {
            message: format!("a compiled {what} op has no driver arm"),
        }
    }

    /// A compiled jump names an op past the end of the range it is running in
    /// -- an internal inconsistency, never a program error.
    fn jump_out_of_range() -> Loud {
        Loud {
            message: "a compiled jump leaves the range it is running in".to_string(),
        }
    }

    /// A register a branch op reads holds something that is not a Rexx
    /// logical value -- an internal inconsistency, never a program error.
    fn register_not_logical() -> Loud {
        Loud {
            message: "a compiled branch read a register holding no logical value".to_string(),
        }
    }

    /// A compiled `SELECT` op does not describe the `SELECT` it was emitted
    /// for -- an internal inconsistency, never a program error.
    fn select_op_off_its_node() -> Loud {
        Loud {
            message: "a compiled SELECT op does not name a SELECT of its own body".to_string(),
        }
    }

    /// A compiled `DO`/`LOOP` op does not describe the loop it was emitted for
    /// -- an internal inconsistency, never a program error.
    fn loop_op_off_its_node() -> Loud {
        Loud {
            message: "a compiled DO/LOOP op does not name a DO/LOOP of its own body".to_string(),
        }
    }

    /// A compiled `Signal` op carries an operand its instruction's own form
    /// does not have, or lacks the one it does -- an internal inconsistency,
    /// never a program error.
    fn signal_op_off_its_node() -> Loud {
        Loud {
            message: "a compiled SIGNAL op does not match the form of the SIGNAL it names"
                .to_string(),
        }
    }

    /// A compiled `Store` op does not describe the assignment it was emitted
    /// for -- an internal inconsistency, never a program error.
    fn store_op_off_its_node() -> Loud {
        Loud {
            message: "a compiled Store op does not name an assignment of its own body".to_string(),
        }
    }

    /// A compiled op that runs or traces a call or send names a node or an
    /// instruction of the wrong kind for it, or counts more arguments than
    /// the argument stack holds -- an internal inconsistency, never a program
    /// error. A node id is never out of range here: the compiler took it from
    /// the chunk's own body.
    fn call_op_off_its_node() -> Loud {
        Loud {
            message: "a compiled call op does not name a call of its own body".to_string(),
        }
    }

    /// A compiled `Const` op names a constant its own chunk does not carry --
    /// an internal inconsistency, never a program error.
    fn constant_out_of_range() -> Loud {
        Loud {
            message: "a compiled Const op names no constant of its own chunk".to_string(),
        }
    }

    /// A wait that nothing left to run can end. Blocking would never end
    /// (Deviation 20).
    fn unsatisfiable_wait() -> Loud {
        Loud {
            message: owned_message("a wait that nothing left to run can end"),
        }
    }

    /// A state of the activity table nothing should produce: an internal
    /// inconsistency, never a program error.
    fn scheduler_inconsistency(what: &'static str) -> Loud {
        Loud {
            message: format!("the scheduler found {what}"),
        }
    }

    /// A pinned wait for `what` that only an activity pinned below it can end
    /// (an inverted wait; Deviation 14).
    fn inverted_wait(what: &str) -> Loud {
        Loud {
            message: o…37370 tokens truncated…y.program);
            if !keep {
                release(&constant.chunk);
            }
            keep
        });
        for copy in pinned {
            self.unpin_copy(copy);
        }
        // The holder is the dead program, whose package went with it, so only
        // the count is left to drop.
        debug_assert!(
            holds <= self.site_hold_count,
            "a dead program's chunks hold more than are counted"
        );
        self.site_hold_count -= holds;
        if !interned.is_empty() {
            let interned: rustc_hash::FxHashSet<ObjRef> = interned.into_iter().collect();
            self.heap
                .release_immortal(0, |handle| interned.contains(&handle));
        }
        self.compiled_method_names
            .retain(|program, _| !dead(program));
        self.required_paths.retain(|program, _| !dead(program));
        self.untranslated.retain(|program| !dead(program));
        self.required_packages.retain(|_, program| !dead(program));
        let mut methods = rustc_hash::FxHashSet::default();
        self.method_bodies.retain(|method, body| {
            let keep = !dead(&body.program);
            if !keep {
                methods.insert(*method);
            }
            keep
        });
        self.generated_methods.retain(|method, generated| {
            let keep = !dead(&generated.program);
            if !keep {
                methods.insert(*method);
            }
            keep
        });
        self.external_packages.retain(|method, program| {
            let keep = !dead(program);
            if !keep {
                methods.insert(*method);
            }
            keep
        });
        if !methods.is_empty() {
            self.executable_objects
                .retain_entries(|method, _| !methods.contains(&method));
            self.native_externals
                .retain(|method, _| !methods.contains(method));
            self.library_externals
                .retain(|method, _| !methods.contains(method));
            self.guarded_externals
                .retain(|method| !methods.contains(method));
        }
        self.special_methods
            .retain(|scope| !matches!(scope.package, Package::Program(program) if dead(&program)));
        self.routine_objects
            .retain(|installed, _| !dead(&installed.program));
        self.library_routine_codes
            .retain(|installed, _| !dead(&installed.program));
        self.rexx_routine_rows
            .retain(|installed, _| !dead(&installed.program));
        self.classic_routine_entries
            .retain(|installed, _| !dead(&installed.program));
        self.executable_sources
            .retain(|_, record| !record.names_program(dead));
        let mut unrooted = Vec::new();
        self.annotations.retain(|site, _| {
            let program = match site {
                environment::Annotated::Package(Package::Program(program))
                | environment::Annotated::Unattached(program, _)
                | environment::Annotated::Routine(program, _) => program,
                _ => return true,
            };
            if dead(program) {
                unrooted.push(site.clone());
            }
            !dead(program)
        });
        for site in unrooted {
            self.unroot_annotation_table(&site);
        }
    }

    /// Flags a class carrying a class-side `UNINIT` so the collector
    /// resurrects it rather than freeing it, exactly as it does for an
    /// instance.
    pub(crate) fn flag_class_uninit(&mut self, class: ObjRef) {
        if self.classes().has_pending_class_uninit(class) {
            self.heap.set_uninit(class);
        }
    }

    /// Records that `class` keeps `object` alive.
    fn class_owns(&mut self, class: ObjRef, object: ObjRef) {
        match self.heap.get_mut(class).map(|held| &mut held.body) {
            Some(correxxt_core::Body::Class { owned }) => owned.push(object),
            _ => panic!("class_owns on a handle that is not a live class object"),
        }
    }

    /// Undoes every [`Interp::class_owns`] by `class` of each of `objects`,
    /// in one pass over what `class` owns.
    pub(crate) fn class_disowns_all(
        &mut self,
        class: ObjRef,
        objects: &std::collections::HashSet<ObjRef>,
    ) {
        if let Some(correxxt_core::Body::Class { owned }) =
            self.heap.get_mut(class).map(|held| &mut held.body)
        {
            owned.retain(|held| !objects.contains(held));
        }
    }

    /// A class object a program made, which the collector may take.
    fn mint_class(&mut self) -> ObjRef {
        let class = self.alloc_with(
            correxxt_core::BehaviourId::OBJECT,
            correxxt_core::Body::Class { owned: Vec::new() },
        );
        self.roots.activity_mut().push_temp(class);
        class
    }

    /// [`alloc_with`](Self::alloc_with), for an object the collector must never take.
    fn alloc_immortal_with(
        &mut self,
        behaviour: correxxt_core::BehaviourId,
        body: correxxt_core::Body,
    ) -> ObjRef {
        self.collect_if_due();
        self.heap.alloc_immortal(behaviour, body)
    }

    // ---- values ----

    // `enter_call_level`/`stack_span` live in `eval.rs`, beside the
    // operators. `depth`/`max_depth`/`stack_entry`/`stack_first`/
    // `stack_deepest` are `Activity` fields, like every other field a sibling
    // module's `impl Interp` block reaches into.
}

// ---- the public entry point ----

/// The environment variable that asks for standard output to be handed over
/// a line at a time, as ooRexx writes it, rather than in blocks: any value but
/// the empty string (r[instr.say.deviation.40]).
pub const UNBUFFERED_ENV: &str = "REXX_UNBUFFERED";

/// The environment variable that fixes the seed of the keyed string hash, so
/// that a run's `hashCode` answers can be had again: decimal digits naming a
/// number below 2**64. The empty string is the same as no value.
pub const HASH_SEED_ENV: &str = "REXX_HASH_SEED";

/// The environment variable that bounds the body bytes the heap may hold
/// (r[env.invocation.heap-limit]): decimal digits, optionally followed by `K`, `M` or
/// `G` for that many binary kilo-, mega- or gigabytes. The empty string is the
/// same as no value, which leaves the heap unbounded. An
/// [`Invocation::with_heap_limit`] overrides it.
pub const HEAP_LIMIT_ENV: &str = "REXX_HEAP_LIMIT";

/// What a [`HEAP_LIMIT_ENV`] value says: `Ok(None)` for the empty string,
/// `Ok(Some(bytes))` for a size it names, and otherwise `Err` with the
/// message that refuses it.
pub fn parse_heap_limit(value: &[u8]) -> Result<Option<usize>, String> {
    if value.is_empty() {
        return Ok(None);
    }
    let (digits, shift) = match value.split_last() {
        Some((b'K' | b'k', digits)) => (digits, 10),
        Some((b'M' | b'm', digits)) => (digits, 20),
        Some((b'G' | b'g', digits)) => (digits, 30),
        _ => (value, 0),
    };
    std::str::from_utf8(digits)
        .ok()
        .filter(|text| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|text| text.parse::<usize>().ok())
        .and_then(|count| count.checked_mul(1 << shift))
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{HEAP_LIMIT_ENV} must be empty or decimal digits, optionally followed by K, M \
                 or G, naming a size this host can address, not `{}`",
                String::from_utf8_lossy(value)
            )
        })
}

/// The [`HEAP_LIMIT_ENV`] value of `environment`, as [`parse_heap_limit`]
/// reads it, `Ok(None)` where there is none.
fn named_heap_limit(environment: &[(Vec<u8>, Vec<u8>)]) -> Result<Option<usize>, String> {
    environment
        .iter()
        .find(|(name, _)| name == HEAP_LIMIT_ENV.as_bytes())
        .map_or(Ok(None), |(_, value)| parse_heap_limit(value))
}

/// What a [`HASH_SEED_ENV`] value says: `Ok(None)` for the empty string, which
/// leaves the seed unset, `Ok(Some(seed))` for decimal digits, with no sign,
/// naming a number below 2**64, and otherwise `Err` with the message that
/// refuses it.
pub fn parse_hash_seed(value: &[u8]) -> Result<Option<u64>, String> {
    if value.is_empty() {
        return Ok(None);
    }
    std::str::from_utf8(value)
        .ok()
        .filter(|text| text.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|text| text.parse().ok())
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{HASH_SEED_ENV} must be empty or decimal digits naming a number below \
                 2**64, not `{}`",
                String::from_utf8_lossy(value)
            )
        })
}

/// The [`HASH_SEED_ENV`] value of `environment`, as [`parse_hash_seed`] reads
/// it, `Ok(None)` where there is none.
fn named_hash_seed(environment: &[(Vec<u8>, Vec<u8>)]) -> Result<Option<u64>, String> {
    environment
        .iter()
        .find(|(name, _)| name == HASH_SEED_ENV.as_bytes())
        .map_or(Ok(None), |(_, value)| parse_hash_seed(value))
}

/// The hash seed of a run: the one [`HASH_SEED_ENV`] in `environment` names,
/// else the simulation seed's, else a random one. A value
/// [`parse_hash_seed`] refuses counts as unset, and
/// [`Interp::warn_of_refused_hash_seed`] says so where the run can.
fn hash_seed_of(
    environment: &[(Vec<u8>, Vec<u8>)],
    sim: Option<&SimConfig>,
) -> correxxt_core::HashSeed {
    match (named_hash_seed(environment).ok().flatten(), sim) {
        (Some(seed), _) => correxxt_core::HashSeed::from_u64(seed),
        (None, Some(config)) => crate::sim::hash_seed(config),
        (None, None) => correxxt_core::HashSeed::random(),
    }
}

impl Interp {
    /// Keys this interpreter's handles with `key` from now on, before any
    /// native call has been handed one: every table of its space mints with
    /// it, and the directories' handles, if built already, are re-keyed. A
    /// 32-bit target's handles carry no key, and nothing changes there.
    #[cfg_attr(
        not(target_pointer_width = "64"),
        expect(
            clippy::needless_pass_by_ref_mut,
            reason = "a 64-bit target re-keys the space; the signature is one for every target"
        )
    )]
    fn set_handle_key(&mut self, key: u64) {
        debug_assert!(
            self.global_references.roots().next().is_none(),
            "a global reference was minted under the old key"
        );
        #[cfg(target_pointer_width = "64")]
        {
            self.handle_space.set_key(key);
            let directories: Vec<ObjRef> = self
                .borrowed_native_handles
                .drain()
                .map(|(_, object)| object)
                .collect();
            for object in directories {
                let address = self.handle_space.hold(object);
                self.borrowed_native_handles.insert(address, object);
            }
        }
        #[cfg(not(target_pointer_width = "64"))]
        let _ = key;
    }

    /// Writes to the run's standard error that its [`HASH_SEED_ENV`] value
    /// was refused, and the seed drawn as if it were unset, where it was: an
    /// embedding cannot be refused a run the way the `rexx` command refuses
    /// one.
    fn warn_of_refused_hash_seed(&mut self) {
        if let Err(message) = named_hash_seed(&self.env) {
            self.write_err(
                format!("correxxt: {message}; the seed is drawn as if unset\n").as_bytes(),
            );
        }
    }

    /// Sets the run's heap limit: `named` where the invocation named one,
    /// else the [`HEAP_LIMIT_ENV`] value of the run's environment. A value
    /// [`parse_heap_limit`] refuses leaves the heap unbounded, and the run's
    /// standard error says so. The first collection falls due as
    /// [`Interp::bound_by_heap_limit`] paces the later ones, counting what the
    /// heap could hold so far as live.
    fn set_heap_limit(&mut self, named: Option<usize>) {
        self.heap_limit = match named {
            Some(limit) => Some(limit),
            None => match named_heap_limit(&self.env) {
                Ok(limit) => limit,
                Err(message) => {
                    self.write_err(
                        format!("correxxt: {message}; the heap is left unbounded\n").as_bytes(),
                    );
                    None
                }
            },
        };
        if let Some(limit) = self.heap_limit {
            let headroom = limit
                .saturating_sub(self.heap.body_bytes_bound())
                .max(heap_limit_step(limit));
            let due = self.heap.bytes_since().saturating_add(headroom);
            self.bytes_due = self.bytes_due.min(due);
        }
    }
}

/// Writes out what native code left in C's standard streams, for a sink to
/// call before it writes, so that what C wrote first lands first
/// (r[instr.say.deviation.40]).
pub fn flush_c_streams() {
    signal::flush_c_streams();
}

/// Whether [`UNBUFFERED_ENV`] is set to anything but the empty string.
pub fn unbuffered_requested() -> bool {
    std::env::var_os(UNBUFFERED_ENV).is_some_and(|value| !value.is_empty())
}

/// Installs the SIGINT, SIGTERM and SIGHUP handlers that halt every live
/// interpreter, once per process: for
/// a process entry point that starts Rexx for a user. An embedding that does
/// not call it keeps its own dispositions. Blocks them in the calling thread:
/// the interpreter's thread and its blocking waits take them.
pub fn install_signal_handlers() {
    timer::install_signals();
    signal::block();
}

/// Runs a Rexx program and returns what it produced.
pub fn run_program(path: &str, text: Vec<u8>, invocation: Invocation) -> Outcome {
    run_program_named(path.as_bytes(), text, invocation)
}

/// [`run_program`] for a program whose name is any bytes.
pub fn run_program_named(path: &[u8], text: Vec<u8>, invocation: Invocation) -> Outcome {
    let path = path.to_vec();
    on_interpreter_thread(move || {
        execute_kept(
            &path,
            text,
            Entry::Run,
            invocation,
            Some(INTERPRETER_STACK_BYTES),
        )
    })
}

/// Translates the program `text` names `path` without running any of it,
/// and reports a refusal as [`run_program_named`] would. The translation
/// binds each `EXTERNAL` library name as the run does.
pub fn translate_program(path: &[u8], text: Vec<u8>) -> Outcome {
    translate_program_with_image(path, text, None).0
}

/// Translates without running the program. When `encode` is supplied and
/// translation succeeds, also returns the binary or encoded compiled image.
pub fn translate_program_with_image(
    path: &[u8],
    text: Vec<u8>,
    encode: Option<bool>,
) -> (Outcome, Option<Vec<u8>>) {
    let path = path.to_vec();
    on_interpreter_thread(move || {
        let image_source = encode.map(|encode| (text.clone(), encode));
        let required_level = std::cell::Cell::new(correxxt_parse::RequiredLanguageLevel::V6_06);
        let (outcome, interp) = execute_kept(
            &path,
            text,
            Entry::Translate(encode.map(|_| &required_level)),
            Invocation::none(),
            Some(INTERPRETER_STACK_BYTES),
        );
        let image = image_source
            .filter(|_| outcome.error.is_none())
            .map(|(source, encode)| {
                compiled::write_image_for_level(&source, &path, encode, required_level.get())
            });
        ((outcome, image), interp)
    })
}

/// [`run_program`] on an interpreter thread of `stack` bytes.
#[cfg(test)]
pub(crate) fn run_program_on_stack(
    path: &str,
    text: Vec<u8>,
    invocation: Invocation,
    stack: usize,
) -> Outcome {
    let path = path.as_bytes().to_vec();
    on_thread_of(stack, move || {
        execute_kept(&path, text, Entry::Run, invocation, Some(stack))
    })
}

/// [`run_program`], answering with its outcome what `inspect` reads from the
/// interpreter once the program has ended, before the interpreter is dropped.
#[cfg(test)]
pub(crate) fn run_program_inspected<R: Send + 'static>(
    text: Vec<u8>,
    inspect: impl FnOnce(&mut Interp) -> R + Send + 'static,
) -> (Outcome, Option<R>) {
    on_interpreter_thread(move || {
        let answer = Rc::new(std::cell::Cell::new(None));
        let answered = Rc::clone(&answer);
        AT_RUN_END.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |interp: &mut Interp| {
                answered.set(Some(inspect(interp)));
            }));
        });
        let (outcome, kept) = execute_kept(
            b"inspected.rex",
            text,
            Entry::Run,
            Invocation::none(),
            Some(INTERPRETER_STACK_BYTES),
        );
        AT_RUN_END.with(|hook| hook.borrow_mut().take());
        ((outcome, answer.take()), kept)
    })
}

/// [`run_program`] with `widths` in force on the interpreter thread, so a test
/// reaches a width of the compiled form with a small program.
#[cfg(test)]
pub(crate) fn run_program_with_widths(path: &str, text: Vec<u8>, widths: ir::Widths) -> Outcome {
    let path = path.as_bytes().to_vec();
    on_interpreter_thread(move || {
        widths.lowered(|| {
            execute_kept(
                &path,
                text,
                Entry::Run,
                Invocation::none(),
                Some(INTERPRETER_STACK_BYTES),
            )
        })
    })
}

/// `run_program`, except that `Heap::collect` runs after every allocation
/// instead of never. `Outcome::collections` shows the mode collected.
#[doc(hidden)]
pub fn run_program_collect_every_alloc(
    path: &str,
    text: Vec<u8>,
    invocation: Invocation,
) -> Outcome {
    let path = path.as_bytes().to_vec();
    on_interpreter_thread(move || {
        execute_kept(
            &path,
            text,
            Entry::CollectEveryAlloc,
            invocation,
            Some(INTERPRETER_STACK_BYTES),
        )
    })
}

/// Every body of `text`, compiled to a chunk and rendered as text: what the
/// `rexx-ir` binary prints.
#[doc(hidden)]
pub fn render_ir(text: Vec<u8>, setting: &[u8]) -> Result<String, String> {
    let mode = trace::mode_from_setting(setting).map_err(|byte| {
        format!(
            "not a TRACE setting: {} (at {:?})",
            String::from_utf8_lossy(setting),
            char::from(byte)
        )
    })?;
    let trace = trace::ChunkTrace::of(mode);
    let program = correxxt_parse::parse_program(text).map_err(|error| format!("{error:?}"))?;

    let mut out = String::new();
    for (body, what, kind) in ir_bodies(&program) {
        out.push_str(&format!("=== {what} ===\n"));
        let plan = plan::Plan::build(body, &program.symbols, Some(&program.source), kind);
        match ir::compile(body, &program.symbols, &plan, trace) {
            Ok(chunk) => out.push_str(&ir::render_annotated(&chunk, body, &program.source)),
            Err(ir::Refused::Body(width)) => out.push_str(&format!("(refused: {width:?})\n")),
            Err(ir::Refused::Operand) => out.push_str("(refused: Operand)\n"),
        }
    }
    Ok(out)
}

// ---- the registry projection ----

/// One row of the `LIBRARY REXX` entry-point registry, for a caller
/// that walks it.
#[doc(hidden)]
pub struct NativeEntryPoint {
    /// The name the `REXX` package exports the entry point under, spelled as
    /// the table spells it. The lookup that matches it is caseless.
    pub entry: &'static str,
    /// The family it belongs to, lower case: the interpreter subsystem that
    /// defines it.
    pub family: &'static str,
    /// The label of the owner that owes this entry point a body, as its
    /// refusal prints it, or `None` for one this crate runs, which every
    /// entry point of the registry is.
    pub owner: Option<&'static str>,
    /// Whether this crate runs the entry point rather than refusing a send to
    /// it, which it does for every entry point of the registry.
    pub implemented: bool,
}

/// Every entry point a `::METHOD ... EXTERNAL 'LIBRARY REXX name'` can bind
/// to. See [`NativeEntryPoint`].
#[doc(hidden)]
pub fn native_entry_points() -> Vec<NativeEntryPoint> {
    dispatch::native::entry_points().collect()
}

/// Every body [`render_ir`] compiles, in source order, each with the name it is
/// printed under.
fn ir_bodies(
    program: &correxxt_parse::Program,
) -> Vec<(&correxxt_parse::CodeBody, String, BodyKind)> {
    use correxxt_parse::DirectiveKind;

    let mut out = vec![(&program.main, "main".to_string(), BodyKind::Plain)];
    for directive in &program.directives {
        let (body, what, kind) = match &directive.kind {
            DirectiveKind::Method(method) => (method.body.as_ref(), "::METHOD", BodyKind::Method),
            DirectiveKind::Attribute(attribute) => {
                (attribute.body.as_ref(), "::ATTRIBUTE", BodyKind::Method)
            }
            DirectiveKind::Routine(routine) => {
                (routine.body.as_ref(), "::ROUTINE", BodyKind::Plain)
            }
            DirectiveKind::Annotate(_)
            | DirectiveKind::Class(_)
            | DirectiveKind::Constant(_)
            | DirectiveKind::Options(_)
            | DirectiveKind::Requires(_)
            | DirectiveKind::Resource(_) => (None, "", BodyKind::Plain),
        };
        if let Some(body) = body {
            out.push((body, what.to_string(), kind));
        }
    }
    out
}

/// Reports what a body run after the main one failed with: a refusal on its
/// own line and in the exit status, a condition as its traceback; the status
/// stays the main body's otherwise.
fn report_late_failures(
    interp: &mut Interp,
    failures: Vec<(Failure, Vec<FailureSite>)>,
    path: &[u8],
    exit_code: &mut i32,
) {
    for (failure, sites) in failures {
        match failure {
            // A started activity answers `Ok` for this variant, exactly as a
            // send does; the arm is what makes this match exhaustive and
            // nothing else.
            Failure::Exited(_) => {}
            // The guard below the `UNINIT` sweep is what reports this, for
            // the reason the main body's own arm gives.
            Failure::Deadline => {}
            Failure::Loud(loud) => {
                interp
                    .trace
                    .extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
                *exit_code = NOT_IMPLEMENTED_EXIT;
            }
            Failure::Slice => {
                let loud = Loud::scheduler_inconsistency("a slice outside a root driver");
                interp
                    .trace
                    .extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
                *exit_code = NOT_IMPLEMENTED_EXIT;
            }
            Failure::Raised(raised) => {
                // An empty stack names no program or line, as for the main
                // body (`Raised::report_lines`).
                let site = ClauseSite {
                    path,
                    sites: &sites,
                };
                let raised = raised.uncaught();
                // No spec example reaches this arm: no probe found a body run
                // after the main one whose condition got here with a trace
                // destination that refuses a report line, so switching to
                // stdout after a refusal (`r[env.objects.error.report]`) is
                // covered only at the started-activity site.
                interp.write_trace_report_lines(&raised.report_lines(&site));
            }
        }
    }
}

/// Runs `body` on a thread with `INTERPRETER_STACK_BYTES` of stack.
fn on_interpreter_thread<T: Send + 'static>(
    body: impl FnOnce() -> (T, Option<Interp>) + Send + 'static,
) -> T {
    on_thread_of(INTERPRETER_STACK_BYTES, body)
}

/// Runs `body` on a thread with `stack` bytes of stack and answers its
/// outcome as soon as it has one. An interpreter `body` hands back still has
/// calls in flight: it stays on that thread, serving them, and is dropped
/// once they have ended ([`Interp::wind_down`]), while the caller goes on.
fn on_thread_of<T: Send + 'static>(
    stack: usize,
    body: impl FnOnce() -> (T, Option<Interp>) + Send + 'static,
) -> T {
    let (deliver, delivered) = std::sync::mpsc::channel();
    #[cfg(test)]
    let family = libraries::round_gate::family();
    let interpreter = std::thread::Builder::new()
        .name("rexx-interp".to_string())
        .stack_size(stack)
        .spawn(move || {
            #[cfg(test)]
            libraries::round_gate::started_by(family);
            signal::receive();
            let (outcome, kept) = body();
            let _ = deliver.send(outcome);
            free_ended();
            if let Some(interp) = kept {
                interp.wind_down();
            }
        })
        .expect("spawning the interpreter thread");
    match delivered.recv() {
        Ok(outcome) => outcome,
        Err(_) => match interpreter.join() {
            Err(panic) => std::panic::resume_unwind(panic),
            Ok(()) => unreachable!("the interpreter thread ended without an outcome"),
        },
    }
}

/// [`execute_on`] on a thread whose stack size is not known.
#[cfg(test)]
fn execute(
    path: &str,
    text: Vec<u8>,
    collect_every_alloc: bool,
    invocation: Invocation,
) -> Outcome {
    execute_on(path.as_bytes(), text, collect_every_alloc, invocation, None)
}

/// What a program that does not parse produces: the standard error report,
/// its clause the only traceback line, and nothing else runs.
fn parse_failure_outcome(path: &[u8], rejected: &correxxt_parse::Rejected) -> Outcome {
    let line = rejected.error.line(&rejected.source);
    let (raised, text) = Raised::parse_failure(&rejected.error, &rejected.source, line);
    let sites = [FailureSite::Clause {
        line,
        text,
        indent: 0,
    }];
    let stderr = raised.report(&ClauseSite {
        path,
        sites: &sites,
    });
    Outcome {
        error: Some(i32::from(raised.number)),
        ..Outcome::new(raised.exit_code(), Vec::new(), stderr)
    }
}

/// A simulated run refused before it starts, as the `rexx` command refuses a
/// `REXX_SWITCH_MODE` it cannot read: `message` on standard error, status 2.
fn switch_mode_refused(message: &str) -> Outcome {
    Outcome::new(
        2,
        Vec::new(),
        format!("rexx: REXX_SWITCH_MODE: {message}\n").into_bytes(),
    )
}

/// The outcome of a program file whose image cannot be restored: the
/// condition displayed with no position, as a failure to start.
#[cold]
#[inline(never)]
fn unrestorable_outcome(raised: Raised) -> Outcome {
    let number = i32::from(raised.number);
    let (stderr, exit_code) = launcher::positionless(raised);
    Outcome {
        error: Some(number),
        ..Outcome::new(exit_code, Vec::new(), stderr)
    }
}

/// What `execute_as` does with the program it parses.
#[derive(Copy, Clone)]
enum Entry<'a> {
    /// Runs it.
    Run,
    /// Runs it with `Heap::collect` after every allocation.
    CollectEveryAlloc,
    /// Translates it and runs none of it.
    Translate(Option<&'a std::cell::Cell<correxxt_parse::RequiredLanguageLevel>>),
}

/// Everything that happens on the interpreter thread: parse, run, report.
/// `stack` is the thread's stack size, where known.
#[cfg(test)]
fn execute_on(
    path: &[u8],
    text: Vec<u8>,
    collect_every_alloc: bool,
    invocation: Invocation,
    stack: Option<usize>,
) -> Outcome {
    let entry = if collect_every_alloc {
        Entry::CollectEveryAlloc
    } else {
        Entry::Run
    };
    execute_as(path, text, entry, invocation, stack)
}

/// [`execute_on`] for any [`Entry`]; an interpreter left with calls in
/// flight serves them on this thread before this returns.
#[cfg(test)]
fn execute_as(
    path: &[u8],
    text: Vec<u8>,
    entry: Entry<'_>,
    invocation: Invocation,
    stack: Option<usize>,
) -> Outcome {
    let (outcome, kept) = execute_kept(path, text, entry, invocation, stack);
    free_ended();
    if let Some(interp) = kept {
        interp.wind_down();
    }
    outcome
}

/// `execute_as`, answering the interpreter with the outcome where a call is
/// still in flight: a pool thread still running a call ends it under the
/// baton, through this interpreter's state, which therefore outlives the
/// run until [`Interp::wind_down`] has served that end.
fn execute_kept(
    path: &[u8],
    text: Vec<u8>,
    entry: Entry<'_>,
    invocation: Invocation,
    stack: Option<usize>,
) -> (Outcome, Option<Interp>) {
    let probe = 0u8;
    let base = (&raw const probe).addr();
    // `rexxc` translates its input as source, an image included: `rexxc`
    // answers 13.1 at the `@` of a `.rxo` it is given.
    let source = if matches!(entry, Entry::Translate(_)) {
        correxxt_parse::ProgramSource::new(text, correxxt_parse::SourceKind::Program)
    } else {
        match compiled::program_source(text, path) {
            Ok(source) => source,
            Err(raised) => return (unrestorable_outcome(raised), None),
        }
    };
    // A rejected source that passed an `EXTERNAL`'s resolution point needs an
    // interpreter to resolve it in, which `Interp::raise_parse_failure` does.
    let parsed = if let Entry::Translate(Some(required_level)) = entry {
        correxxt_parse::program_from_with_language_level(source).map(|(program, level)| {
            required_level.set(level);
            program
        })
    } else {
        correxxt_parse::program_from(source)
    };
    let program = match parsed {
        Ok(program) => Ok(program),
        Err(rejected) if rejected.binds.is_empty() => {
            return (parse_failure_outcome(path, &rejected), None);
        }
        Err(rejected) => Err(rejected),
    };

    let mut interp = Interp::new();
    if let Some(stack) = stack {
        interp.measure_stack(base, stack);
    }
    interp.program_path = path.to_vec();
    if matches!(entry, Entry::CollectEveryAlloc) {
        interp.enable_stress_collect();
    }
    // The command line is the top-level program's caller, so what it supplied
    // goes into the same `call_context` a `CALL` fills -- see that field's own
    // doc for what reads it and for the three measured invocations that tell
    // "no argument" from "one empty argument" apart.
    interp.activity.call_context.name = Rc::from(path);
    let parts = invocation.into_parts();
    interp
        .roots
        .activity_mut()
        .set_frame_block(parts.frame_block);
    let (argument, deadline, switch_mode) = (parts.argument, parts.deadline, parts.switch_mode);
    let (arguments, start, address) = (parts.arguments, parts.start, parts.address);
    let exits = parts.exits;
    // Reachable by `RexxSetHalt` and `RexxSetTrace` through either thread while it runs.
    interp.trace_switchable = parts.classic_thread.is_some();
    let _classic = parts.classic_thread.map(|caller| {
        embedding::ClassicRun::register([caller, signal::current_thread()], interp.timer.inbox())
    });
    // The host's native code may end a wait nothing in the program can.
    if parts.hosted {
        interp.note_outside_host();
    }
    interp.input = Input::new(parts.input);
    interp.standard_transient = parts.standard_transient;
    if let Some(sinks) = &parts.sinks {
        interp.set_buffering(sinks.stdout_terminal, sinks.unbuffered);
    }
    interp.sinks = parts.sinks;
    interp.command_words = parts.words;
    interp.command_words_base = parts.words_base;
    let default_options = parts.default_options;
    if let Some(directory) = parts.directory {
        interp.cwd = directory;
    }
    if let Some(environment) = parts.environment {
        interp.adopt_environment(environment);
    }
    // A seed the environment names is recorded in the simulation's own
    // configuration, so that its trace header and report name it.
    let mut switch_mode = switch_mode;
    if let Some(SwitchMode::Sim(config)) = &mut switch_mode
        && let Ok(Some(seed)) = named_hash_seed(&interp.env)
    {
        config.knobs.hash = Some(seed);
    }
    // So is the handle key, where a replay could not make it again; it is
    // set below, before the bootstrap mints the first handles.
    let sim_key = match &mut switch_mode {
        Some(SwitchMode::Sim(config)) => match sim::reserve_handle_key(config) {
            Ok(live) => Some(live),
            Err(refusal) => return (switch_mode_refused(&refusal), None),
        },
        _ => None,
    };
    let sim_config = match &switch_mode {
        Some(SwitchMode::Sim(config)) => Some(config),
        _ => None,
    };
    // Before the bootstrap, which hashes the first strings: a store holds
    // hashes made under the seed of its time, so the seed never changes once
    // one is made.
    interp.hash_seed = hash_seed_of(&interp.env, sim_config);
    interp.warn_of_refused_hash_seed();
    // Before the bootstrap too, which mints the first handles: a simulated
    // run's handles follow its seed.
    if let Some(live) = sim_key {
        interp.set_handle_key(live.key());
        interp.sim_key = Some(live);
    }
    interp.set_heap_limit(parts.heap_limit);
    // Armed here rather than in `Interp::new`, and after the parse, so that
    // what it bounds is the running of this program. `Interp::bootstrap_library`
    // below runs clauses of its own and is inside the bound, which is what a
    // caller asking for a bounded run wants: a bootstrap that did not finish
    // is a run that did not finish.
    interp.deadline = deadline.map(crate::clause::Deadline::starting_now);
    // **The library bootstrap runs before the command line's own program is
    // installed or run, and before its argument string exists.** The program
    // has already been *parsed* above, which is where a syntax error is
    // reported from and is why that report does not wait on this. The
    // library's classes have to be
    // in `.environment` by the time the program's first clause runs --
    // `Interp::bootstrap_library` carries why that is at start rather than on
    // demand -- and running it first leaves nothing of this program's to keep
    // reachable across the allocation it does.
    let result = interp.bootstrap_library().and_then(|()| {
        if let Some(arguments) = &arguments {
            let mut values = Vec::with_capacity(arguments.len());
            for argument in arguments {
                values.push(argument.as_deref().map(|bytes| {
                    let value = interp.text(bytes);
                    // Rooted as the one argument below is.
                    interp.roots.activity_mut().push_temp(value);
                    value
                }));
            }
            interp.activity.call_context.arguments = Rc::from(values);
        } else if let Some(argument) = argument {
            let value = interp.text(&argument);
            // Rooted with a `push_temp` taken before `run`, which is what makes it
            // outlive every clause: `Op::Clause`'s region truncates the
            // temporaries stack back to a watermark it takes on entry, and every
            // such watermark sits above this push. `call_context` itself is not
            // walked by the collector, so without this the value is unreachable
            // the first time anything allocates.
            interp.roots.activity_mut().push_temp(value);
            interp.activity.call_context.arguments = Rc::from(&[Some(value)][..]);
        }
        if let Some((directive, count)) = default_options {
            interp.send_default_options(&directive, count)?;
        }
        if !exits.is_empty() {
            interp.install_exits(&exits, &[], false);
        }
        // After the bootstrap, so `SwitchMode::AtClause` counts this program's
        // clauses alone.
        if let Some(mode) = switch_mode {
            interp.set_switch_mode(mode);
        }
        match (entry, program) {
            (_, Err(rejected)) => Err(interp.raise_parse_failure(&rejected, None)),
            (Entry::Translate(_), Ok(program)) => interp.translate(program),
            (Entry::Run | Entry::CollectEveryAlloc, Ok(program)) => {
                interp.run_as_started(program, start, address)
            }
        }
    });
    // The whole echo stack, innermost first: the levels `seal_site_level`
    // already closed, then the level that was still unwinding when the
    // condition reached the top. See `Activity::failure_sites` for why the two
    // are separate fields, and `Raised::report` for what the order means.
    let mut failure_sites = std::mem::take(&mut interp.activity.failure_sites);
    failure_sites.extend(interp.activity.failure_site.take());
    if let Err(Failure::Raised(raised)) = &result {
        interp.show_kept_traceback(&mut failure_sites, raised);
    }
    interp.activity.traceback_object = None;
    // `exit_code_for` needs `&mut interp` (`to_number` fills a lazy cache),
    // so this has to run before `interp.trace`/`interp.out` move out of
    // `interp` below -- a partial move of one field ends `interp`'s usability
    // as a whole value, and every other call above this one only reads or
    // takes a single field, never the whole struct.
    let refused_main = matches!(result, Err(Failure::Loud(_) | Failure::Slice));
    let error = match &result {
        Err(Failure::Raised(raised)) => Some(i32::from(raised.uncaught().number)),
        _ => None,
    };
    let returned = match &result {
        Ok(Some(value)) | Err(Failure::Exited(Some(value))) => {
            interp.string_value_text(*value).ok()
        }
        _ => None,
    };
    let mut exit_code = match result {
        // `Failure::Exited` is not a failure -- it is `EXIT` (or falling off
        // the routine's own end) reached through `NodeKind::Call`'s
        // expression form, tunnelled here through `Err`/`?` only because a
        // function call's value has no `Flow` to carry it through instead
        // (`Failure::Exited`'s own doc, `error.rs`, has the full argument).
        // Treated exactly like an ordinary `Ok(value)`: same exit-code rule,
        // no stderr report, because it is not one.
        Ok(value) | Err(Failure::Exited(value)) => interp.exit_code_for(value),
        Err(Failure::Loud(loud)) => {
            interp
                .trace
                .extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
            NOT_IMPLEMENTED_EXIT
        }
        Err(Failure::Slice) => {
            let loud = Loud::scheduler_inconsistency("a slice outside a root driver");
            interp
                .trace
                .extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
            NOT_IMPLEMENTED_EXIT
        }
        Err(Failure::Raised(raised)) => {
            // `run_activation` records the site on the way out. An empty
            // stack, as for a main program whose body is past a width of its
            // compiled form (`docs/design/expressions.md`, "Where Error 5 is
            // raised"), names no program or line.
            let site = ClauseSite {
                path,
                sites: &failure_sites,
            };
            let raised = raised.uncaught();
            interp.write_trace_report_lines(&raised.report_lines(&site));
            raised.exit_code()
        }
        // No report and no status here: the run may still have activities
        // and `UNINIT`s to abandon, and the one place that says a deadline
        // fired is the guard below them.
        Err(Failure::Deadline) => 0,
    };

    // Main's dispatch has ended.
    let mut refused = interp.run_ready_uninits();

    // Termination waits for every activity; a refusal in main ends the run
    // without the wait.
    let started = if refused_main {
        interp.take_late_failures()
    } else {
        interp.run_started_to_end()
    };
    report_late_failures(&mut interp, started, path, &mut exit_code);

    // The last-chance uninit pass, reached from interpreter termination --
    // after everything the program and its activities do, and reached whatever
    // the program's own outcome was. For example, a program whose main body
    // raises 42.3 still prints its class `UNINIT` and exits 214, and one ending
    // `exit 7` prints it and exits 7. An activity those `UNINIT`s start is not
    // waited for.
    refused.extend(interp.terminate());
    refused.extend(interp.sim_finish());
    for loud in refused {
        interp
            .trace
            .extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
        exit_code = NOT_IMPLEMENTED_EXIT;
    }

    // **The one place a deadline becomes an answer**, below everything that
    // runs clauses, so that a run abandoned part-way cannot report the status
    // its main body happened to reach. It is here rather than in the three arms
    // above because one of the paths between them discards failures on purpose:
    // `Interp::run_one_uninit` throws away a raised condition and an `EXIT`
    // because the dispatcher does, and a deadline reaching it would otherwise
    // vanish. `Interp::deadline_expired` reads the flag the check itself set,
    // not the clock, so a run that finished inside its bound is untouched
    // however narrow the margin was.
    if interp.deadline_expired() {
        interp.trace.extend_from_slice(DEADLINE_REPORT);
        exit_code = DEADLINE_EXIT;
    }

    // Read after the activities above, so a collection or a refused chunk
    // inside one is counted: `run_program_collect_every_alloc` decides that its
    // mode ran from `collections`.
    let stack = interp.stack_span();
    let collections = interp.heap.collections_performed() - interp.collections_before_program;
    let chunks_refused = interp.chunks_refused;
    #[cfg(test)]
    crate::dispatch::library::note_callback_takes(interp.baton.takes());
    #[cfg(test)]
    crate::timer::note_busy_claims(interp.baton.busy_claims());
    #[cfg(test)]
    crate::scheduler::note_abandoned_held(&interp.activities);

    let outcome = Outcome {
        exit_code,
        result: returned,
        error,
        stdout: std::mem::take(&mut interp.out),
        stderr: std::mem::take(&mut interp.trace),
        stack,
        collections,
        #[cfg(test)]
        peak_body_bytes: interp.heap.peak_body_bytes(),
        #[cfg(test)]
        failure_level_roots: interp.failure_level_roots,
        chunks_refused,
        sim: interp.sim_report(),
        #[cfg(feature = "pinning")]
        pinning: interp.pinning.take(&interp.activity.pins),
        #[cfg(feature = "sharing")]
        sharing: {
            let [bootstrap, program] = interp.heap.sharing_counts();
            SharingReport { bootstrap, program }
        },
    };
    #[cfg(test)]
    if let Some(inspect) = AT_RUN_END.with(|hook| hook.borrow_mut().take()) {
        inspect(&mut interp);
    }
    if interp.activities.in_flight() {
        return (outcome, Some(interp));
    }
    let ballast = Ballast {
        _object_model: interp.object_model.take(),
        _programs: std::mem::take(&mut interp.programs),
    };
    drop(interp);
    ENDED.with(|ended| *ended.borrow_mut() = Some(ballast));
    (outcome, None)
}

/// What only takes memory of an interpreter that has ended: its class model
/// and its parsed programs, which are most of the time a short run takes to
/// free. Everything else of the interpreter, which closes files and libraries,
/// is dropped before its outcome is answered.
struct Ballast {
    _object_model: Option<dispatch::ObjectModel>,
    _programs: plan::Programs,
}

thread_local! {
    /// The [`Ballast`] of the last interpreter to end on this thread with nothing
    /// in flight, freed once its outcome has been delivered, or when the next one
    /// ends here.
    static ENDED: std::cell::RefCell<Option<Ballast>> = const { std::cell::RefCell::new(None) };
}

/// Frees the [`Ballast`] this thread holds, if any.
fn free_ended() {
    let ballast = ENDED.with(|ended| ended.borrow_mut().take());
    drop(ballast);
}

/// The program an embedding instance's root activity runs: the native call
/// it waits in, which the thread that created the instance acts as until
/// `Terminate`. A halt that finds it running is taken quietly.
const INSTANCE_ROOT: &[u8] = b"signal on halt name done\n\
call WAIT\n\
done:\n\
exit\n\
::routine WAIT external 'LIBRARY REXXEMBEDDING WAIT'\n";

/// The name the root program's library is registered under.
const INSTANCE_LIBRARY: &[u8] = b"REXXEMBEDDING";

/// Everything an embedding instance's interpreter thread does: the
/// interpreter is built and bootstrapped, `options` applied, `started` told
/// the root thread context, the instance and the inbox, and the root activity waits in a
/// native call that leaves the driver free to serve the attached threads'
/// callbacks; once it returns, the run ends as a program's does.
pub(crate) fn run_instance(
    options: embedding::InstanceOptions,
    started: Box<dyn FnOnce(usize, usize, crate::sync::Arc<timer::Inbox<timer::Posted>>) + Send>,
) -> (Outcome, Option<Interp>) {
    use correxxt_api::callbacks::Surface as _;
    let probe = 0u8;
    let base = (&raw const probe).addr();
    let program = correxxt_parse::program_from(correxxt_parse::ProgramSource::new(
        INSTANCE_ROOT.to_vec(),
        correxxt_parse::SourceKind::Program,
    ))
    .unwrap_or_else(|_| panic!("the instance's root program parses"));
    let mut interp = Interp::new();
    // Only `RexxCreateInterpreter` creates an instance, for a host that holds
    // it and may attach a thread at any time (Deviation 20).
    interp.note_outside_host();
    interp.measure_stack(base, INTERPRETER_STACK_BYTES);
    interp.program_path = b"RexxCreateInterpreter".to_vec();
    interp.activity.call_context.name = Rc::from(&b"RexxCreateInterpreter"[..]);
    interp.input = Input::new(ProgramInput::Stdin);
    let stdout_terminal = std::io::IsTerminal::is_terminal(&std::io::stdout());
    let unbuffered = unbuffered_requested();
    interp.set_buffering(stdout_terminal, unbuffered);
    // After what the embedding C program wrote through stdio, in that order.
    interp.sinks = Some(Sinks {
        stdout: Box::new(|bytes| {
            use std::io::Write;
            signal::flush_c_streams();
            let mut stdout = std::io::stdout();
            stdout.write_all(bytes).and_then(|()| stdout.flush())
        }),
        stderr: Box::new(|bytes| {
            use std::io::Write;
            signal::flush_c_streams();
            std::io::stderr().write_all(bytes)
        }),
        stdout_terminal,
        unbuffered,
        own_descriptors: true,
    });
    interp.warn_of_refused_hash_seed();
    interp.set_heap_limit(None);
    let result = interp.bootstrap_library().and_then(|()| {
        interp.default_address = options.initial_address.as_deref().map(Rc::from);
        interp.call_search = require::Instance {
            path: options.external_call_path,
            extensions: options.external_call_extensions,
        };
        for (name, handler) in options.command_handlers {
            interp.add_command_handler(&name, handler.into_inner());
        }
        for (name, registered) in options.registered_environments {
            interp
                .subcom_aliases
                .insert(name.to_ascii_uppercase(), registered);
        }
        for (name, package) in options.registered_libraries {
            let library = package.into_library(&String::from_utf8_lossy(&name));
            interp.register_library(&name, library);
        }
        for library in &options.load_libraries {
            interp.load_library(library);
        }
        interp.install_exits(&options.registered_exits, &options.context_exits, true);
        let library = correxxt_api::load::embedding_library(embedding::wait_in_root);
        interp.register_library(INSTANCE_LIBRARY, Ok(Some(library)));
        let thread = interp.thread_context();
        thread.keep();
        thread.set_application_data(options.application_data);
        started(
            thread.address(),
            thread.instance_address(),
            interp.timer.inbox(),
        );
        interp.leave_next_native = true;
        let program = Rc::new(program);
        let program_id = interp.load_program(Rc::clone(&program));
        interp.instance_root = Some(program_id);
        interp.run_loaded(program, program_id, CallType::Command, None, None)
    });
    let mut stderr = Vec::new();
    if let Err(Failure::Loud(loud)) = &result {
        stderr.extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
    }
    let mut refused = interp.run_ready_uninits();
    let late = interp.run_started_to_end();
    report_late_failures(&mut interp, late, b"RexxCreateInterpreter", &mut 0);
    refused.extend(interp.terminate());
    for loud in refused {
        stderr.extend_from_slice(format!("correxxt: {}\n", loud.message).as_bytes());
    }
    let mut trace = std::mem::take(&mut interp.trace);
    trace.extend(stderr);
    let outcome = Outcome {
        exit_code: 0,
        result: None,
        error: None,
        stdout: std::mem::take(&mut interp.out),
        stderr: trace,
        stack: interp.stack_span(),
        collections: 0,
        #[cfg(test)]
        peak_body_bytes: 0,
        #[cfg(test)]
        failure_level_roots: 0,
        chunks_refused: 0,
        sim: None,
        #[cfg(feature = "pinning")]
        pinning: PinReport::default(),
        #[cfg(feature = "sharing")]
        sharing: SharingReport::default(),
    };
    let kept = interp.activities.in_flight().then_some(interp);
    (outcome, kept)
}

#[cfg(test)]
mod library_shape;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod test_process;
