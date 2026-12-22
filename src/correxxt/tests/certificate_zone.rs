//! A `Certificate`'s `notBefore` and `notAfter` are `DateTime` objects in UTC
//! whatever the host's zone (`r[oosockets.certificate.fields]`). The witness
//! has to pin the zone of the run, so each test runs `rexx` as a child with
//! `TZ` set to a zone away from UTC. On the stable build, which does not ship
//! the package, they pass without running (`r[oosockets.index.nightly]`).

#[path = "support/api_socket.rs"]
mod api_socket;
#[path = "support/bounded.rs"]
mod bounded;

use std::path::Path;
use std::process::{Command, Stdio};

/// Prints each moment's offset and its UTC ISO form, for the certificate in
/// the file given as the argument.
const PROGRAM: &str = "\
parse arg file
c = .Certificate~new(.stream~new(file)~charIn(1, 99999))
say c~notBefore~offset c~notBefore~utcIsoDate
say c~notAfter~offset c~notAfter~utcIsoDate
::requires 'oosockets.cls'
";

/// What the program prints for `tests/oosockets_tls/server.pem`, valid from
/// 2026-01-01 to 2126-01-01, both at 00:00:00 UTC.
const EXPECTED: &str = "\
00:00:00.000000 2026-01-01T00:00:00.000000Z
00:00:00.000000 2126-01-01T00:00:00.000000Z
";

/// Runs the program under `TZ=zone` and answers its standard output.
fn run(zone: &str) -> String {
    let case = zone.replace('/', "-");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("certificate-zone-{case}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let program = dir.join("p.rex");
    std::fs::write(&program, PROGRAM).expect("the program written");
    let pem = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/oosockets_tls/server.pem");
    let service = api_socket::private_service();
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "60"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .arg(&pem)
        .current_dir(&dir)
        .env("TZ", zone)
        .env_remove("TZDIR")
        .env("REXX_API_DIR", service.dir())
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .output()
        .expect("rexx runs");
    let output = bounded::ended_on_its_own(output, zone);
    assert!(output.status.success(), "TZ={zone}: {output:?}");
    drop(service);
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A zone east of UTC: a local offset would move the moments an hour early.
// spec: oosockets.certificate.fields
#[test]
fn the_moments_are_in_utc_east_of_it() {
    if !correxxt::NIGHTLY {
        return;
    }
    assert_eq!(run("Europe/Berlin"), EXPECTED);
}

/// A zone west of UTC: a local offset would move the moments five hours late.
// spec: oosockets.certificate.fields
#[test]
fn the_moments_are_in_utc_west_of_it() {
    if !correxxt::NIGHTLY {
        return;
    }
    assert_eq!(run("America/New_York"), EXPECTED);
}
