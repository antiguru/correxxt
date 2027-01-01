use crate::loaded::LoadedProgram;
use crate::{Interp, Invocation, Outcome, SwitchMode, run_program};
use correxxt_inventory::errors::expand;
use correxxt_parse::parse_program;

/// A bound on every run here: a program end waits for an activity nothing
/// can wake.
const RUN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

fn run(source: &str) -> Outcome {
    run_with(source, Invocation::none().with_deadline(RUN_DEADLINE))
}

/// [`run_with`] where the system gives no thread, as on a platform without
/// them: a wait inside a nested construct runs the other activities on its own
/// stack, so their frames come to lie above its own.
fn run_without_threads(source: &str, invocation: Invocation) -> Outcome {
    finished(run_without_threads_until_its_deadline(source, invocation))
}

/// [`run_without_threads`] for a test that waits for the deadline on purpose.
fn run_without_threads_until_its_deadline(source: &str, invocation: Invocation) -> Outcome {
    crate::run_program_without_threads(source, invocation, crate::INTERPRETER_STACK_BYTES)
}

/// The simulation's switch mode, with a seed.
fn sim_mode() -> SwitchMode {
    SwitchMode::Sim(crate::SimConfig::parse("sim:1").expect("a sim spec"))
}

/// Fails, showing what the run printed, where `outcome` is a run stopped at
/// its deadline: what it printed before it stopped is where it stopped, never
/// an answer, however much of the expected one it is.
fn finished(outcome: Outcome) -> Outcome {
    assert!(
        !(outcome.exit_code == crate::DEADLINE_EXIT
            && outcome.stderr.ends_with(crate::DEADLINE_REPORT)),
        "the run did not end on its own\n--- stdout\n{}\n--- stderr\n{}",
        stdout(&outcome),
        stderr(&outcome)
    );
    outcome
}

fn stdout(outcome: &Outcome) -> String {
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

fn stderr(outcome: &Outcome) -> String {
    String::from_utf8_lossy(&outcome.stderr).into_owned()
}

/// `finished` fails a run stopped at its deadline, showing what it printed,
/// and hands back a run that ended by itself.
#[test]
fn a_run_stopped_at_its_deadline_fails_with_what_it_printed() {
    let message = |outcome: Outcome| {
        std::panic::catch_unwind(|| finished(outcome))
            .err()
            .map(|panic| {
                panic
                    .downcast_ref::<String>()
                    .cloned()
                    .expect("a formatted message")
            })
    };
    let stopped = Outcome::new(
        crate::DEADLINE_EXIT,
        b"the answer\n".to_vec(),
        [&b"a complaint\n"[..], crate::DEADLINE_REPORT].concat(),
    );
    let text = message(stopped).expect("a run stopped at its deadline passed");
    assert!(
        text.contains("did not end on its own")
            && text.contains("the answer")
            && text.contains("a complaint"),
        "{text}"
    );
    assert_eq!(
        message(Outcome::new(3, b"the answer\n".to_vec(), Vec::new())),
        None
    );
}

/// rexxref, CALL ON: a trap is delayed from the raise on, and an ERROR raised
/// again while it is delayed is ignored. The command's own ERROR comes after
/// the one its expression's method raised, so the handler runs once, for
/// that one. The oracle answers the same (`corpus/oracle-crashes.txt` entry
/// 58, dropped).
#[test]
fn a_command_error_while_its_call_on_trap_is_delayed_is_ignored() {
    let outcome = run(
        "call on error name h\no = .g~new\naddress system o~cmd\nsay 'after' rc\nexit\n\
              h: say 'handler' '['condition('d')']' rc\nreturn\n\
              ::class g\n::method cmd\n  raise error 3 return 'exit 5'\n",
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "handler [] 3\nafter 3\n");
}

/// The adjacent case: with nothing delayed, the command's ERROR runs the
/// handler.
#[test]
fn a_command_error_with_its_call_on_trap_enabled_runs_the_handler() {
    let outcome = run(
        "call on error name h\naddress system 'exit 5'\nsay 'after' rc\nexit\n\
              h: say 'handler' '['condition('d')']' rc\nreturn\n",
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "handler [exit 5] 5\nafter 5\n");
}

/// A started method nothing waits on runs once main has ended, so its line
/// comes after main's last one.
#[test]
fn a_started_method_nothing_waits_on_runs_after_mains_last_line() {
    let outcome = run(".k~new~start('HELLO')\nsay 'main done'\n\
                       ::class k\n::method hello\n  say 'started'\n");
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "main done\nstarted\n");
}

/// Three activities that run for four milliseconds each and wait for nothing run
/// one after the other in the order they were started, and the sender of a method
/// that replies goes on before the code after its `REPLY`. The end of a slice can
/// fall into a run, so most of the runs have to show the order and not all.
// spec: conc.activities.deviation.22
#[test]
fn short_activities_run_one_after_the_other_in_the_order_they_became_ready() {
    let started = "log = .array~new\nsent = .array~new\n\
         do name over .array~of('a', 'b', 'c')\n  sent~append(.busy~new~start('WORK', log, name))\nend\n\
         log~append('main')\ndo m over sent\n  m~wait\nend\n\
         last = ''\ndo entry over log\n  if entry \\== last then call charout , entry' '\n  last = entry\nend\n\
         ::class busy\n::method work unguarded\n  use arg log, name\n  call time 'R'\n\
         do until time('E') > 0.004\n    log~append(name)\n  end\n";
    let replied = "o = .r~new\no~go\ndo 3\n  call charout , 'sender '\nend\no~done~wait\n\
         ::class r\n::attribute done\n::method init\n  expose done\n  done = .eventSemaphore~new\n\
         ::method go\n  expose done\n  reply\n  do 3\n    call charout , 'rest '\n  end\n  done~post\n";
    for (program, order) in [
        (started, "main a b c "),
        (replied, "sender sender sender rest rest rest "),
    ] {
        let answers: Vec<String> = (0..20)
            .map(|_| {
                let outcome = run(program);
                assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
                stdout(&outcome)
            })
            .collect();
        let shown = answers.iter().filter(|answer| *answer == order).count();
        assert!(shown > 10, "{answers:?}");
    }
}

/// The activities a message's send wakes run in the order they parked,
/// after the activity that completed it parks or ends.
#[test]
fn a_completed_message_wakes_its_waiters_in_the_order_they_parked() {
    let outcome = run("m = .message~new('abc', 'length')\n\
         a = .w~new~start('WAITON', m, 'a')\n\
         b = .w~new~start('WAITON', m, 'b')\n\
         c = .w~new~start('WAITON', m, 'c')\n\
         d = .w~new~start('SEND', m)\n\
         say 'main waits'\n\
         d~wait\n\
         say a~result b~result c~result\n\
         ::class w\n::method waiton\n  use arg m, name\n  say name 'waits'\n\
         \x20 r = m~result\n  say name 'woke'\n  return r\n\
         ::method send\n  use arg m\n  m~send\n  say 'sent'\n");
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        "main waits\na waits\nb waits\nc waits\nsent\na woke\nb woke\nc woke\n3 3 3\n"
    );
}

/// A wait under a Rust frame that pins the activity runs the activity it
/// waits on from that frame, and goes on with its answer.
#[test]
fn a_pinned_wait_runs_the_activity_it_waits_on() {
    let outcome = run("m = .message~new('abc', 'length')\n\
         t = .k~new~start('SEND', m)\n\
         a = .array~of(2, 1)\na~sortWith(.c~new(m))\nsay 'sorted' a~toString('L', ',')\n\
         ::class k\n::method send\n  use arg m\n  m~send\n\
         ::class c\n::method init\n  expose m\n  use arg m\n\
         ::method compare\n  expose m\n  use arg l, r\n  say m~result\n  return l - r\n");
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "3\nsorted 1,2\n");
}

/// A pinned wait under each kind of pinning frame a program can open runs
/// the started activity that ends it.
#[test]
fn a_pinned_wait_completes_under_each_pinning_frame() {
    const SETUP: &str = "m = .message~new('abc', 'length')\n.local~m = m\n\
                         t = .s~new~start('SEND', m)\n";
    const CLASSES: &str = "::class s\n::method send\n  use arg m\n  m~send\n\
                           ::class c\n::method unknown\n  return .m~result\n\
                           ::method '+'\n  return .m~result\n";
    let mut wrong = Vec::new();
    for (kind, program) in [
        ("Interpret", "interpret '/*pinned*/ say .m~result'\n"),
        ("LabelledBlock", "do label l\n  say .m~result\nend\n"),
        (
            "LoopHeader",
            "do i = 1 to 2 while f()\nend\nsay i\nexit\nf: return .m~result = 3\n",
        ),
        (
            "TrapHandler",
            "call on error name h\naddress system 'false'\nexit\nh:\n  say .m~result\n  return\n",
        ),
        ("Unknown", "say .c~new~foo\n"),
        ("Operator", "say .c~new + 1\n"),
        (
            "Program",
            "say f()\nexit\n::routine f\n  interpret 'return .m~result'\n",
        ),
    ] {
        let outcome = run(&format!("{SETUP}{program}{CLASSES}"));
        if outcome.exit_code != 0 || stdout(&outcome) != "3\n" {
            wrong.push(format!(
                "{kind}: rc {} {:?} {:?}",
                outcome.exit_code,
                stdout(&outcome),
                stderr(&outcome)
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The waits of the inversion witnesses: main parks on `m0` at `$MAIN`; `s1`
/// waits pinned on `m1` and starts `s3`, which sends `m0` and starts `s2`;
/// `s2` waits pinned on `m2`, which main sends once it runs. The oracle
/// completes.
const HIDDEN_INVERSION: &str = "c = .w~new\n\
    m0 = .message~new(c, 'val', 'I', 0)\nm1 = .message~new(c, 'val', 'I', 1)\n\
    m2 = .message~new(c, 'val', 'I', 2)\nc~start('s1', m0, m1, m2)\n\
    $MAIN\nm2~send\nsay 'main sent m2'\nsay 'done'\n\
    ::class w\n::method val unguarded; use arg x; return x*10\n\
    ::method s1 unguarded\n  use arg m0, m1, m2\n  .w~new~start('s3', m0, m1, m2)\n\
    \x20 interpret '/*pinned*/ say \"S1 got\" m1~result'\n\
    ::method s3 unguarded\n  use arg m0, m1, m2\n  m0~send\n  say 's3 sent m0'\n\
    \x20 .w~new~start('s2', m1, m2)\n\
    ::method s2 unguarded\n  use arg m1, m2\n  interpret '/*pinned*/ say \"S2 got\" m2~result'\n  m1~send\n";

/// Activities that wait inside nested constructs each go on once what they
/// wait for has happened, whichever waited first: main waits inside
/// a pinned `INTERPRET`, and `s1` and `s2` after it. The oracle prints the same lines.
// spec: conc.activities.waiting
#[test]
fn a_pinned_wait_ends_whatever_waits_after_it() {
    let source =
        HIDDEN_INVERSION.replace("$MAIN", "interpret \"/*pinned*/ say 'main got' m0~result\"");
    for mode in [None, Some(SwitchMode::EveryOpportunity), Some(sim_mode())] {
        let mut invocation = Invocation::none().with_deadline(RUN_DEADLINE);
        if let Some(mode) = mode {
            invocation = invocation.with_switch_mode(mode);
        }
        let outcome = run_with(&source, invocation);
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        let mut lines: Vec<String> = stdout(&outcome).lines().map(str::to_string).collect();
        lines.sort();
        assert_eq!(
            lines,
            [
                "S1 got 10",
                "S2 got 20",
                "done",
                "main got 0",
                "main sent m2",
                "s3 sent m0"
            ]
        );
    }
}

/// Without threads, a pinned wait whose loop finds nothing to run while an
/// activity is ready below it on the stack is refused as inverted, loudly and
/// with no owner: main waits pinned inside a pinned `INTERPRET`, so `s1`'s loop sets it
/// aside.
// spec: conc.locks.deviation.14
#[test]
fn an_inverted_pinned_wait_is_refused_without_threads() {
    let source =
        HIDDEN_INVERSION.replace("$MAIN", "interpret \"/*pinned*/ say 'main got' m0~result\"");
    for mode in [None, Some(SwitchMode::EveryOpportunity)] {
        let mut invocation = Invocation::none().with_deadline(RUN_DEADLINE);
        if let Some(mode) = mode {
            invocation = invocation.with_switch_mode(mode);
        }
        let outcome = run_without_threads(&source, invocation);
        assert_eq!(outcome.exit_code, 120);
        assert_eq!(stdout(&outcome), "s3 sent m0\n");
        assert_eq!(stderr(&outcome), INVERTED);
    }
}

/// The same waits with main parked at its root driver, unpinned: its state
/// is all in its record, so `s2`'s loop runs it and every wait ends, as on
/// the oracle. The oracle's order of the last lines varies
/// between runs, so the lines are compared as a set.
#[test]
fn a_wait_main_can_end_from_its_root_is_satisfied() {
    let outcome = run(&HIDDEN_INVERSION.replace("$MAIN", "say 'main got' m0~result"));
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    let mut lines: Vec<String> = stdout(&outcome).lines().map(str::to_string).collect();
    lines.sort();
    assert_eq!(
        lines,
        [
            "S1 got 10",
            "S2 got 20",
            "done",
            "main got 0",
            "main sent m2",
            "s3 sent m0"
        ]
    );
}

const INVERTED: &str = "correxxt: a pinned wait for a message's completion that only an \
                        activity pinned below it can end is not implemented\n";

/// Two sorts wait inside their comparators: main's on `m1`, which a started
/// activity sends, whose own waits on `m2`, which main sends once its sort is
/// over.
const CROSSED_SORTS: &str = "m1 = .message~new('abc', 'length')\nm2 = .message~new('de', 'length')\n\
         t = .s~new~start('RUN', m1, m2)\n\
         a = .array~of(2, 1)\na~sortWith(.c~new(m1))\nsay 'main sorted'\nm2~send\nsay t~result\n\
         ::class s\n::method run\n  use arg m1, m2\n  m1~send\n\
         \x20 b = .array~of(2, 1)\n  b~sortWith(.c~new(m2))\n  return 'done'\n\
         ::class c\n::method init\n  expose m\n  use arg m\n\
         ::method compare\n  expose m\n  use arg l, r\n  say m~result\n  return l - r\n";

/// Each of two sorts whose comparators wait for each other's activity ends.
/// The oracle prints the same.
// spec: conc.activities.waiting
#[test]
fn sorts_that_wait_for_each_other_both_end() {
    let outcome = run(CROSSED_SORTS);
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "3\nmain sorted\n2\ndone\n");
}

/// Without threads, the inversion where the refusing loop itself set the
/// ready activity aside.
// spec: conc.locks.deviation.14
#[test]
fn an_inversion_the_refusing_loop_set_aside_is_refused_without_threads() {
    let outcome = run_without_threads(
        CROSSED_SORTS,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "");
    assert_eq!(stderr(&outcome), INVERTED);
}

/// Main goes on to a second wait that nothing ends, `s1` still in its own:
/// the run is refused there, where the oracle blocks for ever (Deviation 20).
/// Without threads main is ready below the refusing loop, so its first wait is
/// refused as inverted.
#[test]
fn a_deadlock_with_a_nested_wait_is_refused() {
    let outcome = run(BURIED_DEADLOCK);
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "main got 10\nmain waits m3\n");
    assert_eq!(
        stderr(&outcome),
        "correxxt: a wait that nothing left to run can end is not implemented\n"
    );
    let outcome = run_without_threads(
        BURIED_DEADLOCK,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "");
    assert_eq!(stderr(&outcome), INVERTED);
}

/// The deadlock witness: main waits pinned on `m1`; `s1` starts `s2` and
/// waits pinned on `m2`, which nothing sends; `s2` sends `m1`.
const BURIED_DEADLOCK: &str = "c = .w~new\n\
    m1 = .message~new(c, 'val', 'I', 1)\nm2 = .message~new(c, 'val', 'I', 2)\n\
    m3 = .message~new(c, 'val', 'I', 3)\nc~start('s1', m1, m2)\n\
    interpret '/*pinned*/ say \"main got\" m1~result'\nsay 'main waits m3'\nsay m3~result\nsay 'done'\n\
    ::class w\n::method val unguarded; use arg x; return x*10\n\
    ::method s1 unguarded\n  use arg m1, m2\n  .w~new~start('s2', m1)\n\
    \x20 interpret '/*pinned*/ say \"S1 got\" m2~result'\n\
    ::method s2 unguarded\n  use arg m1\n  m1~send\n";

/// A pinned wait nothing left to run can end is refused as such.
#[test]
fn a_pinned_wait_nothing_can_end_is_refused() {
    let outcome = run(
        "m = .message~new('abc', 'length')\na = .array~of(2, 1)\na~sortWith(.c~new(m))\n\
         ::class c\n::method init\n  expose m\n  use arg m\n\
         ::method compare\n  expose m\n  use arg l, r\n  say m~result\n  return l - r\n",
    );
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(
        stderr(&outcome),
        "correxxt: a wait that nothing left to run can end is not implemented\n"
    );
}

/// `~result` of a message nothing ever sends is refused, owner none, where
/// the oracle blocks for ever (`oracle-crashes.txt`'s unsent `Message~result`
/// entry); the readers before it answer.
#[test]
fn the_result_of_a_message_never_sent_is_refused() {
    let outcome = run("m = .message~new('abc', 'length')
                       say m~hasResult m~completed m~target m~messageName
                       say m~result
say 'not reached'
");
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "0 0 abc LENGTH\n");
    assert_eq!(
        stderr(&outcome),
        "correxxt: a wait that nothing left to run can end is not implemented\n"
    );
}

/// A started activity whose wait nothing can end is refused once main has
/// ended (Deviation 20, where the oracle waits for ever): exit code 120, and
/// main's output stands.
#[test]
fn a_started_wait_nothing_can_end_is_refused_at_the_programs_end() {
    let outcome = run_with(
        ".w~new~start('WAITON', .message~new('abc', 'length'))\nsay 'main done'\n\
         ::class w\n::method waiton\n  use arg m\n  say 'waits'\n  return m~result\n",
        Invocation::none().with_deadline(std::time::Duration::from_secs(30)),
    );
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "main done\nwaits\n");
    assert_eq!(
        stderr(&outcome),
        "correxxt: a wait that nothing left to run can end is not implemented\n"
    );
}

/// Main waits inside a pinned INTERPRET, with `$WAIT`, for a line of the session queue
/// that a started activity queues once its own pinned sleep, which began
/// first, ends. The oracle prints `main got fed` and `fed`.
const BURIED_FEEDER: &str = "t = .feeder~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
    interpret \"/*pinned*/ $WAIT\"\nsay 'main got' x\nsay t~result\n\
    ::class feeder\n::method go\n  interpret '/*pinned*/ call SysSleep 1; queue \"fed\"'\n  return 'fed'\n";

/// The reads of the session queue that wait for a line, `lineIn` and the
/// `LINEIN` of `QUEUE:`, which sends it.
const QUEUE_WAITS: [&str; 2] = ["x = .rexxqueue~new~lineIn", "x = linein('QUEUE:')"];

/// A pinned wait for a line of the session queue ends with the line that an
/// activity queues whose own pinned wait began first, on the plain schedule
/// and the simulation's, as on the oracle.
// spec: conc.activities.waiting
#[test]
fn a_pinned_queue_wait_gets_the_line_of_an_activity_that_waited_before_it() {
    for wait in QUEUE_WAITS {
        for mode in [None, Some(sim_mode())] {
            let mut invocation =
                Invocation::none().with_deadline(std::time::Duration::from_secs(30));
            if let Some(mode) = mode {
                invocation = invocation.with_switch_mode(mode);
            }
            let outcome = run_with(&BURIED_FEEDER.replace("$WAIT", wait), invocation);
            assert_eq!(
                (outcome.exit_code, stdout(&outcome), stderr(&outcome)),
                (
                    0,
                    "main waits\nmain got fed\nfed\n".to_owned(),
                    String::new()
                ),
                "{wait}"
            );
        }
    }
}

/// Without threads, a pinned wait for a line of the session queue that only an
/// activity suspended beneath it can queue is refused as inverted, exit code
/// 120, as the other inverted waits are (Deviation 14).
// spec: conc.locks.deviation.14
#[test]
fn a_pinned_queue_wait_only_a_buried_activity_can_end_is_refused_without_threads() {
    for wait in QUEUE_WAITS {
        let outcome = run_without_threads(
            &BURIED_FEEDER.replace("$WAIT", wait),
            Invocation::none().with_deadline(std::time::Duration::from_secs(30)),
        );
        assert_eq!(
            (outcome.exit_code, stdout(&outcome), stderr(&outcome)),
            (
                120,
                "main waits\n".to_owned(),
                "correxxt: a pinned wait for a queue's line that only an activity pinned \
                 below it can end is not implemented\n"
                    .to_owned()
            ),
            "{wait}"
        );
    }
}

/// A pinned wait for a line of the session queue ends with the line another
/// activity queues meanwhile, by the `QUEUE` instruction or by the queue's
/// `queue` method, as on the oracle.
#[test]
fn a_pinned_queue_wait_gets_the_line_another_activity_queues() {
    for wait in QUEUE_WAITS {
        for queue in ["queue 'fed'", ".rexxqueue~new~queue('fed')"] {
            let outcome = run(&format!(
                "t = .feeder~new~start('go')\ninterpret \"/*pinned*/ {wait}\"\nsay 'main got' x\n\
                 say t~result\n::class feeder\n::method go\n  call SysSleep 0.5\n  {queue}\n\
                 \x20 return 'fed'\n"
            ));
            assert_eq!(
                (outcome.exit_code, stdout(&outcome), stderr(&outcome)),
                (0, "main got fed\nfed\n".to_owned(), String::new()),
                "{wait} {queue}"
            );
        }
    }
}

/// A wait for a line of the session queue while every other activity waits
/// for something nothing can end is refused as a wait nothing can end, exit
/// code 120, pinned or not, where the oracle blocks for ever (Deviation 20).
// spec: conc.activities.deviation.20
#[test]
fn a_queue_wait_the_other_activities_cannot_end_is_refused() {
    for wait in [
        "x = .rexxqueue~new~lineIn",
        "interpret '/*pinned*/ x = .rexxqueue~new~lineIn'",
    ] {
        let outcome = run_with(
            &format!(
                "m = .reader~new~start('go')\nsay 'result' m~result\n\
                 ::class reader\n::method go\n  {wait}\n  return x\n"
            ),
            Invocation::none().with_deadline(std::time::Duration::from_secs(30)),
        );
        assert_eq!(
            (outcome.exit_code, stdout(&outcome), stderr(&outcome)),
            (
                120,
                String::new(),
                "correxxt: a wait that nothing left to run can end is not implemented\n".to_owned()
            ),
            "{wait}"
        );
    }
}

/// The worktree's `build/lib`, which holds the extensions built from the
/// oracle's test sources.
fn build_libraries() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/lib")
        .canonicalize()
        .expect("the worktree's build/lib is two directories above this crate")
}

/// Once an external native library has loaded, a wait nothing left to run
/// can end is not refused (Deviation 20): a thread the library started may
/// attach later and end it. The run goes on until its deadline, where a
/// program that loaded no such library is refused at once
/// ([`the_result_of_a_message_never_sent_is_refused`]), both by main's own
/// wait and by a started activity's at the program's end.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the run must last until its deadline"
)]
fn a_wait_after_an_external_library_loaded_is_not_refused() {
    let environment = vec![(
        b"LD_LIBRARY_PATH".to_vec(),
        build_libraries().into_os_string().into_encoded_bytes(),
    )];
    for source in [
        "say 'waits'\nsay .message~new('abc', 'length')~result\n\
         ::requires 'orxmethod' LIBRARY\n",
        ".w~new~start('WAITON', .message~new('abc', 'length'))\nsay 'main done'\n\
         ::requires 'orxmethod' LIBRARY\n\
         ::class w\n::method waiton\n  use arg m\n  say 'waits'\n  return m~result\n",
    ] {
        let began = std::time::Instant::now();
        let outcome = run_until_its_deadline(
            source,
            Invocation::none()
                .with_environment(environment.clone())
                .with_deadline(std::time::Duration::from_secs(2)),
        );
        assert!(
            began.elapsed() >= std::time::Duration::from_secs(2),
            "the wait ended before the deadline: {} {}",
            outcome.exit_code,
            stderr(&outcome)
        );
        assert!(
            !stderr(&outcome).contains("a wait that nothing left to run can end"),
            "{}",
            stderr(&outcome)
        );
        assert!(stdout(&outcome).contains("waits\n"), "{}", stdout(&outcome));
    }
}

