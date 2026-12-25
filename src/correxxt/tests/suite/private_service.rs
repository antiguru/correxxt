use std::path::{Path, PathBuf};

/// This crate's `rxapi`, `rxqueue` and `rxsubcom`, which a workspace build puts beside `rexx`.
pub fn service_binaries() -> [PathBuf; 3] {
    let rexx = Path::new(env!("CARGO_BIN_EXE_rexx"));
    ["rxapi", "rxqueue", "rxsubcom"].map(|name| {
        let binary = rexx.with_file_name(name);
        assert!(
            binary.is_file(),
            "{} is missing; run `cargo build --workspace --bins` first",
            binary.display()
        );
        binary
    })
}

/// Dropping the service a crate run reaches through `XDG_RUNTIME_DIR` stops the daemon in the
/// directory's `correxxt` through `rxapi --stop`. The daemon runs under another name, which the
/// Linux process scan does not match, so only that stop reaches it, as on a host without `/proc`.
#[cfg(unix)]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the fixture waits for a real daemon"
)]
fn dropping_a_runtime_service_stops_its_daemon_on_any_unix() {
    use correxxt_oracle::private_service::{PrivateService, Side};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let wait_until = |mut ready: Box<dyn FnMut() -> bool + '_>| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    };
    let [rxapi, _, _] = service_binaries();
    let service = PrivateService::new(Side::CrateRuntime, Some(rxapi.clone())).unwrap();
    let (_, dir) = service.variable();
    let dir = dir.to_path_buf();
    let renamed = dir.join("other-name");
    // A link, not a copy: the test binary's other threads fork while a copy is open for writing,
    // and a child that has not yet executed holds that descriptor, so executing the copy then
    // fails with ETXTBSY. The kernel names the process after the path it was started by.
    std::os::unix::fs::symlink(&rxapi, &renamed).unwrap();
    let mut command = Command::new(&renamed);
    service.configure(&mut command);
    let mut daemon = command
        .env("REXX_API_IDLE_MS", "600000")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let listening = wait_until(Box::new(|| {
        std::fs::read_dir(dir.join("correxxt")).is_ok_and(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".sock"))
        })
    }));
    drop(service);
    let mut status = None;
    let stopped = wait_until(Box::new(|| {
        status = daemon.try_wait().unwrap();
        status.is_some()
    }));
    if !stopped {
        let _ = daemon.kill();
        let _ = daemon.wait();
    }
    assert!(listening, "the daemon never listened in {}", dir.display());
    assert!(stopped, "dropping the service left its daemon running");
    assert!(status.is_some_and(|status| status.success()), "{status:?}");
}
