//! Native calls and commands on the interpreter's pool threads, over
//! routines this test defines.

use std::sync::{Condvar, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use correxxt_api::layout::{RexxCallContext_, ValueDescriptor};
use correxxt_api::values::{ARGUMENT_TERMINATOR, code};

use crate::{Invocation, Outcome};

/// A routine that answers nothing.
static SIGNATURE: [u16; 2] = [code::REXX_OBJECT_PTR, ARGUMENT_TERMINATOR];

/// Two calls meeting: how many are here, met and gave up.
struct Meeting {
    counts: Mutex<(usize, usize, usize)>,
    arrived: Condvar,
}

impl Meeting {
    const fn new() -> Meeting {
        Meeting {
            counts: Mutex::new((0, 0, 0)),
            arrived: Condvar::new(),
        }
    }

    fn reset(&self) {
        *self.counts.lock().expect("unpoisoned") = (0, 0, 0);
    }

    /// Arrives, and waits up to `patience` for a second call to be here.
    fn arrive(&self, patience: Duration) {
        let mut counts = self.counts.lock().expect("unpoisoned");
        counts.0 += 1;
        self.arrived.notify_all();
        let end = Instant::now() + patience;
        while counts.0 < 2 {
            let now = Instant::now();
            if now >= end {
                counts.0 -= 1;
                counts.2 += 1;
                return;
            }
            counts = self
                .arrived
                .wait_timeout(counts, end - now)
                .expect("unpoisoned")
                .0;
        }
        counts.1 += 1;
    }

    /// How many met and how many gave up.
    fn outcome(&self) -> (usize, usize) {
        let counts = self.counts.lock().expect("unpoisoned");
        (counts.1, counts.2)
    }
}

static MEETINGS: [Meeting; 5] = [
    Meeting::new(),
    Meeting::new(),
    Meeting::new(),
    Meeting::new(),
    Meeting::new(),
];

/// How long the meeting in each slot waits for its second call.
const PATIENCE: [Duration; 5] = [
    Duration::from_secs(10),
    Duration::from_millis(300),
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(5),
];

extern "C-unwind" fn meet<const SLOT: usize>(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    MEETINGS[SLOT].arrive(PATIENCE[SLOT]);
    std::ptr::null_mut()
}

/// The threads [`nap`] and [`here`] ran on.
#[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
static THREADS: Mutex<Vec<(&str, ThreadId)>> = Mutex::new(Vec::new());

/// Sleeps a fifth of a second.
extern "C-unwind" fn nap(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    THREADS
        .lock()
        .expect("unpoisoned")
        .push(("nap", std::thread::current().id()));
    std::thread::sleep(Duration::from_millis(200));
    std::ptr::null_mut()
}

extern "C-unwind" fn here(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    THREADS
        .lock()
        .expect("unpoisoned")
        .push(("here", std::thread::current().id()));
    std::ptr::null_mut()
}

/// The threads [`note`] and [`fill_stack`] ran on. Only one test calls these,
/// so another one in the same process does not write here.
#[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
static DEEPEST: Mutex<Vec<(&str, ThreadId)>> = Mutex::new(Vec::new());

/// Notes the thread it runs on.
extern "C-unwind" fn note(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    DEEPEST
        .lock()
        .expect("unpoisoned")
        .push(("note", std::thread::current().id()));
    std::ptr::null_mut()
}

/// The stack that [`fill_stack`] uses: half of what a pool thread keeps free
/// ([`crate::scheduler::POOL_STACK_MARGIN`]).
const FILLED: usize = 1024 * 1024;

/// Uses [`FILLED`] bytes of stack a kibibyte at a time, as a deep recursion in C does.
extern "C-unwind" fn fill_stack(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    /// Fills the levels below, and answers how many there are.
    #[inline(never)]
    fn walk(levels: usize) -> usize {
        let level = std::hint::black_box([1_u8; 1024]);
        let below = if levels == 0 { 0 } else { walk(levels - 1) };
        below + usize::from(std::hint::black_box(&level)[levels % 1024])
    }
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    DEEPEST
        .lock()
        .expect("unpoisoned")
        .push(("fill", std::thread::current().id()));
    assert_eq!(walk(FILLED / 1024), FILLED / 1024 + 1);
    std::ptr::null_mut()
}

fn library() -> correxxt_api::load::Library {
    correxxt_api::load::routines_only(&[
        ("MEET", meet::<0>),
        ("MEETBRIEFLY", meet::<1>),
        ("MEETATFULLPOOL", meet::<2>),
        ("MEETNESTED", meet::<3>),
        ("MEETAGAIN", meet::<4>),
        ("AWAITTHENSEND", correxxt_api::load::await_then_send),
        ("NAP", nap),
        ("HERE", here),
        ("FILLSTACK", fill_stack),
        ("NOTE", note),
        ("SENDTHENAWAIT", correxxt_api::load::send_then_await),
        ("AWAITSENDTWICE", correxxt_api::load::await_send_twice),
        ("SIGNALAWAITSEND", correxxt_api::load::signal_await_send),
        ("AWAITFILE", correxxt_api::load::await_file_briefly),
        ("NAPSIGNALAWAIT", correxxt_api::load::nap_signal_await),
        ("AWAITATTACHSEND", correxxt_api::load::await_attach_send),
        ("NAPASK", correxxt_api::load::nap_ask),
        ("REQUEST", correxxt_api::load::request),
        ("BOOM", boom),
        ("BOOMMARKED", boom_marked),
    ])
}

/// Panics with the payload [`crate::scheduler::pool::MARKED_PANIC`], whose
/// unwinding the pool thread marks in the file a test names.
extern "C-unwind" fn boom_marked(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    std::panic::panic_any(crate::scheduler::pool::MARKED_PANIC);
}

extern "C-unwind" fn boom(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    panic!("a native panicked");
}

/// The pool a run gets, where a test sets it, and whether it stops at its
/// bound, the run's deadline, the
/// library offered, by name, the interpreter thread's stack, the file
/// [`crate::set_panic_at_call_end`] names, and whether
/// [`crate::set_fail_native_wait`] is set.
pub(super) struct Shape {
    pub(super) stack: Option<usize>,
    pub(super) bound: Option<usize>,
    pub(super) fixed: bool,
    /// How many reservations the pool refuses first, as where the system refuses a thread.
    pub(super) refusals: usize,
    /// How many strands may be set aside, where not the pool's own bound.
    pub(super) strands: Option<usize>,
    /// How long a callback is held back for want of room, where not the pool's own time.
    pub(super) room_wait: Option<Duration>,
    pub(super) deadline: Duration,
    pub(super) library: (&'static [u8], fn() -> correxxt_api::load::Library),
    pub(super) interpreter_stack: usize,
    pub(super) panic_at_call_end: Option<std::path::PathBuf>,
    pub(super) fail_native_wait: bool,
    pub(super) switch: Option<crate::SwitchMode>,
    /// Never serve a held recall of a callback of a blocked call of the interpreter's thread.
    pub(super) hold_call_recalls: bool,
    /// A file main's vacated call writes once it posts a recall for a vacancy out of force.
    pub(super) recall_posted: Option<std::path::PathBuf>,
}

pub(super) const SHAPE: Shape = Shape {
    stack: None,
    bound: None,
    fixed: false,
    refusals: 0,
    strands: None,
    room_wait: None,
    deadline: Duration::from_secs(60),
    library: (b"pooltest", library),
    interpreter_stack: crate::INTERPRETER_STACK_BYTES,
    panic_at_call_end: None,
    fail_native_wait: false,
    switch: None,
    hold_call_recalls: false,
    recall_posted: None,
};

/// A run: its outcome, its driver exits, the pool threads it spawned beyond
/// the bound, the interpreter's thread, how many times a callback took the
/// baton, and how many abandoned calls' frames it still held at its end.
pub(super) struct Ran {
    pub(super) outcome: Outcome,
    pub(super) exits: u64,
    /// The pool threads the run's pool spawned, from whichever thread reserved them.
    pub(super) spawned: u64,
    /// The vacancies the interpreter's thread had the timer watch.
    pub(super) watched: u64,
    /// How many times the timer found a vacancy of the run's busy.
    pub(super) busy: u64,
    pub(super) beyond: u64,
    pub(super) thread: ThreadId,
    pub(super) takes: u64,
    pub(super) abandoned: usize,
    /// How many times the run held a callback back for want of room.
    pub(super) held_back: u64,
    /// How many recalls a callback of the run withdrew.
    pub(super) withdrawn: u64,
    /// Whether the run's interpreter was dropped once it had served its calls: its pool,
    /// which the interpreter and each pool thread hold, was released within ten seconds of the
    /// run's end. `None` where the run made no pool.
    pub(super) pool_released: Option<bool>,
}

impl Ran {
    pub(super) fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.outcome.stdout).into_owned()
    }

    pub(super) fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.outcome.stderr).into_owned()
    }
}

/// Runs `source` on an interpreter thread of its own, with this module's
/// routines as the library `pooltest`, the test libraries on its library
/// path, and its pool threads given `pool_stack` bytes where that is set.
fn run(source: &str, pool_stack: Option<usize>) -> Ran {
    run_shaped(
        source,
        Shape {
            stack: pool_stack,
            ..SHAPE
        },
    )
    .expect("the run did not panic")
}

/// [`run`] with what `shape` gives, answering whether the interpreter
/// thread panicked.
pub(super) fn run_shaped(source: &str, shape: Shape) -> std::thread::Result<Ran> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/lib");
    let invocation = Invocation::none()
        .with_deadline(shape.deadline)
        .with_environment(vec![
            (
                b"LD_LIBRARY_PATH".to_vec(),
                directory.into_os_string().into_encoded_bytes(),
            ),
            (b"PATH".to_vec(), b"/usr/bin:/bin".to_vec()),
        ]);
    let invocation = match shape.switch {
        Some(mode) => invocation.with_switch_mode(mode),
        None => invocation,
    };
    let text = source.as_bytes().to_vec();
    std::thread::Builder::new()
        .stack_size(shape.interpreter_stack)
        .spawn(move || {
            let (name, library) = shape.library;
            crate::install::offer_library(name, library);
            if let Some(bytes) = shape.stack {
                crate::set_pool_stack(bytes);
            }
            if let Some(threads) = shape.bound {
                crate::set_pool_bound(threads);
            }
            if shape.fixed {
                crate::set_pool_fixed();
            }
            crate::set_pool_refusals(shape.refusals);
            if let Some(strands) = shape.strands {
                crate::set_pool_strands(strands);
            }
            if let Some(wait) = shape.room_wait {
                crate::set_pool_room_wait(wait);
            }
            if let Some(path) = shape.panic_at_call_end {
                crate::set_panic_at_call_end(path);
            }
            if shape.fail_native_wait {
                crate::set_fail_native_wait();
            }
            if shape.hold_call_recalls {
                crate::scheduler::hold_call_recalls();
            }
            if let Some(path) = shape.recall_posted {
                crate::dispatch::library::set_recall_posted(path);
            }
            let outcome = crate::execute_on(
                b"/tmp/pool.rex",
                text,
                false,
                invocation,
                Some(shape.interpreter_stack),
            );
            Ran {
                outcome,
                exits: crate::scheduler::native_exits(),
                spawned: crate::scheduler::threads_spawned(),
                watched: crate::timer::vacancies_watched(),
                busy: crate::timer::busy_claims(),
                beyond: crate::scheduler::threads_beyond_bound(),
                thread: std::thread::current().id(),
                takes: crate::dispatch::library::callback_takes(),
                abandoned: crate::scheduler::abandoned_held(),
                held_back: crate::scheduler::held_back(),
                withdrawn: crate::scheduler::withdrawn(),
                pool_released: pool_released(),
            }
        })
        .expect("the interpreter thread")
        .join()
}

