//! A symbolic link swapped while `setWritable` or `setReadOnly` runs: the mode
//! of the file the link names at the start is never written to another file.
//!
//! The tests need root, to give one file to root and run the program as
//! `nobody`, so they are in `needs_root` and ignored; CI runs that module with
//! `sudo` (`docs/ci.md`, Tests that need root).
#![cfg(unix)]

#[path = "../../capi-rxapi/tests/support/cdylibs.rs"]
mod cdylibs;

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const REXX: &str = env!("CARGO_BIN_EXE_rexx");

/// The user the program runs as: `nobody` on most systems.
const NOBODY: u32 = 65534;

/// How long the link is swapped while the program calls the method again and
/// again; the change this test guards against showed within a second.
const SWAPPING: Duration = Duration::from_secs(4);

/// How long the program may take to its first call of the method.
const STARTING: Duration = Duration::from_secs(30);

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path)
        .expect("the file is there")
        .permissions()
        .mode()
        & 0o7777
}

/// Runs `method` of a File for the link `l` in a directory everybody may write,
/// as `nobody`, while root swaps the link between root's file of mode 0777 and
/// nobody's file of mode 0600; answers the mode of nobody's file afterwards.
/// Fails unless the method, called first on a file of nobody's of mode `before`,
/// gives it the mode `after`, and the program still runs when the race ends.
#[expect(
    clippy::disallowed_methods,
    reason = "a race run for a bounded time against a real clock"
)]
fn raced(method: &str, before: u32, after: u32) -> u32 {
    assert!(
        rustix::process::geteuid().is_root(),
        "the race needs root, to run a program as another user"
    );
    let root = std::env::temp_dir().join(format!("c4zq-mode-race-{method}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir(&root).expect("a directory");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o777)).expect("open to all");
    let roots = root.join("roots");
    let own = root.join("own");
    std::fs::write(&roots, "r").expect("root's file");
    std::fs::set_permissions(&roots, std::fs::Permissions::from_mode(0o777)).expect("its mode");
    std::fs::write(&own, "n").expect("nobody's file");
    std::os::unix::fs::chown(&own, Some(NOBODY), Some(NOBODY)).expect("nobody's");
    std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o600)).expect("its mode");
    let check = root.join("check");
    std::fs::write(&check, "c").expect("the file to check the method on");
    std::os::unix::fs::chown(&check, Some(NOBODY), Some(NOBODY)).expect("nobody's");
    std::fs::set_permissions(&check, std::fs::Permissions::from_mode(before)).expect("its mode");
    // `nobody` may be unable to reach the build directory, which can lie in a private home, so
    // `rexx` and the library it loads from beside it are copied.
    let rexx = root.join("rexx");
    std::fs::copy(REXX, &rexx).expect("a copy of rexx");
    cdylibs::stage_library(&cdylibs::librexx(), &root.join(cdylibs::cargo_file("rexx")))
        .expect("the library beside rexx");
    let link = root.join("l");
    std::os::unix::fs::symlink(&own, &link).expect("the link");
    let program = root.join("p.rex");
    std::fs::write(
        &program,
        format!(
            ".File~new('{}')~{method}\nf = .File~new('{}')\ndo forever\n  f~{method}\nend\n",
            check.display(),
            link.display()
        ),
    )
    .expect("the program");
    let mut child = Command::new(&rexx);
    child
        .arg(&program)
        .current_dir(&root)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    std::os::unix::process::CommandExt::uid(&mut child, NOBODY);
    std::os::unix::process::CommandExt::gid(&mut child, NOBODY);
    let mut child = child.spawn().expect("the program runs");
    let start = Instant::now();
    while start.elapsed() < STARTING && mode(&check) != after {
        std::thread::sleep(Duration::from_millis(10));
    }
    let checked = mode(&check);
    let stop = Arc::new(AtomicBool::new(false));
    let swapper = {
        let stop = Arc::clone(&stop);
        let (roots, own, link, next) =
            (roots.clone(), own.clone(), link.clone(), root.join("next"));
        std::thread::spawn(move || {
            let mut flip = false;
            while !stop.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&next);
                let target = if flip { &roots } else { &own };
                std::os::unix::fs::symlink(target, &next).expect("the next link");
                std::fs::rename(&next, &link).expect("the link swapped");
                flip = !flip;
            }
        })
    };
    let start = Instant::now();
    while start.elapsed() < SWAPPING && mode(&own) & 0o077 == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    stop.store(true, Ordering::Relaxed);
    swapper.join().expect("the swapper ends");
    let ended = child.try_wait().expect("the program's state");
    let _ = child.kill();
    let _ = child.wait();
    let found = mode(&own);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        checked, after,
        "{method} changes the mode of a file of nobody's"
    );
    assert_eq!(ended, None, "the program calls {method} until it is killed");
    found
}

mod needs_root {
    use super::raced;

    /// **`setWritable` never gives nobody's file root's file's mode.**
    #[test]
    #[ignore = "needs root; CI runs it with sudo"]
    // spec: class.file.permissions.owner.deviation.311
    fn set_writable_through_a_swapped_link_copies_no_mode() {
        assert_eq!(raced("setWritable", 0o400, 0o600), 0o600);
    }

    /// **`setReadOnly` never gives nobody's file root's file's mode without write.**
    #[test]
    #[ignore = "needs root; CI runs it with sudo"]
    // spec: class.file.permissions.owner.deviation.311
    fn set_read_only_through_a_swapped_link_copies_no_mode() {
        assert_eq!(raced("setReadOnly", 0o600, 0o400), 0o400);
    }
}
