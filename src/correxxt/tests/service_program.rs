//! Where a program that loaded `librexx` finds the service program `rxapi`
//! (`r[util.macrospace.service.deviation.309]`). A C host loads the library by its path from a layout
//! that this test builds and registers a function, which needs the service; each `rxapi` it may
//! find is a script that writes its own path to a log and then runs the real `rxapi`, so the log
//! says which one was started.
#![cfg(unix)]

#[path = "support/bounded.rs"]
mod bounded;
#[path = "../../capi-rxapi/tests/support/cdylibs.rs"]
mod cdylibs;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const REXX: &str = env!("CARGO_BIN_EXE_rexx");

/// The real `rxapi`, beside `rexx`.
fn real_rxapi() -> PathBuf {
    let rxapi = Path::new(REXX).with_file_name("rxapi");
    assert!(
        rxapi.is_file(),
        "rxapi is not beside rexx; build the workspace's binaries first"
    );
    rxapi
}

/// The host: it loads the library its first argument names, registers a function and prints the
/// return code.
const HOST: &str = r#"
#include <dlfcn.h>
#include <stdio.h>
typedef int (*Register)(const char *, const char *, const char *);
typedef int (*Deregister)(const char *);
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    void *lib = dlopen(argv[1], RTLD_NOW);
    if (!lib) { printf("load failed %s\n", dlerror()); return 3; }
    Register reg = (Register)dlsym(lib, "RexxRegisterFunctionDll");
    Deregister dereg = (Deregister)dlsym(lib, "RexxDeregisterFunction");
    if (!reg || !dereg) { printf("no symbol\n"); return 4; }
    printf("%d\n", reg("C4ZQPROBE", "c4zqlib", "c4zqproc"));
    dereg("C4ZQPROBE");
    return 0;
}
"#;

