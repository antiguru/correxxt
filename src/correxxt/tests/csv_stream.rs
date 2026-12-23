//! `csvStream.cls` where the specification's examples cannot look: the file a program leaves
//! behind when it ends.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// A csvStream that is still open when the program ends writes its header then, as on the oracle
/// (`r[pkg.csvstream.write.position]`).
#[test]
fn a_stream_left_open_gets_its_header_when_the_program_ends() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("csv-stream-left-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory");
    let program = dir.join("main.rex");
    std::fs::write(
        &program,
        "csv = .csvStream~new('left.csv', .true)\n\
         csv~open('write')\n\
         csv~csvLineOut(.Table~of(('name', 'Ada')))\n\
         ::requires 'csvStream.cls'\n",
    )
    .expect("the program");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    let written = std::fs::read_to_string(dir.join("left.csv")).expect("the file");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(written.replace('\r', ""), "\"name\"\n\"Ada\"\n");
}