/// Whether waits are refused as unending: a library built into the
/// interpreter leaves it on, a classic library's load turns it off, and the
/// interpreter's dropping of the function, which `RxFuncDrop` does besides
/// the service's registration, does not turn it on again.
#[test]
fn the_switch_stays_off_after_a_classic_load_and_drop() {
    let mut interp = Interp::new();
    interp.adopt_environment(vec![(
        b"LD_LIBRARY_PATH".to_vec(),
        build_libraries().into_os_string().into_encoded_bytes(),
    )]);
    assert!(interp.refuses_unending_waits());
    assert!(matches!(
        interp.resolve_library(b"rxmath"),
        crate::LibraryLoad::Loaded(_)
    ));
    assert!(
        interp.refuses_unending_waits(),
        "a library built into the interpreter counted"
    );
    let entry = interp.load_classic_procedure(b"orxclassic1", b"MyTestExtFunc");
    assert!(
        entry.is_some(),
        "liborxclassic1.so did not load from build/lib"
    );
    assert!(!interp.refuses_unending_waits());
    interp
        .classic_functions
        .insert(b"MYTESTEXTFUNC".to_vec(), entry.expect("loaded"));
    interp.classic_functions.remove(b"MYTESTEXTFUNC".as_slice());
    interp.routines_changed();
    assert!(!interp.refuses_unending_waits());
}

/// A run of `source` with `build/lib` on the library path, bounded by a
/// deadline, with `library` (a `::REQUIRES` directive or nothing) after it.
fn run_loading(source: &str, library: &str) -> Outcome {
    finished(run_loading_until_its_deadline(source, library))
}

/// [`run_loading`] for a test that waits for the deadline on purpose: a run
/// stopped at it is handed back, not failed.
fn run_loading_until_its_deadline(source: &str, library: &str) -> Outcome {
    run_until_its_deadline(&format!("{source}{library}"), finding_libraries())
}

/// An invocation with `build/lib` on the library path and a deadline.
fn finding_libraries() -> Invocation {
    Invocation::none()
        .with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            build_libraries().into_os_string().into_encoded_bytes(),
        )])
        .with_deadline(std::time::Duration::from_secs(10))
}

/// [`a_pinned_queue_wait_only_a_buried_activity_can_end_is_refused_without_threads`] with an
/// external native library loaded: the wait goes on (Deviation 14), and once
/// it has waited five seconds with nothing else left to run, stderr says so,
/// naming the activity it keeps from running. The run then lasts until its
/// deadline.
// spec: conc.locks.deviation.14
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the run must last until its deadline"
)]
fn a_pinned_queue_wait_only_a_buried_activity_can_end_is_reported_without_threads() {
    let began = std::time::Instant::now();
    let outcome = run_without_threads_until_its_deadline(
        &format!(
            "{}{}",
            BURIED_FEEDER.replace("$WAIT", QUEUE_WAITS[0]),
            LOADED_OR_NOT[0]
        ),
        finding_libraries(),
    );
    assert!(
        began.elapsed() >= std::time::Duration::from_secs(10),
        "the wait ended before the deadline: {} {}",
        outcome.exit_code,
        stderr(&outcome)
    );
    assert_eq!(stdout(&outcome), "main waits\n");
    // The seconds the line names are at least the five after which it is
    // written, and fewer than the deadline's, so a loaded machine that writes
    // it late still passes.
    let stderr = stderr(&outcome);
    let waited = stderr
        .strip_prefix("correxxt: a pinned wait has waited ")
        .and_then(|rest| {
            rest.split_once(
                " s for a queue's line while activity 1, which it keeps from running, makes no \
                 progress\ncorrexxt: the run exceeded its deadline\n",
            )
        })
        .filter(|(_, rest)| rest.is_empty())
        .and_then(|(seconds, _)| seconds.parse::<u64>().ok());
    assert!(
        waited.is_some_and(|seconds| (5..10).contains(&seconds)),
        "{stderr}"
    );
}

/// A program waiting on something outside the process that another process
/// ends: an untimed `SockAccept` of a listening socket, which a connection
/// another process makes ends, and a command that runs until a file exists,
/// which another process creates. `$OUTSIDE` starts that process `$DELAY`
/// seconds later; `$FEED` is what an activity of the program would do to end
/// the wait instead; `$WAIT` is the wait. Each is `(setup, outside, feed,
/// wait, what the stall line names)`.
#[cfg(unix)]
const OUTSIDE_WAITS: [(&str, &str, &str, &str, &str); 2] = [
    (
        "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
         a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
         call SockBind s, 'a.'\ncall SockListen s, 1\ncall SockGetSockName s, 'n.'\n\
         .local~target = n.port\n",
        "'(sleep $DELAY; bash -c \"exec 3<>/dev/tcp/127.0.0.1/'n.port'\") >/dev/null 2>&1 &'",
        "c = SockSocket('AF_INET', 'SOCK_STREAM', 0); b.family = 'AF_INET'; \
         b.port = .target; b.addr = '127.0.0.1'; call SockConnect c, 'b.'",
        "x = SockAccept(s) >= 0",
        "a socket",
    ),
    (
        ".local~target = '$FLAG'\n",
        "'(sleep $DELAY; touch $FLAG) >/dev/null 2>&1 &'",
        "call lineout .target, 'x'; call lineout .target",
        "'while [ ! -e $FLAG ]; do sleep 0.1; done; rm -f $FLAG'; x = rc = 0",
        "a command's end",
    ),
];

/// A run of [`OUTSIDE_WAITS`]' program `index`, with the outside process
/// `delay` seconds later where there is a delay, `wait` as the program's
/// body, in which `$WAIT` is the wait, and a file of its own as `$FLAG`,
/// removed after the run, as an activity may write it once the wait is over.
/// Answers the program and the run's outcome.
#[cfg(unix)]
fn run_outside_wait(index: usize, delay: Option<u32>, wait: &str) -> (String, Outcome) {
    run_outside_wait_by(index, delay, wait, run_with)
}

/// [`run_outside_wait`], run by `run`.
#[cfg(unix)]
fn run_outside_wait_by(
    index: usize,
    delay: Option<u32>,
    wait: &str,
    run: fn(&str, Invocation) -> Outcome,
) -> (String, Outcome) {
    let (setup, outside, feed, plain, _) = OUTSIDE_WAITS[index];
    let flag = std::env::temp_dir().join(format!(
        "correxxt-outside-wait-{}-{index}-{}",
        std::process::id(),
        delay.unwrap_or(0)
    ));
    let _ = std::fs::remove_file(&flag);
    let outside = delay.map_or(String::new(), |delay| {
        outside.replace("$DELAY", &delay.to_string())
    });
    let source = format!(
        "{setup}{outside}\n{wait}\n::requires 'rxsock' LIBRARY\n\
         ::class feeder\n::method go\n  interpret \"/*pinned*/ call SysSleep 1; $FEED\"\n  return 'fed'\n"
    )
    .replace("$WAIT", plain)
    .replace("$FEED", feed)
    .replace("$FLAG", &flag.to_string_lossy());
    let outcome = run(
        &source,
        Invocation::none().with_deadline(std::time::Duration::from_secs(30)),
    );
    let _ = std::fs::remove_file(&flag);
    (source, outcome)
}

/// [`run_with`] on an interpreter with neither the process's socket reactor
/// nor a pool thread to wait for sockets, so that a socket wait polls its
/// sockets on a short sleep, as where the platform has no reactor and the
/// system refuses a thread.
#[cfg(unix)]
fn run_polling_sockets(source: &str, invocation: Invocation) -> Outcome {
    let text = source.as_bytes().to_vec();
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            crate::set_pool_bound(0);
            crate::set_refuse_socket_reactor();
            crate::execute_on(
                b"/tmp/scheduler.rex",
                text,
                false,
                invocation,
                Some(crate::INTERPRETER_STACK_BYTES),
            )
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run answers")
}

/// Main waits inside a pinned `INTERPRET` for something outside the process, which the
/// feeder, whose own wait inside a pinned `INTERPRET` began first, ends in the process.
const NESTED_OUTSIDE_WAIT: &str = "t = .feeder~new~start('go')\ncall SysSleep 0.3\n\
    say 'main waits'\ninterpret \"/*pinned*/ $WAIT\"\nsay 'main got' x\nsay t~result";

/// A pinned wait on something outside the process ends once an activity whose
/// own pinned wait began first ends it, as on the oracle.
// spec: conc.activities.waiting
#[cfg(unix)]
#[test]
fn a_pinned_outside_wait_is_ended_by_an_activity_that_waited_before_it() {
    for index in 0..OUTSIDE_WAITS.len() {
        let (source, outcome) = run_outside_wait(index, None, NESTED_OUTSIDE_WAIT);
        assert_eq!(
            (stdout(&outcome), stderr(&outcome), outcome.exit_code),
            ("main waits\nmain got 1\nfed\n".to_owned(), String::new(), 0),
            "{source}"
        );
    }
}

/// Without threads, a pinned wait for a socket that only an activity suspended
/// beneath it would end in the process goes on, as another process may end it,
/// even where waits are refused as unending (Deviation 14); once it has waited
/// five seconds with nothing else left to run, stderr says so, naming the
/// activity it keeps from running. What the other process does later ends it,
/// and the activity beneath goes on.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_outside_wait_only_a_buried_activity_would_end_is_reported_and_goes_on() {
    let (source, outcome) =
        run_outside_wait_by(0, Some(7), NESTED_OUTSIDE_WAIT, run_without_threads);
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), 0),
        "{source}\n{}",
        stderr(&outcome)
    );
    assert_pinned_stall(&stderr(&outcome), "a socket");
}

/// Asserts that `stderr` is the one line that reports a pinned wait for
/// `waits_for` while activity 1, set aside below it, makes no progress. The
/// seconds the line names are at least the five after which it is written,
/// and fewer than the seven after which the other process ends the wait, so
/// a loaded machine that writes it late still passes.
#[cfg(unix)]
fn assert_pinned_stall(stderr: &str, waits_for: &str) {
    let waited = stderr
        .strip_prefix("correxxt: a pinned wait has waited ")
        .and_then(|rest| {
            rest.strip_suffix(&format!(
                " s for {waits_for} while activity 1, which it keeps from running, makes no \
                 progress\n"
            ))
        })
        .and_then(|seconds| seconds.parse::<u64>().ok());
    assert!(
        waited.is_some_and(|seconds| (5..7).contains(&seconds)),
        "{waits_for}: {stderr}"
    );
}

/// [`a_pinned_outside_wait_only_a_buried_activity_would_end_is_reported_and_goes_on`]'s socket
/// wait where neither the process's reactor nor a pool thread waits for the sockets, so the wait
/// polls them on a short sleep: it is watched as the others are, and stderr says that it waits.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_socket_wait_that_polls_is_reported_and_goes_on() {
    let (source, outcome) =
        run_outside_wait_by(0, Some(7), NESTED_OUTSIDE_WAIT, run_polling_sockets);
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), 0),
        "{source}\n{}",
        stderr(&outcome)
    );
    assert_pinned_stall(&stderr(&outcome), "a socket");
}

/// [`run_with`] on an interpreter whose first socket wait waits with the
/// process's reactor or a pool thread for three seconds only, after which it
/// can have neither, so that the wait switches to polling its sockets on a
/// short sleep three seconds in.
#[cfg(unix)]
fn run_switching_to_polling(source: &str, invocation: Invocation) -> Outcome {
    run_switching_to_polling_after(3, source, invocation)
}

/// [`run_switching_to_polling`] with the switch `seconds` in.
#[cfg(unix)]
fn run_switching_to_polling_after(seconds: u64, source: &str, invocation: Invocation) -> Outcome {
    let text = source.as_bytes().to_vec();
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            crate::set_pool_bound(0);
            crate::set_lapse_socket_helper(std::time::Duration::from_secs(seconds));
            crate::execute_on(
                b"/tmp/scheduler.rex",
                text,
                false,
                invocation,
                Some(crate::INTERPRETER_STACK_BYTES),
            )
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run answers")
}

/// [`a_pinned_socket_wait_that_polls_is_reported_and_goes_on`] where the
/// wait switches to polling three seconds in: the watch counts from the
/// wait's start, not from the switch, so the line comes five seconds after
/// the wait began, before the other process ends it seven seconds in, and
/// names the seconds the wait has lasted.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_socket_wait_that_switches_to_polling_is_reported_from_its_start() {
    let (source, outcome) =
        run_outside_wait_by(0, Some(7), NESTED_OUTSIDE_WAIT, run_switching_to_polling);
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), 0),
        "{source}\n{}",
        stderr(&outcome)
    );
    assert_pinned_stall(&stderr(&outcome), "a socket");
}

/// [`a_pinned_socket_wait_that_switches_to_polling_is_reported_from_its_start`]
/// with the switch seven seconds in, after the wait's line was written, and
/// the other process ending the wait ten seconds in: the wait is reported
/// once, not again once it polls.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_socket_wait_reported_before_it_switches_to_polling_is_reported_once() {
    let (source, outcome) =
        run_outside_wait_by(0, Some(10), NESTED_OUTSIDE_WAIT, |source, invocation| {
            run_switching_to_polling_after(7, source, invocation)
        });
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), 0),
        "{source}\n{}",
        stderr(&outcome)
    );
    assert_pinned_stall(&stderr(&outcome), "a socket");
}

/// [`run_with`] on an interpreter whose first socket wait's reactor or
/// pool-thread wait ends `seconds` after it starts, before the wait is over,
/// and is replaced by another, so that the wait goes on off the baton.
#[cfg(unix)]
fn run_replacing_socket_helper_after(
    seconds: u64,
    source: &str,
    invocation: Invocation,
) -> Outcome {
    let text = source.as_bytes().to_vec();
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            crate::set_pool_bound(0);
            crate::set_lapse_socket_helper_replaced(std::time::Duration::from_secs(seconds));
            crate::execute_on(
                b"/tmp/scheduler.rex",
                text,
                false,
                invocation,
                Some(crate::INTERPRETER_STACK_BYTES),
            )
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run answers")
}

/// [`a_pinned_socket_wait_that_switches_to_polling_is_reported_from_its_start`]
/// where the wait's reactor or pool-thread wait ends three seconds in and
/// another takes its place: the watch counts from the wait's start, not
/// from the second's, so the line comes five seconds after the wait began,
/// before the other process ends it seven seconds in.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_socket_wait_whose_helper_is_replaced_is_reported_from_its_start() {
    let (source, outcome) =
        run_outside_wait_by(0, Some(7), NESTED_OUTSIDE_WAIT, |source, invocation| {
            run_replacing_socket_helper_after(3, source, invocation)
        });
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), 0),
        "{source}\n{}",
        stderr(&outcome)
    );
    assert_pinned_stall(&stderr(&outcome), "a socket");
}

/// [`a_pinned_socket_wait_whose_helper_is_replaced_is_reported_from_its_start`]
/// with the replacement six seconds in, after the wait's line was written,
/// and the other process ending the wait thirteen seconds in: the wait is
/// reported once, not again five seconds after the replacement.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_socket_wait_reported_before_its_helper_is_replaced_is_reported_once() {
    let (source, outcome) =
        run_outside_wait_by(0, Some(13), NESTED_OUTSIDE_WAIT, |source, invocation| {
            run_replacing_socket_helper_after(6, source, invocation)
        });
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), 0),
        "{source}\n{}",
        stderr(&outcome)
    );
    assert_pinned_stall(&stderr(&outcome), "a socket");
}

