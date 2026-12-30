//! A symbolic link swapped while `setWritable` or `setReadOnly` runs: the mode
//! of the file the link names at the start is never written to another file.
//!
//! The case needs root, to give one file to root and run the program as
//! `nobody`, and is passed over otherwise.
#![cfg(unix)]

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
#[expect(
    clippy::disallowed_methods,
    reason = "a race run for a bounded time against a real clock"
)]
fn raced(method: &str) -> u32 {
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
    let link = root.join("l");
    std::os::unix::fs::symlink(&own, &link).expect("the link");
    let program = root.join("p.rex");
    std::fs::write(
        &program,
        format!(
            "f = .File~new('{}')\ndo forever\n  f~{method}\nend\n",
            link.display()
        ),
    )
    .expect("the program");
    let mut child = Command::new(REXX);
    child
        .arg(&program)
        .current_dir(&root)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    std::os::unix::process::CommandExt::uid(&mut child, NOBODY);
    std::os::unix::process::CommandExt::gid(&mut child, NOBODY);
    let mut child = child.spawn().expect("the program runs");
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
    let _ = child.kill();
    let _ = child.wait();
    let found = mode(&own);
    let _ = std::fs::remove_dir_all(&root);
    found
}

/// **`setWritable` never gives nobody's file root's file's mode.**
#[test]
// spec: class.file.permissions.owner.deviation.311
fn set_writable_through_a_swapped_link_copies_no_mode() {
    if !rustix::process::geteuid().is_root() {
        eprintln!("passed over: the race needs root");
        return;
    }
    assert_eq!(raced("setWritable"), 0o600);
}

/// **`setReadOnly` never gives nobody's file root's file's mode without write.**
#[test]
// spec: class.file.permissions.owner.deviation.311
fn set_read_only_through_a_swapped_link_copies_no_mode() {
    if !rustix::process::geteuid().is_root() {
        eprintln!("passed over: the race needs root");
        return;
    }
    assert_eq!(raced("setReadOnly"), 0o400);
}
