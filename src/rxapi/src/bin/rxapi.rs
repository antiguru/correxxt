//! `rxapi`: the service, and `rxapi --stop` to stop it. Clients start it on demand.

use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;

use correxxt_rxapi::daemon::{Exit, MAX_BACKLOG, Options, serve};
use correxxt_rxapi::message::wire::PROTOCOL_VERSION;
#[cfg(unix)]
use correxxt_rxapi::transport::unix::{check_fits, detach, prepare_dir};
use correxxt_rxapi::transport::{PlatformClient, service_dir};

/// The status `rxapi.testGroup` sees when another instance holds the lock.
const LOCKED: u8 = 13;
/// How long a daemon nobody has connected to waits for a first client. A daemon started by hand
/// outlives a few seconds of its starter's preparation, as `rxapi.testGroup`'s `TEST_BUG_1762`
/// needs.
const IDLE_GRACE: Duration = Duration::from_secs(30);

fn say(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// `REXX_API_IDLE_MS`, when set, replaces the grace for a daemon nobody connected to.
fn idle_grace() -> Duration {
    std::env::var("REXX_API_IDLE_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or(IDLE_GRACE, Duration::from_millis)
}

fn main() -> ExitCode {
    // Started by a client: the daemon is this process's child, which outlives it. Only a start
    // detaches; a stop with the variable in its environment still stops before it returns.
    #[cfg(unix)]
    let stopping = std::env::args()
        .skip(1)
        .any(|argument| argument == "--stop");
    #[cfg(unix)]
    if !stopping && let Some(started) = detach() {
        return match started {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("rxapi: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let mut dry_run = false;
    let mut stop = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--dryrun" => {
                dry_run = true;
                say("rxapi: dryrun");
            }
            "--stop" => stop = true,
            _ => say("rxapi: no args allowed"),
        }
    }
    let dir = service_dir();
    if stop {
        return match PlatformClient::stop(&dir) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("rxapi: {error}");
                ExitCode::FAILURE
            }
        };
    }
    #[cfg(unix)]
    if let Err(error) = check_fits(&dir) {
        eprintln!("rxapi: {error}");
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    let dir = match prepare_dir(&dir) {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("rxapi: {error}");
            return ExitCode::FAILURE;
        }
    };
    // Fails harmlessly for a process group leader, which a shell's foreground job is.
    #[cfg(unix)]
    let _ = rustix::process::setsid();
    let options = Options {
        dir: &dir,
        version: PROTOCOL_VERSION,
        #[cfg(unix)]
        uid: rustix::process::getuid().as_raw(),
        backlog: MAX_BACKLOG,
        dry_run,
        idle_grace: idle_grace(),
        #[cfg(unix)]
        close_inherited: true,
        #[cfg(unix)]
        stop_on_signal: true,
        report: &say,
    };
    match serve(&options) {
        Ok(Exit::Stopped) => ExitCode::SUCCESS,
        Ok(Exit::LockHeld | Exit::PathOccupied) => ExitCode::from(LOCKED),
        Err(error) => {
            eprintln!("rxapi: {error}");
            ExitCode::FAILURE
        }
    }
}
