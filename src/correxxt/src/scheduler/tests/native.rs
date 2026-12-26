//! Native calls that leave their driver, over
//! the test libraries in the worktree's `build/lib`.

use crate::{Interp, Invocation, Outcome, SwitchMode};
use correxxt_inventory::errors::expand;

const RUN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// A run of a program, with the driver exits it made and the times a
/// callback took the baton.
struct Counted {
    outcome: Outcome,
    exits: u64,
    takes: u64,
    /// The pool threads the run spawned.
    spawned: u64,
    /// The native calls it ran with the baton vacated.
    vacates: u64,
    /// The times those calls asked the baton whether the thread holds it.
    asks: u64,
}

impl Counted {
    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.outcome.stdout).into_owned()
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.outcome.stderr).into_owned()
    }
}

/// Runs `source` on an interpreter thread of its own, collecting at every
/// allocation where `stress`, with the test libraries on its library path.
fn counted(source: &str, stress: bool, invocation: Invocation) -> Counted {
    counted_watch(source, stress, invocation, None)
}

/// A directory holding `librxsockc.so`, a link to the checkout build's C
/// `librxsock.so` under a name this crate does not answer with its own Rust
/// `rxsock`, so that a program naming `rxsockc` makes a native call. It is
/// kept in the target directory beside this test binary (a unit test has no
/// `CARGO_TARGET_TMPDIR`), where it outlives the run and `cargo clean`
/// removes it.
fn c_rxsock_directory(build: &std::path::Path) -> std::path::PathBuf {
    let directory = std::env::current_exe()
        .expect("this test binary")
        .parent()
        .expect("its directory")
        .join("rexx-native-instruments");
    std::fs::create_dir_all(&directory).expect("an instrument directory");
    let link = directory.join("librxsockc.so");
    if std::fs::read_link(&link).is_err() {
        // A thread id is unique only within a process, and nextest runs each test in a
        // process of its own, so the staged name carries the process id too.
        let staged = directory.join(format!(
            ".librxsockc.{}.{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&staged);
        std::os::unix::fs::symlink(build.join("librxsock.so"), &staged)
            .expect("a link to librxsock.so");
        let _ = std::fs::rename(&staged, &link);
    }
    directory
}

fn counted_watch(
    source: &str,
    stress: bool,
    invocation: Invocation,
    watch_result: Option<bool>,
) -> Counted {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/lib")
        .canonicalize()
        .expect("checkout-local build/lib missing: run python3 scripts/test_preflight.py");
    let instruments = c_rxsock_directory(&directory);
    let path = std::env::join_paths([directory, instruments]).expect("a library path");
    let invocation = invocation.with_environment(vec![(
        b"LD_LIBRARY_PATH".to_vec(),
        path.into_encoded_bytes(),
    )]);
    let text = source.as_bytes().to_vec();
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            crate::sim::native_watch::set_test_result(watch_result);
            let outcome = crate::execute_on(
                b"/tmp/native.rex",
                text,
                stress,
                invocation,
                Some(crate::INTERPRETER_STACK_BYTES),
            );
            Counted {
                outcome,
                exits: crate::scheduler::native_exits(),
                takes: crate::dispatch::library::callback_takes(),
                spawned: crate::scheduler::threads_spawned(),
                vacates: crate::scheduler::vacates(),
                asks: crate::dispatch::library::vacated_asks(),
            }
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run did not panic")
}

fn bounded() -> Invocation {
    Invocation::none().with_deadline(RUN_DEADLINE)
}

fn switched() -> Invocation {
    bounded().with_switch_mode(SwitchMode::EveryOpportunity)
}

/// A started activity and main each call a routine while the other is
/// alive: each call leaves its driver and its activity finishes it.
#[test]
fn a_native_call_where_another_activity_lives_leaves_its_driver() {
    let run = counted(
        "m = .t~new~start('work')\nsay TestIntArg(5)\nsay m~result\n\
         ::requires 'orxfunction' LIBRARY\n::class t\n::method work\n  return TestIntArg(7)\n",
        false,
        bounded(),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "5\n7\n");
    assert_eq!(run.exits, 2);
}

/// A lone activity's call runs on the baton, with no driver exit.
#[test]
fn a_lone_activitys_native_call_keeps_its_driver() {
    let run = counted(
        "say TestIntArg(5)\n::requires 'orxfunction' LIBRARY\n",
        false,
        bounded(),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "5\n");
    assert_eq!(run.exits, 0);
}

/// A lone activity's call into a loaded library runs its stub with the baton
/// vacated, once, and spawns no pool thread: nobody called back from
/// another thread.
#[test]
fn a_lone_activitys_external_call_vacates_the_baton() {
    let run = counted(
        "say TestIntArg(5)\n::requires 'orxfunction' LIBRARY\n",
        false,
        bounded(),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "5\n");
    assert_eq!((run.vacates, run.spawned), (1, 0));
}

/// A lone activity's vacated call converts its arguments and its result
/// holding the baton, and so asks the baton nothing; a callback its stub
/// makes while the baton is vacated (`TestGetArguments` calls back
/// `GetArguments`) asks it.
#[test]
fn a_vacated_call_asks_its_baton_only_while_vacated() {
    let quiet = counted(
        "say TestIntArg(5)\n::requires 'orxfunction' LIBRARY\n",
        false,
        bounded(),
    );
    assert_eq!(quiet.outcome.exit_code, 0, "{}", quiet.stderr());
    assert_eq!(quiet.stdout(), "5\n");
    assert_eq!((quiet.vacates, quiet.asks), (1, 0));
    let calling_back = counted(
        "say TestGetArguments(16)[1]\n::requires 'orxfunction' LIBRARY\n",
        false,
        bounded(),
    );
    assert_eq!(
        calling_back.outcome.exit_code,
        0,
        "{}",
        calling_back.stderr()
    );
    assert_eq!(calling_back.stdout(), "16\n");
    assert_eq!(calling_back.vacates, 1);
    assert!(calling_back.asks >= 1, "{} asks", calling_back.asks);
}

/// A program that loads no external library never vacates the baton: its
/// RexxUtil calls, its sleeps and a started activity's work all run the
/// native-call path as before.
#[test]
fn a_program_with_no_external_library_never_vacates_the_baton() {
    let run = counted(
        "m = .t~new~start('work')\ncall SysSleep 0.01\nsay SysGetErrorText(2) <> ''\n\
         say m~result\n::class t\n::method work\n  call SysSleep 0.01\n  return 'worked'\n",
        false,
        bounded(),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "1\nworked\n");
    assert_eq!(run.vacates, 0);
}

/// Collecting at every allocation across driver exits whose calls build
/// their answers during the call (`TestGetArguments` calls back
/// `GetArguments`): each answer is reached through the call's frame after
/// the collections at the exit and before `finish`.
#[test]
fn collect_stress_across_a_native_calls_driver_exit() {
    let source = "m = .t~new~start('work')\nsay TestGetArguments(16)[1]\nsay m~result\n\
                  ::requires 'orxfunction' LIBRARY\n::class t\n::method work\n  \
                  return TestGetArguments(2, 5)~items\n";
    let plain = counted(source, false, bounded());
    let stressed = counted(source, true, bounded());
    for run in [&plain, &stressed] {
        assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
        assert_eq!(run.stdout(), "16\n2\n");
        assert_eq!(run.exits, 2);
        assert!(run.takes >= 2, "{} callback takes", run.takes);
    }
    assert!(
        stressed.outcome.collections > plain.outcome.collections,
        "{} collections stressed, {} not",
        stressed.outcome.collections,
        plain.outcome.collections
    );
}

/// A callback during a call that runs with the baton released takes the
/// baton, here to run a Rexx method, under collect stress; the same call
/// made under a pinned `INTERPRET` keeps the baton and
/// takes nothing.
#[test]
fn a_callback_during_an_off_baton_call_takes_the_baton() {
    const CLASSES: &str = "::requires 'orxfunction' LIBRARY\n::class t\n::method work\n  \
                           return TestIntArg(7)\n::class base\n::method who\n  return 'base'\n\
                           ::class sub subclass base\n::method who\n  return 'sub'\n\
                           ::class k\n\
                           ::method scoped external \"LIBRARY orxmethod TestSendMessageScoped\"\n";
    let off = counted(
        &format!(
            "m = .t~new~start('work')\n\
             say .k~new~scoped(.sub~new, 'who', .base, .array~new)\nsay m~result\n{CLASSES}"
        ),
        true,
        bounded(),
    );
    assert_eq!(off.outcome.exit_code, 0, "{}", off.stderr());
    assert_eq!(off.stdout(), "base\n7\n");
    assert_eq!(off.exits, 2);
    assert!(off.takes >= 1, "{} callback takes", off.takes);
    let pinned = counted(
        &format!(
            "interpret \"/*pinned*/ say .k~new~scoped(.sub~new, 'who', .base, .array~new)\"\n{CLASSES}"
        ),
        true,
        switched(),
    );
    assert_eq!(pinned.outcome.exit_code, 0, "{}", pinned.stderr());
    assert_eq!(pinned.stdout(), "base\n");
    assert_eq!((pinned.exits, pinned.takes), (0, 0));
}

/// A pinned waiter whose wait an activity returning from a native call
/// satisfies: the loop on the waiter's strand, or on the one that runs the
/// others meanwhile, drains the call's completion and runs the activity's
/// `finish`, rather than refusing the wait.
#[test]
fn a_pinned_wait_is_satisfied_by_an_activity_returning_from_a_native_call() {
    let source = "m = .t~new~start('work')\na = .array~of(2, 1)\na~sortWith(.c~new(m))\n\
                  say 'sorted' a~toString('L', ',')\n\
                  ::requires 'orxfunction' LIBRARY\n::class t\n::method work\n  \
                  return TestIntArg(7)\n\
                  ::class c\n::method init\n  expose m\n  use arg m\n\
                  ::method compare\n  expose m\n  use arg l, r\n  say m~result\n  return l - r\n";
    for invocation in [bounded(), switched()] {
        let run = counted(source, false, invocation);
        assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
        assert_eq!(run.stdout(), "7\nsorted 1,2\n");
    }
}

/// A wait nothing in the program can end, made by Rexx code a callback runs
/// during a call into an external library, is not refused (Deviation 20),
/// whether the call keeps the baton or leaves its driver: the run's deadline
/// ends it.
#[test]
fn a_callbacks_wait_on_a_call_below_it_goes_on() {
    let source = "m = .message~new('abc', 'length')\n\
                  say .k~new~send0(.w~new(m), 'wait')\nsay 'after'\n\
                  ::class w\n::method init\n  expose m\n  use arg m\n\
                  ::method wait\n  expose m\n  return m~result\n\
                  ::class k\n::method send0 external \"LIBRARY orxmethod TestSendMessage0\"\n";
    let deadline = std::time::Duration::from_secs(1);
    // The program loaded an external library, and a thread it starts could
    // attach later and end the wait.
    let kept = counted(source, false, Invocation::none().with_deadline(deadline));
    let left = counted(
        source,
        false,
        Invocation::none()
            .with_deadline(deadline)
            .with_switch_mode(SwitchMode::EveryOpportunity),
    );
    assert_eq!((kept.exits, left.exits), (0, 1));
    for run in [&kept, &left] {
        assert_eq!(
            run.outcome.exit_code,
            crate::DEADLINE_EXIT,
            "{}",
            run.stderr()
        );
        assert_eq!(run.stdout(), "");
        assert!(
            !run.stderr()
                .contains("a wait that nothing left to run can end"),
            "{}",
            run.stderr()
        );
    }
    assert_eq!(kept.outcome.stderr, left.outcome.stderr);
}

/// A function call whose routine left its driver and answered nothing is
/// 44.1 under the call's spelling, as where the call kept the baton.
#[test]
fn a_function_whose_call_left_its_driver_and_answered_nothing_is_44_1() {
    let source = "say TestAddCommandEnvironment('T17', 'DIRECT')\n\
                  ::requires 'orxfunction' LIBRARY\n";
    let kept = counted(source, false, bounded());
    let left = counted(source, false, switched());
    assert_eq!((kept.exits, left.exits), (0, 1));
    for run in [&kept, &left] {
        assert_eq!(run.outcome.exit_code, 212);
        assert!(
            run.stderr()
                .ends_with(&expand("Error 44.1:  ⟨44.1¦TESTADDCOMMANDENVIRONMENT⟩\n")),
            "{}",
            run.stderr()
        );
    }
    assert_eq!(kept.outcome.stderr, left.outcome.stderr);
}

/// The timer is armed while a native call is in flight, with no other
/// activity ready.
#[test]
fn the_timer_is_armed_for_a_call_in_flight() {
    let mut interp = Interp::new();
    interp.serve_requests(false).expect("no request fails");
    assert!(!interp.timer.armed_in_registry());
    interp.activities.in_flight = 1;
    interp.serve_requests(false).expect("no request fails");
    assert!(interp.timer.armed_in_registry());
    interp.activities.in_flight = 0;
    interp.serve_requests(false).expect("no request fails");
    assert!(!interp.timer.armed_in_registry());
}

/// The timer arms no slice in the simulation mode, even with a call in
/// flight.
#[test]
fn the_timer_arms_no_slice_in_the_simulation_mode() {
    let mut interp = Interp::new();
    let config = crate::SimConfig::parse("sim:1").expect("a sim spec");
    interp.set_switch_mode(SwitchMode::Sim(config));
    interp.activities.in_flight = 1;
    interp.serve_requests(false).expect("no request fails");
    assert!(!interp.timer.armed_in_registry());
    interp.activities.in_flight = 0;
}

/// In the simulation mode a native call that leaves its driver runs on the
/// baton: the pool spawns no thread, where it spawns one under the switch
/// mode, and the program prints the same.
#[test]
fn a_native_call_in_the_simulation_mode_spawns_no_pool_thread() {
    let source = "m = .t~new~start('work')\nsay TestIntArg(5)\nsay m~result\n\
                  ::requires 'orxfunction' LIBRARY\n::class t\n::method work\n  return TestIntArg(7)\n";
    let config = crate::SimConfig::parse("sim:1").expect("a sim spec");
    let switched_run = counted(source, false, switched());
    let sim_run = counted(
        source,
        false,
        bounded().with_switch_mode(SwitchMode::Sim(config)),
    );
    for run in [&switched_run, &sim_run] {
        assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
        assert_eq!(run.stdout(), "5\n7\n");
        assert_eq!(run.exits, 2);
    }
    assert!(switched_run.spawned > 0);
    assert_eq!(sim_run.spawned, 0);
}

/// A native answer becomes ready at the seed's clause boundary even though
/// its worker has already returned. The trace header carries the setting
/// so replay runs the same worker and delivers its completion at that boundary.
#[test]
fn simulated_pool_delivers_native_completions_at_seeded_clauses() {
    // Alone in its own process (#1099): a replay takes exactly its recording's
    // handle key and is refused while another simulated interpreter in this
    // process holds it, and the tests beside this one run seeds of their own.
    if !crate::test_process::alone(
        "scheduler::tests::native::simulated_pool_delivers_native_completions_at_seeded_clauses",
    ) {
        return;
    }
    let source = "m = .worker~new~start('work')\nsay 'main' TestGetArguments(5)[1]\nsay m~result\n\
                  ::requires 'orxfunction' library\n::class worker\n::method work\n  \
                  do i = 1 to 8\n    say 'tick' i\n  end\n  return TestIntArg(7)\n";
    let run = |setting: &str| {
        let config = crate::SimConfig::parse(setting).expect("simulation configuration");
        counted(
            source,
            false,
            bounded().with_switch_mode(SwitchMode::Sim(config)),
        )
    };
    let trace = std::env::temp_dir().join(format!("rexx-sim-pool-{}.txt", std::process::id()));
    let first = run("sim:1,uniform:1,pool=8,block=10");
    let second = run(&format!(
        "sim:5,uniform:1,pool=8,block=10,trace={}",
        trace.display()
    ));
    let replay = run(&format!("sim:replay={}", trace.display()));
    std::fs::remove_file(&trace).expect("the trace was written");
    for attempt in [&first, &second, &replay] {
        assert_eq!(attempt.outcome.exit_code, 0, "{}", attempt.stderr());
        assert!(attempt.spawned > 0, "a native call uses a real worker");
    }
    assert_eq!(
        first.stdout(),
        "main 5\ntick 1\ntick 2\ntick 3\ntick 4\ntick 5\ntick 6\ntick 7\ntick 8\n7\n"
    );
    assert_eq!(
        second.stdout(),
        "tick 1\ntick 2\ntick 3\nmain 5\ntick 4\ntick 5\ntick 6\ntick 7\ntick 8\n7\n"
    );
    assert_eq!(replay.outcome.stdout, second.outcome.stdout);
    assert_eq!(replay.outcome.stderr, second.outcome.stderr);
    assert_eq!(replay.outcome.sim, second.outcome.sim);
}

#[test]
fn simulated_sequential_calls_reuse_the_worker() {
    let source = "do i = 1 to 400\n  value = TestGetArguments(i)[1]\nend\nsay value\n\
                  ::requires 'orxfunction' library\n";
    let config = crate::SimConfig::parse("sim:7,pool=2,uniform:1,block=10").unwrap();
    let run = counted(
        source,
        false,
        bounded().with_switch_mode(SwitchMode::Sim(config)),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "400\n");
    assert_eq!(run.exits, 400);
    assert_eq!(
        run.spawned, 1,
        "every completed worker is idle before reuse"
    );
}

/// A worker recalls the baton to call Rexx, which can call native code again.
/// Once all activities wait, both staged answers are delivered without waiting
/// for a clause that cannot be reached. Collecting across the waits keeps both
/// answers rooted through their native frames.
#[test]
fn simulated_pool_delivers_while_idle_after_nested_native_calls() {
    let source = "m = .worker~new~start('work')\n\
                  say .native~new~scoped(.target~new, 'who', .target, .array~new)\nsay m~result\n\
                  ::requires 'orxfunction' library\n::class worker\n::method work\n  \
                  return TestGetArguments(7)[1]\n\
                  ::class target\n::method who\n  return TestGetArguments(5)[1]\n\
                  ::class 'native'\n::method scoped external 'library orxmethod TestSendMessageScoped'\n";
    let setting = format!("sim:1,pool={},block=10", u64::MAX);
    let config = crate::SimConfig::parse(&setting).expect("simulation configuration");
    let run = counted(
        source,
        true,
        bounded().with_switch_mode(SwitchMode::Sim(config)),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "5\n7\n");
    assert_eq!(run.exits, 2);
    assert!(run.spawned > 0);
}

/// A server activity blocks in the C `SockAccept` (`rxsockc`, the build's
/// `librxsock.so`), which main's later connect ends. In the simulation mode
/// the accept runs on the baton, main never connects, and the call is
/// interrupted and refused after `block=`.
#[test]
fn a_native_call_only_another_activity_can_end_is_refused_after_its_bound() {
    let source = |port: u32| {
        format!(
            "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
         addr.family = 'AF_INET'; addr.port = {port}; addr.addr = '127.0.0.1'\n\
         call SockSetSockOpt s, 'SOL_SOCKET', 'SO_REUSEADDR', 1\n\
         say 'bind' SockBind(s, 'addr.') 'listen' SockListen(s, 1)\n\
         t = .srv~new~start('ACCEPT', s)\ncall SysSleep 0.1\n\
         c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\nsay 'connect' SockConnect(c, 'addr.')\n\
         say 'got' t~result\ncall SockClose c; call SockClose s\n\
         ::routine SockSocket public external \"LIBRARY rxsockc SockSocket\"\n\
         ::routine SockSetSockOpt public external \"LIBRARY rxsockc SockSetSockOpt\"\n\
         ::routine SockBind public external \"LIBRARY rxsockc SockBind\"\n\
         ::routine SockListen public external \"LIBRARY rxsockc SockListen\"\n\
         ::routine SockAccept public external \"LIBRARY rxsockc SockAccept\"\n\
         ::routine SockConnect public external \"LIBRARY rxsockc SockConnect\"\n\
         ::routine SockClose public external \"LIBRARY rxsockc SockClose\"\n\
         ::class srv\n::method accept\n  use arg s\n  a = SockAccept(s)\n  return a > 0\n"
        )
    };
    // Below the ephemeral range, one port per run.
    let port = 20_000 + 2 * (std::process::id() % 5_000);
    let real = counted(&source(port), false, bounded());
    assert_eq!(real.outcome.exit_code, 0, "{}", real.stderr());
    assert_eq!(real.stdout(), "bind 0 listen 0\nconnect 0\ngot 1\n");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let config = crate::SimConfig::parse("sim:1,block=0.5").expect("a sim spec");
        let began = std::time::Instant::now();
        let run = counted(
            &source(port + 1),
            false,
            bounded().with_switch_mode(SwitchMode::Sim(config)),
        );
        let _ = sender.send((run, began.elapsed()));
    });
    let (run, took) = receiver
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the run ended");
    assert_eq!(run.outcome.exit_code, 120);
    assert_eq!(run.stdout(), "bind 0 listen 0\n");
    assert_eq!(
        run.stderr(),
        "correxxt: a native call in the simulation mode that runs longer than its bound is \
         not implemented\n"
    );
    assert!(
        took >= std::time::Duration::from_millis(500),
        "took {took:?}"
    );
}

