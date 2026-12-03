//! An error whose message names an object whose own `OBJECTNAME` raises a
//! condition (`r[conv.string.answer.raised]`). Each case in
//! `tests/error_object_name_cases/` is a program and its standard output. A
//! message's wording is unspecified, so the programs write the code, the
//! position and the traceback's length of the error trapped, never its words.

use interrexx::{Invocation, run_program};

const CASES: &str = "tests/error_object_name_cases";

/// The routine and the class every program may use, appended to it.
///
/// `t(clause, b)` runs `clause`, where `b` is the caller's `b`, with `INTERPRET` under `SIGNAL ON SYNTAX`, and
/// writes `ok`, or the trapped condition's code, whether its position is the
/// `INTERPRET`'s line, and the number of lines of its traceback. `.badname`'s `OBJECTNAME` raises 93.900.
const ROUTINES: &str = r#"
::routine t
  use arg clause, b
  signal on syntax name raised
  here = .context~line + 1
  interpret clause
  say 'ok'
  return
raised:
  c = condition('o')
  say c~code (c~position == here) c~traceback~items
  return
::class badname public
::method objectname
  raise syntax 93.900 array('boom')
"#;

/// Every case runs as a program; the answer is what it wrote, a line each.
#[test]
fn error_object_name() {
    let mut cases = 0;
    datadriven::walk(CASES, |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "program",
                "unknown directive {:?}",
                case.directive
            );
            let source = format!("{}\n{ROUTINES}", case.input);
            let outcome = run_program("/t.rex", source.into_bytes(), Invocation::none());
            let stderr = String::from_utf8_lossy(&outcome.stderr);
            assert_eq!(outcome.exit_code, 0, "{}: {stderr}", case.input);
            String::from_utf8_lossy(&outcome.stdout).into_owned()
        });
    });
    assert!(cases > 0, "{CASES} ran no case");
}