/// [`a_pinned_socket_wait_that_polls_is_reported_and_goes_on`] with the
/// other process ending the wait after a second, before it is reported, and
/// a pinned sleep after it longer than the stall bound: the ended wait leaves
/// no watch behind, so stderr does not report the sleep as a wait for a
/// socket.
// spec: conc.locks.deviation.14
#[cfg(unix)]
#[test]
fn a_pinned_socket_wait_that_polls_leaves_no_watch_once_it_ends() {
    let (source, outcome) = run_outside_wait_by(
        0,
        Some(1),
        "t = .feeder~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
         interpret \"/*pinned*/ $WAIT\"\nsay 'main got' x\ninterpret \"/*pinned*/ call SysSleep 7\"\nsay t~result",
        run_polling_sockets,
    );
    assert_eq!(
        (stdout(&outcome), stderr(&outcome), outcome.exit_code),
        ("main waits\nmain got 1\nfed\n".to_owned(), String::new(), 0),
        "{source}"
    );
}

/// A wait on something outside the process, a socket or a command's end,
/// with no other activity alive, is not refused as one nothing can end, as
/// another process may end it (`r[conc.activities.waiting]`), and what the
/// other process does ends it without a word.
// spec: conc.activities.waiting
#[cfg(unix)]
#[test]
fn an_outside_wait_another_process_ends_is_not_refused() {
    for index in 0..OUTSIDE_WAITS.len() {
        for wait in ["$WAIT", "interpret \"/*pinned*/ $WAIT\""] {
            let (source, outcome) =
                run_outside_wait(index, Some(1), &format!("{wait}\nsay 'got' x"));
            assert_eq!(
                (stdout(&outcome), stderr(&outcome), outcome.exit_code),
                ("got 1\n".to_owned(), String::new(), 0),
                "{source}"
            );
        }
    }
}

/// A pinned socket wait with a timeout ends by itself, so it is not watched
/// as stalled however long it lasts, even, without threads, with only an
/// activity suspended beneath it left to run.
#[cfg(unix)]
#[test]
fn a_pinned_timed_socket_wait_is_not_reported_as_stalled() {
    let (source, outcome) = run_outside_wait_by(
        0,
        None,
        "t = .feeder~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
         interpret \"/*pinned*/ r.0 = 1; r.1 = s; w.0 = 0; e.0 = 0; x = SockSelect('r.', 'w.', 'e.', 6)\"\n\
         say 'main got' x\nsay t~result",
        run_without_threads,
    );
    assert_eq!(
        (stdout(&outcome), stderr(&outcome), outcome.exit_code),
        ("main waits\nmain got 0\nfed\n".to_owned(), String::new(), 0),
        "{source}"
    );
}

/// The `::REQUIRES` of an external native library, and none.
const LOADED_OR_NOT: [&str; 2] = ["::requires 'orxmethod' LIBRARY\n", ""];

/// A wait, with `result` or `wait`, for a message whose send the waiting
/// activity itself runs and has not replied to is refused, rc 120, whether or
/// not an external native library has loaded (Deviation 20).
#[test]
fn a_wait_on_the_activitys_own_unreplied_message_is_refused_whatever_was_loaded() {
    // The message completes only when its method returns, and its method is
    // what waits, so a thread the library starts could not end the wait.
    for source in [
        "m = .message~new(.k~new, 'run')\n.environment~mm = m\nm~send\nsay 'not reached'\n\
         ::class k\n::method run\n  say 'in run'\n  say .environment~mm~result\n",
        "m = .message~new(.k~new, 'run')\n.environment~mm = m\nm~send\nsay 'not reached'\n\
         ::class k\n::method run\n  say 'in run'\n  .environment~mm~wait\n",
        "m = .message~new(.k~new, 'run')\n.environment~mm = m\nm~start\nsay 'main ends'\n\
         ::class k\n::method run\n  say 'in run'\n  say .environment~mm~result\n",
    ] {
        for library in LOADED_OR_NOT {
            let outcome = run_loading(source, library);
            assert_eq!(
                (outcome.exit_code, stderr(&outcome).as_str()),
                (
                    120,
                    "correxxt: a wait that nothing left to run can end is not implemented\n"
                ),
                "{source}{library}"
            );
            assert!(
                stdout(&outcome).contains("in run\n") && !stdout(&outcome).contains("not reached"),
                "{source}{library}: {}",
                stdout(&outcome)
            );
        }
    }
}

/// A started activity's wait on its own unreplied message lets the other
/// activities run on, whether or not an external native library has loaded
/// (Deviation 20): the main program prints all its lines, or reports its
/// error, before the wait is refused, rc 120.
#[test]
fn a_wait_on_the_activitys_own_message_is_refused_once_nothing_else_runs() {
    let method = "::class k\n::method run\n  say 'in run'\n  say .environment~mm~result\n";
    let start = "m = .message~new(.k~new, 'run')\n.environment~mm = m\nm~start\n";
    let printing = format!(
        "{start}do i = 1 to 3\n  call SysSleep 0.1\n  say 'main' i\nend\nsay 'main done'\n{method}"
    );
    let raising = format!("{start}call SysSleep 0.2\nsay 'main' 1\nx = 1 + 'a'\n{method}");
    let refusal = "correxxt: a wait that nothing left to run can end is not implemented\n";
    for library in LOADED_OR_NOT {
        let outcome = run_loading(&printing, library);
        assert_eq!(
            (outcome.exit_code, stdout(&outcome), stderr(&outcome)),
            (
                120,
                "in run\nmain 1\nmain 2\nmain 3\nmain done\n".to_owned(),
                refusal.to_owned()
            ),
            "{library}"
        );
        let outcome = run_loading(&raising, library);
        let error = stderr(&outcome);
        assert_eq!(
            (outcome.exit_code, stdout(&outcome)),
            (120, "in run\nmain 1\n".to_owned()),
            "{library}: {error}"
        );
        assert!(
            error.contains("Error 41.1:") && error.ends_with(refusal),
            "{library}: {error}"
        );
    }
}

/// Once its method has replied, a message's `result` and `wait` from that
/// method's continuation answer at once: the reply settled the result.
#[test]
fn a_wait_on_the_activitys_own_replied_message_answers() {
    let source = ".environment~done = .eventsemaphore~new\n\
                  m = .message~new(.k~new, 'run')\n.environment~mm = m\nr = m~send\n\
                  .environment~done~wait\nsay 'sent' r\n\
                  ::class k\n::method run\n  reply 'r'\n  say 'result' .environment~mm~result\n\
                  .environment~mm~wait\n  say 'waited'\n  .environment~done~post\n";
    for library in LOADED_OR_NOT {
        let outcome = run_loading(source, library);
        assert_eq!(
            (outcome.exit_code, stdout(&outcome), stderr(&outcome)),
            (0, "result r\nwaited\nsent r\n".to_owned(), String::new()),
            "{library}"
        );
    }
}

/// A ring of two activities, each waiting for the result of the message the
/// other runs, raises 98.905 in the one whose wait closes it, also after an
/// external native library has loaded, where a wait nothing can end is no
/// longer refused (`r[conc.locks.deadlock]`).
#[test]
fn a_ring_of_message_waits_raises_after_a_library_loaded() {
    let source = ".environment~ma = .message~new(.k~new, 'waitfor', 'i', 'MB')\n\
                  .environment~mb = .message~new(.k~new, 'waitfor', 'i', 'MA')\n\
                  .environment~ma~start\n.environment~mb~start\ncall SysSleep 1\n\
                  say 'a' .environment~ma~completed .environment~ma~hasError\n\
                  say 'b' .environment~mb~completed .environment~mb~hasError\n\
                  ::class k\n::method waitfor\n  use arg other\n  call SysSleep 0.1\n\
                  return .environment~entry(other)~result\n";
    let outcome = run_loading(source, LOADED_OR_NOT[0]);
    assert_eq!(
        (outcome.exit_code, stdout(&outcome)),
        (0, "a 1 1\nb 1 1\n".to_owned()),
        "{}",
        stderr(&outcome)
    );
    assert_eq!(
        stderr(&outcome).matches("Error 98.905:").count(),
        2,
        "{}",
        stderr(&outcome)
    );
}

/// A library a host registers with the interpreter counts as an external one
/// loaded: waits are no longer refused as unending (Deviation 20).
#[test]
fn a_library_a_host_registers_turns_the_switch_off() {
    use correxxt_api::callbacks::Surface as _;
    let mut interp = Interp::new();
    assert!(interp.refuses_unending_waits());
    assert!(interp.register_library(
        b"REXXEMBEDDING",
        Ok(Some(correxxt_api::load::routines_only(&[])))
    ));
    // The old private root name is now an ordinary registered library.
    assert!(!interp.refuses_unending_waits());
}

/// An ended activity's thread context stays with the interpreter, so an
/// address an extension took from it during a native call stays valid; a
/// native call on a started activity reads the instance through it.
#[test]
fn an_ended_activitys_thread_context_is_kept() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/lib")
        .canonicalize()
        .expect("the worktree's build/lib is two directories above this crate");
    let source = b"m = .k~new~start('V')\nsay m~result\n::class k\n\
                   ::method v external \"LIBRARY orxmethod TestInterpreterVersion\"\n"
        .to_vec();
    let kept = std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let mut interp = Interp::new();
            interp.adopt_environment(vec![(
                b"LD_LIBRARY_PATH".to_vec(),
                directory.into_os_string().into_encoded_bytes(),
            )]);
            let program = parse_program(source).expect("the program parses");
            let ran = interp
                .bootstrap_library()
                .and_then(|()| interp.run(program))
                .and_then(|_| interp.run_started_activities());
            assert!(ran.is_ok(), "{}", String::from_utf8_lossy(&interp.trace));
            assert_eq!(String::from_utf8_lossy(&interp.out), "328448\n");
            assert_eq!(interp.activity.pin_depth, 0);
            let kept = interp.activities.retired().len();
            // The call an extension that kept the started activity's instance
            // makes once that activity has ended.
            let version = interp
                .activities
                .retired()
                .first()
                .map(correxxt_api::ffi::ThreadContext::interpreter_version_through_instance);
            assert_eq!(version, Some(328_448));
            assert!(interp.terminate().is_empty());
            kept
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run did not panic");
    assert_eq!(kept, 1, "the started activity's context was not kept");
}

/// An activity that made no native call and ran no package hook made no
/// thread context, so its end retains nothing: a started send and a `REPLY`'s
/// continuation, both ended before termination.
#[test]
fn an_activity_without_a_native_call_retains_no_thread_context() {
    let source = b"m = .k~new~start('v')\nsay m~result\nsay .k~new~r\n\
                   ::class k\n::method v\n  return 'started'\n\
                   ::method r\n  reply 'replied'\n  say 'rest'\n"
        .to_vec();
    let kept = std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let mut interp = Interp::new();
            let program = parse_program(source).expect("the program parses");
            let ran = interp
                .bootstrap_library()
                .and_then(|()| interp.run(program))
                .and_then(|_| interp.run_started_activities());
            assert!(ran.is_ok(), "{}", String::from_utf8_lossy(&interp.trace));
            assert_eq!(
                String::from_utf8_lossy(&interp.out),
                "started\nreplied\nrest\n"
            );
            assert!(interp.activities.idle.iter().all(Option::is_none));
            let kept = interp.activities.retired().len();
            assert!(interp.terminate().is_empty());
            kept
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run did not panic");
    assert_eq!(kept, 0, "an ended activity's unmade context was kept");
}

/// A cold worker needs the spare record. Each later wait switches from
/// main to the started activity and back, without a third switch.
#[test]
fn a_warm_worker_switches_straight_from_the_waiter() {
    crate::on_interpreter_thread(|| {
        let mut interp = Interp::new();
        interp.main_stays = true;
        assert!(interp.bootstrap_library().is_ok());
        let program = parse_program(
            b"o = .t~new\ndo 4\n  say o~start('w')~result\nend\n\
              ::class t\n::method w unguarded\n  return 1\n"
                .to_vec(),
        )
        .expect("the program parses");
        let before = interp.activities.switches();
        let cold = u64::from(interp.activities.nobody.is_none());
        assert!(interp.run(program).is_ok());
        assert_eq!(interp.out, b"1\n1\n1\n1\n");
        assert_eq!(interp.activities.switches() - before, 8 + cold);
        assert!(interp.terminate().is_empty());
        ((), None)
    });
}

/// Post after the caller has parked but before the worker picks, without
/// relying on the relative speed of two threads.
#[test]
fn a_post_in_transit_is_served_with_nobody_running() {
    use super::{MAIN, NOBODY, Posted, Scheduler};
    let mut interp = Interp::new();
    interp.switch_to_nobody(false);
    interp.switch_to(MAIN, false);
    let idle = interp.new_activity();
    let next = interp.spawn(idle);
    interp.activities.handoff = Some(next);
    let id = interp.park_for_worker(MAIN, false);
    assert_eq!(interp.activities.running, MAIN);
    interp.timer.inbox().post(Posted::TraceAll(true));
    assert_eq!(interp.next_runnable(NOBODY, 0, false).unwrap(), Some(next));
    assert!(interp.trace_switchable);
    assert_eq!(interp.activities.running, NOBODY);
    interp.switch_to(next, false);
    interp.switch_to(MAIN, true);
    assert!(!interp.turn_back(MAIN, id).unwrap());
    assert!(interp.terminate().is_empty());
}

/// An unowned vacancy server files an instance trace request without a
/// running activation. It still makes subsequent compilation switchable.
#[test]
fn an_unowned_strand_files_an_instance_trace_request() {
    use super::{MAIN, NOBODY};
    let mut interp = Interp::new();
    interp.switch_to_nobody(false);
    assert_eq!(interp.activities.running, NOBODY);
    assert!(interp.running_activation().is_none());
    assert!(!interp.trace_switchable);
    interp.set_external_trace_all(true);
    assert!(interp.trace_switchable);
    assert!(!interp.activity.clause_state.instance_trace_started);
    interp.set_external_trace_all(false);
    interp.switch_to(MAIN, false);
    assert!(interp.terminate().is_empty());
}

/// `Halt` and `SetTrace` through the instance reach the interpreter while it
/// is live and post nothing once it has terminated, though the kept root
/// context still holds its requester (`r[native.threads.trace]`).
#[test]
fn a_request_through_the_instance_after_termination_posts_nothing() {
    let mut interp = Interp::new();
    let table = interp.activities.thread_table.clone();
    let root = interp.thread_context();
    let inbox = interp.timer.inbox();
    table.halt_and_set_trace_through_instance(true);
    assert_eq!(
        inbox.drain().len(),
        2,
        "a live interpreter's inbox missed a request"
    );
    assert!(interp.terminate().is_empty());
    table.halt_and_set_trace_through_instance(true);
    assert_eq!(
        inbox.drain().len(),
        0,
        "a terminated interpreter's inbox grew"
    );
    drop(interp);
    drop(root);
    table.halt_and_set_trace_through_instance(false);
    assert_eq!(inbox.drain().len(), 0, "a dropped interpreter's inbox grew");
}

/// A halt naming the activity that ran native code on a thread reaches no activity that has since
/// got its handle, whose native code ran on no such thread, and one naming an activity whose trace
/// line is being delivered goes to the activity that delivers it
/// (`r[instr.trace.delivery.owner]`).
// spec: native.threads.named
#[test]
fn a_named_halt_passes_over_a_reused_handle_and_a_delivery_takes_its_owners() {
    use super::{ActivityId, MAIN, Named};
    let mut interp = Interp::new();
    let thread = crate::signal::current_thread();
    let named = Named::Running {
        activity: MAIN,
        thread,
    };
    assert!(!interp.halt_named(named), "main ran no native code here");
    drop(interp.enter_native());
    assert!(interp.halt_named(named));
    let delivery = ActivityId(1);
    interp.activities.delivery_owners.insert(delivery, MAIN);
    assert!(
        !interp.halt_named(named),
        "main is halted beside its line's delivery"
    );
}

/// A request that reaches a closed inbox is not posted, so one that a `Halt`
/// racing the close got past the instance's check posts nothing either
/// (`r[native.threads.trace]`).
#[test]
fn a_halt_or_trace_request_to_a_closed_inbox_posts_nothing() {
    let interp = Interp::new();
    let inbox = interp.timer.inbox();
    inbox.close();
    inbox.post_halt();
    inbox.post_trace_all(true);
    assert_eq!(inbox.drain().len(), 0, "a closed inbox took a request");
    assert!(
        !inbox.requests().pending(crate::timer::HALT),
        "a closed inbox's request flag was set"
    );
}

/// A callback that runs in a call's vacancy files the call's return, and the vacancy is then handed
/// to a thread that serves it: the caller is ready as that thread begins, and nothing counts as in
/// flight, so the thread hands the baton on rather than idling for a return that has come.
// spec: native.threads.blocking
#[test]
fn a_return_filed_before_its_vacancy_is_served_readies_the_caller() {
    use super::MAIN;

    for returns_first in [true, false] {
        let mut interp = Interp::new();
        interp.push_vacancy(1);
        if returns_first {
            interp.vacancy_returned(MAIN, 1);
        }
        assert!(interp.activities.ready.is_empty());
        interp.begin_strand_above(MAIN, 1, std::thread::current().id());
        assert_eq!(
            interp.activities.in_flight,
            usize::from(!returns_first),
            "returns first: {returns_first}"
        );
        if !returns_first {
            interp.vacancy_returned(MAIN, 1);
        }
        assert_eq!(interp.activities.in_flight, 0);
        assert_eq!(interp.activities.ready, [MAIN]);
    }
}

/// Halt reaches the main and running attached activations. The second attached callback
/// is already held at that point, but it has no running activation to halt yet.
// spec: native.threads.halt, conc.locks.deviation.14
#[test]
fn a_held_callback_runs_after_an_instance_halt() {
    use super::{DrainAt, Posted, Recall, Recaller};
    use crate::{Activation, Failure, island::wait_served, plan::BodyKey};
    use std::rc::Rc;

    fn push_probe(interp: &mut Interp) {
        let program = Rc::new(LoadedProgram::from(
            parse_program(b"nop".to_vec()).expect("a NOP program"),
        ));
        let program_id = interp.programs.insert(Rc::clone(&program));
        let plan = interp.plan_for(
            BodyKey {
                program: program_id,
                directive: None,
            },
            &program.main,
            &program.symbols,
            &program.source,
        );
        let slots = interp.roots.push_slots(plan.len());
        let id = interp.next_activation_id();
        interp.push_activation(Activation::new(id, program, program_id, plan, slots));
    }

    fn probe_halt(interp: &mut Interp) -> Result<bool, Failure> {
        let halt = interp.take_requested_halt();
        let ended = interp.pop_activation().expect("the test frame");
        interp.roots.activity_mut().pop_slots(ended.frame);
        halt
    }

    let mut interp = Interp::new();
    push_probe(&mut interp);
    let main = interp.activities.running;
    let first = interp.pending_attached_context().expect("first attachment");
    let first = interp.file_attached(first).expect("first activity");
    interp.swap_running(first, main);
    push_probe(&mut interp);
    interp.pretend_callback_runs(true);

    let held = interp
        .pending_attached_context()
        .expect("second attachment");
    let baton = crate::sync::Arc::clone(&interp.baton);
    let worker = std::thread::spawn(move || {
        let Some(mut lent) = wait_served(&baton, true) else {
            return false;
        };
        let interp = lent.interp();
        push_probe(interp);
        matches!(probe_halt(interp), Ok(false))
    });
    let inbox = interp.timer.inbox();
    inbox.post(Posted::Recall(Recall {
        by: Recaller::Context(held),
        thread: worker.thread().id(),
        stack: crate::scheduler::RecallStack::Unknown,
        asks: crate::scheduler::Asks::Run,
    }));
    interp.drain_completions(DrainAt::MidRun);
    assert_eq!(interp.activities.held.len(), 1);

    inbox.post_halt();
    interp.drain_completions(DrainAt::MidRun);
    assert_eq!(interp.activities.held.len(), 1);
    assert!(
        matches!(probe_halt(&mut interp), Err(Failure::Raised(e)) if (e.number, e.sub) == (4, 1)),
        "the running callback missed 4.1"
    );
    interp.pretend_callback_runs(false);
    interp.swap_running(main, first);
    assert!(
        matches!(probe_halt(&mut interp), Err(Failure::Raised(e)) if (e.number, e.sub) == (4, 1)),
        "main missed 4.1"
    );
    interp.drain_completions(DrainAt::Stopped);
    assert!(interp.activities.held.is_empty());
    assert!(worker.join().expect("the held callback ran"));
}

