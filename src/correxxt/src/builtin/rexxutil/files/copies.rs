//! The copies of `SysFileCopy` and the moves of `SysFileMove`.
//!
//! Other programs work in the same directories, so a check by name only chooses the answer. What keeps a
//! file from being overwritten or removed is the call to the system that can't do it, or a second look at
//! the file that is open.

use std::fs::File;
use std::io::{self, Read as _, Write as _};

use rustix::fs::{
    Access, AtFlags, CWD, FileType, Mode, OFlags, RenameFlags, Stat, Timestamps, fstat, lstat, stat,
};
use rustix::io::{Errno, retry_on_intr};

use super::whole_second;

/// The flags for every file opened here: it isn't handed to commands and never becomes the terminal of
/// the process.
const PLAIN: OFlags = OFlags::CLOEXEC.union(OFlags::NOCTTY);

/// Says whether a halt ends the copy, which is asked before each part of it and when a signal has
/// interrupted a call that waits: the copy then fails with [`Errno::INTR`].
type Halted<'a> = &'a mut dyn FnMut() -> bool;

/// Copies the file `from` to `to` (`util.sysfilecopy.answer`), with the checks in the order of
/// `util.sysfilecopy.fail`. A copy that fails in the middle, or that `halted` ends there, leaves what it
/// has written.
pub(super) fn copy(from: &[u8], to: &[u8], halted: Halted<'_>) -> Result<(), Errno> {
    let source = stat(from)?;
    let target = stat(to).ok();
    if target.is_some_and(|target| same_file(&source, &target)) {
        return Err(Errno::EXIST);
    }
    let input = open_source(from, OFlags::empty(), halted)?;
    let output = open_target(to, target.is_some(), input.permissions(), halted)?;
    let target = fstat(&output.file)?;
    // The names may have changed since the first check, and emptying the source loses it.
    if same_file(&input.stat, &target) {
        return Err(Errno::EXIST);
    }
    if !output.made && file_type(&target) == FileType::RegularFile {
        retry_on_intr(|| rustix::fs::ftruncate(&output.file, 0))?;
    }
    fill(input, output, halted)
}

/// Gives the entry `from` the name `to` in one file system (`util.sysfilemove.*`). [`Errno::XDEV`] says
/// that the two are on different ones, after all checks that don't depend on that.
pub(super) fn rename(from: &[u8], to: &[u8]) -> Result<(), Errno> {
    if to.is_empty() {
        // The system refuses an empty name before it looks for the directory of `from`, whose failure
        // comes first.
        return Err(lstat(without_slash(from)).err().unwrap_or(Errno::NOENT));
    }
    // macOS lets this call give an entry its own name and answers success, so the same entry under the
    // same name is found before it. A link that leads nowhere is moved to its own name.
    if cfg!(target_vendor = "apple")
        && let (Ok(source), Ok(target)) = (stat(from), stat(to))
        && same_file(&source, &target)
    {
        return Err(Errno::EXIST);
    }
    // This call replaces nothing, so most moves need no check. When it fails, the checks say why.
    let Err(refused) = rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) else {
        return Ok(());
    };
    if let Ok(target) = stat(to)
        && (file_type(&target) == FileType::RegularFile
            || stat(from).is_ok_and(|source| same_file(&source, &target)))
    {
        return Err(Errno::EXIST);
    }
    match refused {
        // An entry that a move replaces has the name (`util.sysfilemove.replace`), or the file system
        // doesn't know the flag.
        Errno::EXIST | Errno::INVAL | Errno::NOSYS | Errno::NOTSUP => rustix::fs::rename(from, to),
        _ => Err(refused),
    }
}

