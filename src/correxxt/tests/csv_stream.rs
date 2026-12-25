//! `csvStream.cls` where the specification's examples cannot look: the file a program leaves
//! behind when it ends.

use std::io::Write as _;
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

/// A byte order mark is left out at the start of the input alone, also of a pipe, which has no
/// position, and of a file that is read from the start again
/// (`r[pkg.csvstream.read.bom.deviation.261]`).
#[test]
fn a_byte_order_mark_is_left_out_at_the_start_only() {
    const ROWS: &[u8] = b"\xEF\xBB\xBFa,1\n\xEF\xBB\xBFb,2\n";
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("csv-stream-mark-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory");
    std::fs::write(dir.join("rows.csv"), ROWS).expect("the file");
    let program = dir.join("main.rex");
    std::fs::write(
        &program,
        "do name over 'STDIN', 'rows.csv'\n\
         csv = .csvStream~new(name)\n\
         csv~skipBOM? = .true\n\
         say csv~csvLineIn[1]~c2x csv~csvLineIn[1]~c2x\n\
         end\n\
         csv~seek('=1 read')\n\
         say csv~csvLineIn[1]~c2x\n\
         csv~close\n\
         ::requires 'csvStream.cls'\n",
    )
    .expect("the program");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rexx starts");
    let mut input = child.stdin.take().expect("the input");
    input.write_all(ROWS).expect("the rows are written");
    drop(input);
    let output = child.wait_with_output().expect("rexx ends");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let answers = String::from_utf8_lossy(&output.stdout).replace('\r', "");
    assert_eq!(answers, "61 EFBBBF62\n61 EFBBBF62\n61\n");
}
