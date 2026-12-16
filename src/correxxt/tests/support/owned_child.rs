//! `owned-child`, a test helper: transfers a waitable child through exec. It is
//! not part of the interpreter and nothing outside the tests runs it.
//!
//! ```text
//! owned-child retained|dropped COMMAND [ARG]...
//! ```
//!
//! It starts `sh -c 'exit 5'` and waits until that child has exited, observing
//! the exit without consuming its status (`waitid` with `WNOWAIT`); no
//! scheduling delay is assumed. With `retained` the child stays unreaped, so
//! that after this process execs COMMAND the child is COMMAND's to wait for.
//! With `dropped` it is reaped first, so that COMMAND has no child to wait for.
//! A failure to set up the child, or a malformed command line, answers 125; a
//! failure to exec COMMAND answers 126.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode};

use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};

const USAGE_STATUS: u8 = 125;
const EXEC_STATUS: u8 = 126;

fn fail(why: &str) -> ExitCode {
    eprintln!("owned-child: {why}");
    ExitCode::from(USAGE_STATUS)
}

/// Starts the child and answers it once it has exited with status 5, its
/// status still unconsumed.
fn waitable_child() -> Result<Child, String> {
    let child = Command::new("sh")
        .args(["-c", "exit 5"])
        .spawn()
        .map_err(|error| format!("cannot start the child: {error}"))?;
    let raw = i32::try_from(child.id()).map_err(|_| "child id out of range".to_owned())?;
    let pid = Pid::from_raw(raw).ok_or_else(|| "child id out of range".to_owned())?;
    // Observe exit without consuming status.
    let status = waitid(
        WaitId::Pid(pid),
        WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
    )
    .map_err(|error| format!("cannot observe the child: {error}"))?
    .ok_or_else(|| "the child has not exited".to_owned())?;
    if !status.exited() || status.exit_status() != Some(5) {
        return Err(format!("the child did not exit with 5: {status:?}"));
    }
    Ok(child)
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    let command: Vec<OsString> = args.collect();
    let Some((program, rest)) = command.split_first() else {
        return fail("usage: owned-child retained|dropped COMMAND [ARG]...");
    };
    let mut child = match waitable_child() {
        Ok(child) => child,
        Err(why) => return fail(&why),
    };
    match mode.as_ref().and_then(|mode| mode.to_str()) {
        // Dropping a `Child` does not wait for it, and exec keeps the process
        // it names a child of this one, now running COMMAND.
        Some("retained") => drop(child),
        Some("dropped") => {
            if let Err(error) = child.wait() {
                return fail(&format!("cannot reap the child: {error}"));
            }
        }
        _ => return fail("the mode is retained or dropped"),
    }
    let error = Command::new(program).args(rest).exec();
    eprintln!(
        "owned-child: cannot run {}: {error}",
        program.to_string_lossy()
    );
    ExitCode::from(EXEC_STATUS)
}