/// Whether the last pool this thread made is released within ten seconds: its threads end on
/// their own once the interpreter has dropped it.
#[expect(clippy::disallowed_methods, reason = "this waits on real pool threads")]
fn pool_released() -> Option<bool> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match crate::scheduler::last_pool_held() {
            Some(true) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(10));
            }
            held => return held.map(|held| !held),
        }
    }
}

const MEETING: &str = "m = .t~new~start('other')\ncall MEET\nsay 'main'\nsay m~result\n\
                       ::requires 'pooltest' LIBRARY\n::class t\n::method other\n  \
                       call MEET\n  return 'other'\n";

/// Two activities each in a native call that waits for the other: the
/// calls run at once on pool threads, so they meet.
#[test]
fn two_native_calls_waiting_for_each_other_meet_on_pool_threads() {
    MEETINGS[0].reset();
    let ran = run(MEETING, None);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main\nother\n");
    assert_eq!(ran.exits, 2);
    assert_eq!(MEETINGS[0].outcome(), (2, 0));
}

/// A native call that returns at once, made under a pinned `INTERPRET`, which pins it, so that it runs
/// with the baton vacated, while another activity's `GC('FORCE')` runs an `UNINIT` that waits
/// for main to set a flag: the call is not served by a thread that would leave main below the
/// `UNINIT` until the method ended, and main sets the flag within the method's wait. The first
/// example of `conc.halt.uninit.runs` with the quick call in main's loop.
// spec: conc.halt.uninit.runs, native.threads.blocking
#[test]
fn a_quick_vacated_call_does_not_bury_its_activity_below_an_uninit() {
    let ran = run(
        ".environment~log = .array~new\n\
         .environment~go = .false\n\
         .environment~started = 0\n\
         x = .blocker~new\n\
         drop x\n\
         m = .worker~new~start('forcer')\n\
         do 600 until .environment~started > 0\n\
           interpret '/*pinned*/ call HERE'\n\
           call syssleep 0.01\n\
         end\n\
         .environment~log~append('main goes on')\n\
         .environment~go = .true\n\
         say m~result\n\
         say .environment~log~makeString('l', '|')\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method forcer unguarded\n\
           do 600 until .environment~started > 0\n\
             call gc 'force'\n\
           end\n\
           .environment~log~append('GC returns')\n\
           return 'worker done'\n\
         ::class blocker\n\
         ::method uninit\n\
           .environment~log~append('uninit starts')\n\
           .environment~started += 1\n\
           do 300 until .environment~go\n\
             call syssleep 0.01\n\
           end\n\
           .environment~log~append('uninit ends')\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(
        ran.stdout(),
        "worker done\nuninit starts|main goes on|uninit ends|GC returns\n"
    );
}

/// As [`a_blocked_vacated_call_goes_on_while_the_uninit_its_server_ran_waits`], with an
/// `UNINIT` that waits for the flag in a loop of clauses with no wait in it: main's thread is
/// handed a turn at the end of the `UNINIT`'s slice.
// spec: native.threads.blocking
#[test]
fn a_blocked_vacated_call_goes_on_while_the_uninit_its_server_ran_loops() {
    let ran = run(
        ".environment~log = .array~new\n\
         .environment~go = .false\n\
         .environment~started = 0\n\
         x = .blocker~new\n\
         drop x\n\
         m = .worker~new~start('forcer')\n\
         interpret '/*pinned*/ call NAP'\n\
         .environment~log~append('main goes on')\n\
         .environment~go = .true\n\
         say m~result\n\
         say .environment~log~makeString('l', '|')\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method forcer unguarded\n\
           do 600 until .environment~started > 0\n\
             call gc 'force'\n\
           end\n\
           .environment~log~append('GC returns')\n\
           return 'worker done'\n\
         ::class blocker\n\
         ::method uninit\n\
           .environment~log~append('uninit starts')\n\
           .environment~started += 1\n\
           do 20000000 until .environment~go\n\
           end\n\
           .environment~log~append('uninit ends')\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(
        ran.stdout(),
        "worker done\nuninit starts|main goes on|uninit ends|GC returns\n"
    );
}

/// A started activity's `NAP`, called inside a pinned `INTERPRET`, outlasts a slice, so a thread runs
/// another activity meanwhile, which waits inside a pinned `INTERPRET` of its own. Once `NAP` has
/// returned its activity goes on and ends, and others take its handle, while that thread still
/// holds the waiting activity's frames: it runs on once the wait is over.
// spec: native.threads.blocking
#[test]
fn the_thread_that_served_a_call_outlives_the_activity_that_made_it() {
    let ran = run(
        ".environment~go = .false\n\
         .environment~waits = .false\n\
         caller = .worker~new~start('caller')\n\
         waiter = .worker~new~start('waiter')\n\
         do 600 until caller~completed\n\
           call syssleep 0.01\n\
         end\n\
         say 'caller ended' .environment~waits\n\
         do 5\n\
           .worker~new~start('nothing')~wait\n\
         end\n\
         .environment~go = .true\n\
         waiter~wait\n\
         say 'end'\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method caller unguarded\n\
           interpret '/*pinned*/ call NAP'\n\
           say 'NAP returned'\n\
         ::method waiter unguarded\n\
           interpret '/*pinned*/ .environment~waits = .true;',\n\
             'do 3000 until .environment~go; call syssleep 0.01; end'\n\
           say 'waiter done'\n\
         ::method nothing unguarded\n\
           return\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(
        ran.stdout(),
        "NAP returned\ncaller ended 1\nwaiter done\nend\n"
    );
}

