//! What WebAssembly under WASI preview 1 differs in from the other hosts: it has no processes
//! and no threads, and the program that runs the module serves its files.

use std::fs::File;
use std::io;

/// Standard input, output or error as a file. WASI has no `dup`, so the module's host serves
/// each under a name.
pub(crate) fn standard_file(number: i32) -> io::Result<File> {
    match number {
        0 => File::open("/dev/stdin"),
        1 => File::options().write(true).open("/dev/stdout"),
        2 => File::options().write(true).open("/dev/stderr"),
        _ => Err(io::ErrorKind::NotFound.into()),
    }
}

/// Whether `file` is a stream of bytes and not a file with positions.
pub(crate) fn transient(file: &File) -> bool {
    file.metadata()
        .is_ok_and(|meta| !meta.is_file() && !meta.is_dir())
}

/// Whether [`case_sensitive`] depends on its path.
pub(crate) const CASE_VARIES: bool = false;

/// Whether the file system that holds `path` tells names apart by their case, which WASI does not
/// say.
pub(crate) fn case_sensitive(_path: &std::path::Path) -> bool {
    true
}

/// How many bytes a read finds at once, which WASI does not say.
pub(crate) fn bytes_waiting(_file: &File) -> Option<u32> {
    None
}

/// Runs `spawn`, which fails here: there are no processes.
pub(crate) fn spawning<T>(spawn: impl FnOnce() -> T) -> T {
    spawn()
}

pub(crate) fn pipe() -> io::Result<(io::PipeReader, io::PipeWriter)> {
    io::pipe()
}
