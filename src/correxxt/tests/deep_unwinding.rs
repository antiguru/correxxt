//! A condition that leaves many levels through CATCH and FINALLY clauses, or
//! passed on by a handler in each, takes time in proportion to the levels it
//! leaves. The programs that check it leave so many that the square of their
//! number is out of reach of the time they get. The others check what a level
//! may not take over from the level that asked for its callers' CATCH clauses
//! before it.

use std::io::Write;
use std::process::{Command, Stdio};

// spec: instr.catch.covers
#[test]
fn a_catch_far_below_the_raise_is_reached_in_time() {
    assert_prints(
        "k = 0\n\
         do\n\
           call r\n\
         catch syntax\n\
           say condition('o')~code k\n\
         end\n\
         exit\n\
         r: k = k + 1\n\
         if k = 50000 then x = 1 / 0\n\
         call r\n\
         return\n",
        "42.3 50000\n",
    );
}

// spec: instr.finally.order
#[test]
fn a_finally_clause_in_every_level_runs_in_time() {
    assert_prints(
        "k = 0\n\
         ended = 0\n\
         signal on syntax\n\
         call first\n\
         first: signal off syntax\n\
         r: k = k + 1\n\
         if k = 8000 then x = 1 / 0\n\
         do\n\
           call r\n\
         finally\n\
           ended = ended + 1\n\
         end\n\
         return\n\
         syntax: say condition('o')~code k ended\n",
        "42.3 8000 7999\n",
    );
}

// spec: instr.raise.propagate
#[test]
fn a_condition_propagated_by_every_level_arrives_in_time() {
    assert_prints(&passed_on_by_every_trap("raise"), "42.3 32002\n");
}

// spec: instr.throw.propagate
#[test]
fn a_condition_thrown_on_by_every_level_arrives_in_time() {
    assert_prints(&passed_on_by_every_trap("throw"), "42.3 32002\n");
}

// spec: instr.raise.propagate
#[test]
fn a_condition_propagated_by_every_catch_clause_arrives_in_time() {
    assert_prints(&passed_on_by_every_catch_clause("raise"), "42.3 24002\n");
}

// spec: instr.throw.propagate
#[test]
fn a_condition_thrown_on_by_every_catch_clause_arrives_in_time() {
    assert_prints(&passed_on_by_every_catch_clause("throw"), "42.3 24002\n");
}

// spec: class.message.errorcondition.fixed
/// Each message answers a condition object of its own, with the frames of all
/// the levels, and the program asks two of them.
#[test]
fn a_condition_that_ends_nested_message_sends_arrives_in_time() {
    assert_prints(
        ".local~messages = .array~new\n\
         signal on syntax\n\
         .t~new~run(8000)\n\
         exit\n\
         syntax: say condition('o')~traceback~items\n\
         say .messages[1]~errorCondition~traceback~items\n\
         say .messages[4000]~errorCondition~stackFrames~items\n\
         exit\n\
         ::class t\n\
         ::method run\n\
         use arg n\n\
         if n = 0 then x = 1 / 0\n\
         m = .message~new(self, 'run', 'I', n - 1)\n\
         .messages~append(m)\n\
         do\n\
           m~send\n\
         finally\n\
           n = length(n)\n\
         end\n",
        "16002\n16002\n16002\n",
    );
}

/// A program whose condition leaves 32,000 routines, each of which traps it
/// and passes it on with `verb`. It prints how many levels the traceback has.
fn passed_on_by_every_trap(verb: &str) -> String {
    passed_on_by_every_level(
        32_000,
        &format!(
            "signal on syntax\n\
         if n = 0 then x = 1 / 0\n\
         call r n - 1\n\
         return\n\
         syntax: {verb} propagate\n"
        ),
    )
}

/// [`passed_on_by_every_trap`], with 24,000 routines and a CATCH clause in
/// place of each trap.
fn passed_on_by_every_catch_clause(verb: &str) -> String {
    passed_on_by_every_level(
        24_000,
        &format!(
            "do\n\
           if n = 0 then x = 1 / 0\n\
           call r n - 1\n\
         catch syntax\n\
           {verb} propagate\n\
         end\n"
        ),
    )
}

fn passed_on_by_every_level(levels: usize, routine: &str) -> String {
    format!(
        "signal on syntax\n\
         call r {levels}\n\
         exit\n\
         syntax: say condition('o')~code condition('o')~traceback~items\n\
         exit\n\
         ::routine r\n\
         use arg n\n\
         {routine}"
    )
}