/// Main waits in a C `SockRecv` (`rxsockc`, the build's `librxsock.so`) under
/// `INTERPRET`, which pins it, so the call runs with the baton vacated rather
/// than leaving its driver. The bytes come from a started activity, which only
/// a thread that runs the other activities during the call lets send them; a
/// run where nothing does blocks until the harness's own timeout.
// spec: native.threads.blocking
#[test]
fn a_pinned_external_call_runs_the_other_activities_while_it_waits() {
    let routines = [
        "SockSocket",
        "SockSetSockOpt",
        "SockBind",
        "SockListen",
        "SockAccept",
        "SockConnect",
        "SockSend",
        "SockClose",
    ]
    .map(|name| format!("::routine {name} public external \"LIBRARY rxsockc {name}\"\n"))
    .concat();
    let port = 22_000 + 2 * (std::process::id() % 5_000);
    let source = format!(
        "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
         addr.family = 'AF_INET'; addr.port = {port}; addr.addr = '127.0.0.1'\n\
         call SockSetSockOpt s, 'SOL_SOCKET', 'SO_REUSEADDR', 1\n\
         call SockBind s, 'addr.'; call SockListen s, 1\n\
         t = .peer~new~start('SERVE', s)\n\
         c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
         call SockConnect c, 'addr.'\n\
         interpret '/*pinned*/ n = SockRecv(c, \"data\", 4)'\n\
         say 'read' data 'peer' t~result\n\
         call SockClose c; call SockClose s\n\
         ::class peer\n::method serve\n  use arg s\n  a = SockAccept(s)\n  \
         call SockSend a, 'sent'\n  call SockClose a\n  return 'served'\n{routines}"
    );
    let began = std::time::Instant::now();
    let run = counted(&source, false, bounded());
    let took = began.elapsed();
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "read sent peer served\n");
    assert!(took < std::time::Duration::from_secs(5), "took {took:?}");
}