/// Makes at `to`, on another file system, what `from` is, and answers what `from` was. A `to` that wasn't
/// there is gone again when this fails (`util.sysfilemove.deviation.265`). The bytes of a fifo are what is
/// written into it meanwhile, and those for a `to` that is a fifo go into it.
pub(super) fn carry(from: &[u8], to: &[u8]) -> Result<Stat, Errno> {
    let source = lstat(from)?;
    removable(from, &source)?;
    if file_type(&source) == FileType::Symlink {
        let points_to = rustix::fs::readlink(from, Vec::new())?;
        rustix::fs::symlink(&points_to, to)?;
        return Ok(source);
    }
    if lstat(to).is_ok_and(|target| file_type(&target) == FileType::Symlink) {
        return Err(Errno::EXIST);
    }
    if file_type(&source) == FileType::Directory {
        return Err(Errno::ISDIR);
    }
    let never = &mut || false;
    let input = open_source(from, OFlags::NOFOLLOW, never)?;
    let source = input.stat;
    let output = match create(to, input.permissions(), never) {
        Err(Errno::EXIST) => open_other(to)?,
        made => made?,
    };
    let made = if output.made {
        Some(fstat(&output.file)?)
    } else {
        None
    };
    fill(input, output, never).inspect_err(|_| {
        if let Some(made) = made {
            let _ = remove(to, &made);
        }
    })?;
    Ok(source)
}

/// Removes the entry `name` if it still is the file `file`.
pub(super) fn remove(name: &[u8], file: &Stat) -> Result<(), Errno> {
    if !same_file(&lstat(name)?, file) {
        return Err(Errno::EXIST);
    }
    rustix::fs::unlink(name)
}

/// Whether the entry `name`, which `entry` describes, can be removed from its directory: the number that
/// the system would answer if not. Nothing is changed.
fn removable(name: &[u8], entry: &Stat) -> Result<(), Errno> {
    let name = without_slash(name);
    let end = name.iter().rposition(|byte| *byte == b'/').unwrap_or(0);
    let directory = if end == 0 { b"/" } else { &name[..end] };
    let change = Access::WRITE_OK | Access::EXEC_OK;
    rustix::fs::accessat(CWD, directory, change, AtFlags::EACCESS)?;
    let directory = stat(directory)?;
    let user = rustix::process::geteuid();
    let sticky = Mode::from_raw_mode(directory.st_mode).contains(Mode::SVTX);
    let owner = [entry.st_uid, directory.st_uid].contains(&user.as_raw());
    if sticky && !owner && !user.is_root() {
        return Err(Errno::PERM);
    }
    Ok(())
}

/// The source of a copy, opened.
struct Source {
    file: File,
    stat: Stat,
}

impl Source {
    /// The mode that a file made as its copy gets: the source's permission
    /// bits without the set-user-id and set-group-id bits
    /// (`r[util.sysfilecopy.attributes.set-id]`).
    fn permissions(&self) -> Mode {
        // A copy belongs to whoever makes it, so with either bit it would run with
        // that user's rights or group, which the source's owner chose for theirs.
        Mode::from_raw_mode(self.stat.st_mode) - (Mode::SUID | Mode::SGID)
    }
}

/// The target of a copy, opened.
struct Target {
    file: File,
    /// Whether this copy has made the file.
    made: bool,
}

/// Opens the file `name` to be read; a directory is refused.
fn open_source(name: &[u8], flags: OFlags, halted: Halted<'_>) -> Result<Source, Errno> {
    let file = open(name, OFlags::RDONLY | flags, Mode::empty(), halted)?;
    let stat = fstat(&file)?;
    if is_directory(&stat) {
        return Err(Errno::ISDIR);
    }
    Ok(Source { file, stat })
}

/// Opens the file `name` to be written, and makes it when there is none; `there` is whether one was there
/// just now. One that is there keeps its bytes for now.
fn open_target(
    name: &[u8],
    there: bool,
    permissions: Mode,
    halted: Halted<'_>,
) -> Result<Target, Errno> {
    if there {
        match open(name, OFlags::WRONLY, Mode::empty(), halted) {
            Err(Errno::NOENT) => {}
            opened => return opened.map(|file| Target { file, made: false }),
        }
    }
    match create(name, permissions, halted) {
        Err(Errno::EXIST) => {}
        made => return made,
    }
    // The name is a link that points to nothing, or another program has just made the file.
    let made = lstat(name).is_ok_and(|entry| file_type(&entry) == FileType::Symlink);
    let file = open(name, OFlags::WRONLY | OFlags::CREATE, permissions, halted)?;
    Ok(Target { file, made })
}

/// Makes the file `name`: [`Errno::EXIST`] when anything has the name, a link included.
fn create(name: &[u8], permissions: Mode, halted: Halted<'_>) -> Result<Target, Errno> {
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL;
    open(name, flags, permissions, halted).map(|file| Target { file, made: true })
}

