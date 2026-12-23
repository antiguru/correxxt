//! A primitive that runs itself again with no Rexx code in between raises
//! 11.1 once the stack is used up (`r[class.object.native-recursion]`). The
//! run is a `rexx` process of its own, so that a regression, which overflows
//! the stack, fails this test alone.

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
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "120"])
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
        (Some(0), "SYNTAX 11.1\n".to_owned()),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
