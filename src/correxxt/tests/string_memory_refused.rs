//! A string operation whose answer the host has no memory for raises
//! `SYNTAX 5.0` where it is asked for, which the program can trap, as ooRexx
//! raises it (`r[env.invocation.heap-limit.raise]`). An answer that is the
//! string itself needs no memory for a copy, and is answered. The refusal
//! needs a host that refuses, so the run is capped by `ulimit -v`, which an
//! in-process run cannot be.
//!
//! Linux only: macOS refuses `setrlimit(RLIMIT_AS)` below what a process has
//! already reserved, as `buffer_growth_error_exit` says.

#![cfg(target_os = "linux")]
#![expect(clippy::disallowed_methods, reason = "this harness bounds a real run")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The address-space cap, in KiB: room for the interpreter and one string of
/// [`LENGTH`] bytes, and short of a second one.
const CAP_KIB: u32 = 2_200_000;

/// The cap for the REPLY probes, in KiB: room for the interpreter and
/// hundreds of retained buffer reservations. The pressure is independent
/// of the register-frame block size.
const ACTIVITY_CAP_KIB: u32 = 1_500_000;

/// The length of the string each probe works on.
const LENGTH: u32 = 1_200_000_000;

/// A directory of this run's own, holding `program` as `main.rex`.
fn probe(name: &str, program: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("a probe directory of this run's own");
    fs::write(dir.join("main.rex"), program).expect("the program is writable");
    dir
}