/// Only a pinned wait's own loop ends that wait on a halt (Deviation 14), not
/// a loop run above it. Main waits pinned for the result of an activity that
/// asks a halt of itself (`TestHaltThread`) and, in the same clause, makes a
/// pinned C `SockSelect` (`rxsockc`) that sleeps a second with the baton
/// vacated. The loop that serves the vacancy runs above main's wait with that
/// activity's halt pending, and finds the activity pinned below main's wait
/// ready once its sleep ends, so it is set aside: that loop does not end on
/// the halt but waits for the call's return. The activity then takes its
/// halt at the end of the clause and answers, and main's wait ends with
/// that answer, not with a halt it never had.
// spec: conc.locks.deviation.14
#[test]
fn a_halt_pending_in_a_vacancy_served_above_a_pinned_wait_ends_neither_loop() {
    let source = "t = .sleeper~new~start('go')\ncall SysSleep 0.1\n\
         v = .selector~new~start('go')\ninterpret \"/*pinned*/ x = v~result\"\n\
         say 'main got' x\nsay t~result\n\
         ::requires 'orxfunction' LIBRARY\n\
         ::routine SockSelect public external \"LIBRARY rxsockc SockSelect\"\n\
         ::class sleeper\n::method go\n  interpret '/*pinned*/ call SysSleep 0.3'\n  return 'slept'\n\
         ::class selector\n::method go\n  signal on halt\n  \
         interpret \"/*pinned*/ x = TestHaltThread() || SockSelect('', '', '', 1)\"\n  \
         return 'selected'\nhalt: return 'halted'\n";
    let run = counted(
        source,
        false,
        Invocation::none().with_deadline(std::time::Duration::from_secs(15)),
    );
    assert_eq!(
        (run.stdout(), run.stderr(), run.outcome.exit_code),
        ("main got halted\nslept\n".to_owned(), String::new(), 0)
    );
    assert!(run.vacates > 0 && run.spawned > 0, "no vacancy was served");
}