/// A layout of its own for one case, with a log and a service directory, whose service is
/// stopped on drop.
struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(case: &str) -> Layout {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "c4zq-svc-{case}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("api")).expect("a service directory");
        std::fs::set_permissions(root.join("api"), std::fs::Permissions::from_mode(0o700))
            .expect("a private service directory");
        let root = std::fs::canonicalize(&root).expect("the layout's root");
        let host = root.join("host.c");
        std::fs::write(&host, HOST).expect("the host's source");
        let output = Command::new("cc")
            .arg("-o")
            .arg(root.join("host"))
            .arg(&host)
            .arg("-ldl")
            .output()
            .expect("cc runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Layout { root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    /// `librexx` in the directory `relative`, under cargo's name for it.
    fn library(&self, relative: &str) -> PathBuf {
        let dir = self.path(relative);
        std::fs::create_dir_all(&dir).expect("a library directory");
        let library = dir.join(cdylibs::cargo_file("rexx"));
        cdylibs::stage_library(&cdylibs::librexx(), &library).expect("the library in place");
        library
    }

    /// An `rxapi` at `relative` that logs its path and then runs `then`, a shell command.
    fn rxapi_running(&self, relative: &str, then: &str) {
        let file = self.path(relative);
        std::fs::create_dir_all(file.parent().expect("a directory")).expect("its directory");
        std::fs::write(
            &file,
            format!(
                "#!/bin/sh\necho \"$0\" >> '{}'\n{then}\n",
                self.path("started.log").display()
            ),
        )
        .expect("the script");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
            .expect("an executable script");
    }

    /// An `rxapi` at `relative` that logs its path and starts the service.
    fn rxapi(&self, relative: &str) {
        self.rxapi_running(
            relative,
            &format!("exec '{}' \"$@\"", real_rxapi().display()),
        );
    }

    /// The host at `host` run with `library` and `path` as its `PATH`: its answer and the
    /// `rxapi` programs started, relative to the layout.
    fn run(&self, host: &Path, library: &Path, path: &str) -> (String, Vec<String>) {
        self.run_as(host, library, path, "api", None)
    }

    /// [`Layout::run`] with the service directory `api` of the layout, as the user `uid` where
    /// one is given.
    fn run_as(
        &self,
        host: &Path,
        library: &Path,
        path: &str,
        api: &str,
        uid: Option<u32>,
    ) -> (String, Vec<String>) {
        let _ = std::fs::remove_file(self.path("started.log"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
        command
            .args(["-k", "5", "30"])
            .arg(host)
            .arg(library)
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", path)
            .env("REXX_API_DIR", self.path(api));
        if let Some(uid) = uid {
            std::os::unix::process::CommandExt::uid(&mut command, uid);
        }
        let output = command.output().expect("the host runs");
        let output = bounded::ended_on_its_own(output, "the host");
        let log = std::fs::read_to_string(self.path("started.log")).unwrap_or_default();
        let root = format!("{}/", self.root.display());
        let started = log
            .lines()
            .map(|line| line.strip_prefix(&root).unwrap_or(line).to_string())
            .collect();
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            started,
        )
    }

    fn host(&self) -> PathBuf {
        self.path("host")
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = Command::new(real_rxapi())
            .arg("--stop")
            .env("REXX_API_DIR", self.path("api"))
            .output();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const SYSTEM: &str = "/usr/bin:/bin";

/// The `rxapi` in the `bin` beside the library's `lib` directory is started, also where the library
/// is reached through a link, and comes before the one on `PATH`.
#[test]
// spec: util.macrospace.service.deviation.309
fn the_installations_bin_comes_first() {
    let layout = Layout::new("bin");
    let library = layout.library("install/lib");
    layout.rxapi("install/bin/rxapi");
    layout.rxapi("path/rxapi");
    let path = format!("{}:{SYSTEM}", layout.path("path").display());
    assert_eq!(
        layout.run(&layout.host(), &library, SYSTEM),
        (
            "0\n".to_string(),
            vec!["install/lib/../bin/rxapi".to_string()]
        )
    );
    assert_eq!(
        layout.run(&layout.host(), &library, &path),
        (
            "0\n".to_string(),
            vec!["install/lib/../bin/rxapi".to_string()]
        )
    );
    std::fs::create_dir_all(layout.path("linked")).expect("a directory for the link");
    std::os::unix::fs::symlink(
        &library,
        layout.path("linked").join(cdylibs::cargo_file("rexx")),
    )
    .expect("a link to the library");
    assert_eq!(
        layout.run(
            &layout.host(),
            &layout.path("linked").join(cdylibs::cargo_file("rexx")),
            SYSTEM
        ),
        (
            "0\n".to_string(),
            vec!["install/lib/../bin/rxapi".to_string()]
        )
    );
}

/// Without an installation's `bin`, the `rxapi` beside the host program is started (Deviation
/// 309), and then the one on `PATH`; with none of them the call answers 1004. An `rxapi` beside
/// the library alone is not looked for.
#[test]
// spec: util.macrospace.service.deviation.309
fn the_program_s_directory_and_then_path_follow() {
    let layout = Layout::new("program");
    let library = layout.library("lib");
    layout.rxapi("lib/rxapi");
    std::fs::create_dir_all(layout.path("hosted")).expect("a directory for the host");
    std::fs::copy(layout.host(), layout.path("hosted/host")).expect("a copy of the host");
    layout.rxapi("hosted/rxapi");
    layout.rxapi("path/rxapi");
    let path = format!("{}:{SYSTEM}", layout.path("path").display());
    assert_eq!(
        layout.run(&layout.path("hosted/host"), &library, &path),
        ("0\n".to_string(), vec!["hosted/rxapi".to_string()])
    );
    let _ = Command::new(real_rxapi())
        .arg("--stop")
        .env("REXX_API_DIR", layout.path("api"))
        .output();
    assert_eq!(
        layout.run(&layout.host(), &library, &path),
        ("0\n".to_string(), vec!["path/rxapi".to_string()])
    );
    let _ = Command::new(real_rxapi())
        .arg("--stop")
        .env("REXX_API_DIR", layout.path("api"))
        .output();
    assert_eq!(
        layout.run(&layout.host(), &library, "/nonexistent"),
        ("1004\n".to_string(), Vec::new())
    );
}

/// An `rxapi` that cannot be run is passed over; one that runs and fails to start the service is
/// not followed by a later one, and the call answers 1004.
#[test]
// spec: util.macrospace.service.deviation.309
fn a_program_that_cannot_run_is_passed_over_and_one_that_fails_is_not() {
    let layout = Layout::new("fails");
    let library = layout.library("install/lib");
    layout.rxapi("install/bin/rxapi");
    std::fs::set_permissions(
        layout.path("install/bin/rxapi"),
        std::fs::Permissions::from_mode(0o644),
    )
    .expect("a script that cannot run");
    layout.rxapi("path/rxapi");
    let path = format!("{}:{SYSTEM}", layout.path("path").display());
    assert_eq!(
        layout.run(&layout.host(), &library, &path),
        ("0\n".to_string(), vec!["path/rxapi".to_string()])
    );
    let _ = Command::new(real_rxapi())
        .arg("--stop")
        .env("REXX_API_DIR", layout.path("api"))
        .output();
    layout.rxapi_running("install/bin/rxapi", "exit 1");
    let (answer, started) = layout.run(&layout.host(), &library, &path);
    assert_eq!(answer, "1004\n");
    assert!(
        !started.is_empty()
            && started
                .iter()
                .all(|line| line == "install/lib/../bin/rxapi"),
        "{started:?}"
    );
}

/// The user the set-user-id case runs as: `nobody` on most systems.
const NOBODY: u32 = 65534;

/// A host that runs with the rights of another user, as a set-user-id program does, starts only
/// the `rxapi` of the installation's `bin`, so with none there the call answers 1004 and the one
/// on the caller's `PATH` is not started; the same host without the bit starts it. The case needs
/// root, to give the host to root with the bit and run it as `nobody`, and is passed over
/// otherwise.
#[test]
// spec: util.macrospace.service.raised
fn a_set_user_id_host_does_not_start_an_rxapi_from_the_caller_s_path() {
    if !rustix::process::geteuid().is_root() {
        eprintln!("passed over: the set-user-id case needs root");
        return;
    }
    let layout = Layout::new("raised");
    // The user runs the host and the scripts, so the layout is open to it, and each run has a
    // service directory of that user's.
    std::fs::set_permissions(&layout.root, std::fs::Permissions::from_mode(0o777))
        .expect("a layout every user may write");
    let library = layout.library("lib");
    layout.rxapi("path/rxapi");
    for api in ["api-plain", "api-raised"] {
        std::fs::create_dir(layout.path(api)).expect("a service directory");
        std::fs::set_permissions(layout.path(api), std::fs::Permissions::from_mode(0o700))
            .expect("a private service directory");
        std::os::unix::fs::chown(layout.path(api), Some(NOBODY), None)
            .expect("the user's service directory");
    }
    std::fs::create_dir_all(layout.path("raised")).expect("a directory for the raised host");
    std::fs::copy(layout.host(), layout.path("raised/host")).expect("a copy of the host");
    std::fs::set_permissions(
        layout.path("raised/host"),
        std::fs::Permissions::from_mode(0o4755),
    )
    .expect("a set-user-id host");
    let path = format!("{}:{SYSTEM}", layout.path("path").display());
    assert_eq!(
        layout.run_as(&layout.host(), &library, &path, "api-plain", Some(NOBODY)),
        ("0\n".to_string(), vec!["path/rxapi".to_string()])
    );
    let mut stop = Command::new(real_rxapi());
    stop.arg("--stop")
        .env("REXX_API_DIR", layout.path("api-plain"));
    std::os::unix::process::CommandExt::uid(&mut stop, NOBODY);
    let _ = stop.output();
    assert_eq!(
        layout.run_as(
            &layout.path("raised/host"),
            &library,
            &path,
            "api-raised",
            Some(NOBODY)
        ),
        ("1004\n".to_string(), Vec::new())
    );
}
