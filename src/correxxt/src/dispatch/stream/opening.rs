//! How a file is opened for a stream, and the positions that it then has.

use std::fs::{File, OpenOptions as HostOptions};
use std::io::{Error, IsTerminal, Result};
use std::path::Path;

use correxxt_core::{OpenFile, OpenMode};

use super::is_transient;
use super::options::{Access, Existing};
use crate::lines::{as_position, size_of};

/// The number of an error that has none of the host's: that of a missing file.
pub(super) fn host_number(error: &Error) -> i32 {
    super::stream_errno(error, libc::ENOENT)
}

/// The mode of a stream that is opened for `access`, and nothing else of a mode.
pub(super) fn mode_for(access: Access) -> OpenMode {
    OpenMode {
        read_only: access == Access::Read,
        write_only: access == Access::Write,
        read_write: access == Access::Both,
        ..OpenMode::default()
    }
}

/// Opens `path` with `options`. On Windows a name longer than the system's short paths fails as a
/// missing path (`bif.stream.windows.errors`): the standard library opens such a name with the
/// long-path prefix, and the system then refuses a part of it that is too long as an invalid name,
/// where a program that opens it without the prefix finds no such path.
fn host_open(options: &HostOptions, path: &Path) -> Result<File> {
    let opened = options.open(path);
    #[cfg(windows)]
    if let Err(error) = &opened {
        // ERROR_INVALID_NAME, answered as ERROR_PATH_NOT_FOUND.
        if error.raw_os_error() == Some(123) && longer_than_short_paths(path) {
            return Err(Error::from_raw_os_error(3));
        }
    }
    opened
}

/// Whether the full name of `path` is longer than a path without the long-path prefix can be.
#[cfg(windows)]
fn longer_than_short_paths(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    // MAX_PATH, which counts the terminating NUL.
    std::path::absolute(path).is_ok_and(|full| full.as_os_str().encode_wide().count() >= 260)
}

/// Opens `path` for reading alone. A directory is refused as a missing file is
/// (`bif.stream.open.result`), also where the host opens one, or refuses it in its own way.
fn open_for_reading(path: &Path) -> Result<File> {
    let opened = host_open(HostOptions::new().read(true), path);
    let directory = match &opened {
        Ok(file) => file.metadata().is_ok_and(|meta| meta.is_dir()),
        Err(_) => path.is_dir(),
    };
    if directory {
        return Err(Error::from_raw_os_error(libc::ENOENT));
    }
    opened
}

/// Opens `path` as an OPEN with these options does (`bif.stream.open.result`,
/// `bif.stream.open.mode`). A file for writing only is opened for reading too where it allows that,
/// because the line of a position is counted in it; one that can't be read is opened for writing
/// alone, with the same APPEND and REPLACE (`bif.stream.open.write-only`).
pub(super) fn open_as_asked(
    path: &Path,
    access: Access,
    existing: Option<Existing>,
) -> Result<File> {
    if access == Access::Read {
        return open_for_reading(path);
    }
    let mut host = HostOptions::new();
    host.read(true)
        .write(true)
        .create(true)
        .append(existing == Some(Existing::Append))
        .truncate(existing == Some(Existing::Replace));
    match host_open(&host, path) {
        Err(_) if access == Access::Write => host_open(host.read(false), path),
        opened => opened,
    }
}

/// Opens `path` as the first use of a stream does, for as much as the file allows, and answers what
/// that is (`bif.index.stream.open`). A use that writes creates a file that is missing.
pub(super) fn open_unasked(path: &Path, for_write: bool) -> Result<(File, OpenMode)> {
    let both = host_open(
        HostOptions::new()
            .read(true)
            .write(true)
            .create(for_write)
            .truncate(false),
        path,
    );
    if let Ok(file) = both {
        return Ok((file, mode_for(Access::Both)));
    }
    if for_write {
        // The first try created the file if that can be done at all.
        let file = host_open(HostOptions::new().write(true), path)?;
        return Ok((file, mode_for(Access::Write)));
    }
    Ok((open_for_reading(path)?, mode_for(Access::Read)))
}

/// Opens the file behind `file` once more, for reading and with an offset of its own.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn reopen_for_reading(file: &File) -> Result<File> {
    use std::os::fd::AsRawFd;
    File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// Opens the file behind `file` once more, for reading and with an offset of its own. Another file
/// may have its name since, which is no answer.
#[cfg(target_vendor = "apple")]
pub(super) fn reopen_for_reading(file: &File) -> Result<File> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    let path = rustix::fs::getpath(file)?;
    let reader = File::open(std::ffi::OsStr::from_bytes(path.to_bytes()))?;
    let (wanted, found) = (file.metadata()?, reader.metadata()?);
    if (wanted.dev(), wanted.ino()) != (found.dev(), found.ino()) {
        return Err(Error::from_raw_os_error(libc::ENOENT));
    }
    Ok(reader)
}

/// This host has no way to open the file behind a file once more.
#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub(super) fn reopen_for_reading(_file: &File) -> Result<File> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// A file that a stream is about to have open.
pub(super) struct Opened {
    file: File,
    pub transient: bool,
    /// The number of its characters, 0 for a transient one.
    pub size: u64,
}

impl Opened {
    pub fn new(file: File) -> Opened {
        let transient = is_transient(&file);
        let size = if transient { 0 } else { size_of(&file) };
        Opened {
            file,
            transient,
            size,
        }
    }

    /// The write position after the last character, which is 1 on a transient stream.
    pub fn end(&self) -> i64 {
        as_position(self.size).saturating_add(1)
    }

    /// The file with its positions. NOBUFFER and a terminal leave it without a buffer.
    pub fn at(self, write_position: i64, nobuffer: bool) -> OpenFile {
        let buffered = !nobuffer && !(self.transient && self.file.is_terminal());
        OpenFile::new(self.file, write_position, self.transient, buffered)
    }
}