/// The same server and client over this crate's Rust `rxsock`: its accept
/// parks its activity rather than blocking the baton, so in the simulation
/// mode too main connects and the run ends normally
/// (`extensions-behaviour.md`: `SockAccept` blocks only the calling
/// activity).
#[test]
fn the_rust_rxsock_accept_waits_without_holding_up_main_in_the_simulation_mode() {
    let port = 30_000 + 2 * (std::process::id() % 5_000);
    let source = format!(
        "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
         addr.family = 'AF_INET'; addr.port = {port}; addr.addr = '127.0.0.1'\n\
         call SockSetSockOpt s, 'SOL_SOCKET', 'SO_REUSEADDR', 1\n\
         say 'bind' SockBind(s, 'addr.') 'listen' SockListen(s, 1)\n\
         t = .srv~new~start('ACCEPT', s)\ncall SysSleep 0.1\n\
         c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\nsay 'connect' SockConnect(c, 'addr.')\n\
         say 'got' t~result\ncall SockClose c; call SockClose s\n\
         ::requires 'rxsock' LIBRARY\n\
         ::class srv\n::method accept\n  use arg s\n  a = SockAccept(s)\n  return a > 0\n"
    );
    let config = crate::SimConfig::parse("sim:1,block=0.5").expect("a sim spec");
    let run = counted(
        &source,
        false,
        bounded().with_switch_mode(SwitchMode::Sim(config)),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "bind 0 listen 0\nconnect 0\ngot 1\n");
}