/// Another thread runs `outer` and, above it, `inner`, each asleep inside a pinned `INTERPRET`, while
/// main's pinned `NAP` outlasts a slice. Main then waits for `outer`, whose sleep ends first, while
/// `inner`'s frames still lie above its own: it goes on once `inner` has.
// spec: native.threads.blocking
#[test]
fn an_activity_woken_below_another_on_a_serving_thread_goes_on_after_it() {
    let ran = run(
        "outer = .worker~new~start('nap', 'outer', 0.5)\n\
         inner = .worker~new~start('nap', 'inner', 0.8)\n\
         interpret '/*pinned*/ call NAP'\n\
         say 'main waits'\n\
         outer~wait\n\
         inner~wait\n\
         say 'end'\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method nap unguarded\n\
           use arg name, seconds\n\
           interpret '/*pinned*/ call syssleep' seconds\n\
           say name\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    let printed = ran.stdout();
    let mut lines: Vec<_> = printed.lines().collect();
    assert_eq!(lines.len(), 4, "{printed}");
    // Which of the two ends first is the server's nesting to say.
    lines[1..3].sort_unstable();
    assert_eq!(lines, ["main waits", "inner", "outer", "end"]);
}

/// Main's sleep, outside any nested construct, lets a started activity run on main's thread, whose
/// `NAP`, called inside a pinned `INTERPRET`, outlasts a slice. Another thread runs main on meanwhile, into
/// a pinned `INTERPRET` of its own. Once `NAP` has returned and the started activity has ended, main's
/// thread finds main ready, whose frames are on the other thread: main goes on there.
// spec: native.threads.blocking
#[test]
fn main_goes_on_where_its_nested_construct_runs() {
    let ran = run(
        ".environment~go = .false\n\
         napper = .worker~new~start('nap')\n\
         call syssleep 0.05\n\
         interpret '/*pinned*/ do 3000 until .environment~go; call syssleep 0.01; end'\n\
         say 'main goes on' .environment~go napper~result\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method nap unguarded\n\
           interpret '/*pinned*/ call NAP'\n\
           .environment~go = .true\n\
           return 'napped'\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main goes on 1 napped\n");
}

/// Two activities install packages that inherit `NUMERIC` settings at once, one a package made
/// from source and one a called program, each of which requires a file that waits and then one
/// that says its `DIGITS`. The first one's wait is `NAP`, which outlasts a slice, so another
/// thread installs the second's package meanwhile, and the first goes on while that one waits:
/// the prologue of each last file starts from the settings of its own package's caller, and the
/// first package's constant sees a level named for that package, as a called program's is not.
// spec: native.threads.blocking
#[test]
fn installs_that_take_turns_keep_their_callers_settings() {
    let directory =
        std::env::temp_dir().join(format!("correxxt-turned-installs-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a directory");
    let at = directory.display();
    for (name, text) in [
        (
            "napper",
            ".environment~napping = .true\ncall NAP\n::requires 'pooltest' LIBRARY\n".to_owned(),
        ),
        (
            "waiter",
            ".environment~waited = .environment~napping\n\
             do 3000 while .environment~wait\n  call syssleep 0.01\nend\n"
                .to_owned(),
        ),
        (
            "nappersays",
            "say 'napper' digits()\n::options numeric inherit\n".to_owned(),
        ),
        (
            "waitersays",
            "say 'waiter' digits()\n::options numeric inherit\n".to_owned(),
        ),
        (
            "waiting",
            format!(
                "::options numeric inherit\n\
                 ::requires '{at}/waiter.rex'\n::requires '{at}/waitersays.rex'\n"
            ),
        ),
    ] {
        std::fs::write(directory.join(format!("{name}.rex")), text).expect("a file");
    }
    let ran = run(
        &format!(
            ".environment~wait = .true\n\
             napper = .worker~new~start('napper')\n\
             waiter = .worker~new~start('waiter')\n\
             napper~wait\n\
             .environment~wait = .false\n\
             waiter~wait\n\
             say 'end' .environment~waited\n\
             ::class worker\n\
             ::method napper unguarded\n\
               numeric digits 4\n\
               package = .package~new('napping', .array~of('::options numeric inherit',,\n\
                 '::requires \"{at}/napper.rex\"', '::requires \"{at}/nappersays.rex\"',,\n\
                 '::class c public', '::constant level (.context~stackframes[2]~name)'))\n\
               say package~findClass('c')~level\n\
             ::method waiter unguarded\n\
               numeric digits 7\n\
               call '{at}/waiting.rex'\n"
        ),
        None,
    );
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "napper 4\nnapping\nwaiter 7\nend 1\n");
}

/// Two activities deliver a trace line at once. The first one's line waits in the `NOTIFY`
/// object, before its destination is sent `LINEOUT`, for `NAP`, which outlasts a slice, so
/// another thread runs the others meanwhile: the second activity, whose line waits in the
/// destination, and one that counts without waiting. The first goes on during that wait and runs
/// clauses for many slices: as its own line has not reached its destination, the count stays as
/// it is until it has.
// spec: native.threads.blocking, instr.trace.delivery.thread
#[test]
fn a_delivery_that_takes_turns_with_another_keeps_the_others_waiting_until_its_lineout() {
    let ran = run(
        ".environment~wait = .true\n\
         .environment~waiting = .false\n\
         .environment~turns = 0\n\
         .environment~worker = .worker\n\
         .traceoutput~destination(.sink~new)\n\
         .traceobject~notify = .watcher~new\n\
         napper = .worker~new~start('napper')\n\
         napper~wait\n\
         .environment~wait = .false\n\
         .environment~waiter~wait\n\
         .traceoutput~destination(.output)\n\
         say .environment~before .environment~during\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method napper unguarded\n\
           trace r\n\
           call napped\n\
           trace off\n\
           return\n\
           napped: return\n\
         ::method waiter unguarded\n\
           trace r\n\
           call waited\n\
           trace off\n\
           return\n\
           waited: return\n\
         ::method counter unguarded\n\
           do while .environment~wait\n\
             .environment~turns += 1\n\
           end\n\
         ::class watcher\n\
         ::method append unguarded\n\
           use arg line\n\
           if pos('call napped', line['TRACELINE']) = 0 then return\n\
           .environment~waiter = .environment~worker~new~start('waiter')\n\
           .environment~worker~new~start('counter')\n\
           call NAP\n\
           .environment~before = .environment~waiting (.environment~turns > 0)\n\
           turns = .environment~turns\n\
           call time 'r'\n\
           do until time('e') > 0.3\n\
           end\n\
           .environment~during = .environment~turns - turns\n\
         ::class sink\n\
         ::method lineout unguarded\n\
           use arg line\n\
           if pos('call waited', line['TRACELINE']) > 0 then do 3000 while .environment~wait\n\
             .environment~waiting = .true\n\
             call syssleep 0.01\n\
           end\n\
           return 0\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "1 1 0\n");
}

/// Main's pinned `NAP` outlasts a slice, so a thread runs the forcer meanwhile, whose
/// `GC('FORCE')` runs an `UNINIT` that waits for main to set a flag. Once `NAP` has returned,
/// main's thread is handed a turn at the `UNINIT`'s next wait, rather than waiting until the
/// `UNINIT` has ended, and sets the flag within the method's wait.
// spec: native.threads.blocking, native.threads.blocking.deviation.235
#[test]
fn a_blocked_vacated_call_goes_on_while_the_uninit_its_server_ran_waits() {
    let ran = run(
        ".environment~log = .array~new\n\
         .environment~go = .false\n\
         .environment~started = 0\n\
         x = .blocker~new\n\
         drop x\n\
         m = .worker~new~start('forcer')\n\
         interpret '/*pinned*/ call NAP'\n\
         .environment~log~append('main goes on')\n\
         .environment~go = .true\n\
         say m~result\n\
         say .environment~log~makeString('l', '|')\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class worker\n\
         ::method forcer unguarded\n\
           do 600 until .environment~started > 0\n\
             call gc 'force'\n\
           end\n\
           .environment~log~append('GC returns')\n\
           return 'worker done'\n\
         ::class blocker\n\
         ::method uninit\n\
           .environment~log~append('uninit starts')\n\
           .environment~started += 1\n\
           do 300 until .environment~go\n\
             call syssleep 0.01\n\
           end\n\
           .environment~log~append('uninit ends')\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(
        ran.stdout(),
        "worker done\nuninit starts|main goes on|uninit ends|GC returns\n"
    );
}

/// A native call that blocks, made by a callback of another native call that runs with the
/// baton vacated: the other activities run while it blocks. Main's pinned `SENDTHENAWAIT` sends
/// `INNER`, which raises a flag and waits in `MEETNESTED` for a started activity that calls it
/// only once it has seen the flag, so the two meet only where that activity runs meanwhile.
// spec: native.threads.blocking
#[test]
fn a_blocking_call_in_a_callback_of_a_vacated_call_runs_the_others() {
    MEETINGS[3].reset();
    let ran = run(
        ".environment~flag = 0\n\
         t = .t~new~start('other')\n\
         interpret \"/*pinned*/ r = SENDTHENAWAIT(.k~new, 'INNER', '/nonexistent/correxxt-nested')\"\n\
         say 'main' r t~result\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class k\n\
         ::method inner\n\
           .environment~flag = 1\n\
           call MEETNESTED\n\
         ::class t\n\
         ::method other\n\
           do until .environment~flag = 1\n\
             call syssleep 0.01\n\
           end\n\
           call MEETNESTED\n\
           return 'other'\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main 0 other\n");
    assert_eq!(MEETINGS[3].outcome(), (2, 0));
}

/// Runs, with at most `strands` strands set aside, a program in which a native call that blocks
/// is made by a callback of main's vacated call. Main's pinned `AWAITTHENSEND` waits for a file a started writer writes, then sends `INNER`, which
/// naps ten times; meanwhile the forcer, which waits for the naps under a guard so that the
/// callback stops neither it nor a wait of its, runs a `GC('FORCE')` whose `UNINIT` waits for
/// `INNER` to set a flag. Answers what it writes, the order of the four events.
fn naps_beside_an_uninit(name: &str, strands: Option<usize>) -> String {
    let path = awaited_file(name);
    let ran = run_shaped(
        &format!(
            ".environment~log = .array~new\n\
             .environment~go = .false\n\
             .environment~w = .w~new\n\
             .environment~started = 0\n\
             x = .blocker~new\n\
             drop x\n\
             m = .worker~new~start('forcer')\n\
             .worker~new~start('writer')\n\
             interpret \"/*pinned*/ call AWAITTHENSEND '{path}', .k~new, 'INNER'\"\n\
             say m~result\n\
             say .environment~log~makeString('l', '|')\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method inner\n\
               .environment~w~raise\n\
               do 10\n\
                 call NAP\n\
               end\n\
               .environment~log~append('inner goes on')\n\
               .environment~go = .true\n\
             ::class worker\n\
             ::method writer unguarded\n\
               call lineout '{path}', 'x'\n\
               call lineout '{path}'\n\
             ::method forcer unguarded\n\
               .environment~w~awaitnap\n\
               do 600 until .environment~started > 0\n\
                 call gc 'force'\n\
               end\n\
               .environment~log~append('GC returns')\n\
               return 'worker done'\n\
             ::class w\n\
             ::method init\n\
               expose napping\n\
               napping = 0\n\
             ::method raise\n\
               expose napping\n\
               napping = 1\n\
             ::method awaitnap\n\
               expose napping\n\
               guard on when napping = 1\n\
             ::class blocker\n\
             ::method uninit\n\
               .environment~log~append('uninit starts')\n\
               .environment~started += 1\n\
               do 300 until .environment~go\n\
                 call syssleep 0.01\n\
               end\n\
               .environment~log~append('uninit ends')\n"
        ),
        Shape { strands, ..SHAPE },
    )
    .expect("the run did not panic");
    let _ = std::fs::remove_file(&path);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    ran.stdout()
}

/// A native call that blocks, made by a callback, has the others run on a thread of its own: once
/// a `NAP` has returned, `INNER` goes on while the `UNINIT` still waits for it.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_blocked_call_in_a_callback_returns_while_an_uninit_runs() {
    assert_eq!(
        naps_beside_an_uninit("callback-beside-uninit", None),
        "worker done\nuninit starts|inner goes on|uninit ends|GC returns\n"
    );
}

/// The exception of Deviation 235, beyond the bound on strands: the thread that lent the baton for
/// the callback serves the vacancy of the callback's call, so `INNER` goes on only when the
/// `UNINIT` has ended, its wait for the flag having run out.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_blocked_call_in_a_callback_its_lender_serves_returns_after_the_uninit() {
    assert_eq!(
        naps_beside_an_uninit("lender-serves-uninit", Some(0)),
        "worker done\nuninit starts|uninit ends|GC returns|inner goes on\n"
    );
}

/// Once the run has ended, an activity whose wait was set aside with its strand stays where it is,
/// as the interpreter has moved from where that strand's frames reach it. A callback served by the
/// main thread waits, so that another thread serves the next one, `KEPT`, which waits too; the
/// first then returns, main fails, and `KEPT` stays set aside. `LATE`, the callback of a call
/// still in flight, posts what `KEPT` waits for and waits, so that its loop finds that one ready.
// spec: native.threads.end
#[test]
fn a_wait_set_aside_as_the_run_ends_does_not_go_on_for_a_later_callback() {
    let (now, late, on) = (
        awaited_file("ends-now"),
        awaited_file("ends-late"),
        awaited_file("ends-went-on"),
    );
    let ran = run(
        &format!(
            ".environment~first = .EventSemaphore~new\n\
             .environment~kept = .EventSemaphore~new\n\
             .environment~waiting = 0\n\
             address system 'echo x > {now}'\n\
             first = .w~new~start('call', '{now}', 'FIRST')\n\
             call waiting 1\n\
             .w~new~start('call', '{now}', 'KEPT')\n\
             call waiting 2\n\
             .w~new~start('call', '{late}', 'LATE')\n\
             .environment~first~post\n\
             first~wait\n\
             address system '(sleep 0.5; echo x > {late}) &'\n\
             call syssleep 0.1\n\
             call SysCreateMutexSem 'named'\n\
             waiting:\n\
               do 500 until .environment~waiting = arg(1)\n\
                 call syssleep 0.01\n\
               end\n\
               return\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class w\n\
             ::method call unguarded\n\
               call AWAITTHENSEND arg(1), .k~new, arg(2)\n\
             ::class k\n\
             ::method first\n\
               .environment~waiting += 1\n\
               .environment~first~wait\n\
             ::method kept\n\
               .environment~waiting += 1\n\
               .environment~kept~wait\n\
               call lineout '{on}', 'went on'\n\
             ::method late\n\
               .environment~kept~post\n\
               call syssleep 0.1\n\
               call lineout '{on}', 'late'\n"
        ),
        None,
    );
    assert_eq!(ran.outcome.exit_code, 120, "{}", ran.stderr());
    let lines = std::fs::read_to_string(&on);
    for path in [now, late, on] {
        let _ = std::fs::remove_file(path);
    }
    assert_eq!(lines.expect("LATE ran"), "late\n");
}