/// A pool thread's call back into the interpreter, from a native call that
/// runs off the baton, waits in the same hold as an attached thread's
/// callback while a callback runs, and the two are served in the order they
/// arrived once it no longer runs (`r[conc.locks.deviation.14]`).
// spec: conc.locks.deviation.14
#[test]
fn a_pool_threads_recall_is_held_with_the_callbacks_in_arrival_order() {
    use super::{DrainAt, Posted, Recall, Recaller};
    use crate::island::wait_served;
    use std::sync::{Arc, Mutex};

    /// Posts a recall `by` for a new thread that, once lent the baton,
    /// writes `tag` to `served` and gives the baton back.
    fn post(
        interp: &Interp,
        by: Recaller,
        tag: &'static str,
        served: &Arc<Mutex<Vec<&'static str>>>,
    ) -> std::thread::JoinHandle<bool> {
        let baton = crate::sync::Arc::clone(&interp.baton);
        let served = Arc::clone(served);
        let worker = std::thread::spawn(move || {
            let Some(_lent) = wait_served(&baton, true) else {
                return false;
            };
            served.lock().expect("the log").push(tag);
            true
        });
        interp.timer.inbox().post(Posted::Recall(Recall {
            by,
            thread: worker.thread().id(),
            stack: crate::scheduler::RecallStack::Unknown,
            asks: crate::scheduler::Asks::Run,
        }));
        worker
    }

    // A pool thread's recall names the running activity's native frame `0`,
    // which no call has, so its lend makes no other activity the running one.
    let recaller = |interp: &mut Interp, tag: &str| match tag {
        "call" => Recaller::Call {
            activity: interp.activities.running,
            frame: 0,
        },
        _ => Recaller::Context(interp.pending_attached_context().expect("an attachment")),
    };
    for order in [["context", "call"], ["call", "context"]] {
        let mut interp = Interp::new();
        let served = Arc::new(Mutex::new(Vec::new()));
        interp.pretend_callback_runs(true);
        let mut workers = Vec::new();
        for tag in order {
            let by = recaller(&mut interp, tag);
            workers.push(post(&interp, by, tag, &served));
            interp.drain_completions(DrainAt::MidRun);
        }
        assert_eq!(
            interp.activities.held.len(),
            2,
            "a recall was served while a callback ran"
        );
        assert!(served.lock().expect("the log").is_empty());
        interp.pretend_callback_runs(false);
        interp.drain_completions(DrainAt::Stopped);
        assert!(interp.activities.held.is_empty());
        for worker in workers {
            assert!(worker.join().expect("a held recall ran"));
        }
        assert_eq!(*served.lock().expect("the log"), order);
    }
}

/// The direct root recall is an optimization, not a low-resource fallback.
/// A claimant must not synchronously serve another host's earlier recall:
/// that host may wait for a callback only this claimant can make.
#[test]
fn only_a_lone_own_root_recall_can_skip_the_vacancy_server() {
    use super::{Asks, Posted, Recall, RecallStack, Recaller};

    let mut interp = Interp::new();
    let root = interp.thread_context().address();
    interp.push_attached_frame();
    let frame = interp.native_token();
    interp.note_root_call(frame);
    interp.push_vacancy(frame);
    let foreign = std::thread::spawn(|| std::thread::current().id())
        .join()
        .expect("foreign thread id");
    let here = std::thread::current().id();
    let recall = |thread| {
        Posted::Recall(Recall {
            by: Recaller::Context(root),
            thread,
            stack: RecallStack::Unknown,
            asks: Asks::Data,
        })
    };
    let inbox = interp.timer.inbox();
    inbox.post(recall(foreign));
    inbox.post(Posted::TraceAll(true));
    inbox.post(recall(here));
    assert!(!interp.try_serve_own_root_recall());
    assert!(interp.activities.held.is_empty());
    let mut posted = interp.timer.drain();
    assert!(matches!(posted.pop_front(), Some(Posted::Recall(r)) if r.thread == foreign));
    assert!(matches!(posted.pop_front(), Some(Posted::TraceAll(true))));
    assert!(matches!(posted.pop_front(), Some(Posted::Recall(r)) if r.thread == here));
    assert!(posted.is_empty());
    inbox.post(recall(here));
    assert!(interp.try_serve_own_root_recall());
    assert!(interp.activities.held.is_empty());
    interp.leave_own_recall();
    let attached = interp
        .pending_attached_context()
        .expect("pending attachment");
    interp.timer.inbox().post(Posted::Recall(Recall {
        by: Recaller::Context(attached),
        thread: here,
        stack: RecallStack::Unknown,
        asks: Asks::Run,
    }));
    assert!(!interp.try_serve_own_root_recall());
    assert!(interp.activities.held.is_empty());
    let mut posted = interp.timer.drain();
    assert!(matches!(posted.pop_front(), Some(Posted::Recall(r))
        if matches!(r.by, Recaller::Context(address) if address == attached)));
    assert!(posted.is_empty());
    interp.pop_vacancy(frame);
    interp.end_root_call(frame);
    interp.pop_attached_frame();
}

/// Sets up only the native root, without running guest code or starting a
/// server. The check can file synthetic posts in a chosen order without a
/// real thread draining them first.
fn direct_root_recall_check(check: impl FnOnce(&mut Interp, usize) -> bool) -> bool {
    let mut interp = Interp::new();
    let root = interp.thread_context().address();
    interp.push_attached_frame();
    let frame = interp.native_token();
    interp.note_root_call(frame);
    interp.push_vacancy(frame);
    let passed = check(&mut interp, root);
    interp.pop_vacancy(frame);
    interp.end_root_call(frame);
    interp.pop_attached_frame();
    passed
}

fn root_data_recall(root: usize, thread: std::thread::ThreadId) -> super::Recall {
    super::Recall {
        by: super::Recaller::Context(root),
        thread,
        stack: super::RecallStack::Unknown,
        asks: super::Asks::Data,
    }
}

/// Even with the claimant's own recall first, serving it directly must not
/// file a later trace or HALT request early, before the worker serves it.
#[test]
fn direct_root_recall_rejects_posts_after_its_own() {
    use super::Posted;
    assert!(direct_root_recall_check(|interp, root| {
        let here = std::thread::current().id();
        let inbox = interp.timer.inbox();
        inbox.post(Posted::Recall(root_data_recall(root, here)));
        inbox.post(Posted::TraceAll(true));
        inbox.post(Posted::Halt(None));
        let served = interp.try_serve_own_root_recall();
        if served {
            interp.leave_own_recall();
        }
        let mut posted = interp.timer.drain();
        !served
            && interp.activities.held.is_empty()
            && matches!(posted.pop_front(), Some(Posted::Recall(r)) if r.thread == here)
            && matches!(posted.pop_front(), Some(Posted::TraceAll(true)))
            && matches!(posted.pop_front(), Some(Posted::Halt(None)))
            && posted.is_empty()
    }));
}

/// A live attached activity is enough to require a vacancy server, even
/// when the only post on the inbox is the root's own callback.
#[test]
fn direct_root_recall_rejects_another_live_activity() {
    use super::Posted;
    assert!(direct_root_recall_check(|interp, root| {
        let attached = interp.pending_attached_context().expect("an attachment");
        interp.file_attached(attached).expect("a live activity");
        assert!(interp.others_live());
        let here = std::thread::current().id();
        interp
            .timer
            .inbox()
            .post(Posted::Recall(root_data_recall(root, here)));
        let served = interp.try_serve_own_root_recall();
        if served {
            interp.leave_own_recall();
        }
        let mut posted = interp.timer.drain();
        let unchanged = matches!(posted.pop_front(), Some(Posted::Recall(r)) if r.thread == here)
            && posted.is_empty()
            && interp.activities.held.is_empty();
        assert!(interp.detach_activity(attached));
        !served && unchanged
    }));
}

/// A callback already held by the scheduler precedes an own recall that
/// is now the inbox's only post: a claimant must not serve that foreign
/// callback itself or move its own recall into the hold on refusal.
#[test]
fn direct_root_recall_rejects_an_earlier_held_callback() {
    use super::Posted;
    assert!(direct_root_recall_check(|interp, root| {
        let foreign = std::thread::spawn(|| std::thread::current().id())
            .join()
            .expect("foreign thread id");
        let here = std::thread::current().id();
        interp
            .activities
            .held
            .push_back((root_data_recall(root, foreign), None));
        interp
            .timer
            .inbox()
            .post(Posted::Recall(root_data_recall(root, here)));
        let served = interp.try_serve_own_root_recall();
        if served {
            interp.leave_own_recall();
        }
        let held = std::mem::take(&mut interp.activities.held);
        let mut posted = interp.timer.drain();
        !served
            && held.len() == 1
            && held[0].0.thread == foreign
            && matches!(posted.pop_front(), Some(Posted::Recall(r)) if r.thread == here)
            && posted.is_empty()
    }));
}

/// A thread that claimed a vacancy no pool thread serves, and lends the baton
/// there to a held callback ahead of its own (`Interp::serve_own_recall`),
/// runs on a stack the interpreter has not measured: a vacancy that callback
/// makes above the lend is not the lender's to serve
/// (`Baton::lender_serving_below`), whose stack checks would measure from the
/// vacating thread's base.
// spec: native.threads.blocking
#[test]
fn a_callback_lent_in_a_claimed_vacancy_does_not_hand_its_lender_a_nested_one() {
    use super::{Posted, Recall, Recaller};
    use crate::baton::Awaited;
    use crate::island::{Island, wait_served};
    use std::sync::mpsc;

    crate::set_pool_bound(0);
    let mut interp = Interp::new();
    let probe = 0u8;
    interp.measure_stack((&raw const probe).addr(), 64 << 20);
    let baton = crate::sync::Arc::clone(&interp.baton);
    assert!(baton.held_here());
    let (vacated, nested) = mpsc::channel();
    let (asked, answer) = mpsc::channel();
    let held = {
        let baton = crate::sync::Arc::clone(&baton);
        std::thread::spawn(move || {
            let island = baton.await_lend();
            let depth = baton.vacate(island);
            vacated
                .send(())
                .expect("the test waits for the nested vacancy");
            let below = answer.recv().expect("the claim asks");
            assert!(matches!(
                baton.await_return(depth),
                crate::baton::Returned::Back
            ));
            baton.give_back();
            below
        })
    };
    let claimer = {
        let baton = crate::sync::Arc::clone(&baton);
        std::thread::spawn(move || wait_served(&baton, true).is_some())
    };
    let running = interp.activities.running;
    for thread in [held.thread().id(), claimer.thread().id()] {
        interp.timer.inbox().post(Posted::Recall(Recall {
            by: Recaller::Call {
                activity: running,
                frame: 0,
            },
            thread,
            stack: crate::scheduler::RecallStack::Unknown,
            asks: crate::scheduler::Asks::Run,
        }));
    }
    let depth = baton.vacate(Island::of(&mut interp));
    nested.recv().expect("the held callback vacates");
    let other = {
        let baton = crate::sync::Arc::clone(&baton);
        std::thread::spawn(move || match baton.await_lend_or_vacancy(true, false) {
            Awaited::Vacancy(_) => {
                let below = baton.lender_serving_below();
                baton.free_vacancy();
                asked.send(below).expect("the held callback waits");
            }
            _ => panic!("the nested vacancy was not claimed"),
        })
    };
    other.join().expect("the nested claim");
    assert_eq!(held.join().expect("the held callback"), None);
    assert!(claimer.join().expect("the claimer's own callback"));
    assert!(matches!(
        baton.await_return(depth),
        crate::baton::Returned::Back
    ));
    assert!(baton.held_here());
}

/// A thread running no native call attaches through the instance while the
/// interpreter is live, and gets nothing once it has terminated, though the
/// instance still has its root context (`r[native.threads.end]`).
#[test]
fn a_thread_attaching_after_termination_gets_nothing() {
    let mut interp = Interp::new();
    let table = interp.activities.thread_table.clone();
    let _root = interp.thread_context();
    assert!(
        table.attaches_from_another_thread(),
        "a live interpreter refused the attach"
    );
    assert!(interp.terminate().is_empty());
    assert!(
        !table.attaches_from_another_thread(),
        "a terminated interpreter attached the thread"
    );
}

/// An interpreter dropped without terminating posts nothing either.
#[test]
fn a_request_through_the_instance_of_a_dropped_interpreter_posts_nothing() {
    let interp = Interp::new();
    let table = interp.activities.thread_table.clone();
    let inbox = interp.timer.inbox();
    drop(interp);
    table.halt_and_set_trace_through_instance(true);
    assert_eq!(inbox.drain().len(), 0, "a dropped interpreter's inbox grew");
}

/// `source` run under `invocation`, failing where it is stopped at its
/// deadline.
fn run_with(source: &str, invocation: Invocation) -> Outcome {
    finished(run_until_its_deadline(source, invocation))
}

/// `source` run under `invocation`, for a test of where a deadline stops it.
fn run_until_its_deadline(source: &str, invocation: Invocation) -> Outcome {
    run_program("/tmp/scheduler.rex", source.as_bytes().to_vec(), invocation)
}

const INTERLEAVED: &str = "a = .t~new~start('run', 'a')\nb = .t~new~start('run', 'b')\n\
                           a~wait\nb~wait\nsay 'done'\n\
                           ::class t\n::method run\n  use arg tag\n  do i = 1 to 3\n    \
                           say tag i\n  end\n";

/// Under `EveryOpportunity` every clause boundary ends the slice, so two
/// started activities' lines alternate, the same on every run.
#[test]
fn started_activities_interleave_under_every_opportunity() {
    for _ in 0..3 {
        let outcome = run_with(
            INTERLEAVED,
            Invocation::none()
                .with_deadline(RUN_DEADLINE)
                .with_switch_mode(SwitchMode::EveryOpportunity),
        );
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        assert_eq!(stdout(&outcome), "a 1\nb 1\na 2\nb 2\na 3\nb 3\ndone\n");
    }
    let outcome = run(INTERLEAVED);
    assert_eq!(stdout(&outcome), "a 1\na 2\na 3\nb 1\nb 2\nb 3\ndone\n");
}

/// Another activity assigns an exposed tail variable in the middle of a
/// clause `t.k = t.k + 1`, while the `+` that clause sends waits for it: the
/// write takes its key from the tail variable as it is then, not from the
/// key the read resolved.
#[test]
fn a_tail_assigned_by_another_activity_mid_clause_moves_the_write() {
    let outcome = run_with(
        "say .c~new~run\n\
         ::class c\n::attribute done unguarded\n\
         ::method run unguarded\n  expose k t. done\n  done = 0\n  k = 'A'\n  \
         t. = .waiter~new(self)\n  t.k = t.k + 1\n  \
         return t.A~class~id t.B k\n\
         ::method setK unguarded\n  expose k done\n  k = 'B'\n  done = 1\n\
         ::class waiter\n::method init\n  expose owner\n  use arg owner\n\
         ::method '+'\n  expose owner\n  owner~start('setK')\n  \
         do while \\owner~done\n  end\n  return 1\n",
        Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "WAITER 1 B\n");
}

/// A busy loop with no park point in it ends only because the timer ends its
/// slice and the activity that sets the flag runs; the loop's body is empty,
/// so the slice ends at the loop's own step.
#[test]
fn a_busy_loop_yields_to_the_activity_that_ends_it() {
    let outcome = run_with(
        "f = .flag~new\na = f~start('waitForFlag')\nf~start('setFlag')\nsay a~result\n\
         ::class flag\n::attribute done unguarded\n::method init\n  expose done\n  done = 0\n\
         ::method waitForFlag unguarded\n  do while \\self~done\n  end\n  return 'A ended'\n\
         ::method setFlag unguarded\n  self~done = 1\n",
        Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "A ended\n");
}

const SORTED: &str = "b = .t~new~start('other')\narr = .array~of(3, 1, 2)\n\
                      arr~sortWith(.cmp~new)\nsay 'sorted' arr~makeString('L', ' ')\n\
                      ::class t\n::method other\n  say 'other ran'\n\
                      ::class cmp\n::method compare\n  use arg l, r\n  say 'cmp' l r\n  \
                      return l - r\n";

/// A slice that ends inside the comparator, where the sort pins the
/// activity, is deferred to the first clause after the sort: the other
/// activity's line follows the sort's, whichever comparator clause it fell
/// on. Clauses 4 to 15 are the comparator's.
#[test]
fn a_slice_inside_a_sort_comparator_waits_for_the_sort() {
    for clause in 4..=15 {
        let outcome = run_with(
            SORTED,
            Invocation::none()
                .with_deadline(RUN_DEADLINE)
                .with_switch_mode(SwitchMode::AtClause(clause)),
        );
        assert_eq!(
            stdout(&outcome),
            "cmp 1 3\ncmp 2 1\ncmp 2 1\ncmp 2 3\nother ran\nsorted 1 2 3\n",
            "a slice at clause {clause}"
        );
    }
    let outcome = run_with(
        SORTED,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::AtClause(3)),
    );
    assert_eq!(
        stdout(&outcome),
        "other ran\ncmp 1 3\ncmp 2 1\ncmp 2 1\ncmp 2 3\nsorted 1 2 3\n"
    );
}

const HALT_START: &str = "m = .message~new(.t~new, 'delayValueReturn')\nsay m~halt\nm~start\nsay m~halt\n\
     m~wait\nsay m~hasResult m~hasError m~completed\nc = m~errorCondition\n\
     say c~code '['c~description']'\n\
     m = .message~new(.t~new, 'delayValueReturn')\nm~start\nsay m~halt('HALT Test')\n\
     m~wait\nsay m~hasResult m~hasError m~completed\nc = m~errorCondition\n\
     say c~code '['c~description']'\n\
     m = .message~new(.t~new, 'delayHaltReturn')\nm~start\nsay m~halt('HALT Test')\n\
     m~wait\nsay m~hasResult m~hasError m~completed\nc = m~result\n\
     say c~condition '['c~description']'\n\
     ::class t\n::method delayValueReturn\n  do i = 1 to 50\n  end\n  return arg(1)\n\
     ::method delayHaltReturn\n  signal on halt\n  do i = 1 to 50\n  end\n  x = 123\n\
     \x20 return .nil\n  halt:\n  return condition('o')\n";

/// Message.testGroup's `test_halt_start` (`:643`), its sleeps replaced by
/// loops so that the switch mode, not time, decides that the started
/// activity is running when the halt is asked.
#[test]
fn message_halt_in_the_shape_of_test_halt_start() {
    let outcome = run_with(
        HALT_START,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        "0\n1\n0 1 1\n4.1 []\n1\n0 1 1\n4.1 []\n1\n1 0 1\nHALT [HALT Test]\n"
    );
    assert_eq!(
        stderr(&outcome)
            .matches(&expand("Error 4.1:  ⟨4.1¦HALT⟩"))
            .count(),
        2,
        "{}",
        stderr(&outcome)
    );
}