/// Opens the entry `name`, which has refused [`create`], to be written. A move doesn't replace a file or a
/// link.
fn open_other(name: &[u8]) -> Result<Target, Errno> {
    let entry = lstat(name)?;
    match file_type(&entry) {
        FileType::Directory => return Err(Errno::ISDIR),
        FileType::RegularFile | FileType::Symlink => return Err(Errno::EXIST),
        _ => {}
    }
    let file = open(
        name,
        OFlags::WRONLY | OFlags::NOFOLLOW,
        Mode::empty(),
        &mut || false,
    )?;
    if !same_file(&fstat(&file)?, &entry) {
        return Err(Errno::EXIST);
    }
    Ok(Target { file, made: false })
}

fn open(name: &[u8], flags: OFlags, permissions: Mode, halted: Halted<'_>) -> Result<File, Errno> {
    loop {
        match rustix::fs::open(name, flags | PLAIN, permissions) {
            Err(Errno::INTR) if !halted() => {}
            opened => return opened.map(File::from),
        }
    }
}

/// Writes the bytes of `source` to `target`, and then the attributes (`util.sysfilecopy.attributes`). The
/// bytes decide the answer: attributes that can't be set are left.
fn fill(mut source: Source, mut target: Target, halted: Halted<'_>) -> Result<(), Errno> {
    write_all(&mut source, &mut target.file, halted).map_err(|error| number(&error))?;
    if target.made {
        // The process mask has taken some bits away when the file was made.
        let _ = rustix::fs::fchmod(&target.file, source.permissions());
    }
    let times = Timestamps {
        last_access: whole_second(source.stat.st_atime),
        last_modification: whole_second(source.stat.st_mtime),
    };
    let _ = rustix::fs::futimens(&target.file, &times);
    // Some file systems tell only here that they couldn't write.
    match nix::unistd::close(target.file) {
        Ok(()) | Err(nix::errno::Errno::EINTR) => Ok(()),
        Err(error) => Err(number(&error.into())),
    }
}

/// Writes what `source` holds to `target`. The size of the file bounds the call that copies in the
/// system: asked for more at the end of the file, some systems refuse it when `target` is as large as the
/// process may make a file, though nothing is left to write. The end is therefore found by a read, which
/// also takes what the size leaves out, as of a fifo or a file that has grown. Only a regular `target` is
/// written by that call, which no halt ends.
fn write_all(source: &mut Source, target: &mut File, halted: Halted<'_>) -> io::Result<()> {
    if file_type(&fstat(&*target)?) == FileType::RegularFile {
        let size = u64::try_from(source.stat.st_size).unwrap_or(0);
        io::copy(&mut (&source.file).take(size), target)?;
    }
    let mut block = [0; 8192];
    loop {
        // A pipe whose other end is always ready never waits, so no signal interrupts it.
        if halted() {
            return Err(Errno::INTR.into());
        }
        match source.file.read(&mut block) {
            Ok(0) => return Ok(()),
            Ok(count) => write_block(target, &block[..count], halted)?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// Writes all of `block` to `target`.
fn write_block(target: &mut File, mut block: &[u8], halted: Halted<'_>) -> io::Result<()> {
    while !block.is_empty() {
        match target.write(block) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => block = &block[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted && !halted() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The system's number of `error`.
fn number(error: &io::Error) -> Errno {
    Errno::from_io_error(error).unwrap_or(Errno::IO)
}

/// Whether two names led to the same file (`util.sysfilecopy.target`).
fn same_file(one: &Stat, other: &Stat) -> bool {
    (one.st_dev, one.st_ino) == (other.st_dev, other.st_ino)
}

fn file_type(entry: &Stat) -> FileType {
    FileType::from_raw_mode(entry.st_mode)
}

fn is_directory(entry: &Stat) -> bool {
    file_type(entry) == FileType::Directory
}

/// The name without the slash that a full name can end with; the root keeps its own.
fn without_slash(name: &[u8]) -> &[u8] {
    match name {
        [shorter @ .., b'/'] if !shorter.is_empty() => shorter,
        _ => name,
    }
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
