//! `socket.cls` where the specification's examples cannot look: a connection that is not made
//! takes a listener whose queue is full, which only Linux leaves waiting.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// While a `connect` waits, the socket can be asked and closed in another activity, and the
/// close ends the wait (`r[rxsock.socket.activities]`).
#[test]
fn a_socket_is_closed_while_its_connect_waits() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("socket-package-connect-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory");
    let program = dir.join("main.rex");
    std::fs::write(
        &program,
        "listener = .Socket~new\n\
         listener~bind(.InetAddress~new('127.0.0.1', 0))\n\
         listener~listen(0)\n\
         address = .InetAddress~new('127.0.0.1', listener~getSockName~port)\n\
         clients = .Array~new\n\
         /* The queue takes one connection or two, and the next one waits. */\n\
         do 8 until \\made~completed\n\
         client = .Socket~new\n\
         clients~append(client)\n\
         made = .Message~new(client, 'connect', 'i', address)~~start\n\
         call wait made, 1\n\
         end\n\
         say 'waits' (\\made~completed)\n\
         asked = .Message~new(client, 'getSockName')~~start\n\
         call wait asked, 10\n\
         closed = .Message~new(client, 'close')~~start\n\
         call wait closed, 10\n\
         say 'answered' asked~completed closed~completed\n\
         call wait made, 10\n\
         say 'ended' made~completed\n\
         exit 0\n\
         wait: use arg message, seconds\n\
         do seconds * 50 until message~completed\n\
         call SysSleep 0.02\n\
         end\n\
         return\n\
         ::requires 'socket.cls'\n",
    )
    .expect("the program");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "waits 1\nanswered 1 1\nended 1\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
