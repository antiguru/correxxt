use std::fs;
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::time::{Duration, UNIX_EPOCH};

use rustix::fs::{CWD, FileType, Mode, lstat};

use super::super::{copy_file, move_across, move_file};

/// A copy that no halt ends.
fn copy_unhalted(from: &[u8], to: &[u8]) -> i32 {
    copy_file(from, to, &mut || false)
}

/// A directory of the test's own, removed with all in it at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        use std::hash::BuildHasher as _;
        let unique = std::hash::RandomState::new().hash_one(std::process::id());
        let path = std::env::temp_dir().join(format!("rexxutil-copies-{unique:016x}"));
        fs::create_dir(&path).expect("a new directory");
        Scratch(path)
    }

    fn file(&self, name: &str, text: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).expect("a file");
        path
    }

    fn fifo(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        // `mkfifo` where `mknodat` isn't there for every user.
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.expect("mkfifo runs").success());
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn called(function: fn(&[u8], &[u8]) -> i32, from: &Path, to: &Path) -> i32 {
    function(from.as_os_str().as_bytes(), to.as_os_str().as_bytes())
}

fn text(path: &Path) -> Vec<u8> {
    fs::read(path).expect("a file to read")
}

fn kind(path: &Path) -> FileType {
    FileType::from_raw_mode(lstat(path).expect("an entry").st_mode)
}

/// A new copy has all mode bits of its source, whatever the process mask, and both its times in whole
/// seconds. A file that was there loses its old bytes and keeps its mode.
#[test]
fn a_copy_has_the_attributes_of_its_source() {
    let scratch = Scratch::new();
    let from = scratch.file("from", b"new");
    let time = |seconds| UNIX_EPOCH + Duration::new(seconds, 700_000_000);
    let times = fs::FileTimes::new()
        .set_accessed(time(900_000_000))
        .set_modified(time(1_000_000_000));
    fs::set_permissions(&from, fs::Permissions::from_mode(0o767)).expect("a mode");
    let made = scratch.0.join("made");
    let old = scratch.file("old", b"longer than the new text");
    fs::set_permissions(&old, fs::Permissions::from_mode(0o600)).expect("a mode");
    for (to, mode) in [(&made, 0o767), (&old, 0o600)] {
        // Each copy reads the source, which changes its access time.
        let file = fs::File::options().write(true).open(&from);
        file.and_then(|file| file.set_times(times)).expect("times");
        assert_eq!(called(copy_unhalted, &from, to), 0);
        // Reading the copy changes its access time.
        let metadata = fs::metadata(to).expect("the copy");
        assert_eq!(text(to), b"new");
        assert_eq!(metadata.mode() & 0o7777, mode);
        assert_eq!((metadata.atime(), metadata.atime_nsec()), (900_000_000, 0));
        assert_eq!(
            (metadata.mtime(), metadata.mtime_nsec()),
            (1_000_000_000, 0)
        );
    }
}

/// The size that the system gives for a file under `/proc` is 0, whatever it holds.
#[cfg(target_os = "linux")]
#[test]
fn a_file_that_does_not_say_its_size_is_copied_whole() {
    let scratch = Scratch::new();
    let to = scratch.0.join("version");
    assert_eq!(called(copy_unhalted, Path::new("/proc/version"), &to), 0);
    assert_eq!(text(&to), text(Path::new("/proc/version")));
    assert!(!text(&to).is_empty());
}

/// Two programs give different files the same new name: one of them does, and the other keeps its file.
#[test]
fn a_move_does_not_replace_a_file_that_comes_meanwhile() {
    let scratch = Scratch::new();
    let to = scratch.0.join("to");
    for _ in 0..300 {
        let files = [scratch.file("a", b"a"), scratch.file("b", b"b")];
        let start = Barrier::new(2);
        let answers = std::thread::scope(|scope| {
            files
                .each_ref()
                .map(|file| {
                    scope.spawn(|| {
                        start.wait();
                        called(move_file, file, &to)
                    })
                })
                .map(|move_| move_.join().expect("a move"))
        });
        let (kept, lost) = match answers {
            [0, libc::EEXIST] => (&files[1], b"a"),
            [libc::EEXIST, 0] => (&files[0], b"b"),
            other => panic!("{other:?}"),
        };
        assert!(kept.exists());
        assert_eq!(text(&to), lost);
        fs::remove_file(&to).expect("the moved file");
    }
}

/// `rename` does nothing for two names of one file, so the check has to find them.
#[test]
fn a_move_to_another_name_of_the_same_entry_is_refused() {
    let scratch = Scratch::new();
    let fifo = scratch.fifo("fifo");
    let other = scratch.0.join("other");
    fs::hard_link(&fifo, &other).expect("a hard link");
    assert_eq!(called(move_file, &fifo, &other), libc::EEXIST);
    let directory = scratch.0.join("directory");
    fs::create_dir(&directory).expect("a directory");
    let link = scratch.0.join("link");
    symlink("directory", &link).expect("a link");
    assert_eq!(called(move_file, &link, &directory), libc::EEXIST);
    assert_eq!(kind(&link), FileType::Symlink);
}