/// A second `Message~halt` while the started activity's `CALL ON HALT`
/// handler runs is held and runs the handler again once it returns
/// (rexxref, `condtra.xml`, CALL ON), where the oracle drops it (10 of 10
/// runs).
#[test]
fn a_message_halt_inside_its_handler_runs_it_again_on_return() {
    let outcome = run_with(
        "d = .directory~new\nd~phase = 0\no = .w~new\nm = o~start('w', d)\n\
         do while d~phase == 0; end\nsay m~halt\ndo while d~phase == 1; end\nsay m~halt\n\
         d~phase = 3\nm~result\nsay 'main end'\nexit\n\
         ::class w\n::method w\n  use arg d\n  call on halt name h\n  d~phase = 1\n\
         \x20 do while d~phase < 4; end\n  say 'w end'\n  return\n\
         h:\n  if d~phase >= 3 then do; say 'h again'; return; end\n  say 'h in'\n  d~phase = 2\n\
         \x20 do while d~phase == 2; end\n  do i = 1 to 3; end\n  say 'h out'\n  d~phase = 4\n  return\n",
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        "1\nh in\n1\nh out\nh again\nw end\nmain end\n"
    );
}

/// A `Message~halt` of an activity inside a pinned region is taken at its next
/// clause, whatever another activity runs meanwhile: `a` spins inside
/// a pinned `INTERPRET`, and `b` spins in one of its own until main has halted `a`. The
/// oracle prints the same (30 of 30 runs).
// spec: conc.halt.pending
#[test]
fn a_halt_of_an_activity_in_a_pinned_region_does_not_wait_for_anothers() {
    let outcome = run_with(
        "g = .gate~new\na = .t~new~start('a')\nb = .t~new~start('b', g)\n\
         do while \\g~started; end\na~halt\ng~sent = 1\nsay 'halt sent'\n\
         ::class gate\n::attribute started unguarded\n::attribute sent unguarded\n\
         ::method init\n  expose started sent\n  started = 0\n  sent = 0\n\
         ::class t\n::method a unguarded\n  signal on halt name h\n  \
         interpret '/*pinned*/ do forever; end'\nh:\n  say 'A halted'\n\
         ::method b unguarded\n  use arg g\n  \
         interpret '/*pinned*/ g~started = 1; do until g~sent; end; do i = 1 to 1000000; end'\n  \
         say 'B done'\n",
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "halt sent\nA halted\nB done\n");
}

/// The stress mode collects at every countdown visit and every switch as
/// well as at every allocation. Under either switch mode every clause visits
/// the countdown, so `AtClause` past the program's end differs from
/// `EveryOpportunity` by the switches alone; one activity never switches, so
/// there the switch mode adds the visits alone.
#[test]
fn the_stress_mode_collects_at_every_visit_and_switch() {
    let stressed = |source: &str, invocation: Invocation| {
        let outcome = crate::run_program_collect_every_alloc(
            "/tmp/scheduler.rex",
            source.as_bytes().to_vec(),
            invocation,
        );
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        outcome
    };
    let switching = stressed(
        INTERLEAVED,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    );
    assert_eq!(stdout(&switching), "a 1\nb 1\na 2\nb 2\na 3\nb 3\ndone\n");
    let unswitched = stressed(
        INTERLEAVED,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::AtClause(u64::MAX)),
    );
    assert!(
        switching.collections > unswitched.collections,
        "{} collections switching, {} visiting alone",
        switching.collections,
        unswitched.collections
    );
    let lone = "do i = 1 to 20\n  nop\nend\n";
    let visiting = stressed(
        lone,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    );
    let unvisited = stressed(lone, Invocation::none().with_deadline(RUN_DEADLINE));
    assert!(
        visiting.collections > unvisited.collections,
        "{} collections visiting every clause, {} not",
        visiting.collections,
        unvisited.collections
    );
}

/// A busy-wait inside a pinned `INTERPRET` and one inside a `CALL ON` handler, each
/// pinned, end once the activity that sets the flag runs: the second slice
/// that finds the waiter pinned runs the others on its stack.
#[test]
fn a_pinned_busy_wait_yields_to_the_activity_that_ends_it() {
    let waits = [
        (
            "interpret \"/*pinned*/ do while \\self~done; end\"\n  say 'interpreted ended'\n",
            "set\ninterpreted ended\nmain ended\n",
        ),
        (
            "call on error name h\n  'exit 1'\n  return\nh:\n  do while \\self~done\n  end\n  \
             say 'handler ended'\n  return\n",
            "set\nhandler ended\nmain ended\n",
        ),
    ];
    for (wait, expected) in waits {
        let source = format!(
            "f = .flag~new\na = f~start('waitForFlag')\nf~start('setFlag')\na~wait\n\
             say 'main ended'\n::class flag\n::attribute done unguarded\n::method init\n  \
             expose done\n  done = 0\n::method waitForFlag unguarded\n  {wait}\
             ::method setFlag unguarded\n  say 'set'\n  self~done = 1\n"
        );
        for invocation in [
            Invocation::none()
                .with_switch_mode(SwitchMode::EveryOpportunity)
                .with_deadline(std::time::Duration::from_secs(60)),
            Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
        ] {
            let outcome = run_with(&source, invocation);
            assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
            assert_eq!(stdout(&outcome), expected);
        }
    }
}

const TWO_PINNED_WAITERS: &str = "g = .flag~new\na = g~start('wait', 'A')\nb = g~start('wait', 'B')\n\
    g~start('setFlag')\na~wait\nb~wait\nsay 'main ended'\n\
    ::class flag\n::attribute done unguarded\n::method init\n  expose done\n  \
    done = 0\n::method wait unguarded\n  use arg tag\n  \
    interpret \"/*pinned*/ do while \\self~done; end\"\n  say tag 'ended'\n\
    ::method setFlag unguarded\n  say 'set'\n  self~done = 1\n";

/// Two pinned busy-waiters on a flag a third activity sets both end, in the
/// order they started, with no livelock between their yields.
#[test]
fn two_pinned_busy_waiters_both_end() {
    let source = TWO_PINNED_WAITERS;
    for invocation in [
        Invocation::none()
            .with_switch_mode(SwitchMode::EveryOpportunity)
            .with_deadline(std::time::Duration::from_secs(60)),
        Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
    ] {
        let outcome = run_with(source, invocation);
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        assert_eq!(stdout(&outcome), "set\nA ended\nB ended\nmain ended\n");
    }
}

/// The timer is disarmed at the switch that leaves no other activity ready,
/// not at the next countdown visit, which a run may never make.
#[test]
fn the_timer_disarms_when_no_other_activity_is_ready() {
    let source = b"m = .t~new~start('quick')\ndo i = 1 to 3000\nend\nsay m~result\n\
                   ::class t\n::method quick\n  return 'q'\n"
        .to_vec();
    let armed = std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let mut interp = Interp::new();
            let program = parse_program(source).expect("the program parses");
            let ran = interp
                .bootstrap_library()
                .and_then(|()| interp.run(program))
                .and_then(|_| interp.run_started_activities());
            assert!(ran.is_ok(), "{}", String::from_utf8_lossy(&interp.trace));
            assert_eq!(String::from_utf8_lossy(&interp.out), "q\n");
            interp.timer.armed_in_registry()
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run did not panic");
    assert!(!armed, "the timer is still armed with one activity left");
}

const MAIN_ENDS_PINNED: &str = "g = .flag~new\ng~start('spin')\ndo while g~started == 0\nend\n\
    say 'main sets'\ng~done = 1\nsay 'main ends'\nexit 3\n\
    ::class flag\n::attribute started unguarded\n::attribute done unguarded\n\
    ::method init\n  expose started done\n  started = 0\n  done = 0\n\
    ::method spin unguarded\n  self~started = 1\n  \
    interpret \"/*pinned*/ do while \\self~done; end\"\n  say 'spin ended'\n";

/// Main is not buried by its own root loop: a started activity's pinned
/// yields run it, and where its body ends there, the program ends with its
/// status once the pinned activity has.
#[test]
fn main_ends_inside_a_pinned_yield() {
    let source = MAIN_ENDS_PINNED;
    for invocation in [
        Invocation::none()
            .with_switch_mode(SwitchMode::EveryOpportunity)
            .with_deadline(std::time::Duration::from_secs(60)),
        Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
    ] {
        let outcome = run_with(source, invocation);
        assert_eq!(outcome.exit_code, 3, "{}", stderr(&outcome));
        assert_eq!(stdout(&outcome), "main sets\nmain ends\nspin ended\n");
    }
}

/// A refusal in a started activity after main ended inside that activity's
/// pinned yield is reported at the program's end, as it is where main ends
/// at its root, under the timer and under `EveryOpportunity`. Where main
/// waits for the activity instead, the refusal answers main's wait.
#[test]
fn a_refusal_after_main_ended_in_a_nested_round_is_reported() {
    let source = |end: &str| {
        format!(
            "g = .flag~new\na = g~start('spin')\ndo while g~started == 0\nend\ng~done = 1\n{end}\n\
             ::class flag\n::attribute started unguarded\n::attribute done unguarded\n\
             ::method init\n  expose started done\n  started = 0\n  done = 0\n\
             ::method spin unguarded\n  self~started = 1\n  \
             interpret \"/*pinned*/ do while \\self~done; end\"\n  say 'spin ended'\n  \
             x = 'a'~send('OBJECTNAME=', 'b')\n  say 'spin after' x\n"
        )
    };
    for (end, expected) in [
        ("say 'main ends'; exit 3", &["main ends", "spin ended"][..]),
        ("a~wait; say 'main ends'; exit 3", &["spin ended"][..]),
    ] {
        for invocation in [
            Invocation::none()
                .with_switch_mode(SwitchMode::EveryOpportunity)
                .with_deadline(std::time::Duration::from_secs(60)),
            Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
        ] {
            let outcome = run_with(&source(end), invocation);
            assert_eq!(outcome.exit_code, 120, "{end}: {}", stderr(&outcome));
            assert_eq!(
                stderr(&outcome),
                "correxxt: OBJECTNAME= on a String is refused because a String is value-based (Deviation 36)\n"
            );
            let printed = stdout(&outcome);
            let mut lines: Vec<&str> = printed.lines().collect();
            lines.sort_unstable();
            assert_eq!(lines, expected, "{end}");
        }
    }
}

const SLEEPERS: &str = "a = .t~new~start('nap', 'A', 2)\nb = .t~new~start('nap', 'B', 1)\n\
                        a~wait\nb~wait\nsay 'done'\n\
                        ::class t\n::method nap\n  use arg name, secs\n  call SysSleep secs\n  \
                        say name 'woke'\n";

/// Two started activities sleep at once: they wake in deadline order, the
/// longer sleeper started first, and the run takes about the longer sleep,
/// well below the sum.
#[test]
fn sleepers_wake_in_deadline_order_and_overlap() {
    for invocation in [
        Invocation::none().with_deadline(RUN_DEADLINE),
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    ] {
        let began = std::time::Instant::now();
        let outcome = run_with(SLEEPERS, invocation);
        let took = began.elapsed();
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        assert_eq!(stdout(&outcome), "B woke\nA woke\ndone\n");
        assert!(
            took >= std::time::Duration::from_secs(2)
                && took < std::time::Duration::from_millis(2900),
            "took {took:?}"
        );
    }
}

/// A sleep inside a sort comparator is a pinned wait: the activity that
/// wakes during it runs on the comparator's stack, so its line comes before
/// the sort ends.
#[test]
fn a_sleep_in_a_sort_comparator_runs_the_others_meanwhile() {
    let source = "b = .t~new~start('other')\narr = .array~of(3, 1, 2)\n\
                  arr~sortWith(.cmp~new)\nsay 'sorted' arr~makeString('L', ' ')\n\
                  ::class t\n::method other\n  call SysSleep 0.2\n  say 'other ran'\n\
                  ::class cmp\n::method compare\n  use arg l, r\n  call SysSleep 0.3\n  \
                  return l - r\n";
    for invocation in [
        Invocation::none().with_deadline(RUN_DEADLINE),
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    ] {
        let outcome = run_with(source, invocation);
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        assert_eq!(stdout(&outcome), "other ran\nsorted 1 2 3\n");
    }
}

/// A busy main sees the flag a sleeper sets: the countdown's visits wake the
/// sleeper when it is due, and the timer then ends main's slice.
#[test]
fn a_sleeper_wakes_while_main_is_busy() {
    let outcome = run_with(
        "f = .flag~new\nf~start('setLater')\ndo while \\f~done\nend\nsay 'saw flag'\n\
         ::class flag\n::attribute done unguarded\n::method init\n  expose done\n  done = 0\n\
         ::method setLater unguarded\n  call SysSleep 0.2\n  say 'set'\n  self~done = 1\n",
        Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "set\nsaw flag\n");
}

/// A run's deadline ends a wait on a sleeper due after it.
#[test]
fn a_deadline_ends_a_wait_on_a_later_sleeper() {
    let began = std::time::Instant::now();
    let outcome = run_until_its_deadline(
        "call SysSleep 30\nsay 'woke'\n",
        Invocation::none().with_deadline(std::time::Duration::from_millis(300)),
    );
    assert!(began.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(outcome.exit_code, crate::DEADLINE_EXIT);
    assert_eq!(stdout(&outcome), "");
}

/// A run's deadline also ends the program's end waiting on a started
/// activity's sleep.
#[test]
fn a_deadline_ends_the_programs_wait_on_a_started_sleeper() {
    let began = std::time::Instant::now();
    let outcome = run_until_its_deadline(
        "t = .t~new~start('nap')\nsay 'main'\n::class t\n::method nap\n  call SysSleep 30\n",
        Invocation::none().with_deadline(std::time::Duration::from_millis(300)),
    );
    assert!(began.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(outcome.exit_code, crate::DEADLINE_EXIT);
    assert_eq!(stdout(&outcome), "main\n");
}

/// More activities than [`crate::scheduler::pool::STRAND_BOUND`], each started
/// method waiting pinned on the next, all end; the oracle answers the same.
/// Without threads the waits share one Rust stack, and the stack remaining
/// bounds their depth with 11.1.
// Ten thousand activities exhaust a 32-bit address space before the stack.
#[cfg(target_pointer_width = "64")]
#[test]
fn deeply_nested_pinned_waits_end() {
    let source = |depth: usize| {
        format!(
            "say .w~new~chain({depth})\n::class w\n::method chain unguarded\n  use arg n\n  \
             if n = 0 then return 0\n  m = .w~new~start('chain', n - 1)\n  \
             interpret '/*pinned*/ r = m~result'\n  return r + 1\n"
        )
    };
    let outcome = run(&source(1000));
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "1000\n");
    // A stack small enough for the bound to fire.
    let outcome = crate::run_program_without_threads(
        &source(10_500),
        Invocation::none().with_deadline(RUN_DEADLINE),
        64 * 1024 * 1024,
    );
    assert_eq!(outcome.exit_code, 245, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "");
    assert!(stderr(&outcome).contains(&expand("Error 11.1:  ⟨11.1⟩")));
}

/// One activity's recursion through a pinned `INTERPRET` stops at the stack remaining
/// before its activation count reaches the limit.
#[test]
fn recursion_is_bounded_by_the_stack_remaining() {
    let outcome = crate::run_program_on_stack(
        "/tmp/scheduler.rex",
        b"say f(1)\nexit\nf: procedure\n  use arg n\n  if n >= 40000 then return n\n  \
          interpret '/*pinned*/ r = f(n + 1)'\n  return r\n"
            .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
        64 * 1024 * 1024,
    );
    assert_eq!(outcome.exit_code, 245, "{}", stderr(&outcome));
    assert!(stderr(&outcome).contains("Error 11.1:"));
}

const REPLIED: &str = "say .c~new~m\nsay 'caller 1'\nsay 'caller 2'\n\
                       ::class c\n::method m\n  reply 'answered'\n  say 'rest 1'\n  say 'rest 2'\n";

/// The lines of `out` that start with `prefix`, in order.
fn lines_of<'a>(out: &'a str, prefix: &str) -> Vec<&'a str> {
    out.lines()
        .filter(|line| line.starts_with(prefix))
        .collect()
}

/// A `REPLY` asks for no switch: the sender runs on until an ordinary one,
/// here its end, and the rest of the method runs after it.
#[test]
fn a_reply_leaves_its_sender_running_until_an_ordinary_switch() {
    let outcome = run(REPLIED);
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        "answered\ncaller 1\ncaller 2\nrest 1\nrest 2\n"
    );
}

/// With another activity ready, a `REPLY`'s sender yields at its next clause
/// boundary, so the waiting continuation and the new one run before the
/// sender's next line; the first `REPLY`, with none ready, does not yield.
/// `AtClause` far past the program keeps the timer out.
#[test]
fn a_reply_yields_at_the_next_boundary_only_where_another_activity_is_ready() {
    let program = "o = .k~new\nsay o~a\nsay o~b\nsay 'main 1'\nsay 'main 2'\n\
                   ::class k\n::method a unguarded\n  reply 'ra'\n  say 'a rest'\n\
                   ::method b unguarded\n  reply 'rb'\n  say 'b rest'\n";
    let outcome = run_with(
        program,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::AtClause(1_000_000)),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "ra\nrb\na rest\nb rest\nmain 1\nmain 2\n");
    let outcome = run_with(
        REPLIED,
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::AtClause(1_000_000)),
    );
    assert_eq!(
        stdout(&outcome),
        "answered\ncaller 1\ncaller 2\nrest 1\nrest 2\n"
    );
}

/// The sender's and the continuation's lines interleave as the switch mode
/// schedules them, each side's own lines in order, and more than one
/// interleaving occurs across the modes.
#[test]
fn a_reply_continuation_interleaves_with_its_sender_under_the_switch_mode() {
    let modes = std::iter::once(SwitchMode::EveryOpportunity)
        .chain((1..=12).map(SwitchMode::AtClause))
        .collect::<Vec<_>>();
    let mut seen = std::collections::BTreeSet::new();
    for mode in modes {
        let outcome = run_with(
            REPLIED,
            Invocation::none()
                .with_deadline(RUN_DEADLINE)
                .with_switch_mode(mode.clone()),
        );
        let out = stdout(&outcome);
        assert_eq!(outcome.exit_code, 0, "{mode:?}: {}", stderr(&outcome));
        assert_eq!(out.lines().next(), Some("answered"), "{mode:?}: {out}");
        assert_eq!(
            lines_of(&out, "caller"),
            ["caller 1", "caller 2"],
            "{mode:?}"
        );
        assert_eq!(lines_of(&out, "rest"), ["rest 1", "rest 2"], "{mode:?}");
        assert_eq!(out.lines().count(), 5, "{mode:?}: {out}");
        seen.insert(out);
    }
    assert!(seen.len() > 1, "one interleaving only: {seen:?}");
}

/// A stream builtin that builds its `Stream` runs that send's body on a
/// nested driver under a pinned frame, so a switch-mode slice inside it is
/// deferred: on a `REPLY` continuation and on a started activity, each with
/// another activity ready.
#[test]
fn a_stream_a_builtin_builds_defers_the_slice_under_the_switch_mode() {
    for (program, expected) in [
        (
            "say .k~new~m\ndo i = 1 to 20; nop; end\nsay 'main end'\n::class k\n::method m\n  \
             reply 'r'\n  say stream('/nonexistent/dir/x', 'S')\n",
            ["UNKNOWN", "main end", "r"].as_slice(),
        ),
        (
            "m = .k~new~start('m')\ndo i = 1 to 20; nop; end\nsay m~result\n::class k\n\
             ::method m\n  return stream('/nonexistent/dir/x', 'S')\n",
            ["UNKNOWN"].as_slice(),
        ),
    ] {
        let outcome = run_with(
            program,
            Invocation::none()
                .with_deadline(RUN_DEADLINE)
                .with_switch_mode(SwitchMode::EveryOpportunity),
        );
        assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
        let mut lines = stdout(&outcome)
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        lines.sort();
        assert_eq!(lines, expected, "{program}");
    }
}