/// A native call that blocks, made by a callback of another native call whose vacancy a thread
/// serves already: the other activities run while it blocks. Main's pinned `AWAITTHENSEND`
/// waits for a file that the started `T` writes, which it does only once a thread serves the
/// call's vacancy, and then sends `INNER`, which raises a flag and waits in `MEETAGAIN` for the
/// started `W`, which waits on the flag under a guard and so runs only while `INNER` blocks.
/// `T` goes on until main is done, so an activity besides `W` is alive as the callback begins.
// spec: native.threads.blocking
#[test]
fn a_blocking_call_in_a_callback_of_a_served_call_runs_the_others() {
    MEETINGS[4].reset();
    let path = awaited_file("served-then-nested");
    let ran = run(
        &format!(
            ".environment~done = 0\n\
             .environment~w = .w~new\n\
             u = .environment~w~start('awaitflag')\n\
             t = .t~new~start('other')\n\
             interpret \"/*pinned*/ call AWAITTHENSEND '{path}', .k~new, 'INNER'\"\n\
             .environment~done = 1\n\
             say 'main' u~result t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method inner\n\
               .environment~w~raise\n\
               call MEETAGAIN\n\
             ::class w\n\
             ::method init\n\
               expose flag\n\
               flag = 0\n\
             ::method raise\n\
               expose flag\n\
               flag = 1\n\
             ::method awaitflag\n\
               expose flag\n\
               guard on when flag = 1\n\
               call MEETAGAIN\n\
               return 'w'\n\
             ::class t\n\
             ::method other\n\
               call lineout '{path}', 'x'\n\
               call lineout '{path}'\n\
               do until .environment~done = 1\n\
                 call syssleep 0.01\n\
               end\n\
               return 't'\n"
        ),
        None,
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main w t\n");
    assert_eq!(MEETINGS[4].outcome(), (2, 0));
}

/// A lone activity's pinned native calls, which run with the baton vacated, have the timer
/// watch none of their vacancies, so a program with one activity costs the timer nothing; a
/// callback that starts an activity has the call's vacancy watched from then on.
// spec: native.threads.blocking
#[test]
fn a_lone_activitys_vacated_calls_have_no_watch() {
    let lone = run(
        "do 50\n  interpret '/*pinned*/ call HERE'\nend\nsay 'done'\n::requires 'pooltest' LIBRARY\n",
        None,
    );
    assert_eq!(lone.outcome.exit_code, 0, "{}", lone.stderr());
    assert_eq!(lone.stdout(), "done\n");
    assert_eq!(lone.watched, 0);
    let path = awaited_file("lone-then-started");
    let started = run(
        &format!(
            "interpret \"/*pinned*/ r = SENDTHENAWAIT(.k~new, 'LAUNCH', '{path}')\"\n\
             say 'main' r .environment~t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method launch\n\
               .environment~t = .t~new~start('other')\n\
             ::class t\n\
             ::method other\n\
               call lineout '{path}', 'x'\n\
               call lineout '{path}'\n\
               return 'other'\n"
        ),
        None,
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(started.outcome.exit_code, 0, "{}", started.stderr());
    assert!(started.watched >= 1, "{} watched", started.watched);
}

/// A file for a test to wait on, named for it and this process, removed first.
fn awaited_file(test: &str) -> String {
    let path = std::env::temp_dir().join(format!("correxxt-{test}-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path.to_string_lossy().into_owned()
}

/// A native call whose callback holds the baton for longer than a slice, and which then
/// blocks until a started activity acts: the other activities run once the callback has
/// returned. Main's pinned `SENDTHENAWAIT` sends `SLOW`, which runs for a while before it raises
/// a flag, and then waits for a file that a started activity writes only once it has seen the
/// flag. The slice after the call vacated the baton passes while the callback holds it, so
/// the call's vacancy is watched again once the callback has given it up, and the timer
/// thread then starts the pool thread that serves it, which the run's count of spawned threads
/// sees. The timer finds the vacancy busy once, not at each slice the callback runs for.
// spec: native.threads.blocking
#[test]
fn a_vacated_call_that_blocks_after_a_long_callback_runs_the_others() {
    let path = awaited_file("long-callback");
    let ran = run(
        &format!(
            ".environment~flag = 0\n\
             t = .t~new~start('other')\n\
             interpret \"/*pinned*/ r = SENDTHENAWAIT(.k~new, 'SLOW', '{path}')\"\n\
             say 'main' r t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method slow\n\
               call time 'R'\n\
               do until time('E') > 0.2\n\
               end\n\
               .environment~flag = 1\n\
             ::class t\n\
             ::method other\n\
               do until .environment~flag = 1\n\
                 call syssleep 0.01\n\
               end\n\
               call lineout '{path}', 'x'\n\
               call lineout '{path}'\n\
               return 'other'\n"
        ),
        None,
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main 1 other\n");
    assert!(ran.spawned >= 1, "{} pool threads spawned", ran.spawned);
    assert!(
        ran.busy <= 1,
        "the vacancy was found busy {} times",
        ran.busy
    );
}

/// A native call that blocks where the system refuses the pool a thread runs the other
/// activities once it gives one: the timer, finding no thread a slice after the call vacated
/// the baton, looks again at each slice. The pool refuses its first reservations, while main's
/// pinned `SENDTHENAWAIT` raises a flag and then waits for a file that a started activity writes
/// only once it has seen the flag.
// spec: native.threads.blocking
#[test]
fn a_vacated_call_that_blocks_where_a_thread_is_refused_runs_the_others_once_one_is_given() {
    let path = awaited_file("refused-thread");
    let ran = run_shaped(
        &format!(
            ".environment~flag = 0\n\
             t = .t~new~start('other')\n\
             interpret \"/*pinned*/ r = SENDTHENAWAIT(.k~new, 'RAISE', '{path}')\"\n\
             say 'main' r t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method raise\n\
               .environment~flag = 1\n\
             ::class t\n\
             ::method other\n\
               do until .environment~flag = 1\n\
               end\n\
               call lineout '{path}', 'x'\n\
               call lineout '{path}'\n\
               return 'other'\n"
        ),
        Shape {
            refusals: 3,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    let _ = std::fs::remove_file(&path);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main 1 other\n");
    assert!(ran.spawned >= 1, "{} pool threads spawned", ran.spawned);
}

/// A pool thread whose callback finds the baton vacated by a native call that blocks, and no
/// pool thread to serve the vacancy, runs the callback on its own thread, as a callback takes a
/// free baton, rather than waiting for the blocked call to return. The pool has one thread,
/// which a started activity's `AWAITSENDTWICE` runs on. Main's pinned `SENDTHENAWAIT` calls back
/// to write the file the pool thread waits for, and then waits for the file that the pool
/// thread's own callback writes.
// spec: native.threads.blocking
#[test]
fn a_recall_that_finds_no_pool_thread_runs_its_callback_in_the_vacancy() {
    let started = awaited_file("recall-no-thread-started");
    let called = awaited_file("recall-no-thread-called");
    let ran = run_shaped(
        &format!(
            "t = .t~new~start('other')\n\
             call syssleep 0.1\n\
             interpret \"/*pinned*/ r = SENDTHENAWAIT(.k~new, 'GO', '{called}')\"\n\
             say 'main' r t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method go\n\
               call lineout '{started}', 'x'\n\
               call lineout '{started}'\n\
             ::method ping\n\
               call lineout '{called}', 'x'\n\
               call lineout '{called}'\n\
             ::method pong\n\
               return 'other'\n\
             ::class t\n\
             ::method other\n\
               return AWAITSENDTWICE('{started}', .k~new, 'PING', 'PONG')\n"
        ),
        Shape {
            bound: Some(1),
            fixed: true,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    let _ = std::fs::remove_file(&started);
    let _ = std::fs::remove_file(&called);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main 1 other\n");
}

/// A callback of a blocked call that arrives while a thread serves its own callback in the
/// call's vacancy, for want of a pool thread, and while that callback waits in a native call of
/// its own, runs in the vacancy that native call made, rather than waiting for the served callback
/// to end: that callback's native call may be waiting for it. The pool has one thread, which a
/// started activity's `AWAITTHENSEND` runs on; it calls back once main's pinned `SIGNALAWAITSEND`
/// is in flight, and its callback lets main's call call back, then waits at native level for the
/// file that main's callback writes. Where main's callback waited the served one out, that wait
/// would run out and answer `0`.
// spec: native.threads.blocking
#[test]
fn a_blocked_calls_callback_meets_a_callback_served_in_its_vacancy() {
    let signal = awaited_file("own-recall-meets-signal");
    let served = awaited_file("own-recall-meets-served");
    let called = awaited_file("own-recall-meets-called");
    let ran = run_shaped(
        &format!(
            "t = .t~new~start('other')\n\
             call syssleep 0.1\n\
             interpret \"/*pinned*/ r = SIGNALAWAITSEND('{signal}', '{served}', .k~new, 'BLOCKED')\"\n\
             say 'main' r t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method blocked\n\
               call lineout '{called}', 'x'\n\
               call lineout '{called}'\n\
               return 'blocked'\n\
             ::method served\n\
               call lineout '{served}', 'x'\n\
               call lineout '{served}'\n\
               return AWAITFILE('{called}')\n\
             ::class t\n\
             ::method other\n\
               return AWAITTHENSEND('{signal}', .k~new, 'SERVED')\n"
        ),
        Shape {
            bound: Some(1),
            fixed: true,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    let _ = std::fs::remove_file(&signal);
    let _ = std::fs::remove_file(&served);
    let _ = std::fs::remove_file(&called);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main blocked 1\n");
}

/// #2248: more callbacks than strands may be set aside for, each waiting for a lock that another
/// activity holds, are held back until room comes, and each still gets the lock once it is
/// released. Six activities' `SENDTHENAWAIT` send `TAKE`, a guarded method of an object whose
/// lock `HOLD` keeps until main lets it go; with two strands, a callback under way is as many as
/// may be, so the others are held back.
// spec: native.threads.blocking.deviation.235
#[test]
fn callbacks_beyond_the_room_for_strands_are_held_back_and_each_gets_its_lock() {
    let ran = run_shaped(
        ".environment~held = 0\n\
         .environment~go = 0\n\
         o = .k~new\n\
         h = o~start('hold')\n\
         do until .environment~held = 1\n\
           call syssleep 0.01\n\
         end\n\
         a = .array~new\n\
         do i = 1 to 6\n\
           a~append(.t~new~start('call', o))\n\
         end\n\
         call syssleep 0.5\n\
         .environment~go = 1\n\
         n = 0\n\
         do r over a\n\
           n = n + (r~result \\= '')\n\
         end\n\
         say 'calls' n 'took' .environment~took 'hold' h~result\n\
         ::requires 'pooltest' LIBRARY\n\
         ::class k\n\
         ::method hold\n\
           .environment~took = 0\n\
           .environment~held = 1\n\
           do until .environment~go = 1\n\
             call syssleep 0.01\n\
           end\n\
           return 'held'\n\
         ::method take\n\
           .environment~took = .environment~took + 1\n\
         ::class t\n\
         ::method call\n\
           use arg o\n\
           return SENDTHENAWAIT(o, 'TAKE', '/nonexistent/correxxt-never')\n",
        Shape {
            strands: Some(2),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "calls 6 took 6 hold held\n");
    assert!(ran.held_back > 0, "no callback was held back");
}

/// #2464: a request for a value is served at once while as many callbacks are under way as may be:
/// it runs no Rexx code. With two strands, `HOLD` is that many. It waits for main, whose `clause`
/// calls `NAPASK`, which makes a string.
fn requests_for_values_are_not_held_back(clause: &str) {
    let ran = run_shaped(
        &format!(
            ".environment~begun = 0\n\
             .environment~go = 0\n\
             r = .t~new~start('call', .k~new)\n\
             do until .environment~begun = 1\n\
               call syssleep 0.01\n\
             end\n\
             do 3\n\
               {clause}\n\
             end\n\
             .environment~go = 1\n\
             r~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::method asks\n\
               say NAPASK()\n\
             ::class k\n\
             ::method hold\n\
               .environment~begun = 1\n\
               do until .environment~go = 1\n\
                 call syssleep 0.01\n\
               end\n\
             ::class t\n\
             ::method pinned\n\
               self~run(.methods['ASKS'])\n\
             ::method call\n\
               use arg o\n\
               return SENDTHENAWAIT(o, 'HOLD', '/nonexistent/correxxt-never')\n"
        ),
        Shape {
            strands: Some(2),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "asked\nasked\nasked\n");
    assert_eq!(ran.held_back, 0, "a request for a value was held back");
}

// spec: native.threads.blocking.deviation.235
#[test]
fn a_request_for_a_value_is_not_held_back_for_want_of_room() {
    requests_for_values_are_not_held_back("say NAPASK()");
}

/// The call is made by a method that `run` runs, so it runs on the interpreter's own thread with the
/// baton vacated.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_pinned_calls_request_for_a_value_is_not_held_back_for_want_of_room() {
    requests_for_values_are_not_held_back(".t~new~pinned");
}

/// The members that work on an object of one class, by an object of it.
const REQUESTS_OF_A_CLASS: &[(&str, &[&str])] = &[
    (
        ".stringtable~new",
        &["StringTablePut", "StringTableAt", "StringTableRemove"],
    ),
    (
        ".array~of(1)",
        &[
            "ArrayAt",
            "ArrayPut",
            "ArrayAppend",
            "ArrayAppendString",
            "ArraySize",
            "ArrayItems",
            "ArrayDimension",
        ],
    ),
    (
        "stem.",
        &[
            "SetStemElement",
            "GetStemElement",
            "DropStemElement",
            "SetStemArrayElement",
            "GetStemArrayElement",
            "DropStemArrayElement",
            "GetAllStemElements",
            "GetStemValue",
        ],
    ),
    (
        ">v",
        &[
            "VariableReferenceName",
            "VariableReferenceValue",
            "SetVariableReferenceValue",
        ],
    ),
    (".routine~new('r', 'return')", &["GetRoutinePackage"]),
    (".method~new('m', 'return')", &["GetMethodPackage"]),
    (
        ".context~package",
        &[
            "GetPackageRoutines",
            "GetPackagePublicRoutines",
            "GetPackageClasses",
            "GetPackagePublicClasses",
            "GetPackageMethods",
        ],
    ),
];

/// The members that convert an object by its string.
const CONVERSIONS: &[&str] = &[
    "ObjectToWholeNumber",
    "ObjectToStringSize",
    "ObjectToInt64",
    "ObjectToUnsignedInt64",
    "ObjectToInt32",
    "ObjectToUnsignedInt32",
    "ObjectToUintptr",
    "ObjectToIntptr",
    "ObjectToLogical",
    "ObjectToDouble",
    "ObjectToValue",
    "ObjectToString",
    "ObjectToStringValue",
];

/// The other members that can run Rexx code and that `REQUEST` calls.
const REQUESTS_THAT_RUN: &[&str] = &[
    "NewSupplier",
    "IsOfType",
    "GetLocalEnvironment",
    "GetGlobalEnvironment",
    "DecodeConditionInfo",
    "RaiseException1",
    "RaiseException2",
    "RaiseException",
    "RaiseConditionObject",
    "ThrowObject",
    "ResolveStemVariable",
    "GetContextVariable",
    "ThrowException1",
    "ThrowException2",
    "ThrowException",
    "Throw",
];

/// `REQUEST` made of each of `requests`, a member's name and the object it is given, while as many
/// callbacks are under way as may be: the lines the program said, and how many requests were held
/// back. With two strands, `HOLD` is that many, and it waits for main, which makes the requests.
/// Each one held back begins after a fiftieth of a second, since no callback returns before it.
fn requests_beside_a_full_room(requests: &[(&str, &str)]) -> (String, u64) {
    requests_made(false, requests)
}

/// [`requests_beside_a_full_room`] for calls that are `pinned` or not. A pinned call stays on the
/// activity's own thread and goes on by itself while no other Rexx code runs, so `HOLD` then runs
/// clauses all the time.
fn requests_made(pinned: bool, requests: &[(&str, &str)]) -> (String, u64) {
    let clauses: String = (requests.iter())
        .map(|(member, object)| {
            if pinned {
                format!(".t~new~pinned('{member}', {object})\n")
            } else {
                format!("call ask '{member}', {object}\n")
            }
        })
        .collect();
    let wait = if pinned { "nop" } else { "call syssleep 0.01" };
    let ran = run_shaped(
        &format!(
            ".environment~begun = 0\n\
             .environment~go = 0\n\
             r = .t~new~start('call', .k~new)\n\
             do until .environment~begun = 1\n\
               call syssleep 0.01\n\
             end\n\
             stem. = 1\n\
             v = 1\n\
             {clauses}\
             .environment~go = 1\n\
             r~result\n\
             exit\n\
             ask: procedure\n\
               signal on any\n\
               call REQUEST arg(1), arg(2), .n~new\n\
             any: return\n\
             ::requires 'pooltest' LIBRARY\n\
             ::method asks\n\
               signal on any\n\
               call REQUEST arg(1), arg(2), .n~new\n\
             any: return\n\
             ::class n\n\
             ::method objectname\n\
               say 'ran'\n\
               return 'n'\n\
             ::class m\n\
             ::method makestring\n\
               say 'ran'\n\
               return 1\n\
             ::class s subclass string\n\
             ::method makestring\n\
               say 'ran'\n\
             ::method request\n\
               say 'array requested'\n\
               return .array~of(1)\n\
             ::method objectname\n\
               say 'pointer named'\n\
               return '0x1'\n\
             ::method string\n\
               say 'ran'\n\
             ::class k\n\
             ::method hold\n\
               .environment~begun = 1\n\
               do until .environment~go = 1\n\
                 {wait}\n\
               end\n\
             ::class t\n\
             ::method pinned\n\
               self~run(.methods['ASKS'], 'I', arg(1), arg(2))\n\
             ::method call\n\
               use arg o\n\
               return SENDTHENAWAIT(o, 'HOLD', '/nonexistent/correxxt-never')\n"
        ),
        Shape {
            strands: Some(2),
            room_wait: Some(Duration::from_millis(20)),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    (ran.stdout(), ran.held_back)
}

/// A request that works on an object of one class, made of an object of another class, is held back
/// for want of room, as a message is: the error it raises names the object by its `OBJECTNAME`
/// method, which is Rexx code.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_request_of_a_wrong_object_is_held_back_for_want_of_room() {
    let requests: Vec<_> = (REQUESTS_OF_A_CLASS.iter())
        .flat_map(|(_, members)| members.iter().map(|member| (*member, ".n~new")))
        .collect();
    let (said, held_back) = requests_beside_a_full_room(&requests);
    assert_eq!(said, "ran\n".repeat(requests.len()));
    assert_eq!(usize::try_from(held_back), Ok(requests.len()));
}

/// The same requests made of an object of the class they work on run no Rexx code, and none is held
/// back.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_request_of_an_object_of_its_class_is_not_held_back_for_want_of_room() {
    let requests: Vec<_> = (REQUESTS_OF_A_CLASS.iter())
        .flat_map(|(object, members)| members.iter().map(|member| (*member, *object)))
        .collect();
    assert_eq!(requests_beside_a_full_room(&requests), (String::new(), 0));
}

/// A `Directory` given for a `StringTable` runs the method set in it under the name asked for.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_string_table_request_of_a_directory_is_held_back_for_want_of_room() {
    let directory = ".directory~new~~setMethod('X', 'say \"ran\"; return 1')";
    let requests = [
        ("StringTableAt", directory),
        ("StringTableRemove", directory),
    ];
    assert_eq!(
        requests_beside_a_full_room(&requests),
        ("ran\nran\n".to_owned(), 2)
    );
}

/// A conversion of an object that is no string is held back for want of room, as a message is: it
/// asks the object for its string by `MAKESTRING`, which can be Rexx code.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_conversion_of_an_object_is_held_back_for_want_of_room() {
    let requests: Vec<_> = (CONVERSIONS.iter())
        .map(|member| (*member, ".m~new"))
        .collect();
    let (said, held_back) = requests_beside_a_full_room(&requests);
    assert_eq!(said, "ran\n".repeat(requests.len()));
    assert_eq!(usize::try_from(held_back), Ok(requests.len()));
}

/// A conversion of a string runs no Rexx code, and none is held back: not of a number, and not of
/// an object of a subclass that has string methods of its own.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_conversion_of_a_string_is_not_held_back_for_want_of_room() {
    let requests: Vec<_> = (CONVERSIONS.iter())
        .flat_map(|member| ["'1'", "0 + 1", ".s~new('1')"].map(|object| (*member, object)))
        .collect();
    assert_eq!(requests_beside_a_full_room(&requests), (String::new(), 0));
}

/// Not every ObjectToValue descriptor reads a string's own characters.
/// An array request can run a method even on a String subclass.
// spec: native.threads.blocking.deviation.235
#[test]
fn object_to_value_can_run_a_method_on_a_string_subclass() {
    let requests = [("ObjectToValueArray", ".s~new('1')")];
    assert_eq!(
        requests_beside_a_full_room(&requests),
        ("array requested\n".to_owned(), 1)
    );
}

/// A handle returned unchanged, a rejected descriptor, an already stored
/// stem or Array, and the ordinary built-in String conversions are data.
// spec: native.threads.blocking.deviation.235
#[test]
fn object_to_value_data_is_not_held_back_for_want_of_room() {
    let requests = [
        ("ObjectToValueObject", ".n~new"),
        ("ObjectToValueUnknown", ".n~new"),
        ("ObjectToValueArray", ".array~of(1)"),
        ("ObjectToValueArray", "'1'"),
        ("ObjectToValueStem", "stem."),
        ("ObjectToValue", ".s~new('1')"),
        ("ObjectToValuePointerString", ".s~new('0x1')"),
    ];
    assert_eq!(requests_beside_a_full_room(&requests), (String::new(), 0));
}

/// A pinned call's requests are held back by the same rule where another thread serves them.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_pinned_calls_request_of_a_wrong_object_is_held_back_for_want_of_room() {
    let wrong = [("ArrayAt", ".n~new"), ("ObjectToString", ".m~new")];
    assert_eq!(requests_made(true, &wrong), ("ran\nran\n".to_owned(), 2));
    let right = [("ArrayAt", ".array~of(1)"), ("ObjectToString", "'1'")];
    assert_eq!(requests_made(true, &right), (String::new(), 0));
}

/// The members that can run Rexx code whatever object they are given are held back for want of room.
// spec: native.threads.blocking.deviation.235
#[test]
fn a_request_that_can_run_rexx_code_is_held_back_for_want_of_room() {
    let requests: Vec<_> = (REQUESTS_THAT_RUN.iter())
        .map(|member| (*member, ".n~new"))
        .collect();
    let (_, held_back) = requests_beside_a_full_room(&requests);
    assert_eq!(usize::try_from(held_back), Ok(requests.len()));
}

/// #2464: a callback held back for want of room begins after a second although the program goes on
/// calling `routine`, whose calls end several times in each second and run no Rexx code. With two
/// strands, the first of two activities' `HOLD` is as many callbacks as may be under way.
fn a_held_back_callback_begins_beside_calls_of(routine: &str) {
    let ran = run_shaped(
        &format!(
            ".environment~begun = 0\n\
             .environment~go = 0\n\
             a = .array~new\n\
             do 2\n\
               a~append(.t~new~start('call', .k~new))\n\
             end\n\
             do 60 until .environment~begun = 2\n\
               call {routine}\n\
             end\n\
             say 'begun' .environment~begun\n\
             .environment~go = 1\n\
             do r over a\n\
               r~result\n\
             end\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method hold\n\
               .environment~begun = .environment~begun + 1\n\
               do until .environment~go = 1\n\
                 call syssleep 0.01\n\
               end\n\
             ::class t\n\
             ::method call\n\
               use arg o\n\
               return SENDTHENAWAIT(o, 'HOLD', '/nonexistent/correxxt-never')\n"
        ),
        Shape {
            strands: Some(2),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "begun 2\n");
    assert!(ran.held_back > 0, "no callback was held back");
}

// spec: native.threads.blocking.deviation.235
#[test]
fn a_held_back_callback_begins_beside_calls_that_only_end() {
    a_held_back_callback_begins_beside_calls_of("NAP");
}

// spec: native.threads.blocking.deviation.235
#[test]
fn a_held_back_callback_begins_beside_requests_for_values() {
    a_held_back_callback_begins_beside_calls_of("NAPASK");
}

/// #1795: a callback of a blocked call that arrives once a pool thread has been freed and handed
/// the vacancy of a native call that a callback served in the blocked call's vacancy makes.
/// The pool has two threads: a started activity's `AWAITTHENSEND` runs on one, another's
/// `AWAITFILE` holds the other until the served callback releases it. That callback then calls
/// `NAPSIGNALAWAIT`, whose vacancy the freed thread is handed while it sleeps, and which then
/// lets main's call call back and waits at native level for the file that main's callback writes.
/// Main's callback is served by the late server, so `NAPSIGNALAWAIT` sees the file.
// spec: native.threads.blocking
#[test]
fn a_blocked_calls_callback_meets_a_callback_whose_vacancy_a_late_server_took() {
    let signal = awaited_file("late-server-signal");
    let release = awaited_file("late-server-release");
    let served = awaited_file("late-server-served");
    let called = awaited_file("late-server-called");
    let ran = run_shaped(
        &format!(
            "t = .t~new~start('other')\n\
             u = .t~new~start('hold')\n\
             call syssleep 0.2\n\
             interpret \"/*pinned*/ r = SIGNALAWAITSEND('{signal}', '{served}', .k~new, 'BLOCKED')\"\n\
             say 'main' r t~result u~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method blocked\n\
               call lineout '{called}', 'x'\n\
               call lineout '{called}'\n\
               return 'blocked'\n\
             ::method served\n\
               call lineout '{release}', 'x'\n\
               call lineout '{release}'\n\
               return NAPSIGNALAWAIT('{served}', '{called}')\n\
             ::class t\n\
             ::method other\n\
               return AWAITTHENSEND('{signal}', .k~new, 'SERVED')\n\
             ::method hold\n\
               return AWAITFILE('{release}')\n"
        ),
        Shape {
            bound: Some(2),
            fixed: true,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    for path in [&signal, &release, &served, &called] {
        let _ = std::fs::remove_file(path);
    }
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main blocked 1 1\n");
}

/// #1795: where the call whose vacancy a late server took returns before anything serves the
/// blocked call's recall, the callback takes its own vacancy back and withdraws the recall. The
/// run never serves the main thread's held recalls of a callback, and `NAPSIGNALAWAIT` waits for
/// the file main's vacated call writes once it has posted its recall, so the vacancy comes back
/// with the recall still filed.
// spec: native.threads.blocking
#[test]
fn a_callback_whose_vacancy_comes_back_unserved_withdraws_its_recall() {
    let signal = awaited_file("unserved-signal");
    let release = awaited_file("unserved-release");
    let served = awaited_file("unserved-served");
    let posted = awaited_file("unserved-posted");
    let ran = run_shaped(
        &format!(
            "t = .t~new~start('other')\n\
             u = .t~new~start('hold')\n\
             call syssleep 0.2\n\
             interpret \"/*pinned*/ r = SIGNALAWAITSEND('{signal}', '{served}', .k~new, 'BLOCKED')\"\n\
             say 'main' r t~result u~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method blocked\n\
               return 'blocked'\n\
             ::method served\n\
               call lineout '{release}', 'x'\n\
               call lineout '{release}'\n\
               return NAPSIGNALAWAIT('{served}', '{posted}')\n\
             ::class t\n\
             ::method other\n\
               return AWAITTHENSEND('{signal}', .k~new, 'SERVED')\n\
             ::method hold\n\
               return AWAITFILE('{release}')\n"
        ),
        Shape {
            bound: Some(2),
            fixed: true,
            hold_call_recalls: true,
            recall_posted: Some(std::path::PathBuf::from(&posted)),
            // A recall left filed is never served here, so the run would wait out its deadline.
            deadline: Duration::from_secs(20),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    for path in [&signal, &release, &served, &posted] {
        let _ = std::fs::remove_file(path);
    }
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main blocked 1 1\n");
    assert_eq!(ran.withdrawn, 1, "the callback did not withdraw its recall");
}

/// #1752 case 1: a callback from an attached thread whose send waits for a guard lock that the
/// activity its lend stopped holds, which is sent again once the lock is granted, while another
/// activity's native call vacates the baton and the pool has no thread to serve the vacancy. The
/// pool has one thread, which a started activity's `AWAITATTACHSEND` runs on; its attached thread
/// sends `SERVED` once `HOLD`, another started activity's method, holds the object's guard and
/// runs, so `HOLD`'s activity lends the baton for it. `HOLD` then opens a gate for a third
/// activity, whose `AWAITFILE` waits for the file `SERVED` writes, and runs on until it is
/// preempted, holding the guard.
// spec: native.threads.blocking
#[test]
#[ignore = "shows the open wait of #1752 case 1"]
fn a_callback_sent_again_for_a_guard_whose_owner_has_no_server_waits_for_the_vacating_call() {
    let held = awaited_file("held-guard-held");
    let served = awaited_file("held-guard-served");
    let ran = run_shaped(
        &format!(
            ".environment~gate = .eventsemaphore~new\n\
             o = .k~new\n\
             t = .t~new~start('other', o)\n\
             z = o~start('hold')\n\
             .gate~wait\n\
             interpret \"/*pinned*/ r = AWAITFILE('{served}')\"\n\
             say 'late' r 'hold' z~result 'other' t~result\n\
             ::requires 'pooltest' LIBRARY\n\
             ::class k\n\
             ::method hold\n\
               call lineout '{held}', 'x'\n\
               call lineout '{held}'\n\
               do 3000000\n\
               end\n\
               .gate~post\n\
               do 3000000\n\
               end\n\
               return 'held'\n\
             ::method served\n\
               call lineout '{served}', 'x'\n\
               call lineout '{served}'\n\
             ::class t\n\
             ::method other\n\
               use arg o\n\
               return AWAITATTACHSEND('{held}', o, 'SERVED')\n"
        ),
        Shape {
            bound: Some(1),
            fixed: true,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    for path in [&held, &served] {
        let _ = std::fs::remove_file(path);
    }
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "late 1 hold held other 1\n");
}

/// Where the pool is disabled, a call runs on the releasing thread
/// and the ready activity waits for the next thread that takes the baton:
/// the calls run one after the other, and each gives up.
#[test]
fn a_disabled_pool_leaves_ready_activities_to_the_next_baton_holder() {
    MEETINGS[1].reset();
    let source = MEETING.replace("MEET\n", "MEETBRIEFLY\n");
    let ran = run_shaped(
        &source,
        Shape {
            bound: Some(0),
            ..SHAPE
        },
    )
    .expect("run");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main\nother\n");
    assert_eq!(ran.exits, 2);
    assert_eq!(MEETINGS[1].outcome(), (0, 2));
}

const DEEP: &str = "m = .t~new~start('idle')\nsay .k~new~send0(.r~new, 'deep')\n\
                    ::class t\n::method idle\n  call SysSleep 0.1\n\
                    ::class r\n::method deep\n  return .k~new~send0(self, 'deep')\n\
                    ::class k\n::method send0 external \"LIBRARY orxmethod TestSendMessage0\"\n";

/// Rexx code a callback runs on a pool thread, recursing without bound
/// through native calls that call back, raises 11.1 when that thread's stack
/// runs low, rather than overflowing it.
#[test]
fn deep_pinned_recursion_on_a_pool_thread_raises_11() {
    let ran = run(DEEP, Some(40 * 1024 * 1024));
    assert_eq!(ran.exits, 1);
    assert_eq!(ran.outcome.exit_code, 245, "{}", ran.stderr());
    assert!(ran.stderr().contains("Error 11.1:"), "{}", ran.stderr());
    let levels = ran.stderr().matches("SEND0").count();
    assert!(
        levels < crate::run::MAX_ACTIVATION_DEPTH / 2,
        "{levels} levels: the depth cap fired, not the pool thread's stack check"
    );
}

/// The same recursion on a pool thread of the shipped size runs each level's
/// callback on that thread's stack, so the stack check ends it, past 6,000
/// levels in the optimised test build. The depth bound would stop it within a
/// few levels of the bound, so stopping well short of it shows that the stack
/// check fired.
#[test]
fn callback_recursion_on_a_pool_thread_goes_as_deep_as_its_stack() {
    let ran = run(DEEP, None);
    assert_eq!(ran.outcome.exit_code, 245, "{}", ran.stderr());
    assert!(ran.stderr().contains("Error 11.1:"), "{}", ran.stderr());
    let levels = ran.stderr().matches("SEND0").count();
    assert!(
        levels > 6_000 && levels < crate::run::MAX_ACTIVATION_DEPTH * 9 / 10,
        "{levels} levels"
    );
}

/// Native code that a handler of 11.1 calls at the deepest level of a recursion on a pool thread
/// has a mebibyte of stack for its own frames, whichever method of the program recurses. The
/// handler can also run a fragment of deeply nested blocks there.
#[test]
fn native_code_at_the_deepest_level_on_a_pool_thread_has_stack_left() {
    for asked in [
        "x = .array~of(2, 1)~sortWith(self)",
        "x = '' || self",
        "x = self + 1",
        "do x over self; nop; end",
        "x = .set~of(self)",
    ] {
        DEEPEST.lock().expect("unpoisoned").clear();
        let ran = run(
            &format!(
                "m = .t~new~start('idle')\nsay AWAITTHENSEND('.', .k~new, 'GO')\n\
                 ::requires 'pooltest' LIBRARY\n\
                 ::class t\n::method idle\n  call SysSleep .1\n\
                 ::class k\n::method go\n  expose code\n  code = ''\n  call NOTE\n\
                   self~deeper\n  return code\n\
                 ::method deeper\n  expose code\n  signal on syntax\n  {asked}\n  return 1\n\
                   syntax: if code = '' then do\n  code = condition('o')~code\n\
                   call FILLSTACK\n  interpret copies('do;', 20000) copies('end;', 20000)\n\
                   end\n  return 1\n\
                 ::method compare\n  self~deeper\n  return 0\n\
                 ::method makeString\n  self~deeper\n  return ''\n\
                 ::method makeArray\n  self~deeper\n  return .array~new\n\
                 ::method hashCode\n  self~deeper\n  return 1\n\
                 ::method '+'\n  self~deeper\n  return 0\n"
            ),
            None,
        );
        assert_eq!(ran.stdout(), "11.1\n", "{asked}: {}", ran.stderr());
        let threads = DEEPEST.lock().expect("unpoisoned");
        assert!(
            matches!(threads[..], [("note", callback), ("fill", deepest)]
                if callback == deepest && deepest != ran.thread),
            "{asked}: {threads:?}, the interpreter on {:?}",
            ran.thread
        );
    }
}

/// The same recursion bounded at 25 levels nests every native call on the
/// pool thread its first callback was lent the baton on: one driver exit,
/// one take. ThreadSanitizer runs this one, not the deep ones.
#[test]
fn bounded_callback_recursion_nests_under_one_lend() {
    let ran = run(
        "m = .t~new~start('idle')\nsay .k~new~send0(.r~new(25), 'deep')\nsay m~result\n\
         ::class t\n::method idle\n  call SysSleep 0.5\n  return 'idled'\n\
         ::class r\n::method init\n  expose left\n  use arg left\n\
         ::method deep\n  expose left\n  left = left - 1\n  if left = 0 then return 'bottom'\n\
         return .k~new~send0(self, 'deep')\n\
         ::class k\n::method send0 external \"LIBRARY orxmethod TestSendMessage0\"\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "bottom\nidled\n");
    assert_eq!(ran.exits, 1);
    assert_eq!(ran.takes, 1);
}

/// The translator, run by a callback on a pool thread, has the interpreter
/// thread's stack: deep nesting and long operator chains translate as they
/// do there.
#[test]
fn the_translator_on_a_pool_thread_has_the_interpreter_threads_stack() {
    let ran = run(
        "m = .t~new~start('idle')\nsay .k~new~send0(.r~new, 'deep')\n\
         ::class t\n::method idle\n  call SysSleep 0.1\n\
         ::class r\n::method deep\n  \
         interpret 'x =' copies('(', 3000)'1'copies(')', 3000)\n  \
         interpret 'y =' copies('1+', 5000)'1'\n  return x y\n\
         ::class k\n::method send0 external \"LIBRARY orxmethod TestSendMessage0\"\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "1 5001\n");
    assert_eq!(ran.exits, 1);
}

/// A pool thread whose callback's nested loop starts another call when no
/// pool thread is free and none can be spawned runs that call on the baton
/// it holds by a lend.
#[test]
fn a_call_on_a_pool_thread_with_no_thread_free_runs_on_its_lend() {
    let ran = run_shaped(
        "n = 4\ndo i = 1 to n\n  a.i = .w~new~start('go')\nend\ns = 0\n\
         do i = 1 to n\n  s = s + a.i~result\nend\nsay 'ok' s\n\
         ::class w\n::method go\n  return .k~new~send0(.r~new, 'cb')\n\
         ::class r\n::method cb\n  call SysSleep 0.3\n  return 1\n\
         ::class k\n::method send0 external \"LIBRARY orxmethod TestSendMessage0\"\n",
        Shape {
            bound: Some(2),
            fixed: true,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "ok 4\n");
    // A fixed pool refuses to spawn past its bound: `reserve_for` returns `None` before
    // spawning, so `beyond` stays zero whatever the run does. `spawned == 2` therefore shows
    // only that both pool threads were busy, the test's precondition, not that the lend held.
    assert_eq!(ran.spawned, 2);
}

/// With every pool thread busy, a command whose child waits for another
/// activity's command runs on a thread beyond the bound, so the other
/// activity runs and the two children meet at the fifo. Run on the baton,
/// the reader's time limit (Perl's `alarm`, which survives the `exec`) ends it first and the
/// writer's ends it after.
#[test]
fn a_command_at_a_full_pool_runs_beyond_the_bound() {
    let path = std::env::temp_dir().join(format!("rexx-full-pool-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let path = path.to_string_lossy().into_owned();
    let ran = run_shaped(
        &format!(
            "address system 'mkfifo {path}'
do i = 1 to 2
  s.i = .s~new~start('nap')
end
             call SysSleep 0.3
w = .w~new~start('write')
             address system 'perl -e ''alarm 5; exec @ARGV'' cat {path}'
say 'read' rc
say w~result
             ::class s
::method nap
  address system 'sleep 2'
             ::class w
::method write
  call SysSleep 0.1
               address system 'perl -e ''alarm 5; exec @ARGV'' sh -c \"echo hi > {path}\"'
  return 'wrote' rc
"
        ),
        Shape {
            bound: Some(2),
            deadline: Duration::from_secs(30),
            switch: Some(crate::SwitchMode::AtClause(1_000_000)),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    let _ = std::fs::remove_file(&path);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "hi\nread 0\nwrote 0\n");
    assert!(ran.beyond >= 1, "{} threads beyond the bound", ran.beyond);
}

/// With the pool's one thread busy, a native call that waits for another
/// activity's call runs on a thread beyond the bound, so the other activity
/// runs and the two calls meet. Run on the baton, each gives up in turn.
#[test]
fn a_native_call_at_a_full_pool_runs_beyond_the_bound() {
    MEETINGS[2].reset();
    let ran = run_shaped(
        "n = .t~new~start('nap')
o = .t~new~start('other')
call SysSleep 0.05
         call MEETATFULLPOOL
say 'main'
say o~result
         ::requires 'pooltest' LIBRARY
::class t
::method nap
  call NAP
         ::method other
  call SysSleep 0.1
  call MEETATFULLPOOL
  return 'other'
",
        Shape {
            bound: Some(1),
            deadline: Duration::from_secs(30),
            switch: Some(crate::SwitchMode::AtClause(1_000_000)),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "main\nother\n");
    assert_eq!(MEETINGS[2].outcome(), (2, 0));
    assert!(ran.beyond >= 1, "{} threads beyond the bound", ran.beyond);
}

/// What a command's child writes off the baton reaches the output as it
/// arrives, ahead of what another activity says later.
#[test]
fn an_off_baton_commands_output_keeps_its_place() {
    let ran = run(
        "m = .t~new~start('tick')\n'echo child; sleep 0.3'\nsay m~result\n\
         ::class t\n::method tick\n  call SysSleep 0.1\n  say 'tick'\n  return 'done'\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "child\ntick\ndone\n");
}

/// The 11.1 of a stack used up is trapped where the stack is a small one, on
/// the interpreter's thread and on a pool thread.
#[test]
fn a_trap_takes_the_11_1_of_a_small_stack() {
    let bytes = 40 * 1024 * 1024;
    let ran = run_shaped(
        "say .k~new~start('m')~result\n\
         signal on syntax\n\
         interpret '/*pinned*/ call r'\n\
         r: interpret '/*pinned*/ call r'\n\
         return\n\
         syntax: say condition('o')~code\n\
         ::class k\n\
         ::method m\n\
           signal on syntax\n\
           interpret '/*pinned*/ x = self~m'\n\
           return x\n\
           syntax: return condition('o')~code\n",
        Shape {
            stack: Some(bytes),
            interpreter_stack: bytes,
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "11.1\n11.1\n");
}

/// A panic on a pool thread ends the run as it would on the interpreter's
/// thread, rather than leaving the call's activity waiting.
#[test]
fn a_panic_on_a_pool_thread_reaches_the_interpreter_thread() {
    let ran = run_shaped(
        "m = .t~new~start('idle')\ncall BOOM\nsay 'after'\n\
         ::requires 'pooltest' LIBRARY\n::class t\n::method idle\n  call SysSleep 0.1\n",
        Shape {
            deadline: Duration::from_secs(10),
            ..SHAPE
        },
    );
    let Err(payload) = ran else {
        panic!("the run ended without the native's panic");
    };
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"a native panicked"));
}

/// A pool thread that panics while it holds the baton by a lend posts the
/// panic before the baton goes back, and the lender panics with it before
/// it runs another clause: nothing the other activity writes follows the
/// pool thread's last line.
#[test]
fn a_panic_under_a_lend_reaches_the_lender_before_it_runs_on() {
    let path = std::env::temp_dir().join(format!("rexx-lent-panic-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let ran = run_shaped(
        &format!(
            "m = .t~new~start('ticks')\ncall NAP\nsay 'after'\n\
             ::requires 'pooltest' LIBRARY\n::class t\n::method ticks\n  \
             do forever\n    call lineout '{}', 'tick'\n    call lineout '{}'\n  end\n",
            path.display(),
            path.display()
        ),
        Shape {
            deadline: Duration::from_secs(10),
            panic_at_call_end: Some(path.clone()),
            ..SHAPE
        },
    );
    let written = std::fs::read_to_string(&path).expect("the file");
    let _ = std::fs::remove_file(&path);
    let Err(payload) = ran else {
        panic!("the run ended without the pool thread's panic");
    };
    assert_eq!(
        payload.downcast_ref::<&str>(),
        Some(&"a call's end panicked under a lend")
    );
    assert!(written.starts_with("tick\n"), "{written:?}");
    assert!(written.ends_with("tick\nend\n"), "{written:?}");
}

/// A native that panics on a pool thread recalls the baton before it
/// unwinds: the pool thread unwinds under the lend, so nothing the other
/// activity writes follows the line the pool thread writes as it catches the
/// panic, though it then waits out a widened window before it posts the panic.
#[test]
fn a_native_panic_on_a_pool_thread_unwinds_under_a_lend() {
    let path = std::env::temp_dir().join(format!("rexx-native-panic-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    *crate::scheduler::pool::UNWIND_MARK.lock() = Some(path.clone());
    let ran = run_shaped(
        &format!(
            "m = .t~new~start('ticks')\ncall SysSleep 0.05\ncall BOOMMARKED\nsay 'after'\n\
             ::requires 'pooltest' LIBRARY\n::class t\n::method ticks\n  \
             do forever\n    call lineout '{}', 'tick'\n    call lineout '{}'\n  end\n",
            path.display(),
            path.display()
        ),
        Shape {
            deadline: Duration::from_secs(10),
            ..SHAPE
        },
    );
    *crate::scheduler::pool::UNWIND_MARK.lock() = None;
    let written = std::fs::read_to_string(&path).expect("the file");
    let _ = std::fs::remove_file(&path);
    let Err(payload) = ran else {
        panic!("the run ended without the native's panic");
    };
    assert_eq!(
        payload.downcast_ref::<&str>(),
        Some(&crate::scheduler::pool::MARKED_PANIC)
    );
    assert!(
        written.starts_with("tick\n"),
        "{:?}",
        &written[..written.len().min(40)]
    );
    assert!(
        written.ends_with("tick\nunwinding\n"),
        "{:?}",
        &written[written.len().saturating_sub(200)..]
    );
}

/// A pinned waiter whose wait an activity's native call satisfies: the call
/// runs on a pool thread, and once it completes the pinned frames resume on
/// the interpreter's thread.
#[test]
fn pinned_frames_resume_on_their_own_thread_once_a_pool_thread_ran_the_call() {
    let ran = run(
        "m = .t~new~start('work')\na = .array~of(2, 1)\na~sortWith(.c~new(m))\n\
         say 'sorted' a~toString('L', ',')\n\
         ::requires 'pooltest' LIBRARY\n::class t\n::method work\n  call NAP\n  return 7\n\
         ::class c\n::method init\n  expose m\n  use arg m\n\
         ::method compare\n  expose m\n  use arg l, r\n  say m~result\n  call HERE\n  \
         return l - r\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "7\nsorted 1,2\n");
    let threads = THREADS.lock().expect("unpoisoned");
    let napped = threads.iter().filter(|(name, _)| *name == "nap").count();
    assert!(napped >= 1);
    let mine = |name| {
        threads
            .iter()
            .filter(|(ran_as, thread)| *ran_as == name && *thread == ran.thread)
            .count()
    };
    assert_eq!(mine("nap"), 0, "the call ran on the interpreter's thread");
    assert!(mine("here") >= 1, "the pinned frames resumed elsewhere");
}

/// An activity in a long command does not stop another activity's output:
/// the command's child is waited for on a pool thread.
#[test]
fn a_long_command_does_not_stop_another_activitys_output() {
    let ran = run(
        "m = .t~new~start('ticks')\n'sleep 0.5'\nsay 'after' rc\nsay m~result\n\
         ::class t\n::method ticks\n  do i = 1 to 3\n    say 'tick' i\n    \
         call SysSleep 0.05\n  end\n  return 'done'\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "tick 1\ntick 2\ntick 3\nafter 0\ndone\n");
}

/// A redirected command's child is waited for on a pool thread too, so
/// another activity's output does not wait for it; the oracle prints `w 1`
/// to `w 3` first (30 of 30 runs).
#[test]
fn a_redirected_command_does_not_stop_another_activity() {
    let ran = run(
        "m = .t~new~start('ticks')\naddress system 'sleep 1' with output stem o.\n\
         say 'main' rc\n::class t\n::method ticks\n  do i = 1 to 3\n    say 'w' i\n    \
         call SysSleep 0.1\n  end\n",
        None,
    );
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "w 1\nw 2\nw 3\nmain 0\n");
}

/// A native call made while its activity is alone, whose callback starts an activity, and
/// which then blocks until that activity acts: the started activity runs meanwhile, once the
/// call has blocked for a slice, and writes the file the call waits for.
// spec: native.threads.blocking
#[test]
fn a_lone_call_runs_an_activity_its_callback_starts() {
    let path = std::env::temp_dir().join(format!("rexx-pool-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let path = path.to_string_lossy().into_owned();
    let ran = run(
        &format!(
            "say SENDTHENAWAIT(.k~new, 'KICK', '{path}')\n::requires 'pooltest' LIBRARY\n\
             ::class k\n::method kick\n  self~start('w')\n\
             ::method w\n  call lineout '{path}', 'w'\n  call lineout '{path}'\n  say 'w'\n"
        ),
        None,
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "w\n1\n");
    assert_eq!(ran.exits, 0);
}

/// Threads spawned beyond the bound end once their jobs have run, leaving
/// the pool at its bound.
#[test]
fn threads_beyond_the_bound_end_after_their_jobs() {
    let pool = crate::scheduler::Pool::new(1 << 20, 1);
    let gate = std::sync::Arc::new((Mutex::new(false), Condvar::new()));
    for _ in 0..3 {
        let worker = pool.reserve().expect("spawn succeeds").expect("a thread");
        let gate = std::sync::Arc::clone(&gate);
        worker.run(Box::new(move || {
            let (open, opened) = &*gate;
            let mut open = open.lock().expect("unpoisoned");
            while !*open {
                open = opened.wait(open).expect("unpoisoned");
            }
        }));
    }
    assert_eq!(pool.threads(), 3);
    *gate.0.lock().expect("unpoisoned") = true;
    gate.1.notify_all();
    let end = Instant::now() + Duration::from_secs(10);
    while pool.threads() > 1 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(pool.threads(), 1);
}

/// Queue item 3: a run that ends, here at its deadline, while main's native call runs on a pool
/// thread keeps its interpreter until that call has ended -- the pool thread's recall to end it
/// is served -- and then drops it, where it used to leak it with the pool thread left waiting.
#[test]
fn a_run_ending_with_a_call_in_flight_serves_the_call_then_drops_the_interpreter() {
    let ran = run_shaped(
        "t = .t~new~start('spin')\ncall NAP\nsay 'after'\n\
         ::requires 'pooltest' LIBRARY\n::class t\n::method spin\n  do forever; end\n",
        Shape {
            deadline: Duration::from_millis(50),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.exits, 1, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "");
    assert_eq!(ran.pool_released, Some(true), "{}", ran.stderr());
}

/// A command whose wait is made on the baton, as with a pool of no thread, is ended by the halt
/// that ends its wait, as one whose wait leaves the baton is.
// spec: conc.halt.pending.deviation.10
#[cfg(unix)]
#[test]
fn a_halt_ends_a_command_waited_for_on_the_baton() {
    let ran = run_shaped(
        "late = SysTempFileName('/tmp/on-baton-????')\n\
         w = .w~new\nm = .message~new(w, 'run', 'i', late)\nw~me = m\nm~start\n\
         say m~result\ncall SysSleep 0.8\nsay 'went on' SysFileExists(late)\n\
         call SysFileDelete late\n\
         ::class w\n::attribute me\n::method run\n  use arg late\n  signal on halt\n\
         \x20 address system 'sleep 0.4; touch' late '; :' self~me~halt\n  return 'not reached'\n\
         halt: return 'rc' rc\n",
        Shape {
            bound: Some(0),
            ..SHAPE
        },
    )
    .expect("the run did not panic");
    assert_eq!(ran.outcome.exit_code, 0, "{}", ran.stderr());
    assert_eq!(ran.stdout(), "rc -4\nwent on 0\n");
    assert_eq!(ran.spawned, 0);
}

/// Run on a host stack with a controlled strand budget. HERE runs inside a
/// comparator, so dispatching the native call cannot itself change threads.
fn on_host(wait: bool, strands: usize, refusals: usize) -> (Outcome, usize) {
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            crate::install::offer_library(b"pooltest", library);
            crate::set_pool_strands(strands);
            crate::set_pool_refusals(refusals);
            let collect = if wait { "say m~result" } else { "exit" };
            let source = format!(
                "call HERE\nm = .t~new~start('work')\n{collect}\n\
                 ::requires 'pooltest' LIBRARY\n::class t\n::method work unguarded\n\
                 .array~of(2, 1)~sortWith(self)\nreturn 'done'\n\
                 ::method compare\ncall HERE\nsay 'compared'\nreturn 1\n"
            );
            let outcome = crate::run_program_here(
                b"host.rex",
                source.into_bytes(),
                Invocation::none().with_deadline(super::RUN_DEADLINE),
            );
            let host = std::thread::current().id();
            let calls = THREADS
                .lock()
                .expect("unpoisoned")
                .iter()
                .filter(|&&(name, thread)| name == "here" && thread == host)
                .count();
            (outcome, calls)
        })
        .expect("host thread")
        .join()
        .expect("host run")
}

// spec: native.threads.start
#[test]
fn host_affinity_without_optional_strands() {
    let (outcome, calls) = on_host(true, 0, 0);
    assert_eq!(outcome.exit_code, 0, "{}", super::stderr(&outcome));
    assert_eq!(outcome.stdout, b"compared\ndone\n");
    assert_eq!(calls, 1, "only main may call HERE on the host");
}

// spec: native.threads.start
#[test]
fn host_affinity_while_finishing_other_activities() {
    let (outcome, calls) = on_host(false, 1, 0);
    assert_eq!(outcome.exit_code, 0, "{}", super::stderr(&outcome));
    assert_eq!(outcome.stdout, b"compared\n");
    assert_eq!(calls, 1, "only main may call HERE on the host");
}

// spec: native.threads.start
#[test]
fn host_affinity_when_the_system_refuses_a_worker() {
    let (outcome, calls) = on_host(true, 1, usize::MAX);
    assert_eq!(calls, 1, "only main may call HERE on the host");
    assert_eq!(outcome.error, Some(48), "{}", super::stderr(&outcome));
    assert!(outcome.stdout.is_empty());
}

// spec: native.threads.start
#[test]
fn host_affinity_when_finishing_without_a_worker() {
    let (outcome, calls) = on_host(false, 1, usize::MAX);
    assert_eq!(calls, 1, "only main may call HERE on the host");
    assert!(outcome.stdout.is_empty());
    assert_eq!(outcome.exit_code, crate::NOT_IMPLEMENTED_EXIT);
    assert!(super::stderr(&outcome).contains("worker thread"));
}

/// A local completion can leave another ready message ahead of main.
/// Refusing that message its worker must raise on the waiting activity.
// spec: native.threads.start
#[test]
fn host_affinity_after_a_local_return_without_a_worker() {
    let outcome = std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(|| {
            crate::set_pool_refusals(1);
            crate::run_program_here(
                b"host.rex",
                b"o = .t~new\n\
                  a = o~start('leaf')\n\
                  b = o~start('work')\n\
                  signal on syntax\n\
                  say b~result\n\
                  exit 1\n\
                  syntax:\n\
                  say rc a~completed a~result b~result\n\
                  ::class t\n\
                  ::method leaf unguarded\nreturn 1\n\
                  ::method work\nreturn 2\n"
                    .to_vec(),
                Invocation::none().with_deadline(super::RUN_DEADLINE),
            )
        })
        .expect("host thread")
        .join()
        .expect("host run");
    assert_eq!(outcome.exit_code, 0, "{}", super::stderr(&outcome));
    assert_eq!(outcome.stdout, b"48 1 1 2\n");
}

/// Selection can inspect the send, but only its own activity may allocate
/// the result. A collection could make UNINIT runnable on the host.
// spec: native.threads.start
#[test]
fn host_affinity_defers_a_string_when_allocation_would_collect() {
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(|| {
            let mut interp = crate::Interp::new();
            let source = b"return .t~new~start('work', copies('ab', 80))\n\
                           ::class t\n::method work unguarded\nuse arg x\nreturn upper(x)\n";
            let program =
                correxxt_parse::parse_program(source.to_vec()).expect("the program parses");
            let message = interp
                .bootstrap_library()
                .and_then(|()| interp.run(program))
                .expect("the send starts")
                .expect("message");
            interp.root_exit_value(message);
            let ready = *interp.activities.ready.front().expect("pending send");
            interp.collect_due = true;
            assert!(interp.prepare_host_return(ready).is_none());
            assert!(
                interp.collect_due,
                "selection collected the detached activity"
            );

            // The slot is available but the 160-byte body would overshoot
            // the current allowance. Recheck the same send at the boundary.
            interp.collect_now();
            let since = interp.heap.bytes_since();
            interp.bytes_due = since + 159;
            assert!(interp.prepare_host_return(ready).is_none());
            assert_eq!(interp.heap.bytes_since(), since);
            assert!(!interp.collect_due);
            interp.bytes_due += 1;
            let local = interp.prepare_host_return(ready).expect("local result");
            // Even collecting between preparation and delivery must preserve
            // the answer.
            interp.collect_now();
            let main = interp.activities.running;
            assert_eq!(interp.activities.ready.pop_front(), Some(ready));
            interp.switch_to(ready, false);
            let parked = crate::scheduler::Scheduler::run_until_park(&mut *interp, Some(local))
                .expect("delivery");
            assert!(!parked);
            interp.switch_to(main, true);
            interp.collect_now();
            let result = interp.native_entry(message, b"RESULT").expect("recorded");
            assert_eq!(interp.try_text(result), Some(b"AB".repeat(80).as_slice()));
        })
        .expect("host thread")
        .join()
        .expect("host run");
}
