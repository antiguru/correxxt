//! The entries of a `TraceObject` where the program changes something while they are put.

use crate::{Invocation, run_program, run_program_collect_every_alloc};

fn output_of(source: &str) -> String {
    let plain = run_program("/t.rex", source.as_bytes().to_vec(), Invocation::none());
    let stderr = String::from_utf8_lossy(&plain.stderr);
    assert_eq!(plain.exit_code, 0, "{stderr}");
    let swept =
        run_program_collect_every_alloc("/t.rex", source.as_bytes().to_vec(), Invocation::none());
    assert!(swept.collections > 0, "the stress mode did not collect");
    let stdout = String::from_utf8_lossy(&plain.stdout).into_owned();
    assert_eq!(String::from_utf8_lossy(&swept.stdout), stdout);
    stdout
}

/// `class.traceobject.entries`, for a program, a method and what a started message runs, with
/// everything that an entry holds read after the line is written.
#[test]
fn the_entries_hold_after_the_line_is_written() {
    let out = output_of(
        "\
.local~log = .array~new
.traceObject~collector = .log
.traceOutput~destination(.quiet~new)
o = .t~new
trace i
text = 'some' || 'what longer than a handle holds'
trace off
o~m('an argument' || ' of some length')
o~start('m', 'another argument')~wait
.traceObject~collector = .nil
do line over .log
  frame = line~stackFrame
  out = line~traceLine~word(1) line~interpreter frame~type frame~name~word(1)
  out = out frame~target~class~id frame~executable~class~id frame~arguments~makeString('l', ',')
  if line~hasIndex('VARIABLE') then
    out = out '('line~variable~name line~variable~value line~variable~assignment')'
  if line~hasIndex('RECEIVER') then out = out line~receiver~class~id line~isGuarded -
    line~hasScopeLock line~scopeLockCount
  if line~hasIndex('CALLERSTACKFRAME') then do
    caller = line~callerStackFrame
    out = out 'from' caller~type caller~line caller~hasIndex('THREAD')
  end
  say out
end
::class t
::method m unguarded
  trace i
  use arg a
  return
::class quiet
::method lineOut
  return 0
",
    );
    let of_method = |argument: &str, from: &str| {
        let lines = [
            (">I>", String::new(), from),
            ("28", String::new(), ""),
            (">>>", String::new(), ""),
            (">=>", format!(" (A {argument} 1)"), ""),
            ("29", String::new(), ""),
            ("<I<", String::new(), ""),
        ];
        lines.map(|(first, variable, from)| {
            format!("{first} 1 METHOD M T Method {argument}{variable} T 0 0 0{from}\n")
        })
    };
    let expected = [
        "\
6 1 PROGRAM /t.rex Object Routine |
>L> 1 PROGRAM /t.rex Object Routine |
>L> 1 PROGRAM /t.rex Object Routine |
>O> 1 PROGRAM /t.rex Object Routine |
>>> 1 PROGRAM /t.rex Object Routine |
>=> 1 PROGRAM /t.rex Object Routine  (TEXT somewhat longer than a handle holds 1)
7 1 PROGRAM /t.rex Object Routine |
"
        .replace('|', ""),
        of_method("an argument of some length", " from PROGRAM 8 0").concat(),
        of_method("another argument", " from PROGRAM 9 1").concat(),
    ];
    assert_eq!(out, expected.concat());
}

/// A `>I>` line's caller is the second of the body's own `stackFrames`, also where that is the
/// built-in method that entered it, and also where the package's setting announces the body.
#[test]
fn the_caller_of_an_announced_body_is_the_level_below_it() {
    let program = |entry: &str, options: &str| {
        format!(
            "\
.local~log = .array~new
.local~levels = .array~new
.traceObject~option = 'P'
.traceObject~collector = .log
o = .o~new(1)
o~m
o = .o~send('NEW')
o~start('m')~wait
.message~new(o, 'm')~send
.traceObject~collector = .nil
do line over .log
  if line~traceLine~word(1) \\= '>I>' then iterate
  caller = line~callerStackFrame
  names = ''
  do frame over .levels~delete(1)
    names = names frame~name
  end
  say line~stackFrame~name caller~name~word(1) caller~arguments~items caller~hasIndex('THREAD') -
    '|' names~strip
end
::class o
::method init
  {entry}
  .levels~append(.context~stackFrames)
::method m
  {entry}
  .levels~append(.context~stackFrames)
{options}
"
        )
    };
    let expected = "\
INIT NEW 1 0 | INIT NEW /t.rex
M /t.rex 0 0 | M /t.rex
INIT NEW 0 0 | INIT NEW SEND /t.rex
M /t.rex 0 1 | M
M SEND 0 0 | M SEND /t.rex
";
    assert_eq!(output_of(&program("trace l", "")), expected);
    assert_eq!(
        output_of(&program("nop", "::options trace label")),
        expected
    );
}