/// An interpreter thread no larger than the stack margin is refused.
#[test]
#[should_panic(expected = "leaves nothing beyond")]
fn a_stack_within_the_margin_is_refused() {
    Interp::new().measure_stack(0, super::STACK_MARGIN);
}

/// A host stack reserves a quarter of its *own* size and exposes only
/// half that reserve to condition recovery, not the interpreter's 16 MiB.
#[test]
fn recovery_of_a_host_stack_stays_inside_its_bounds() {
    use super::StackBounds;

    let mut interp = Interp::new();
    let top = 64 << 20;
    for (bytes, room, recovery_room) in [
        (8 << 20, 6 << 20, 7 << 20),
        (512 << 10, 384 << 10, 448 << 10),
    ] {
        interp.stack = StackBounds::host(top, bytes);
        let normal = interp.stack;
        assert_eq!(normal.room, room);
        let exhausted = |interp: &Interp, depth| {
            interp.stack_exhausted(std::ptr::without_provenance::<u8>(top - depth))
        };
        assert!(!exhausted(&interp, room));
        assert!(exhausted(&interp, room + 1));
        interp.within_stack_margin(|interp| {
            assert_eq!(interp.stack.room, recovery_room);
            assert!(!exhausted(interp, recovery_room));
            assert!(exhausted(interp, recovery_room + 1));
            assert!(exhausted(interp, bytes));
            interp.within_stack_margin(|interp| {
                assert_eq!(interp.stack.room, recovery_room);
                assert!(exhausted(interp, bytes));
            });
            assert_eq!(interp.stack.room, recovery_room);
        });
        assert_eq!(interp.stack, normal);
        assert!(exhausted(&interp, room + 1));

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            interp.within_stack_margin(|_| panic!("inside the host margin"));
        }));
        assert!(panicked.is_err());
        assert_eq!(interp.stack, normal);
    }
}

/// A stack too small even for its reserve, or whose size we do not know,
/// permits no recovery admission. Bounds also cannot overflow at the largest
/// representable size or exceed the stack for a sub-page-sized host stack.
#[test]
fn stack_recovery_keeps_tiny_and_unmeasured_bounds() {
    use super::{STACK_MARGIN, StackBounds};

    for bytes in [0, 1, 3, 4, 7, 8, usize::MAX] {
        let mut host = StackBounds::host(0, bytes);
        let normal = host.room;
        host.admit_recovery();
        assert!((normal..=bytes).contains(&host.room), "{host:?}");
        assert_eq!(host.room, normal + (bytes / 4) / 2);
    }
    let mut interp = Interp::new();
    for bounds in [
        StackBounds::unknown(1234),
        StackBounds::owned(1234, STACK_MARGIN),
        StackBounds::UNBOUNDED,
    ] {
        interp.stack = bounds;
        interp.within_stack_margin(|interp| assert_eq!(interp.stack, bounds));
        assert_eq!(interp.stack, bounds);
    }
}

/// A callback on an attached host thread while the interpreter is within
/// recovery must use the host's own ceiling. Returning the lend restores the
/// interpreter's widened bounds; a recall of those already-widened bounds
/// must not widen them again.
#[test]
fn recovery_bounds_follow_recalls_and_their_lends() {
    use super::{DrainAt, Recall, RecallStack, Recaller, STACK_MARGIN, StackBounds};

    let mut interp = Interp::new();
    interp.measure_stack(256 << 20, STACK_MARGIN + (8 << 20));
    let original = interp.stack;
    let attached = interp.pending_attached_context().expect("attachment");
    let thread = std::thread::current().id();
    let host = StackBounds::host(64 << 20, 512 << 10);
    let recall = |by, stack| Recall {
        by,
        thread,
        stack,
        asks: crate::scheduler::Asks::Run,
    };

    interp.within_stack_margin(|interp| {
        let widened = interp.stack;
        assert_eq!(widened.room, original.room + STACK_MARGIN / 2);
        let served = interp.enter_recall(
            recall(Recaller::Context(attached), RecallStack::Measured(host)),
            DrainAt::Stopped,
        );
        assert!(served.is_some());
        assert_eq!(interp.stack, host);
        interp.within_stack_margin(|interp| {
            let host_widened = interp.stack;
            assert_eq!(host_widened.room, 448 << 10);
            let served = interp.enter_recall(
                recall(Recaller::Context(0), RecallStack::Measured(host_widened)),
                DrainAt::Stopped,
            );
            assert!(served.is_some());
            interp.within_stack_margin(|interp| assert_eq!(interp.stack, host_widened));
            interp.leave_recall(served);

            let served = interp.enter_recall(
                recall(Recaller::Context(0), RecallStack::Unknown),
                DrainAt::Stopped,
            );
            assert!(served.is_some());
            let unknown = StackBounds::unknown(host.base);
            interp.within_stack_margin(|interp| assert_eq!(interp.stack, unknown));
            interp.leave_recall(served);
            assert_eq!(interp.stack, host_widened);
        });
        assert_eq!(interp.stack, host);
        interp.leave_recall(served);
        assert_eq!(interp.stack, widened);

        let pool_base = 128 << 20;
        let served = interp.enter_recall(
            recall(
                Recaller::Call {
                    activity: interp.activities.running,
                    frame: 0,
                },
                RecallStack::Pool(pool_base),
            ),
            DrainAt::Stopped,
        );
        assert!(served.is_some());
        let pool = StackBounds::pooled(pool_base, interp.pool.stack());
        assert_eq!(interp.stack, pool);
        interp.within_stack_margin(|interp| {
            assert_eq!(interp.stack.room, pool.recovery_room);
        });
        interp.leave_recall(served);
        assert_eq!(interp.stack, widened);
    });
    assert_eq!(interp.stack, original);
    assert!(interp.detach_activity(attached));
}

/// A strand set aside during recovery keeps both the current room and its
/// recovery ceiling, rather than obtaining a new reserve on its return.
#[test]
fn recovery_bounds_follow_a_parked_strand() {
    use super::StackBounds;

    let mut interp = Interp::new();
    interp.stack = StackBounds::host(64 << 20, 8 << 20);
    let normal = interp.stack;
    interp.within_stack_margin(|interp| {
        let widened = interp.stack;
        let activity = interp.activities.running;
        let strand = std::mem::take(&mut interp.activities.strand);
        let id = interp.park_strand(strand, std::thread::current().id(), activity, None);
        assert_eq!(
            interp.activities.parked.last().unwrap().strand.stack,
            widened
        );
        interp.stack = StackBounds::host(128 << 20, 512 << 10);
        assert!(matches!(interp.turn_back(activity, id), Ok(false)));
        assert_eq!(interp.stack, widened);
        interp.within_stack_margin(|interp| assert_eq!(interp.stack, widened));
    });
    assert_eq!(interp.stack, normal);
}

/// Runs `source` unswitched, collecting at every allocation and, where
/// `switched`, under `EveryOpportunity`, each answering `expected` at exit 0.
fn in_modes(source: &str, switched: bool, expected: &str) {
    let mut outcomes = vec![
        ("unswitched", run(source)),
        (
            "collect",
            crate::run_program_collect_every_alloc(
                "/tmp/scheduler.rex",
                source.as_bytes().to_vec(),
                Invocation::none().with_deadline(RUN_DEADLINE),
            ),
        ),
    ];
    if switched {
        let invocation = Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(SwitchMode::EveryOpportunity);
        outcomes.push(("every", run_with(source, invocation)));
    }
    for (mode, outcome) in outcomes {
        assert_eq!(outcome.exit_code, 0, "{mode}: {}", stderr(&outcome));
        assert_eq!(stdout(&outcome), expected, "{mode}");
    }
}

/// A `RexxContext` of an activation on another live activity reads that
/// activation, its activity's number and its stack; once the activation
/// has ended it is 98.981.
#[test]
fn a_context_reads_an_activation_of_another_live_activity() {
    in_modes(
        "o = .k~new\ngate = .message~new(o, 'open')\nm = o~start('hold', gate)\n\
         do while o~ctx == .nil\n  call SysSleep 0.01\nend\nc = o~ctx\n\
         say c~line c~name c~variables~x c~digits c~thread .context~thread\n\
         say c~stackFrames~items c~stackFrames[1]~name c~args[1]~messageName\n\
         gate~send\nm~wait\nsignal on syntax\nsay c~line\nexit\n\
         syntax: say condition('o')~code\n\
         ::class k\n::attribute ctx get unguarded\n\
         ::method init\n  expose ctx\n  ctx = .nil\n\
         ::method open unguarded\n\
         ::method hold unguarded\n  expose ctx\n  use arg gate\n  x = 'held'\n\
         \x20 numeric digits 12\n  ctx = .context\n  gate~wait\n",
        true,
        "28 HOLD held 12 2 1\n1 HOLD OPEN\n98.981\n",
    );
}

/// The replier `r` of [`a_context_follows_its_activation_to_a_reply_continuation`],
/// whose continuation waits on `gate` after setting `waiting`.
const REPLIER: &str = "::class k\n::attribute waiting get unguarded\n\
                       ::attribute inv get unguarded\n\
                       ::method init\n  expose waiting\n  waiting = 0\n\
                       ::method open unguarded\n\
                       ::method r unguarded\n  expose waiting inv\n  use arg gate\n  \
                       y = 'before'\n  inv = .context~invocation\n  reply .context\n  \
                       y = 'after'\n  waiting = 1\n  gate~wait\n";

/// A `RexxContext` of an activation a `REPLY` moved reads it on the new
/// activity, keeping its `~invocation`: before the continuation has run,
/// which only the sender-first schedule fixes, and while it waits.
#[test]
fn a_context_follows_its_activation_to_a_reply_continuation() {
    let pending = format!(
        "o = .k~new\ngate = .message~new(o, 'open')\nc = o~r(gate)\n\
         say c~line c~variables~y c~thread .context~thread (c~invocation == o~inv)\n\
         gate~send\n{REPLIER}"
    );
    in_modes(&pending, false, "18 before 2 1 1\n");
    let waiting = format!(
        "o = .k~new\ngate = .message~new(o, 'open')\nc = o~r(gate)\n\
         do while o~waiting == 0\n  call SysSleep 0.01\nend\n\
         say c~line c~variables~y c~thread (c~invocation == o~inv)\n\
         gate~send\n{REPLIER}"
    );
    in_modes(&waiting, true, "24 after 2 1\n");
}

/// A `REPLY` continuation keeps its method's own `RANDOM` seed, and main's
/// stream is main's own: oracle 5 of 5 runs `main 214`, `m 457`, `got 1`,
/// `cont 100`, `main 807`.
#[test]
fn a_reply_continuation_keeps_its_methods_seed_and_main_keeps_its_own() {
    in_modes(
        "say 'main' random(1,1000,3)\no = .t~new\nsay 'got' o~m\ncall SysSleep 0.2\n\
         say 'main' random(1,1000)\n\
         ::class t\n::method m\n  say 'm' random(1,1000,11)\n  reply 1\n  \
         say 'cont' random(1,1000)\n",
        true,
        "main 214\nm 457\ngot 1\ncont 100\nmain 807\n",
    );
}

/// A `REPLY` continuation keeps the elapsed clock its method reset before
/// the `REPLY`, and main's clock is main's own: oracle 5 of 5 runs
/// `got 1`, `cont 1 1`, `main 1`.
#[test]
fn a_reply_continuation_keeps_its_methods_elapsed_clock() {
    in_modes(
        "o = .t~new\nx = time('e')\ncall SysSleep 0.1\nsay 'got' o~m\ncall SysSleep 0.3\n\
         say 'main' (time('e') >= 0.4)\n\
         ::class t\n::method m\n  call SysSleep 0.1\n  call time 'r'\n  reply 1\n  \
         call SysSleep 0.02\n  e = time('e')\n  say 'cont' (e > 0) (e < 0.1)\n",
        true,
        "got 1\ncont 1 1\nmain 1\n",
    );
}

/// A method starts with an elapsed clock of its own, which its `REPLY`
/// continuation keeps: oracle 5 of 5 runs `m before zero 1`, `main got 7`,
/// `main elapsed 1`, `m after 1 1`, `m after below main 1`.
#[test]
fn a_method_starts_its_own_elapsed_clock_across_a_reply() {
    in_modes(
        "call time 'r'\ncall SysSleep 0.05\no = .t~new\nsay 'main got' o~m\n\
         e = time('e')\nsay 'main elapsed' (e >= 0.05)\ncall SysSleep 0.3\n\
         say 'm after below main' (o~after < time('e'))\n\
         ::class t\n::attribute after get unguarded\n::method m\n  expose after\n  \
         after = 99\n  say 'm before zero' (time('e') = 0)\n  reply 7\n  \
         call SysSleep 0.01\n  after = time('e')\n  say 'm after' (after > 0) (after < 0.2)\n",
        true,
        "m before zero 1\nmain got 7\nmain elapsed 1\nm after 1 1\nm after below main 1\n",
    );
}

/// A method's `SETLOCAL` list moves with its `REPLY` continuation, and main's
/// `ENDLOCAL` finds main's own list empty: oracle 5 of 5 runs `got 1`,
/// `cont endlocal 1`, `main endlocal 0`. One restore in the process
/// (`oracle-crashes.txt` entry 10b).
#[test]
fn a_reply_continuation_keeps_its_methods_setlocal_list() {
    in_modes(
        "o = .t~new\nsay 'got' o~m\ncall SysSleep 0.2\nsay 'main endlocal' endlocal()\n\
         ::class t\n::method m\n  call setlocal\n  call value 'P6X', 'yes', 'ENVIRONMENT'\n  \
         reply 1\n  say 'cont endlocal' endlocal()\n",
        true,
        "got 1\ncont endlocal 1\nmain endlocal 0\n",
    );
}

/// The condition a method's `SIGNAL ON` handler took moves with the `REPLY`
/// the handler makes, so `RAISE PROPAGATE` in the continuation re-raises it:
/// oracle 5 of 5 runs report 42.3 at rc 0 after `got 1`, `cont propagates`,
/// `main done`.
#[test]
fn a_reply_continuation_propagates_its_methods_condition() {
    let outcome = run(
        "o = .t~new\nsay 'got' o~m\ncall SysSleep 0.2\nsay 'main done'\n\
         ::class t\n::method m\n  signal on syntax\n  x = 1/0\n  return 0\n\
         syntax:\n  reply 1\n  say 'cont propagates'\n  raise propagate\n",
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "got 1\ncont propagates\nmain done\n");
    let reports = stderr(&outcome);
    assert!(reports.contains("Error 42.3:"), "{reports}");
    assert!(!reports.contains("98.918"), "{reports}");
}

/// A `REPLY` inside a `CALL ON` handler is the handler's, not the method's:
/// oracle 5 of 5 runs 91.999 at rc 165 with nothing on stdout.
#[test]
fn a_reply_in_a_call_on_handler_does_not_reply_for_the_method() {
    let outcome = run(
        "o = .t~new\nsay 'got' o~m\ncall SysSleep 0.2\nsay 'main done'\n\
         ::class t\n::method m\n  call on user foo name h\n  raise user foo\n  \
         say 'cont after handler'\n  signal on any name trapped\n  raise propagate\n  \
         say 'cont no propagate'\n  return\n\
         h:\n  reply 1\n  say 'handler continues'\n  return\n\
         trapped:\n  say 'cont trapped' condition('C')\n  return\n",
    );
    assert_eq!(outcome.exit_code, 165, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "");
    assert!(
        stderr(&outcome).contains("Error 91.999:"),
        "{}",
        stderr(&outcome)
    );
}

/// A `SELECT CASE` value travels with the activation a `REPLY` moves, and
/// an internal call's own `SELECT CASE` in the continuation does not reach
/// it: the WHEN after the call still compares against `b`, where the call's
/// `zz` would fall to OTHERWISE. Oracle 5 of 5 runs `got 1`, `cont b`,
/// `main done`.
#[test]
fn a_reply_continuation_keeps_its_select_case_value() {
    in_modes(
        "o = .t~new\nsay 'got' o~m\ncall SysSleep 0.2\nsay 'main done'\n\
         ::class t\n::method m\n  select case 'a'\n    when 'a' then do\n      reply 1\n      \
         select case 'b'\n        when g() then say 'cont g'\n        \
         when 'b' then say 'cont b'\n        \
         otherwise say 'cont other'\n      end\n    end\n    otherwise nop\n  end\n  return\n\
         g:\n  select case 'zz'\n    when 'zz' then return 'y'\n    otherwise return 'x'\n  end\n",
        true,
        "got 1\ncont b\nmain done\n",
    );
}

/// One store wakes every activity parked in a `GUARD WHEN` on the variable.
#[test]
fn a_store_wakes_every_guard_when_waiter() {
    in_modes(
        "o = .k~new\na = o~start('w', 'a')\nb = o~start('w', 'b')\ncall SysSleep 0.2\n\
         o~set\nsay a~result b~result\n\
         ::class k\n::method init\n  expose v\n  v = 0\n\
         ::method set unguarded\n  expose v\n  v = 1\n\
         ::method w unguarded\n  expose v\n  use arg n\n  guard off when v = 1\n  return n\n",
        true,
        "a b\n",
    );
}

/// A started send's failure whose notifier fails stays the message's: the
/// send's own failure is reported first, before the message ends
/// (`r[class.message.start.report]`), then the notifier's, which runs once
/// (Deviation 116), is reported in turn and leaves the message's
/// `errorCondition` as it was (`r[class.message.notify]`); the waiter the
/// completion woke runs once the notifier failure has unwound.
/// `oracle-crashes.txt` entry 75 is the same program.
#[test]
fn a_notifier_failing_in_a_started_activity_leaves_its_failure() {
    let outcome = run(
        "m = .message~new(.t~new, 'boom')\nm~notify(.bad~new)\nm~start\nm~wait\n\
                       say 'main' m~hasError m~completed m~errorCondition~code\n\
                       call SysSleep 0.2\nsay 'later' m~errorCondition~code\n\
                       ::class t\n::method boom\n  return 1/0\n\
                       ::class bad inherit MessageNotification\n::method messageComplete\n  \
                       use arg msg\n  say 'notifier sees' msg~errorCondition~code\n  \
                       return .nil~foo\n",
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        "notifier sees 42.3\nmain 1 1 42.3\nlater 42.3\n"
    );
    let reports = stderr(&outcome);
    assert_eq!(reports.matches("Error 97.1:").count(), 1, "{reports}");
    assert_eq!(reports.matches("Error 42.3:").count(), 1, "{reports}");
    assert!(
        reports.find("Error 42.3:") < reports.find("Error 97.1:"),
        "{reports}"
    );
}

/// A started send's success notification that fails is the send's failure:
/// the notifier is not run again for it (Deviation 116), its failure is
/// reported once, and the waiter reads the result.
#[test]
fn a_notifier_failing_on_a_started_success_is_the_sends_failure() {
    let outcome = run(
        "m = .message~new('abc', 'length')\nm~notify(.bad~new)\nm~start\nm~wait\n\
                       say 'main' m~result\n\
                       ::class bad inherit MessageNotification\n::method messageComplete\n  \
                       say 'in notifier'\n  return 1/0\n",
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "in notifier\nmain 3\n");
    assert_eq!(stderr(&outcome).matches("Error 42.3:").count(), 1);
}

/// Started sends whose notifiers all fail yield in turn, each one's end
/// running on below the next one's round, which sets it aside: every
/// notifier runs, once (Deviation 116), and the program ends.
#[test]
fn notifier_failures_in_several_started_activities_each_end_their_own() {
    let outcome = run(
        "b = .bad~new\ndo i = 1 to 3\n  m = .message~new('abc', 'length')\n  m~notify(b)\n  \
         m~start\nend\ncall SysSleep 0.2\nsay 'main end'\n\
         ::class bad inherit MessageNotification\n::method messageComplete\n  say 'notified'\n  \
         return 1/0\n",
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        format!("{}main end\n", "notified\n".repeat(3))
    );
    assert_eq!(stderr(&outcome).matches("Error 42.3:").count(), 3);
}

