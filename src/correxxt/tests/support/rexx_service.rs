//! What a differential test that runs one `rexx` process per case shares:
//! the scratch directory, the private API service, and the command for
//! either side (this crate's `rexx` or the oracle's). Each case gets an API
//! service of its own, so a registration made in one case, or a failed run,
//! is not seen by the next.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use super::bounded::Report;

/// The scratch directory one run of a test binary works under, named for the
/// process, so that two runs sharing a target directory do not empty each
/// other's cases. The API service is not in it ([`service`]).
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// Removes the scratch directory [`scratch`] made for `name`, once every case
/// has run. A test calls it only after it has passed, so the directory of a
/// failing run stays for diagnosis.
pub fn remove_scratch(name: &str) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(dir);
}

/// A fresh private service for one case of either side ([`super::api_socket`]): the oracle's
/// daemon, which never exits on its own, and this crate's are stopped and the directory removed
/// when it is dropped.
pub fn service(oracle: bool) -> super::api_socket::PrivateService {
    super::api_socket::private_service_for(if oracle {
        super::api_socket::Side::Oracle
    } else {
        super::api_socket::Side::Crate
    })
}

/// The oracle's installation root.
pub fn oracle_root() -> &'static Path {
    Path::new(env!("REXX_ORACLE_ROOT"))
}

/// The time limit on one case's `rexx`, in seconds, as `bounded-run` reads it.
pub const CASE_BOUND: &str = "60";

/// `rexx` under a time limit, so that a call that waits for ever fails the
/// case rather than the run.
pub fn bounded(rexx: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command.args(["-k", "5", CASE_BOUND]).arg(rexx);
    command
}

/// `rexx` under `bound` seconds, with `bounded-run` saying in `report` whether it stopped the
/// run there, for a case whose recorded status may be one a cut-off answers.
pub fn bounded_within(rexx: &Path, report: &Report, bound: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command
        .args(["-k", "5"])
        .args(report.options())
        .arg(bound)
        .arg(rexx);
    command
}

/// The command that runs a program on the oracle (`oracle`) or on this
/// crate's `rexx`, with the API service in `api`. `rexx` is the base command,
/// plain or [`bounded`].
pub fn with_service(mut command: Command, oracle: bool, api: &Path) -> Command {
    if oracle {
        command
            .env("LD_LIBRARY_PATH", oracle_root().join("lib"))
            .env("XDG_RUNTIME_DIR", api);
    } else {
        command
            .env("REXX_API_DIR", api)
            .env_remove("LD_LIBRARY_PATH");
    }
    command
}

/// The oracle's `rexx`.
pub fn oracle_rexx() -> PathBuf {
    oracle_root().join("bin/rexx")
}

/// This crate's `rexx`.
pub fn own_rexx() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_rexx"))
}
