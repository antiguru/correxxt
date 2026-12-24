use std::fs;
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;

use super::{attributes, divide};

/// A directory of the test's own, removed with all in it at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        use std::hash::BuildHasher as _;
        let unique = std::hash::RandomState::new().hash_one(std::process::id());
        let path = std::env::temp_dir().join(format!("rexxutil-tree-{unique:016x}"));
        fs::create_dir(&path).expect("a new directory");
        Scratch(path)
    }

    /// What a program with `call directory` to this directory in front prints.
    fn printed(&self, source: &str) -> Vec<u8> {
        let mut program = b"call directory '".to_vec();
        program.extend_from_slice(self.0.as_os_str().as_bytes());
        program.extend_from_slice(b"'\n");
        program.extend_from_slice(source.as_bytes());
        let outcome = crate::run_program("/t.rex", program, crate::Invocation::none());
        assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
        outcome.stdout
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // The removal of the standard library may keep a directory open for each level.
        let _ = std::process::Command::new("rm")
            .arg("-rf")
            .arg(&self.0)
            .status();
    }
}

#[test]
fn a_name_is_divided_into_a_directory_and_a_pattern() {
    let divided = |spec: &str| {
        let (directory, pattern) = divide(spec.as_bytes(), b"/a/b")?;
        let text = |bytes| String::from_utf8(bytes).expect("ASCII in, ASCII out");
        Some((text(directory), text(pattern)))
    };
    for (spec, directory, pattern) in [
        ("x*", "/a/b", "x*"),
        (".", "/a/b", "*"),
        ("./", "/a/b", "*"),
        ("../", "/a", "*"),
        ("./..", "/a", "*"),
        ("../.", "/a", "*"),
        ("c/..", "/a/b", "*"),
        ("..x", "/a/b", "..x"),
        ("c*/d?", "/a/b/c*", "d?"),
        ("/", "/", "*"),
        ("/x", "/", "x"),
        ("//x//", "/x", "*"),
        ("../../../x", "/", "x"),
    ] {
        let expected = Some((directory.to_owned(), pattern.to_owned()));
        assert_eq!(divided(spec), expected, "{spec}");
    }
    assert_eq!(divided(".."), None);
}

#[test]
fn a_mode_is_shown_as_a_long_listing_shows_it() {
    for (mode, shown) in [
        (0o100_644, "-rw-r--r--"),
        (0o040_755, "drwxr-xr-x"),
        (0o120_777, "lrwxrwxrwx"),
        (0o010_000, "p---------"),
        (0o020_070, "c---rwx---"),
        (0o060_007, "b------rwx"),
        (0o140_421, "sr---w---x"),
        (0o107_777, "-rwsrwsrwt"),
        (0o107_666, "-rwSrwSrwT"),
    ] {
        assert_eq!(attributes(mode), *shown.as_bytes(), "{mode:o}");
    }
}

/// A tree as deep as names can be, on the small stack of a test: every level is found, and once.
#[test]
fn a_deep_tree_is_searched_to_the_end() {
    let scratch = Scratch::new();
    // A name may have 1024 bytes on macOS and 4096 on Linux.
    let depth = if cfg!(target_vendor = "apple") {
        400
    } else {
        900
    };
    let mut path = scratch.0.clone();
    for _ in 0..depth {
        path.push("d");
    }
    fs::create_dir_all(&path).expect("a deep directory");
    let answer = scratch.printed(
        "call SysFileTree '*', 'f.', 'BSO'\n\
         seen. = 0; twice = 0\n\
         do i = 1 to f.0; n = f.i; twice += seen.n; seen.n = 1; end\n\
         say f.0 twice\n",
    );
    assert_eq!(String::from_utf8_lossy(&answer), format!("{depth} 0\n"));
}

/// Names are bytes: one that is no UTF-8 is matched and stored as it is.
#[cfg(not(target_vendor = "apple"))]
#[test]
fn a_name_that_is_not_utf8_keeps_its_bytes() {
    use std::ffi::OsStr;
    let scratch = Scratch::new();
    let directory = scratch.0.join(OsStr::from_bytes(b"\xfe"));
    fs::create_dir(&directory).expect("a directory");
    fs::write(directory.join(OsStr::from_bytes(b"\xffa")), b"").expect("a file");
    let answer = scratch.printed(
        "call SysFileTree 'fe'x'/?a', 'f.', 'FO'\n\
         say f.0 f.1~right(5)~c2x\n",
    );
    assert_eq!(String::from_utf8_lossy(&answer), "1 2FFE2FFF61\n");
}

/// Each directory that a search has read is closed before the next is opened, so a program can go on
/// opening files afterwards.
#[cfg(target_os = "linux")]
#[test]
fn a_wide_tree_leaves_no_directory_open() {
    let scratch = Scratch::new();
    for name in 0..3_000 {
        fs::create_dir(scratch.0.join(name.to_string())).expect("a directory");
    }
    let answer = scratch.printed(
        "here = directory()\n\
         call SysFileTree '*', 'f.', 'DSO'\n\
         call SysFileTree '/proc/self/fd/*', 'o.', 'BO'\n\
         held = 0\n\
         do i = 1 to o.0\n\
         call SysFileTree o.i, 'n.', 'DO'\n\
         held += n.0\n\
         end\n\
         say f.0 (held < 100)\n",
    );
    assert_eq!(String::from_utf8_lossy(&answer), "3000 1\n");
}

/// The specification leaves the order open, but a program that prints a listing shows it: a directory
/// is listed as the system lists it, and then the directories in it, each with all that is below it.
#[test]
fn matches_come_in_the_order_of_the_system() {
    fn listed(path: &std::path::Path, into: &mut Vec<PathBuf>) {
        let entries: Vec<PathBuf> = fs::read_dir(path)
            .expect("a directory")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        into.extend_from_slice(&entries);
        for entry in entries.iter().filter(|entry| entry.is_dir()) {
            listed(entry, into);
        }
    }
    let scratch = Scratch::new();
    for directory in ["", "q", "b", "b/z", "b/a", "m", "m/c"] {
        let directory = scratch.0.join(directory);
        fs::create_dir_all(&directory).expect("a directory");
        for name in ["k", "d", "x", "a1", "t", "g"] {
            fs::write(directory.join(name), "").expect("a file");
        }
    }
    let mut expected = Vec::new();
    listed(&scratch.0, &mut expected);
    let expected: Vec<&std::ffi::OsStr> = expected
        .iter()
        .map(|path| path.strip_prefix(&scratch.0).expect("below it").as_os_str())
        .collect();
    let printed = scratch.printed(
        "call SysFileTree '*', 'f.', 'BSO'\n\
         do i = 1 to f.0; say f.i~substr(directory()~length + 2); end\n",
    );
    let printed = String::from_utf8(printed).expect("ASCII");
    assert_eq!(printed.lines().collect::<Vec<_>>(), expected);
}
