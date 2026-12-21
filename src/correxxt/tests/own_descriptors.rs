//! The interpreter's own descriptors (Deviation 92), in a `rexx` process of
//! their own, since the program tries to close every one of them.

#![cfg(target_os = "linux")]

use std::process::{Command, Stdio};

/// With a stream open, the interpreter holds descriptors numbered 1000 or
/// above. `SysClose` answers -1 with the error 9 for each, and `SockClose`
/// -1, and the stream goes on: the line written after the attempts reaches
/// the file. The oracle's descriptors are numbered from 3, so it has none
/// there for the program to try.
// spec: rxunixsys.sysclose.deviation.92
#[test]
fn the_interpreters_own_descriptors_are_not_the_programs_to_close() {
    let dir = std::env::temp_dir().join(format!("rexx-own-descriptors-{}", std::process::id()));
    std::fs::create_dir(&dir).expect("a fresh fixture directory");
    let program = "call lineout 'x.tmp', 'a'\n\
        own = 0\n\
        do name over SysGetdirlist('/proc/self/fd')\n\
          if datatype(name, 'W') then if name >= 1000 then own = own + 1\n\
        end\n\
        closed = 0\n\
        do fd = 1000 to 1063\n\
          if SysClose(fd) = 0 then closed = closed + 1\n\
          else if SysGeterrno() \\= 9 then closed = closed + 1\n\
          if SockClose(fd) \\= -1 then closed = closed + 1\n\
        end\n\
        call lineout 'x.tmp', 'b'\n\
        call lineout 'x.tmp'\n\
        say (own > 0) closed linein('x.tmp') linein('x.tmp')\n\
        ::requires 'rxunixsys' library\n\
        ::requires 'rxsock' library\n";
    std::fs::write(dir.join("p.rex"), program).expect("the program written");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(dir.join("p.rex"))
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("rexx runs");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1 0 a b\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}