/// A notifier that fails in a started activity while main waits inside a
/// notifier of its own: main reads the message's own outcome, which a
/// notifier failure after a failed send leaves (`r[class.message.notify]`).
#[test]
fn a_waiter_in_a_notifier_reads_the_outcome_a_failing_notifier_leaves() {
    let outer = |body: &str, bad: &str| {
        run(&format!(
            "m0 = .message~new('a', 'length')\nm0~notify(.outer~new)\nm0~send\n\
             say 'main end'\n::class outer inherit MessageNotification\n\
             ::method messageComplete\n{body}\
             ::class bad inherit MessageNotification\n::method messageComplete\n{bad}"
        ))
    };
    let replaced = outer(
        "  m = .message~new(.t~new, 'boom')\n  m~notify(.bad~new)\n  m~start\n  m~wait\n  \
         say 'outer waited' m~hasError m~errorCondition~code\n\
         ::class t\n::method boom\n  return 1/0\n",
        "  use arg msg\n  say 'notifier sees' msg~errorCondition~code\n  return .nil~foo\n",
    );
    assert_eq!(replaced.exit_code, 0, "{}", stderr(&replaced));
    assert_eq!(
        stdout(&replaced),
        "notifier sees 42.3\nouter waited 1 42.3\nmain end\n"
    );
    let raised = outer(
        "  m = .message~new('abc', 'length')\n  m~notify(.bad~new)\n  m~start\n  m~wait\n  \
         say 'outer waited' m~result\n",
        "  say 'in notifier'\n  return 1/0\n",
    );
    assert_eq!(raised.exit_code, 0, "{}", stderr(&raised));
    assert_eq!(stdout(&raised), "in notifier\nouter waited 3\nmain end\n");
}

/// Notifier failures in more started activities than stacks of 33 MiB, the
/// interpreter's and each strand's, have room to nest the yields of: the
/// yields stop nesting, so no Error 11 reaches main or another activity, and
/// every notifier failure is reported.
#[test]
fn notifier_failures_too_many_to_nest_are_each_reported() {
    for (starts, waits) in [
        (
            "do i = 1 to 3000\n  m = .message~new('abc', 'length')\n  m~notify(.bad~new)\n  \
             m~start\nend\n",
            "do j = 1 to 200000\nend\nsay 'done'\n",
        ),
        (
            "s = .starter~new~start('go')\n",
            "call SysSleep 1\nsay 'done'\n",
        ),
    ] {
        let ran = pool::run_shaped(
            &format!(
                "signal on syntax\n{starts}{waits}exit\nsyntax:\nsay 'trapped' condition('o')~code\n\
                 ::class starter\n::method go\n  do i = 1 to 3000\n    \
                 m = .message~new('abc', 'length')\n    m~notify(.bad~new)\n    m~start\n  end\n\
                 ::class bad inherit MessageNotification\n::method messageComplete\n  return 1/0\n"
            ),
            pool::Shape {
                stack: Some(33 * 1024 * 1024),
                interpreter_stack: 33 * 1024 * 1024,
                ..pool::SHAPE
            },
        )
        .expect("the run did not panic");
        let stderr = ran.stderr();
        assert_eq!(ran.outcome.exit_code, 0, "{starts}");
        assert_eq!(ran.stdout(), "done\n", "{starts}");
        assert!(!stderr.contains("Error 11"), "{starts}");
        assert_eq!(stderr.matches("Error 42.3:").count(), 3000, "{starts}");
    }
}

/// The program does not wait for an activity a termination `UNINIT` starts:
/// it ends at once with the `UNINIT`'s own lines, as the oracle's does.
#[test]
fn an_activity_a_termination_uninit_starts_is_not_waited_for() {
    let began = std::time::Instant::now();
    let outcome = run(
        "o = .k~new\nsay 'main end'\nexit 7\n::class k\n::method uninit\n  \
                       say 'uninit starts'\n  .z~new~start('go')\n  say 'uninit after start'\n\
                       ::class z\n::method go\n  do forever\n    call SysSleep 1\n  end\n",
    );
    assert!(began.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(outcome.exit_code, 7, "{}", stderr(&outcome));
    assert_eq!(
        stdout(&outcome),
        "main end\nuninit starts\nuninit after start\n"
    );
    assert_eq!(stderr(&outcome), "");
}

/// The continuation a termination `UNINIT`'s `REPLY` starts is not waited
/// for, so its line never shows; the oracle prints it in most
/// runs, racing its own process exit.
#[test]
fn a_termination_uninits_reply_continuation_is_not_waited_for() {
    let outcome = run("o = .k~new\nsay 'main end'\n::class k\n::method uninit\n  \
                       say 'uninit before reply'\n  reply\n  say 'uninit after reply'\n");
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "main end\nuninit before reply\n");
}

/// An object a collection readied while a started activity ran is
/// finalized when that activity ends, before main goes on.
#[test]
fn an_uninit_a_collection_readied_runs_when_its_activity_ends() {
    let outcome = crate::run_program_collect_every_alloc(
        "/tmp/scheduler.rex",
        b"m = .w~new~start('run')\nm~wait\nsay 'main after'\n\
          ::class k\n::method uninit\n  say 'uninit'\n\
          ::class w\n::method run\n  d = .k~new\n  drop d\n  s = 'a' || random()\n  \
          say 'activity end'\n"
            .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "activity end\nuninit\nmain after\n");
}

/// Every refusal the `UNINIT`s at an activity's end meet is reported, in
/// order, not only the first.
#[test]
fn every_refusal_of_the_uninits_at_an_activitys_end_is_reported() {
    let outcome = crate::run_program_collect_every_alloc(
        "/tmp/scheduler.rex",
        b"m = .w~new~start('run')\nm~wait\nsay 'main end'\n\
          ::class k\n::method uninit\n  say 'uninit'\n  'abc'~objectName = 'x'\n\
          ::class w\n::method run\n  a = .k~new\n  b = .k~new\n  drop a b\n  \
          s = 'a' || random()\n  say 'activity end'\n"
            .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let refusal = "correxxt: OBJECTNAME= on a String is refused because a String is value-based (Deviation 36)\n";
    assert_eq!(
        stderr(&outcome).matches(refusal).count(),
        2,
        "{}",
        stderr(&outcome)
    );
    assert_eq!(stdout(&outcome), "activity end\nuninit\nuninit\n");
}

/// A refusal in main ends the run at once, without waiting for an activity
/// that is still sleeping.
#[test]
fn a_refusal_in_main_does_not_wait_for_the_other_activities() {
    let began = std::time::Instant::now();
    let outcome = run(".w~new~start('nap')\nsay 'main'\nsay .k~new~m\n\
                       ::class w\n::method nap\n  call SysSleep 99999\n\
                       ::class k\n::method m\n  'abc'~objectName = 'x'\n  return 1\n");
    assert!(began.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "main\n");
    assert_eq!(
        stderr(&outcome),
        "correxxt: OBJECTNAME= on a String is refused because a String is value-based (Deviation 36)\n"
    );
}

/// A started activity blocked in a `GUARD WHEN` nothing can make true is
/// refused once main has ended, as main alone blocked there is (Deviation 20,
/// where the oracle waits for ever).
#[test]
fn a_blocked_guard_when_is_refused_at_the_programs_end() {
    let outcome = run_with(
        "m = .k~new~start('m')\nsay 'main done'\n\
         ::class k\n::method m\n  expose v\n  v = 0\n  say 'waits'\n  guard on when v = 1\n",
        Invocation::none().with_deadline(std::time::Duration::from_secs(30)),
    );
    assert_eq!(outcome.exit_code, 120);
    assert_eq!(stdout(&outcome), "main done\nwaits\n");
    assert_eq!(
        stderr(&outcome),
        "correxxt: a wait that nothing left to run can end is not implemented\n"
    );
    let outcome =
        run("say .k~new~m\n::class k\n::method m\n  expose v\n  v = 0\n  guard on when v = 1\n");
    assert_eq!(
        stderr(&outcome),
        "correxxt: a wait that nothing left to run can end is not implemented\n"
    );
}

/// An uncancelled `.Ticker` keeps the program's end waiting, as the oracle's
/// does, until the run's deadline, and goes on triggering its target.
#[test]
fn an_uncancelled_ticker_keeps_the_programs_end_waiting() {
    let began = std::time::Instant::now();
    let outcome = run_until_its_deadline(
        "t = .t~new\nk = .ticker~new(0.05, t)\nsay 'main done'\n\
         ::class t inherit AlarmNotification\n::method init\n  expose n\n  n = 0\n\
         ::method triggered\n  expose n\n  n = n + 1\n  if n = 3 then say 'ticked'\n",
        Invocation::none().with_deadline(std::time::Duration::from_millis(2000)),
    );
    assert!(began.elapsed() >= std::time::Duration::from_millis(2000));
    assert_eq!(outcome.exit_code, crate::DEADLINE_EXIT);
    assert_eq!(stdout(&outcome), "main done\nticked\n");
    assert_eq!(outcome.stderr, crate::DEADLINE_REPORT);
}

/// A store that wakes an activity parked in a `GUARD WHEN` makes it ready
/// without a switch, so the storing activity runs on to its next wait or
/// end before the waiter runs, as the oracle's notifier does in a run of
/// clauses with no I/O (`TEST_BASE_ALARM`'s `triggered`); a store or `DROP`
/// that wakes nobody does not switch either, whether the variable was
/// watched once (`v`) or never (`w`): the oracle prints `a` first in 30 of 30
/// runs of each. `AtClause` far past the program keeps the timer out.
#[test]
fn a_store_wakes_a_parked_watcher_without_a_switch() {
    const CLASS: &str = "::class k\n::method arm\n  expose v\n  v = 0\n  guard on when v = 0\n\
                         ::method store unguarded\n  expose v\n  v = 1\n\
                         ::method dropit\n  expose v\n  drop v\n\
                         ::method plain\n  expose w\n  w = 1\n\
                         ::method waiter unguarded\n  expose v\n  guard off when v = 1\n  \
                         say 'woke'\n\
                         ::method b\n  say 'b'\n";
    let run_switched = |main: String| {
        run_with(
            &format!("{main}{CLASS}"),
            Invocation::none()
                .with_deadline(RUN_DEADLINE)
                .with_switch_mode(SwitchMode::AtClause(1_000_000)),
        )
    };
    for step in ["store", "dropit", "plain"] {
        let outcome = run_switched(format!(
            "o = .k~new\no~arm\nm = .k~new~start('b')\no~{step}\nsay 'a'\nm~wait\n"
        ));
        assert_eq!(outcome.exit_code, 0, "{step}: {}", stderr(&outcome));
        assert_eq!(stdout(&outcome), "a\nb\n", "{step}");
    }
    let outcome = run_switched(
        "o = .k~new\nm = o~start('waiter')\ncall SysSleep 0.05\no~store\nsay 'a'\nm~wait\n"
            .to_string(),
    );
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "a\nwoke\n");
}

/// `collect` stops the world, which asserts that the caller holds the baton.
#[test]
#[should_panic(expected = "a collection on a thread not holding the interpreter's baton")]
fn a_collection_without_the_baton_fails_its_assertion() {
    let mut interp = Interp::new();
    interp.baton.release();
    interp.collect_now();
}

/// The thread that creates an interpreter holds its baton, so it collects.
#[test]
fn the_creating_thread_holds_the_baton_and_collects() {
    let mut interp = Interp::new();
    assert!(interp.baton.held_here());
    interp.collect_now();
}

/// A sent message's sender record lasts as long as the message: a
/// collection keeps the record of a held message and drops the record of
/// one nothing holds, and `Message~halt` still finds the held one's sender.
#[test]
fn a_sender_record_lives_and_dies_with_its_message() {
    let mut interp = Interp::new();
    // Any heap object stands for a message: the record is keyed by handle.
    let held = interp.text(b"a heap string standing for a held message");
    interp.global_references.register(held);
    let loose = interp.text(b"a heap string standing for a loose message");
    interp.record_message_sender(held);
    interp.record_message_sender(loose);
    assert_eq!(interp.activities.senders.len(), 2);
    interp.collect_now();
    assert!(
        interp.heap.peek(loose).is_none(),
        "nothing held the loose message"
    );
    assert_eq!(
        interp
            .activities
            .senders
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [held]
    );
    // Main has no Rexx frame here, so the request is dropped and answered
    // true.
    assert!(interp.halt_message(held, None));
}

/// Posts reach the holder in order, and the holder's `drain` answers nothing
/// once `INBOX` is clear.
#[test]
fn the_inbox_answers_posts_in_order_then_nothing() {
    let inbox = crate::timer::Inbox::<u32>::new();
    assert!(inbox.drain().is_empty());
    inbox.post(1);
    inbox.post(2);
    assert!(inbox.requests().pending(crate::timer::INBOX));
    assert_eq!(Vec::from(inbox.drain()), [1, 2]);
    assert!(!inbox.requests().pending(crate::timer::INBOX));
    assert!(inbox.drain().is_empty());
}

/// A post from another thread ends the holder's idle.
#[test]
fn a_post_from_another_thread_ends_an_idle() {
    let inbox = std::sync::Arc::new(crate::timer::Inbox::<u32>::new());
    let poster = {
        let inbox = std::sync::Arc::clone(&inbox);
        std::thread::spawn(move || inbox.post(7))
    };
    let mut taken = Vec::from(inbox.idle());
    taken.extend(inbox.drain());
    poster.join().expect("the poster");
    assert_eq!(taken, [7]);
}

/// `uniform:1` in FIFO order preempts at every contended step, which is what
/// `EveryOpportunity` does: on the switch-mode programs here whose output
/// reads no clock, both modes answer alike under any seed.
#[test]
fn uniform_1_in_fifo_order_runs_as_every_opportunity() {
    let inverted =
        HIDDEN_INVERSION.replace("$MAIN", "interpret \"/*pinned*/ say 'main got' m0~result\"");
    let rooted = HIDDEN_INVERSION.replace("$MAIN", "say 'main got' m0~result");
    let programs = [
        INTERLEAVED,
        SORTED,
        REPLIED,
        SLEEPERS,
        HALT_START,
        TWO_PINNED_WAITERS,
        MAIN_ENDS_PINNED,
        &inverted,
        &rooted,
    ];
    let mode = |mode: SwitchMode| {
        Invocation::none()
            .with_deadline(RUN_DEADLINE)
            .with_switch_mode(mode)
    };
    for program in programs {
        let every = run_with(program, mode(SwitchMode::EveryOpportunity));
        for seed in [1, 2] {
            let spec = format!("sim:{seed},uniform:1,order=fifo");
            let config = crate::SimConfig::parse(&spec).expect("a sim spec");
            let simulated = run_with(program, mode(SwitchMode::Sim(config)));
            assert_eq!(
                (simulated.exit_code, stdout(&simulated), stderr(&simulated)),
                (every.exit_code, stdout(&every), stderr(&every)),
                "{spec}: {program}"
            );
        }
    }
}

mod callbacks;
mod lent;
mod mutants;
mod native;
mod pool;

mod spawn_failure;

/// A callback whose send is to be sent again counts as held, so a loop with nothing else to run
/// does not take its wait for one nothing can end before the recall arrives
/// (`r[conc.locks.deviation.14]`).
#[test]
fn a_send_to_be_sent_again_counts_as_a_message_held() {
    let mut interp = Interp::new();
    assert!(
        interp.only_stopped_activities_remain(0),
        "an interpreter with nothing to run still has something held"
    );
    assert!(interp.activities.nothing_held_or_in_flight());
    let key = crate::guards::GuardKey {
        object: correxxt_core::ObjRef::heap(1, 0),
        scope: correxxt_core::ObjRef::NIL,
    };
    interp.activities.retrying.push((0, key));
    assert!(
        !interp.only_stopped_activities_remain(0),
        "a send to be sent again was not counted as held"
    );
    assert!(
        !interp.activities.nothing_held_or_in_flight(),
        "the stall check and the refusal check do not count the send"
    );
}

/// A callback sent again that is still held when the interpreter's termination begins is refused
/// when it is served, and the guard lock its place was granted passes on to the next waiter, so a
/// guard wait in a last-chance `UNINIT` gets the lock and termination does not hang on it
/// (`r[conc.locks.deviation.14]`, `r[native.threads.end]`).
#[test]
fn a_refused_recall_of_a_send_again_passes_its_lock_on() {
    use crate::guards::GuardKey;
    use crate::scheduler::{ActivityId, DrainAt, Recall, Recaller};

    let mut interp = Interp::new();
    let (held, waiter) = (ActivityId::test(1), ActivityId::test(2));
    let key = GuardKey {
        object: correxxt_core::ObjRef::heap(1, 0),
        scope: correxxt_core::ObjRef::NIL,
    };
    // The held send's place, granted the lock unreserved, and a wait behind it.
    interp.activities.guards.queue_retry(key, held, None);
    interp.activities.guards.enqueue(key, waiter);
    assert!(interp.activities.guards.granted_unreserved(key, held));
    // The callback's thread waits for the lend that refusing its recall makes, and gives the
    // baton straight back.
    let baton = std::sync::Arc::clone(&interp.baton);
    let thread = std::thread::spawn({
        let baton = std::sync::Arc::clone(&baton);
        move || {
            baton.await_lend();
            baton.give_back();
            std::thread::current().id()
        }
    });
    let recall = Recall {
        by: Recaller::Context(1),
        thread: thread.thread().id(),
        stack: crate::scheduler::RecallStack::Unknown,
        asks: crate::scheduler::Asks::Run,
    };
    interp
        .activities
        .held
        .push_back((recall, Some((key, held))));
    interp.timer.inbox().end();
    interp.serve_held(DrainAt::Stopped);
    thread
        .join()
        .expect("the callback's thread gave the baton back");
    assert!(
        interp.activities.held.is_empty(),
        "the held recall was not served"
    );
    assert_eq!(
        interp.activities.guards.owner(key),
        Some(waiter),
        "the lock was not passed on after the recall was refused"
    );
}

/// A thread that claims a vacancy no pool thread can serve runs its own callback there only where
/// that callback is the next to serve (`Interp::serve_own_recall`). One held for a guard lock that
/// another activity owns, as a send sent again for a lock a stopped activity held is, is not: the
/// thread frees the vacancy and waits to be lent the baton, and the lock's owner runs only on a
/// thread that serves the vacancy or once the vacating call has returned (a limit of
/// `r[native.threads.blocking]`, #1752). Once the lock is granted, the recall is the next to serve.
// spec: native.threads.blocking
#[test]
fn an_own_recall_held_for_a_guard_lock_is_not_served_in_a_claimed_vacancy() {
    use crate::guards::GuardKey;
    use crate::scheduler::{ActivityId, Recall, Recaller};

    let mut interp = Interp::new();
    let (held, owner) = (ActivityId::test(1), ActivityId::test(2));
    let key = GuardKey {
        object: correxxt_core::ObjRef::heap(1, 0),
        scope: correxxt_core::ObjRef::NIL,
    };
    assert!(matches!(
        interp.activities.guards.try_reserve(key, owner, None),
        crate::guards::Reserve::Held
    ));
    interp.activities.guards.queue_retry(key, held, None);
    let recall = Recall {
        by: Recaller::Context(1),
        thread: std::thread::current().id(),
        stack: crate::scheduler::RecallStack::Unknown,
        asks: crate::scheduler::Asks::Run,
    };
    interp
        .activities
        .held
        .push_back((recall, Some((key, held))));
    assert!(
        !interp.serve_own_recall(),
        "a recall held for a lock another activity owns was served"
    );
    assert_eq!(interp.activities.held.len(), 1);
    let next = interp.activities.guards.release(key);
    assert_eq!(next, Some(held));
    interp.grant_guard(key, held);
    assert!(
        interp.serve_own_recall(),
        "the granted recall was not served"
    );
    assert!(interp.activities.held.is_empty());
    let _baton = interp.leave_own_recall();
}