/// The capped run's exit code, standard output and standard error.
fn capped_run(dir: &Path, cap_kib: u32) -> (Option<i32>, String, String) {
    let output = Command::new("bash")
        .arg("-c")
        .arg(format!(
            "ulimit -v {cap_kib} && exec timeout -s KILL 300 \"$0\" main.rex"
        ))
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .expect("the capped run spawns");
    let _ = fs::remove_dir_all(dir);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Each expression in `expressions` evaluated on a string of [`LENGTH`]
/// `a`s, one line per expression: the length of its answer, or the code of
/// the condition it raised.
fn program(expressions: &[&str]) -> String {
    let mut text = format!("a = copies('a', {LENGTH})\n");
    for expression in expressions {
        text.push_str(&format!("call show '{expression}'\n"));
    }
    text.push_str(
        "exit\n\
         show:\n\
         signal on syntax\n\
         interpret 'n = length(' arg(1) ')'\n\
         say arg(1) n\n\
         return\n\
         syntax:\n\
         say arg(1) condition('o')~code\n\
         return\n",
    );
    text
}

/// The output [`program`] writes when every expression raises 5.0.
fn refused(expressions: &[&str]) -> String {
    expressions
        .iter()
        .map(|expression| format!("{expression} 5.0\n"))
        .collect()
}

/// **A builtin or an operator whose answer is a second copy of the string
/// raises 5.0, which a trap takes.** Without the checks, the run ends with
/// the allocator's abort, exit code 134.
// spec: env.invocation.heap-limit.raise
#[test]
fn a_builtin_or_operator_with_no_room_for_its_answer_raises_5_0() {
    let expressions = [
        "reverse(a)",
        "upper(a)",
        "lower(a, 2)",
        "translate(a)",
        "translate(a, \"b\", \"a\")",
        "delstr(a, 2, 1)",
        "delword(a\" b\", 2)",
        "center(a, 1199999998)",
        "a || \"x\"",
        "a \"x\"",
        "a || \"x\" || \"y\"",
        "word(a, 1)",
    ];
    let dir = probe("string-builtins", &program(&expressions));
    assert_eq!(
        capped_run(&dir, CAP_KIB),
        (Some(0), refused(&expressions), String::new())
    );
}

/// **A `String` or `MutableBuffer` method whose answer is a second copy of
/// the string raises 5.0, which a trap takes.**
// spec: env.invocation.heap-limit.raise
#[test]
fn a_method_with_no_room_for_its_answer_raises_5_0() {
    let expressions = [
        "a~reverse",
        "a~upper",
        "a~lower",
        "a~upper(2)",
        "a~translate",
        "a~translate(\"b\", \"a\")",
        "a~delStr(2, 1)",
        "(a\" b\")~delWord(2)",
        "a~copy",
        "a~makeArray",
        "a~encodeBase64",
        "a~decodeBase64",
        ".mutableBuffer~new(a)",
        "a~word(1)",
        "a~subWord(1)",
        "a~ljust",
        "a~justify(1200000000)",
        ".array~of(a)~makeString",
        ".mutableBuffer~new~append(a)",
    ];
    let dir = probe("string-methods", &program(&expressions));
    assert_eq!(
        capped_run(&dir, CAP_KIB),
        (Some(0), refused(&expressions), String::new())
    );
}

/// **An answer that is the string itself takes no room for a copy, so it is
/// answered under the same cap**: `String~string`, and a deletion that
/// deletes nothing.
// spec: env.invocation.heap-limit.raise
#[test]
fn an_answer_that_is_the_string_itself_needs_no_room() {
    let expressions = [
        "a~string",
        "delword(a, 2)",
        "a~delWord(2)",
        "delword(a, 1, 0)",
        "delstr(a, 1200000001)",
        "a~delStr(1200000001)",
        "changestr(\"b\", a, \"c\")",
    ];
    let mut expected: String = expressions
        .iter()
        .map(|expression| format!("{expression} {LENGTH}\n"))
        .collect();
    // What stays of a deletion of nearly all of it needs room for what stays
    // alone.
    let expressions = [&expressions[..], &["a~delStr(5)", "delstr(a, 5)"]].concat();
    expected.push_str("a~delStr(5) 4\ndelstr(a, 5) 4\n");
    let dir = probe("string-itself", &program(&expressions));
    assert_eq!(
        capped_run(&dir, CAP_KIB),
        (Some(0), expected, String::new())
    );
}

/// **A REPLY whose continuation the host has no memory for raises 48.1 at the
/// REPLY, which a trap in the method takes, and nothing is replied**: the
/// method's RETURN without a value leaves the caller with none, 91.999. Each
/// continuation waits until the caller's loop has ended. The caller also
/// retains empty buffer capacities to impose address-space pressure even
/// when the continuation's register frame is small.
// spec: instr.reply.memory
#[test]
fn a_reply_the_host_has_no_memory_for_raises_48_1_in_the_method() {
    let dir = probe(
        "reply-memory",
        ".environment~gate = .eventsemaphore~new\n\
         buffers = .array~new\n\
         signal on syntax name lost\n\
         do i = 1 to 3000\n\
         \x20 buffers~append(.MutableBuffer~new('', 2097152))\n\
         \x20 if .r~new~go \\== 1 then leave\n\
         end\n\
         .gate~post\n\
         say 'all replied'\n\
         exit\n\
         lost:\n\
         .gate~post\n\
         say 'caller' condition('o')~code (i > 100) 'method' .r~refused 'line' .r~line\n\
         ::class r\n\
         ::attribute refused class\n\
         ::attribute line class\n\
         ::method go\n\
         \x20 signal on syntax\n\
         \x20 reply 1\n\
         \x20 .gate~wait\n\
         \x20 return\n\
         syntax:\n\
         \x20 .r~refused = condition('o')~code\n\
         \x20 .r~line = sigl\n\
         \x20 return\n",
    );
    assert_eq!(
        capped_run(&dir, ACTIVITY_CAP_KIB),
        (
            Some(0),
            "caller 91.999 1 method 48.1 line 19\n".to_owned(),
            String::new()
        )
    );
}

/// **After a REPLY that raised 48.1, a RETURN with an expression hands its
/// value to the caller**, since nothing was replied. ooRexx raises 98.936
/// there instead (Deviation 289).
// spec: instr.reply.deviation.289
#[test]
fn a_return_after_a_refused_reply_hands_its_value_to_the_caller() {
    let dir = probe(
        "reply-memory-return",
        ".environment~gate = .eventsemaphore~new\n\
         buffers = .array~new\n\
         do i = 1 to 3000\n\
         \x20 buffers~append(.MutableBuffer~new('', 2097152))\n\
         \x20 answer = .r~new~go\n\
         \x20 if answer \\== 1 then leave\n\
         end\n\
         .gate~post\n\
         say 'caller got' answer (i > 100) 'method' .r~refused\n\
         ::class r\n\
         ::attribute refused class\n\
         ::method go\n\
         \x20 signal on syntax\n\
         \x20 reply 1\n\
         \x20 .gate~wait\n\
         \x20 return\n\
         syntax:\n\
         \x20 .r~refused = condition('o')~code\n\
         \x20 return 0\n",
    );
    assert_eq!(
        capped_run(&dir, ACTIVITY_CAP_KIB),
        (
            Some(0),
            "caller got 0 1 method 48.1\n".to_owned(),
            String::new()
        )
    );
}

/// SPACE of a string of many short words needs memory for its answer only, as ooRexx r14327
/// answers it under the same cap: it used to keep a table of every word first, 16 bytes a
/// word on 64-bit, so that 300 million words ended the process for want of 4.8 GB (#2068). The
/// string and its answer take 1.2 GB together, which fits under [`CAP_KIB`].
// spec: bif.space.result env.invocation.heap-limit.raise
#[test]
fn space_of_many_words_needs_room_for_its_answer_only() {
    let dir = probe(
        "space-many-words",
        "a = copies('a ', 300000000)\nsay length(space(a, 1))\n",
    );
    assert_eq!(
        capped_run(&dir, CAP_KIB),
        (Some(0), "599999999\n".to_owned(), String::new())
    );
}