/// A move of a file or a directory to its own name, written the same way or another, changes nothing and
/// answers 17. macOS lets the system's exclusive rename do it, so this checks the answer there.
#[test]
fn a_move_to_the_entry_s_own_name_is_refused() {
    let scratch = Scratch::new();
    let file = scratch.file("file", b"text");
    assert_eq!(called(move_file, &file, &file), libc::EEXIST);
    assert_eq!(
        called(move_file, &file, &scratch.0.join(".").join("file")),
        libc::EEXIST
    );
    assert_eq!(text(&file), b"text");
    let directory = scratch.0.join("directory");
    fs::create_dir(&directory).expect("a directory");
    assert_eq!(called(move_file, &directory, &directory), libc::EEXIST);
    assert_eq!(kind(&directory), FileType::Directory);
}

/// A move within one file system replaces a fifo; one to another writes into it, and the fifo stays.
#[test]
fn a_file_goes_into_a_fifo_of_another_file_system() {
    let scratch = Scratch::new();
    let from = scratch.file("from", b"text");
    let fifo = scratch.fifo("fifo");
    let read = std::thread::scope(|scope| {
        let reader = scope.spawn(|| text(&fifo));
        assert_eq!(called(move_across, &from, &fifo), 0);
        reader.join().expect("the reader")
    });
    assert_eq!(read, b"text");
    assert_eq!(kind(&fifo), FileType::Fifo);
    assert!(!from.exists());
    let from = scratch.file("from", b"text");
    assert_eq!(called(move_file, &from, &fifo), 0);
    assert_eq!(text(&fifo), b"text");
}

/// What is written into a fifo while it is moved to another file system arrives in a file.
#[test]
fn a_fifo_becomes_a_file_on_another_file_system() {
    let scratch = Scratch::new();
    let fifo = scratch.fifo("fifo");
    let to = scratch.0.join("to");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut writer = fs::File::options().write(true).open(&fifo).expect("open");
            writer.write_all(b"text").expect("written");
        });
        assert_eq!(called(move_across, &fifo, &to), 0);
    });
    assert_eq!(kind(&to), FileType::RegularFile);
    assert_eq!(text(&to), b"text");
    assert!(fs::symlink_metadata(&fifo).is_err());
}

/// What a move to another file system refuses stays as it is on both sides.
#[test]
fn a_refused_move_to_another_file_system_changes_nothing() {
    let scratch = Scratch::new();
    let from = scratch.file("from", b"from");
    let to = scratch.file("to", b"to");
    let link = scratch.0.join("link");
    symlink("nowhere", &link).expect("a link");
    let directory = scratch.0.join("directory");
    fs::create_dir(&directory).expect("a directory");
    let new = scratch.0.join("new");
    for (from, to, number) in [
        (&from, &to, libc::EEXIST),
        (&from, &link, libc::EEXIST),
        (&from, &directory, libc::EISDIR),
        (&link, &to, libc::EEXIST),
        (&link, &directory, libc::EEXIST),
        (&directory, &new, libc::EISDIR),
        (&new, &to, libc::ENOENT),
    ] {
        assert_eq!(called(move_across, from, to), number, "{from:?} {to:?}");
    }
    assert_eq!((text(&from), text(&to)), (b"from".to_vec(), b"to".to_vec()));
    assert_eq!(kind(&link), FileType::Symlink);
    assert!(directory.is_dir());
    assert!(!new.exists());
}

/// Between the copy and the end of a move, another program has given the name to a file of its own.
#[test]
fn only_the_file_that_was_copied_is_removed() {
    let scratch = Scratch::new();
    let from = scratch.file("from", b"copied");
    let copied = lstat(&from).expect("the file");
    let other = scratch.file("other", b"other");
    fs::rename(&other, &from).expect("another file");
    let name = from.as_os_str().as_bytes();
    assert!(super::remove(name, &copied).is_err());
    assert_eq!(text(&from), b"other");
    let own = lstat(&from).expect("the file");
    assert!(super::remove(name, &own).is_ok());
    assert!(!from.exists());
}

/// In a directory with the sticky bit, only the owner of an entry or of the directory may remove it, and
/// root. A move finds that out before it copies.
#[test]
fn a_sticky_directory_keeps_the_entries_of_others() {
    let scratch = Scratch::new();
    let file = scratch.file("file", b"");
    rustix::fs::chmodat(
        CWD,
        &scratch.0,
        Mode::from_raw_mode(0o1777),
        rustix::fs::AtFlags::empty(),
    )
    .expect("a mode");
    let entry = lstat(&file).expect("the file");
    let name = file.as_os_str().as_bytes();
    assert_eq!(super::removable(name, &entry), Ok(()));
    // The directory belongs to this user, which is enough, so the entry's owner doesn't matter.
    let mut others = entry;
    others.st_uid = others.st_uid.wrapping_add(1);
    assert_eq!(super::removable(name, &others), Ok(()));
    // Neither is this user's in most systems' `/tmp`.
    let shared = fs::metadata("/tmp");
    let theirs = shared.is_ok_and(|tmp| tmp.mode() & 0o1000 != 0 && tmp.uid() == 0);
    if theirs && !rustix::process::geteuid().is_root() {
        let answer = super::removable(b"/tmp/entry", &others);
        assert_eq!(answer, Err(rustix::io::Errno::PERM));
    }
}