/// Completed native calls repeat under a deterministic schedule. The watch
/// outcome is supplied so host descheduling cannot change this control.
#[test]
fn completed_native_calls_repeat_independently_of_host_descheduling() {
    let source = "t = .t~new~start('idle')\ns = 0\ndo i = 1 to 50\n  s = s + TestIntArg(i)\nend\n\
                  say s t~result\n::requires 'orxfunction' LIBRARY\n::class t\n::method idle\n  \
                  call SysSleep 1\n  return 'idle'\n";
    let config = crate::SimConfig::parse("sim:1,block=0.001").expect("a sim spec");
    let first = counted_watch(
        source,
        false,
        bounded().with_switch_mode(SwitchMode::Sim(config.clone())),
        Some(false),
    );
    assert_eq!(first.outcome.exit_code, 0, "{}", first.stderr());
    assert_eq!(first.exits, 50);
    assert!(first.stdout().ends_with(" idle\n"), "{}", first.stdout());
    for _ in 1..20 {
        let run = counted_watch(
            source,
            false,
            bounded().with_switch_mode(SwitchMode::Sim(config.clone())),
            Some(false),
        );
        assert_eq!(
            (run.outcome.exit_code, run.stdout(), run.stderr()),
            (first.outcome.exit_code, first.stdout(), first.stderr())
        );
    }
}

