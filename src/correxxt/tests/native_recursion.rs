//! A primitive that runs itself again with no Rexx code in between raises
//! 11.1 once the stack is used up (`r[class.object.native-recursion]`), and so
//! does recursion through `INTERPRET` (`r[expr.index.nesting]`). Each run is a
//! `rexx` process of its own, so that a regression, which overflows the stack,
//! fails its test alone.

use std::process::{Command, Stdio};

// spec: class.object.native-recursion
/// Table's `SUPPLIER` set as a Directory's method entry runs that entry to
/// answer its item, and so runs itself.
#[test]
fn a_primitive_recursing_into_itself_raises_11_1() {
    let program = "d = .directory~new\n\
                   d['A'] = 1\n\
                   d~setMethod('ALL', .table~method('SUPPLIER'))\n\
                   signal on syntax name bad\n\
                   s = d~all\n\
                   say 'no error'\n\
                   exit\n\
                   bad: say 'SYNTAX' condition('o')~code\n";
    assert_prints(program, "SYNTAX 11.1\n");
}

// spec: expr.index.nesting
/// The trap that takes the 11.1 is the one of the innermost routine, where no
/// stack is left for the messages that make its condition object.
#[test]
fn a_trap_takes_the_11_1_of_recursion_through_interpret() {
    assert_prints(
        "signal on syntax\n\
         interpret 'call r'\n\
         r: interpret 'call r'\n\
         return\n\
         syntax: say condition('o')~code\n",
        "11.1\n",
    );
}

// spec: expr.index.nesting
#[test]
fn an_any_trap_takes_the_11_1_of_recursion_through_interpret() {
    assert_prints(
        "signal on any\n\
         interpret 'call r'\n\
         r: interpret 'call r'\n\
         return\n\
         any: say condition('c') condition('o')~code\n",
        "SYNTAX 11.1\n",
    );
}

// spec: expr.index.nesting
/// The handler sets the trap again and goes on with the recursion, three times.
/// After that it leaves the trap off: where no stack is left for its own sends,
/// it fails too, and the trap of the routine that called it takes that.
#[test]
fn a_handler_that_uses_the_stack_up_again_is_trapped_again() {
    assert_prints(
        "times = 0\n\
         signal on syntax\n\
         interpret 'call r'\n\
         r: interpret 'call r'\n\
         return\n\
         syntax:\n\
         times = times + 1\n\
         if times < 4 then do\n\
           signal on syntax\n\
           interpret 'call r'\n\
         end\n\
         say (times >= 4) condition('o')~code\n\
         exit\n",
        "1 11.1\n",
    );
}

// spec: expr.index.nesting
/// A method of a started activity, on the stack of a pool thread, whose trap
/// is set at each level.
#[test]
fn a_methods_trap_takes_the_11_1_of_recursion_through_interpret() {
    assert_prints(
        "say .k~new~start('m')~result\n\
         ::class k\n\
         ::method m\n\
         signal on syntax\n\
         interpret 'x = self~m'\n\
         return x\n\
         syntax: return condition('o')~code\n",
        "11.1\n",
    );
}

/// Runs `program`, which ends within a minute with exit code 0, having
/// printed `expected`.
#[track_caller]
fn assert_prints(program: &str, expected: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "60"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg("-e")
        .arg(program)
        .env_remove("REXX_HEAP_LIMIT")
        .stdin(Stdio::null())
        .output()
        .expect("rexx runs");
    assert_eq!(
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned()
        ),
        (Some(0), expected.to_owned()),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
