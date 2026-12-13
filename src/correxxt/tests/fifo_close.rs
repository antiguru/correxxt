//! A closing `LINEOUT` on a FIFO (Deviation 82), against a reader this test
//! holds open on the FIFO before the program runs.

#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "this harness makes a FIFO with `mkfifo`"
)]

use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::process::Command;

use correxxt::{Invocation, run_program};

/// The closing `LINEOUT` answers `0` and leaves the line the program wrote
/// whole for the reader. The oracle answers `1` and the reader gets `ello\n`:
/// the close consumed the line's first byte.
// spec: bif.lineout.deviation.82
#[test]
fn a_closing_lineout_on_a_fifo_consumes_nothing() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fifo_close");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let fifo = dir.join("f");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo {} failed", fifo.display());
    let mut reader = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&fifo)
        .expect("a reader on the FIFO");
    let outcome = run_program(
        dir.join("p.rex").to_str().expect("a UTF-8 path"),
        b"say lineout('f', 'hello') lineout('f')\n".to_vec(),
        Invocation::none().with_directory(dir.clone()),
    );
    let mut payload = Vec::new();
    let mut buffer = [0u8; 64];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => payload.extend_from_slice(&buffer[..n]),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) => panic!("reading the FIFO: {error}"),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "0 0\n");
    assert_eq!(payload, b"hello\n");
}