/// Runs `source` with frame blocks of `block` on an interpreter thread of its
/// own, answering its outcome and how many new activities adopted a pooled
/// frame arena.
fn run_counting_adoptions(source: &str, block: correxxt_core::FrameBlock) -> (Outcome, u64) {
    let text = source.as_bytes().to_vec();
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let outcome = crate::execute_on(
                b"/tmp/arenas.rex",
                text,
                false,
                Invocation::none()
                    .with_deadline(RUN_DEADLINE)
                    .with_frame_block(block),
                Some(crate::INTERPRETER_STACK_BYTES),
            );
            (outcome, crate::scheduler::adopted_arenas())
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run did not panic")
}

/// An activity started after another has ended runs on the ended one's frame
/// arena, and its variables start unassigned as a fresh one's do.
#[test]
fn a_started_activity_adopts_the_frame_arena_of_one_that_ended() {
    let (outcome, adopted) =
        run_counting_adoptions(THREE_STARTS, correxxt_core::FrameBlock::DEFAULT);
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), THREE_STARTS_OUTPUT);
    assert_eq!(adopted, 2);
}

/// A newly attached activity can use the frame block left by a detached
/// one, with its registers initialized as on a fresh block.
#[test]
fn an_attached_activity_adopts_the_frame_arena_of_one_that_detached() {
    use correxxt_core::ObjRef;

    let mut interp = Interp::new();
    for blocks in [0, 1] {
        let context = interp.pending_attached_context().expect("an attachment");
        let attached = interp.file_attached(context).expect("an attached activity");
        interp.with_idle_activity(attached, |interp| {
            let arena = interp.roots.activity().frames();
            assert_eq!(arena.blocks(), blocks);
            let frame = arena.reserve(1);
            assert_eq!(frame.get(0), ObjRef::NIL);
            frame.set(0, ObjRef::small_int(1).expect("one fits"));
            arena.release(frame);
        });
        assert!(interp.detach_activity(context));
    }
}

/// Three sequential `~start`s, each on an activity of its own that ends
/// before the next starts.
const THREE_STARTS: &str = "o = .k~new\ndo i = 1 to 3\n  say o~start('m', i)~result\nend\n\
    ::class k\n::method m\n  use arg n\n  if n = 1 then x = 'set'\n  \
    say n symbol('X')\n  return n * 10\n";

const THREE_STARTS_OUTPUT: &str = "1 VAR\n10\n2 LIT\n20\n3 LIT\n30\n";

/// An arena whose block is larger than the default is not pooled, so the
/// pool's memory stays bounded whatever block size an embedding picks.
#[test]
fn an_arena_with_a_block_larger_than_the_default_is_not_pooled() {
    let larger = correxxt_core::FrameBlock::new(correxxt_core::FrameBlock::DEFAULT.cells() + 1)
        .expect("in range");
    let (outcome, adopted) = run_counting_adoptions(THREE_STARTS, larger);
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), THREE_STARTS_OUTPUT);
    assert_eq!(adopted, 0);
}

/// A large frame can allocate a large first block even with the default
/// initial size. The pool must check the actual allocation, not just the hint.
#[test]
fn an_arena_with_an_oversized_first_frame_is_not_pooled() {
    let mut interp = Interp::new();
    let mut roots = correxxt_core::ActivityRoots::new();
    let arena = roots.frames();
    arena.release(arena.reserve(1024));
    assert_eq!(arena.blocks(), 1);
    assert_eq!(arena.allocated_cells(), 1024);
    drop(arena);
    interp.activities.pool_frames(&mut roots);
    assert!(interp.activities.frame_arenas.is_empty());
    assert_eq!(roots.frames().allocated_cells(), 1024);
}

/// A built-in method started on its own that fails reports its error with no
/// program or line: no level of the activity has a line, and the report
/// takes its frame from the innermost one that does (`r[conv.error.text]`).
#[test]
fn a_started_built_in_method_reports_its_error_with_no_program_or_line() {
    let outcome = run("m = .array~new~start('put')\nm~wait\nsay m~hasError\n");
    assert_eq!(outcome.exit_code, 0, "{}", stderr(&outcome));
    assert_eq!(stdout(&outcome), "1\n");
    let report = stderr(&outcome);
    let numbers: Vec<&str> = report
        .lines()
        .filter(|line| line.starts_with("Error "))
        .map(|line| line.split_once(':').map_or(line, |(numbers, _)| numbers))
        .collect();
    assert_eq!(numbers, ["Error 93", "Error 93.901"], "{report}");
}

/// The timer post looks up each sleeper at most once while preserving the
/// waiters' park order, even when the sleeper heap is in a different order.
/// A remaining whole day changes only its own deadline, preserving the
/// remainder. A stale waiter is not readied.
#[test]
fn timer_post_visits_each_sleeper_once() {
    use super::{ActivityId, TIMER_DAY, TIMER_POST_VISITS, Timer, TimerWaiter};
    use correxxt_core::ObjRef;
    use std::cmp::Reverse;
    use std::collections::{BinaryHeap, VecDeque};
    use std::time::{Duration, Instant};

    const N: u32 = 1024;
    let now = Instant::now();
    let extra = Duration::from_secs(1);
    let remainder = Duration::from_millis(50);
    let end = now + TIMER_DAY + extra;
    let mut timer = Timer::default();
    let mut sleepers = BinaryHeap::new();
    let mut ready = VecDeque::from([ActivityId(0)]);
    let mut cancelled = Vec::new();
    for i in 1..=N {
        timer.waiters.push(TimerWaiter {
            activity: ActivityId(i),
            order: u64::from(i),
            receiver: ObjRef::NIL,
            scope: ObjRef::NIL,
            days_end: if i % 3 == 0 { now } else { end },
        });
        // Wake multiples of 2 by cancellation, multiples of 3 because
        // their whole days are already over. Deliberately vary their
        // original deadlines to make heap and park order disagree.
        cancelled.push(i % 2 == 0);
        let days_end = timer.waiters.last().unwrap().days_end;
        sleepers.push(Reverse((
            days_end + remainder + Duration::from_nanos(u64::from(N - i)),
            u64::from(i),
            ActivityId(i),
        )));
        // One non-timer sleeper for every timer waiter.
        sleepers.push(Reverse((end, u64::from(N + i), ActivityId(N + i))));
    }
    // A stale waiter has no corresponding sleeper.
    timer.waiters.push(TimerWaiter {
        activity: ActivityId(2 * N + 1),
        order: u64::from(2 * N + 1),
        receiver: ObjRef::NIL,
        scope: ObjRef::NIL,
        days_end: now,
    });
    cancelled.push(false);

    TIMER_POST_VISITS.with(|visits| visits.set(0));
    timer.post(&mut sleepers, &mut ready, &cancelled, now);
    assert_eq!(
        ready.into_iter().collect::<Vec<_>>(),
        std::iter::once(ActivityId(0))
            .chain((1..=N).filter(|i| i % 2 == 0 || i % 3 == 0).map(ActivityId))
            .collect::<Vec<_>>()
    );
    assert!(timer.cancelled);
    assert!(!timer.posted);
    let waiting: Vec<_> = (1..=N).filter(|i| i % 2 != 0 && i % 3 != 0).collect();
    assert_eq!(
        timer.waiters.iter().map(|w| w.activity).collect::<Vec<_>>(),
        waiting.iter().copied().map(ActivityId).collect::<Vec<_>>()
    );
    assert!(
        timer
            .waiters
            .iter()
            .all(|waiter| waiter.days_end == now + TIMER_DAY)
    );
    let mut expected = (1..=N)
        .map(|i| Reverse((end, u64::from(N + i), ActivityId(N + i))))
        .collect::<Vec<_>>();
    expected.extend(waiting.iter().map(|&i| {
        Reverse((
            now + TIMER_DAY + remainder + Duration::from_nanos(u64::from(N - i)),
            u64::from(i),
            ActivityId(i),
        ))
    }));
    assert_eq!(
        sleepers.into_sorted_vec(),
        BinaryHeap::from(expected).into_sorted_vec()
    );
    assert_eq!(
        TIMER_POST_VISITS.with(std::cell::Cell::get),
        2 * usize::try_from(N).unwrap()
    );
}

/// A started activity that waits in an rxsock call, `$WAIT`, and is sent `Message~halt` 0.3
/// seconds in: `l` is a listening socket nothing connects to, `c` a socket connected to one
/// whose connection nobody accepts.
#[cfg(unix)]
const MESSAGE_HALTED_SOCKET_WAIT: &str = "\
call RxFuncAdd 'SockLoadFuncs', 'rxsock', 'SockLoadFuncs'\ncall SockLoadFuncs 'quiet'\n\
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
call SockBind s, 'a.'\ncall SockListen s, 1\ncall SockGetSockName s, 'a.'\n\
c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\ncall SockConnect c, 'a.'\n\
l = SockSocket('AF_INET', 'SOCK_STREAM', 0)\nb.family = 'AF_INET'; b.port = 0\n\
b.addr = '127.0.0.1'\ncall SockBind l, 'b.'\ncall SockListen l, 1\n\
m = .w~new~start('run', l, c)\ncall SysSleep 0.3\nm~halt\nm~wait\n\
say 'halted' m~errorCondition~code\n\
::class w\n::method run\n  use arg l, c\n  $WAIT\n  say 'answered'\n\
::method nap unguarded\n  call SysSleep 0.6\n  return 0\n";

/// [`MESSAGE_HALTED_SOCKET_WAIT`] with `wait` as its wait, run by `run`: it ends with the HALT
/// at once, where it would wait for ever, as ooRexx r14327 does.
#[cfg(unix)]
fn message_halt_ends(wait: &str, run: fn(&str, Invocation) -> Outcome) {
    let source = MESSAGE_HALTED_SOCKET_WAIT.replace("$WAIT", wait);
    let started = std::time::Instant::now();
    let outcome = run(
        &source,
        Invocation::none().with_deadline(std::time::Duration::from_secs(20)),
    );
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("halted 4.1\n".to_owned(), 0),
        "{wait}\n{}",
        stderr(&outcome)
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{wait} took {:?}",
        started.elapsed()
    );
}

/// A started activity that waits in `$WAIT` and is sent `Message~halt` 0.3 seconds in. `nap`
/// answers after 0.6 seconds, and `holdmx` holds its mutex until the main program has
/// observed the HALT. The program says whether the HALT came within three seconds of the request.
#[cfg(unix)]
const MESSAGE_HALTED_WAIT: &str = "\
.environment~holdrelease = SysCreateEventSem()\n\
m = .w~new~start('run')\ncall SysSleep 0.3\nt = time('r')\nm~halt\nm~wait\n\
say 'halted' m~errorCondition~code (time('e') < 3)\n\
call SysPostEventSem .holdrelease\n\
::class w\n::method run\n  $WAIT\n  say 'answered'\n\
::method nap unguarded\n  call SysSleep 0.6\n  return 0\n\
::method holdmx unguarded\n  use arg h, ready\n  call SysRequestMutexSem h\n  \
  call SysPostEventSem ready\n  call SysWaitEventSem .holdrelease\n  call SysReleaseMutexSem h\n";

/// [`MESSAGE_HALTED_WAIT`] with `wait` as its wait: it ends with the HALT at once, where the
/// wait itself would last ten seconds or wait for a post or release.
#[cfg(unix)]
fn message_halt_ends_wait(wait: &str) {
    let source = MESSAGE_HALTED_WAIT.replace("$WAIT", wait);
    let outcome = run_with(
        &source,
        Invocation::none().with_deadline(std::time::Duration::from_secs(40)),
    );
    assert_eq!(
        (stdout(&outcome), outcome.exit_code),
        ("halted 4.1 1\n".to_owned(), 0),
        "{wait}\n{}",
        stderr(&outcome)
    );
}

/// `Message~halt` ends the waits a signal's halt ends: in `SysSleep`, `SysWaitEventSem` and
/// `SysRequestMutexSem` with and without a limit, for the post of an `EventSemaphore`, and for
/// a command; and the first of them that the activity begins after the halt, in the clause it
/// was asked in, where the halt came during a wait for a message's result, which it does not
/// end. ooRexx r14327 takes the HALT only once each wait has ended by itself.
// spec: conc.halt.pending.deviation.10
#[cfg(unix)]
#[test]
fn a_message_halt_ends_the_waits_a_signal_ends() {
    for wait in [
        "r = SysSleep(10)",
        "h = SysCreateEventSem(); r = SysWaitEventSem(h)",
        "h = SysCreateEventSem(); r = SysWaitEventSem(h, 10000)",
        "h = SysCreateMutexSem(); ready = SysCreateEventSem(); self~start('holdmx', h, ready); \
         call SysWaitEventSem ready; r = SysRequestMutexSem(h)",
        "h = SysCreateMutexSem(); ready = SysCreateEventSem(); self~start('holdmx', h, ready); \
         call SysWaitEventSem ready; r = SysRequestMutexSem(h, 10000)",
        "e = .EventSemaphore~new; r = e~wait(10)",
        "address system 'sleep 10'",
        "r = self~start('nap')~result + SysSleep(10)",
    ] {
        message_halt_ends_wait(wait);
    }
}

/// `Message~halt` ends an rxsock wait for a connection, for data, for a select and for a
/// send that the peer does not read, each at once, and HALT is raised at the call.
// spec: rxsock.sockets.deviation.293
#[cfg(unix)]
#[test]
fn a_message_halt_ends_an_rxsock_wait() {
    for wait in [
        "r = SockAccept(l)",
        "r = SockRecv(c, 'd', 10)",
        "r.0 = 1; r.1 = c; r = SockSelect('r.', '', '')",
        "do forever; r = SockSend(c, copies('x', 65536)); end",
    ] {
        message_halt_ends(wait, run_with);
    }
}

/// [`a_message_halt_ends_an_rxsock_wait`] where the wait polls its sockets on a short sleep,
/// as where it can have neither the process's reactor nor a pool thread.
// spec: rxsock.sockets.deviation.293
#[cfg(unix)]
#[test]
fn a_message_halt_ends_an_rxsock_wait_that_polls() {
    message_halt_ends("r = SockAccept(l)", |source, invocation| {
        run_switching_to_polling_after(0, source, invocation)
    });
}

/// [`a_message_halt_ends_an_rxsock_wait`] for a wait the activity begins after the halt was
/// asked for, in the clause it was asked in (its wait for a message's result, which the halt
/// does not end, is part of the same clause), and for a wait pinned beneath an `INTERPRET`.
// spec: rxsock.sockets.deviation.293
#[cfg(unix)]
#[test]
fn a_message_halt_ends_an_rxsock_wait_begun_after_it_or_pinned() {
    message_halt_ends(
        "r = SockRecv(c, 'd', self~start('nap')~result + 10)",
        run_with,
    );
    message_halt_ends("interpret 'r = SockAccept(l)'", run_with);
}

/// A call's thread that took its vacancy back after posting a recall for a
/// callback takes back its own recall, posted or held, and leaves another
/// thread's, and a recall that ends a call, as they are (#1795).
#[test]
fn a_withdrawn_recall_is_taken_from_the_inbox_and_the_held_callbacks() {
    use crate::scheduler::{Asks, Posted, Recall, Recaller};
    let mut interp = Interp::new();
    let me = std::thread::current().id();
    let other = std::thread::spawn(|| ()).thread().id();
    let running = interp.activities.running;
    let recall = |thread, asks| Recall {
        by: Recaller::Call {
            activity: running,
            frame: 1,
        },
        thread,
        stack: crate::scheduler::RecallStack::Unknown,
        asks,
    };
    let (mine, theirs, ending) = (
        recall(me, Asks::Run),
        recall(other, Asks::Run),
        recall(me, Asks::End),
    );
    let inbox = interp.timer.inbox();
    inbox.post(Posted::Recall(theirs));
    inbox.post(Posted::Recall(ending));
    inbox.post(Posted::Recall(mine));
    interp.withdraw_recall(me);
    let left: Vec<_> = (inbox.drain().into_iter())
        .map(|posted| match posted {
            Posted::Recall(recall) => (recall.thread, recall.asks),
            _ => panic!("only recalls were posted"),
        })
        .collect();
    assert_eq!(left, [(other, Asks::Run), (me, Asks::End)]);

    let held = recall(me, Asks::Run);
    interp
        .activities
        .held
        .push_back((recall(other, Asks::Run), None));
    interp.activities.held.push_back((held, None));
    interp.withdraw_recall(me);
    let left: Vec<_> = (interp.activities.held.iter())
        .map(|(recall, _)| recall.thread)
        .collect();
    assert_eq!(left, [other]);
}

/// A signal taken by another instance may be waiting behind a held recall.
/// The empty host base files that signal before admitting a new guest, without
/// draining an explicitly posted HALT request or other callbacks.
// spec: bif.charout.std.halt
#[cfg(unix)]
#[test]
fn idle_host_recall_files_a_signal_before_guest_code() {
    use super::{Asks, DrainAt, Posted, Recall, RecallStack, Recaller};
    use crate::{Activation, plan::BodyKey};
    use std::rc::Rc;

    let mut interp = Interp::new();
    let thread = interp.thread_context();
    interp.push_attached_frame();
    let frame = interp.native_token();
    interp.note_root_call(frame);
    let count = crate::signal::halts();
    interp.halts_given = count.wrapping_sub(1);
    interp
        .timer
        .inbox()
        .post(Posted::Halt(Some(crate::sync::Arc::new(
            crate::signal::Arrived::already_taken_for_test(count),
        ))));
    interp.timer.inbox().post(Posted::Halt(None));
    interp.timer.requests().set(crate::timer::HALT);
    let served = interp.enter_recall(
        Recall {
            by: Recaller::Context(thread.address()),
            thread: std::thread::current().id(),
            stack: RecallStack::Unknown,
            asks: Asks::Run,
        },
        DrainAt::Stopped,
    );
    assert_eq!(
        interp.halts_given, count,
        "old signal crossed the guest boundary"
    );
    assert!(interp.activity.pending_traps.is_empty());
    assert!(interp.timer.requests().pending(crate::timer::HALT));
    let remaining = interp.timer.drain();
    assert_eq!(remaining.len(), 1);
    assert!(matches!(remaining.front(), Some(Posted::Halt(None))));
    interp.leave_recall(served);
    // A later signal on an actual guest must still be delivered. The same
    // recall geometry now has a real guest activation on the native base.
    let guest = Rc::new(LoadedProgram::from(
        parse_program(b"nop".to_vec()).expect("a guest program"),
    ));
    let guest_id = interp.programs.insert(Rc::clone(&guest));
    let plan = interp.plan_for(
        BodyKey {
            program: guest_id,
            directive: None,
        },
        &guest.main,
        &guest.symbols,
        &guest.source,
    );
    let slots = interp.roots.push_slots(plan.len());
    let guest_activation = interp.next_activation_id();
    interp.push_activation(Activation::new(
        guest_activation,
        guest,
        guest_id,
        plan,
        slots,
    ));
    interp.halts_given = count.wrapping_sub(1);
    interp
        .timer
        .inbox()
        .post(Posted::Halt(Some(crate::sync::Arc::new(
            crate::signal::Arrived::already_taken_for_test(count),
        ))));
    interp.timer.requests().set(crate::timer::HALT);
    let served = interp.enter_recall(
        Recall {
            by: Recaller::Context(thread.address()),
            thread: std::thread::current().id(),
            stack: RecallStack::Unknown,
            asks: Asks::Run,
        },
        DrainAt::Stopped,
    );
    assert_eq!(interp.halts_given, count.wrapping_sub(1));
    interp.serve_posted_halt();
    assert_eq!(interp.halts_given, count);
    assert!(
        interp
            .activity
            .pending_traps
            .iter()
            .any(|pending| { pending.request && pending.activation == guest_activation })
    );
    interp.leave_recall(served);
    let ended = interp.pop_activation().expect("the guest");
    interp.roots.activity_mut().pop_slots(ended.frame);
    interp.end_root_call(frame);
    interp.pop_attached_frame();
}
