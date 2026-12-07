//! A map collection's `new` asks the host for the store its size needs, and
//! a size whose storage the host refuses raises 5.0 there
//! (`r[class.mapcollection.new.resources]`). The refusal needs a host that
//! refuses, so the run is capped by `ulimit -v`, which an in-process run
//! cannot be.
//!
//! Linux only: macOS refuses `setrlimit(RLIMIT_AS)` below what a process has
//! already reserved, as `buffer_growth_error_exit` says.

#![cfg(target_os = "linux")]
#![expect(clippy::disallowed_methods, reason = "this harness bounds a real run")]

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// The address-space cap, in KiB: room for the interpreter and a small
/// store, and far short of the store `new(600000000)` asks for.
const CAP_KIB: u32 = 1_200_000;

/// **A size the capped host refuses raises 5.0 at `new`, before anything is
/// stored, and a small map is still made after it.** Without the request at
/// `new`, the store is built only at the first store, and `new` answers.
#[test]
fn a_map_size_the_host_refuses_raises_at_new() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("map-size-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("a probe directory of this run's own");
    fs::write(
        dir.join("main.rex"),
        "signal on syntax\n\
         d = .directory~new(600000000)\n\
         say 'made'\n\
         exit\n\
         syntax:\n\
         say condition('o')~code\n\
         d = .directory~new(100000); d['A'] = 1\n\
         say d~items d['A']\n",
    )
    .expect("the program is writable");
    let output = Command::new("bash")
        .arg("-c")
        .arg(format!("ulimit -v {CAP_KIB} && exec \"$0\" main.rex"))
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("the capped run spawns");
    assert_eq!(
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned()
        ),
        (Some(0), "5.0\n1 1\n".to_owned(), String::new())
    );
}
