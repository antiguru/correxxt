//! A `Socket` that `new` refuses holds no descriptor, so that reclaiming it
//! closes none (`r[rxsock.socket.new]`, #1540). Given `0`, it once kept
//! descriptor 0 and its `uninit` closed the process's standard input. The
//! program runs in this process, as the spec harness runs examples, and its
//! objects are reclaimed when it ends; this file holds one test, so no other
//! test can open a descriptor that takes number 0 meanwhile.

#![cfg(unix)]

use correxxt::{Invocation, run_program};
use rustix::fd::AsFd as _;

const REFUSED: &str = "\
signal on syntax
s = .Socket~new(0)
exit
syntax: say 'refused' condition('o')~code
::requires 'socket.cls'
";

#[test]
fn a_refused_socket_leaves_standard_input_open() {
    let stdin = std::io::stdin();
    if rustix::io::fcntl_getfd(stdin.as_fd()).is_err() {
        // A runner that closed descriptor 0: the lowest free number goes to
        // the next file opened, and that file stays open for the test.
        std::mem::forget(std::fs::File::open("/dev/null").expect("opening /dev/null"));
    }
    assert!(
        rustix::io::fcntl_getfd(stdin.as_fd()).is_ok(),
        "descriptor 0 is not open before the program runs"
    );
    let outcome = run_program(
        "<refused-socket>",
        REFUSED.as_bytes().to_vec(),
        Invocation::none(),
    );
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "refused 88.905\n");
    assert!(
        rustix::io::fcntl_getfd(stdin.as_fd()).is_ok(),
        "reclaiming the refused Socket closed descriptor 0"
    );
}