// spec: instr.catch.code
/// The level that raises the condition finds that no caller's CATCH clause
/// takes it. Then a FINALLY clause changes the code that one of them names, so
/// that it comes before the trap that the next level inherited.
#[test]
fn a_catch_code_changed_while_the_condition_climbs_is_read_again() {
    assert_prints(
        "signal on syntax name trapped\n\
         want = 1\n\
         do\n\
           call a\n\
         catch syntax want\n\
           say 'caught' want\n\
         end\n\
         exit\n\
         a: call b\n\
         return\n\
         b: signal off syntax\n\
         do\n\
           call c\n\
         finally\n\
           want = 42\n\
         end\n\
         return\n\
         c: x = 1 / 0\n\
         trapped: say 'trapped'\n",
        "caught 42\n",
    );
}

// spec: instr.catch.precedence
/// The level that raises the condition finds the CATCH clause of a caller.
/// Then a FINALLY clause sets a trap in a level on the way there.
#[test]
fn a_trap_set_while_the_condition_climbs_takes_it() {
    assert_prints(
        "do\n\
           call a\n\
         catch syntax\n\
           say 'caught'\n\
         end\n\
         exit\n\
         a:\n\
         do\n\
           call b\n\
         finally\n\
           signal on syntax name trapped\n\
         end\n\
         return\n\
         b: x = 1 / 0\n\
         trapped: say 'trapped'\n",
        "trapped\n",
    );
}

// spec: instr.catch.covers
/// The same condition again, raised in a later level that a CATCH clause
/// covers ahead of an inherited trap, where the first one met no such clause.
#[test]
fn the_same_condition_raised_in_a_later_level_is_caught() {
    assert_prints(
        "do\n\
           call a\n\
         catch novalue\n\
           say 'not this one'\n\
         end\n\
         exit\n\
         a: signal on syntax\n\
         call b\n\
         return\n\
         b: signal off syntax\n\
         call c\n\
         return\n\
         c: x = 1 / 0\n\
         syntax:\n\
         say 'first'\n\
         signal on syntax name second\n\
         do\n\
           call c\n\
         catch syntax\n\
           say 'caught'\n\
         end\n\
         return\n\
         second: say 'second'\n",
        "first\ncaught\n",
    );
}

// spec: instr.throw.propagate
/// A handler's level goes on after its condition was passed on once, and
/// passes it on again: the report still names the line that raised it and has
/// the line of each level.
#[test]
fn a_condition_passed_on_twice_keeps_its_report() {
    let handlers = [
        // Its own CATCH clause takes it.
        (
            "do\n throw propagate\n catch syntax\n say 'back'\n end\n throw propagate\n",
            "",
            "back\n",
        ),
        // A FINALLY clause runs while it leaves.
        (
            "do\n throw propagate\n finally\n throw propagate\n end\n",
            "",
            "",
        ),
        // The trap of an internal routine that threw it takes it.
        (
            "call p\n say 'back'\n throw propagate\n\
             p: signal on syntax name inner\n throw propagate\n\
             inner: say 'inner'\n return\n",
            "",
            "inner\nback\n",
        ),
        // A line typed at a pause of interactive tracing throws it.
        (
            "trace ?r\n nop\n trace n\n throw propagate\n",
            "throw propagate\nsay 'typed'\n\n\n",
            "typed\n",
        ),
    ];
    for (handler, typed, printed) in handlers {
        let program = format!(
            "call r\n\
             exit\n\
             ::routine r\n\
             signal on syntax\n\
             call s\n\
             return\n\
             syntax:\n\
             {handler}\
             ::routine s\n\
             x = 1 / 0\n"
        );
        let raised = program.lines().count();
        let (code, stdout, stderr) = run(&program, typed);
        assert_eq!((code, stdout.as_str()), (Some(214), printed), "{stderr}");
        let levels: Vec<&str> = stderr
            .lines()
            .filter_map(|line| Some(line.split_once("*-*")?.1.trim()))
            .collect();
        assert!(
            levels.ends_with(&["x = 1 / 0", "call s", "call r"]),
            "{stderr}"
        );
        assert!(stderr.contains(&format!(" line {raised}:")), "{stderr}");
    }
}

/// Runs `program`, which ends with exit code 0, having printed `expected`.
#[track_caller]
fn assert_prints(program: &str, expected: &str) {
    let (code, stdout, stderr) = run(program, "");
    assert_eq!((code, stdout.as_str()), (Some(0), expected), "{stderr}");
}

/// The exit code and what `program`, which reads `typed` from stdin, wrote to
/// stdout and stderr, where it gets ten seconds.
fn run(program: &str, typed: &str) -> (Option<i32>, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "10"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg("-e")
        .arg(program)
        .env_remove("REXX_HEAP_LIMIT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rexx starts");
    let mut stdin = child.stdin.take().expect("stdin is piped");
    // A program that ends without reading it closes the pipe.
    let _ = stdin.write_all(typed.as_bytes());
    drop(stdin);
    let output = child.wait_with_output().expect("rexx runs");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}