/// A guarded library method that declares a `CSELF` argument waits for its
/// guard at its send and runs once the guard is granted, from the wait's
/// continuation, which is outside every driver: the call keeps the baton
/// there. One that declares none starts at once, off the baton.
// spec: native.calls.guard
#[test]
fn a_guarded_library_method_runs_after_its_guard_wait() {
    let source = |lib: &str, call: &str| {
        format!(
            "o = .k~new\no~setup(12345)\nm = o~start('hold')\ncall SysSleep 0.05\n\
             say o~lib{call}\nsay m~completed\nsay m~result\n::class k\n\
             ::method setup external \"LIBRARY orxmethod TestBufferInit\"\n\
             ::method hold\n  call SysSleep 0.2\n  return 'held'\n\
             ::method lib external \"LIBRARY orxmethod {lib}\"\n"
        )
    };
    let waits = source("TestBufferCSelf", "");
    let starts = source("TestIntArg", "(5)");
    for (source, exits, expected) in [
        (&waits, 0, "12345\n1\nheld\n"),
        (&starts, 1, "5\n0\nheld\n"),
    ] {
        // Under the switching mode the call of SETUP leaves its driver too.
        for (invocation, setup) in [(bounded(), 0), (switched(), 1)] {
            let run = counted(source, false, invocation);
            assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
            assert_eq!(run.stdout(), expected);
            assert_eq!(run.exits, exits + setup, "{source}");
        }
    }
}

