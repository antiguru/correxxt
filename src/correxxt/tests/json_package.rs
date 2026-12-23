//! `json.cls` where the specification's examples cannot look: what ooRexx's class answers for
//! depends on the order in which a collection lists its indexes.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Indexes that do not compare with a string are ordered by their string values
/// (`r[pkg.json.write.values]`).
#[test]
fn indexes_of_any_class_are_written_in_the_order_of_their_string_values() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("json-package-indexes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory");
    let program = dir.join("main.rex");
    std::fs::write(
        &program,
        "map = .Table~new~~put(1, 'x')~~put(2, .Array~of(1))~~put(3, .nil)\n\
         map~~put(4, .MutableBuffer~new('b'))~~put(5, 10)\n\
         say .JSON~toJSON(map)\n\
         say .JSON~jsonToXml(map)~countStr('<entry>')\n\
         ::requires 'json.cls'\n",
    )
    .expect("the program");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let answer: Vec<_> = output
        .stdout
        .split(|byte| *byte == b'\n')
        .map(|line| String::from_utf8_lossy(line).trim_end().to_owned())
        .collect();
    assert_eq!(
        answer,
        [
            "{\"10\":5,\"The NIL object\":3,\"an Array\":2,\"b\":4,\"x\":1}",
            "5",
            ""
        ]
    );
}
