//! `setWritable` on a file and a directory that their owner may neither read
//! nor write, on Linux, where the mode is changed through a descriptor that
//! needs no permission on the file.
#![cfg(any(target_os = "linux", target_os = "android"))]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

const REXX: &str = env!("CARGO_BIN_EXE_rexx");

/// The user the program runs as where the test runs as root, which may open
/// any file: `nobody` on most systems.
const NOBODY: u32 = 65534;

fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .expect("the entry is there")
        .permissions()
        .mode()
        & 0o7777
}

/// **A file and a directory of mode 000 get the owner's write permission.**
#[test]
// spec: class.file.permissions.owner.deviation.311
fn an_unreadable_file_and_directory_get_the_owner_s_write_permission() {
    let root = std::env::temp_dir().join(format!("c4zq-mode-000-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir(&root).expect("a directory");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o777)).expect("open to all");
    let file = root.join("f");
    let dir = root.join("d");
    std::fs::write(&file, "x").expect("the file");
    std::fs::create_dir(&dir).expect("the directory");
    let program = root.join("p.rex");
    std::fs::write(
        &program,
        format!(
            ".File~new('{}')~setWritable\n.File~new('{}')~setWritable\n",
            file.display(),
            dir.display()
        ),
    )
    .expect("the program");
    let as_root = rustix::process::geteuid().is_root();
    for entry in [&file, &dir] {
        if as_root {
            std::os::unix::fs::chown(entry, Some(NOBODY), Some(NOBODY)).expect("nobody's");
        }
        std::fs::set_permissions(entry, std::fs::Permissions::from_mode(0o000)).expect("mode 000");
    }
    let mut child = Command::new(REXX);
    child.arg(&program).current_dir(&root);
    if as_root {
        std::os::unix::process::CommandExt::uid(&mut child, NOBODY);
        std::os::unix::process::CommandExt::gid(&mut child, NOBODY);
    }
    let status = child.status().expect("the program runs");
    let found = (mode(&file), mode(&dir));
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    let _ = std::fs::remove_dir_all(&root);
    assert!(status.success(), "{status}");
    assert_eq!(found, (0o200, 0o200));
}