/// A library routine called again, by another spelling and by `CALL`,
/// reaches the row its name finds; the cached row is checked against the
/// name at every call in a debug build.
#[test]
fn a_library_routine_called_again_reaches_the_row_its_name_finds() {
    let run = counted(
        "say TestIntArg(1)\nsay testintarg(2)\ncall TestIntArg 3\nsay result\n\
         say TestNameArg()\nsay TestIntArg(4)\n::requires 'orxfunction' LIBRARY\n",
        false,
        bounded(),
    );
    assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "1\n2\n3\nTESTNAMEARG\n4\n");
}

/// A started activity's loud refusal, met while main's call has left its
/// driver and waits to finish, ends main's park in place of the completion:
/// the call is abandoned, its frame popped, and the run ends with the
/// refusal. The empty stdout is that refusal's, not a schedule the
/// oracle takes: measured over 5 runs, the oracle answers the entry and
/// prints `5` and `after` in every one.
#[test]
fn a_failure_ending_a_native_park_abandons_the_call() {
    let run = counted(
        "o = .t~new\nm = o~start('boom')\nsay TestIntArg(5)\nsay 'after'\n\
         ::requires 'orxfunction' LIBRARY\n::class t\n::method boom\n  \
         x = .local~sendWith('ZZZ=', .array~new(1))\n",
        false,
        bounded(),
    );
    assert_eq!(run.outcome.exit_code, 120);
    assert_eq!(run.stdout(), "");
    assert_eq!(
        run.stderr(),
        "correxxt: an entry-method assignment to \"ZZZ\" with no value is not \
         implemented\n"
    );
    assert_eq!(run.exits, 1);
}

