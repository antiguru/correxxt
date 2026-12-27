//! `EXECIO` on files that no example of the spec can have.

#![cfg(target_os = "linux")]

use std::process::{Command, Stdio};

/// What a program answers that runs the command `execio`, started by a shell that
/// runs `before` first.
fn answer(execio: &str, before: &str, name: &str) -> String {
    let program = format!(
        "address hostemu\n\
        line.0 = 'unset'\n\
        line.1 = 'one'\n\
        signal on failure\n\
        'execio {execio} (finis stem line.'\n\
        say 'worked' rc line.0\n\
        exit\n\
        failure: say condition('c') rc line.0\n\
        ::requires 'hostemu' LIBRARY\n"
    );
    run(&program, before, name)
}

/// What `program` answers, started by a shell that runs `before` first.
fn run(program: &str, before: &str, name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("hostemu-files-{name}-{}.rex", std::process::id()));
    std::fs::write(&path, program).expect("the program");
    let output = Command::new("sh")
        .args(["-c", &format!("{before} exec \"$0\" \"$1\"")])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&path)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    std::fs::remove_file(&path).expect("the program is removed");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A write that fails answers 100 and the error number, and raises nothing: 28 is a
/// device that is always full, and 27 a file that may not grow
/// (`r[hostemu.index.fail.write]`).
#[test]
fn a_write_that_fails_answers_its_error_number() {
    assert_eq!(
        answer("1 diskw \"/dev/full\"", "", "full"),
        "worked 128 unset\n"
    );
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("hostemu-files-limit-{}.txt", std::process::id()));
    let answer = answer(
        &format!("1 diskw \"{}\"", file.display()),
        "trap '' XFSZ; ulimit -f 0;",
        "limit",
    );
    std::fs::remove_file(&file).expect("the file was made");
    assert_eq!(answer, "worked 127 unset\n");
}

/// The lines that a failed write has not come to are still on the queue
/// (`r[hostemu.index.fail.write]`).
#[test]
fn a_write_that_fails_leaves_the_lines_behind_it_on_the_queue() {
    let program = "do n = 1 to 1000; queue n~right(100); end\n\
        address hostemu\n\
        'execio * diskw \"/dev/full\" (finis'\n\
        left = queued()\n\
        parse pull next\n\
        say rc (left > 0) (next + left == 1001)\n\
        ::requires 'hostemu' LIBRARY\n";
    assert_eq!(run(program, "", "queue"), "128 1 1\n");
}

/// A read that fails is not the end of the file. The first page of a process
/// is never there to be read (`r[hostemu.index.deviation.262]`).
#[test]
fn a_read_that_fails_is_reported() {
    for (count, first, name) in [("*", "", "all"), ("1", "", "one"), ("1", "3", "third")] {
        let command = format!("{count} diskr \"/proc/self/mem\" {first}");
        assert_eq!(answer(&command, "", name), "FAILURE 103 0\n", "{command}");
    }
}
