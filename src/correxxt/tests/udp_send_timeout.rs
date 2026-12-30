//! A `UDPSocket` send that finds no room in the socket's buffer gives up after
//! `sendTimeout` with `SYNTAX 48.3` and the error name `ETIMEDOUT`, at once for
//! a limit of 0 (`r[oosockets.udpsocket.sendtimeout]`). A buffer that stays full
//! needs a destination whose address the system cannot resolve, so the datagrams
//! queue for it: each test runs `rexx` in a network namespace of its own
//! (`unshare -rn`) with a dummy interface and the neighbour `10.9.9.2` left
//! unresolved, and a socket with a small `sendBufferSize` fills up on its fifth
//! datagram. Where `unshare` or `ip` is missing, or the system refuses an
//! unprivileged network namespace, the tests fail naming the reason; they do
//! not skip (`docs/developing.md`). On the stable build, which does not ship
//! the package, they pass without running (`r[oosockets.index.nightly]`).

#![cfg(target_os = "linux")]

#[path = "support/api_socket.rs"]
mod api_socket;
#[path = "support/bounded.rs"]
mod bounded;

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Makes the interface `d0` with ARP on and no answer from `10.9.9.2`, then
/// runs the command given as the script's arguments.
const SETUP: &str = "ip link add d0 type dummy && ip link set d0 arp on \
                     && ip addr add 10.9.9.1/24 dev d0 && ip link set d0 up \
                     && exec \"$@\"";

/// Sends 1400-byte datagrams to the unresolved neighbour until a send raises
/// a condition, then prints that condition's code, the error name and the
/// seconds since the first send. The first argument is `sendTimeout`, the
/// second says whether the socket is connected.
const PROGRAM: &str = "\
parse arg limit mode
u = .UDPSocket~new(0)
u~sendBufferSize = 4608
u~sendTimeout = limit
if mode = 'connected' then u~connect('10.9.9.2', 9)
data = copies('x', 1400)
call time 'R'
signal on syntax
do 100
  if mode = 'connected' then u~send(data)
  else u~send(data, '10.9.9.2', 9)
end
say 'not given up'
exit
syntax:
c = condition('O')
say 'given-up' c~code c~additional[2] time('E')
::requires 'oosockets.cls'
";

/// Why the tests cannot run here, or `None` where they can: runs the setup
/// with `true` as its command.
fn unavailable() -> Option<&'static str> {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static REASON: OnceLock<Option<String>> = OnceLock::new();
    REASON
        .get_or_init(|| {
            let ran = Command::new("unshare")
                .args(["-rn", "sh", "-c", SETUP, "sh", "true"])
                .stdin(Stdio::null())
                .output();
            match ran {
                Ok(output) if output.status.success() => None,
                Ok(output) => Some(format!(
                    "`unshare -rn` with an interface set up by `ip` failed: {}: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                )),
                Err(error) => Some(format!("`unshare` does not start: {error}")),
            }
        })
        .as_deref()
}

/// What the program printed after the send gave up.
struct GivenUp {
    code: String,
    name: String,
    seconds: f64,
}

/// Runs the program with `sendTimeout` `limit` on a socket that is connected
/// where `connected` says so, and answers what the send raised.
fn run(case: &str, limit: &str, connected: bool) -> GivenUp {
    if let Some(reason) = unavailable() {
        panic!("{case} needs a network namespace and the `ip` command: {reason}");
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("udp-send-timeout-{case}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let program = dir.join("p.rex");
    std::fs::write(&program, PROGRAM).expect("the program written");
    let service = api_socket::private_service();
    // `bounded-run` stops a send that never gives up, which the test then
    // reports; the limit is far above the 0.5 seconds the longest case waits.
    let output = Command::new("unshare")
        .args(["-rn", "sh", "-c", SETUP, "sh"])
        .arg(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "30"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .arg(format!(
            "{limit} {}",
            if connected { "connected" } else { "plain" }
        ))
        .current_dir(&dir)
        .env("REXX_API_DIR", service.dir())
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .output()
        .expect("unshare runs");
    let output = bounded::ended_on_its_own(output, case);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{case}: {output:?}");
    let fields: Vec<&str> = stdout
        .strip_prefix("given-up ")
        .unwrap_or_else(|| panic!("{case}: the send did not give up: {stdout:?}"))
        .split_whitespace()
        .collect();
    let [code, name, seconds] = fields[..] else {
        panic!("{case}: unexpected output {stdout:?}");
    };
    drop(service);
    let _ = std::fs::remove_dir_all(&dir);
    GivenUp {
        code: code.to_owned(),
        name: name.to_owned(),
        seconds: seconds.parse().expect("a number of seconds"),
    }
}

/// Whether this build ships `oosockets.cls`, which a nightly build alone does
/// (`r[oosockets.index.nightly]`): the tests pass on the stable build without
/// running.
fn shipped() -> bool {
    correxxt::NIGHTLY
}

/// The condition is `SYNTAX 48.3` and its error name `ETIMEDOUT`.
fn assert_timed_out(case: &str, given_up: &GivenUp) {
    assert_eq!(given_up.code, "48.3", "{case}");
    assert_eq!(given_up.name, "ETIMEDOUT", "{case}");
}

/// A send gives up once `sendTimeout` has passed since it found no room, not
/// before and not long after.
// spec: oosockets.udpsocket.sendtimeout
#[test]
fn an_unconnected_send_gives_up_after_the_limit() {
    if !shipped() {
        return;
    }
    let given_up = run("unconnected", "0.5", false);
    assert_timed_out("unconnected", &given_up);
    assert!(
        (0.5..10.0).contains(&given_up.seconds),
        "gave up after {} seconds",
        given_up.seconds
    );
}

/// A limit of 0 gives up without waiting.
// spec: oosockets.udpsocket.sendtimeout
#[test]
fn a_limit_of_zero_gives_up_at_once() {
    if !shipped() {
        return;
    }
    let given_up = run("zero", "0", false);
    assert_timed_out("zero", &given_up);
    assert!(
        given_up.seconds < 0.4,
        "gave up after {} seconds",
        given_up.seconds
    );
}

/// The limit applies to a connected socket's send as well.
// spec: oosockets.udpsocket.sendtimeout
#[test]
fn a_connected_send_gives_up_after_the_limit() {
    if !shipped() {
        return;
    }
    let given_up = run("connected", "0.5", true);
    assert_timed_out("connected", &given_up);
    assert!(
        (0.5..10.0).contains(&given_up.seconds),
        "gave up after {} seconds",
        given_up.seconds
    );
}