#[test]
fn only_a_timed_out_native_watch_refuses_a_completed_call() {
    let source = "t = .t~new~start('idle')\nsay TestIntArg(2) t~result\n::requires 'orxfunction' LIBRARY\n::class t\n::method idle\nreturn 'idle'\n";
    for fired in [false, true] {
        let config = crate::SimConfig::parse("sim:1,block=0.001").unwrap();
        let run = counted_watch(
            source,
            false,
            bounded().with_switch_mode(SwitchMode::Sim(config)),
            Some(fired),
        );
        assert_eq!(run.exits, 1);
        if fired {
            assert_eq!(run.outcome.exit_code, 120);
            assert!(
                run.stderr().contains(
                    "a native call in the simulation mode that runs longer than its bound"
                ),
                "{}",
                run.stderr()
            );
        } else {
            assert_eq!(run.outcome.exit_code, 0, "{}", run.stderr());
            assert_eq!(run.stdout(), "2 idle\n");
        }
    }
}

/// A native call's wait for its method's guard lock, on its own thread, ends
/// where the lock goes to an activity that runs on only once the call's
/// callback has ended: the call gives its place up and asks again.
// spec: native.threads.attach.deviation.178
#[test]
fn a_lock_granted_to_a_stopped_activity_ends_a_native_calls_wait() {
    use crate::guards::{CallGuard, GuardKey};
    use crate::scheduler::{ActivityId, MAIN};
    use correxxt_api::values::GuardReserve;
    let mut interp = Interp::new();
    let key = GuardKey {
        object: interp.text(b"the receiver of the method"),
        scope: correxxt_core::ObjRef::NIL,
    };
    let (stopped, between, owner) = (ActivityId(5), ActivityId(6), ActivityId(7));
    interp.guards_go_live(None);
    interp.activities.guards.try_reserve(key, owner, None);
    interp.activities.guards.enqueue(key, stopped);
    // The strand holds the lend that stopped it below the one of this callback.
    interp.activities.push_lend(stopped, between);
    interp.activities.push_lend(ActivityId(8), MAIN);
    interp.push_native_frame(key.object, key.scope, Some(key.object), b"M", &[], None);
    interp.native_frame_mut().guard = CallGuard::OnUse;
    let GuardReserve::Wait(waits) = interp.reserve_call_guard(Some(b"X"), true) else {
        panic!("the call did not wait");
    };
    interp.release_guard(key);
    assert_eq!(interp.activities.guards.owner(key), Some(stopped));
    assert_eq!(interp.activities.guards.queued(key).count(), 0);
    assert_eq!(
        waits.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected),
        "the call's thread still waits"
    );
}
