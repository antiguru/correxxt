//! Message catalogs of the system, as `gencat` makes them: where a name is looked for
//! (`util.sysgetmessage.catalog`) and what is in the file (`util.sysgetmessage.damaged`, and on
//! macOS `util.sysgetmessage.macos`).

use std::fs::{File, OpenOptions};
use std::io;

use correxxt_cast::CastFrom;

use crate::paths::os_path;

#[cfg(any(target_vendor = "apple", test))]
mod bsd;

/// Where a name without a slash is looked for after `NLSPATH`.
#[cfg(not(target_vendor = "apple"))]
const SYSTEM_PATTERNS: [&[u8]; 4] = [
    b"/usr/share/locale/%L/%N",
    b"/usr/share/locale/%L/LC_MESSAGES/%N",
    b"/usr/share/locale/%l/%N",
    b"/usr/share/locale/%l/LC_MESSAGES/%N",
];

/// Where a name without a slash is looked for after `NLSPATH` on macOS.
#[cfg(target_vendor = "apple")]
const SYSTEM_PATTERNS: [&[u8]; 4] = [
    b"/usr/share/nls/%L/%N.cat",
    b"/usr/share/nls/%N/%L",
    b"/usr/local/share/nls/%L/%N.cat",
    b"/usr/local/share/nls/%N/%L",
];

/// The first word of a catalog.
const MAGIC: u32 = 0x9604_08DE;

/// The bytes of the three words at the start.
const HEADER: usize = 12;

/// The bytes of an entry of the table.
const ENTRY: usize = 12;

/// How many entries of the table are read at a time.
const ENTRIES_AT_ONCE: usize = 4_096;

/// How much of a message is read at first.
const MESSAGE_START: usize = 256;

/// The place where names are looked for.
pub(super) struct Surroundings<'a> {
    pub(super) current_directory: &'a [u8],
    pub(super) nlspath: Option<&'a [u8]>,
    pub(super) lang: Option<&'a [u8]>,
}

impl Surroundings<'_> {
    /// The first file for the catalog `name` that can be opened.
    pub(super) fn open(&self, name: &[u8]) -> Option<File> {
        if name.contains(&b'/') {
            return self.open_path(name);
        }
        let locale = Locale::new(self.lang);
        let own = self
            .nlspath
            .filter(|patterns| !patterns.is_empty())
            .into_iter()
            .flat_map(|patterns| patterns.split(|byte| *byte == b':'));
        own.chain(SYSTEM_PATTERNS)
            .filter_map(|pattern| locale.fill(pattern, name))
            .find_map(|path| self.open_path(&path))
    }

    /// Opens the file `path`, from the current directory unless it starts with a slash.
    fn open_path(&self, path: &[u8]) -> Option<File> {
        if path.is_empty() {
            return None;
        }
        let mut options = OpenOptions::new();
        options.read(true);
        // A fifo would wait for a writer.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            libc::O_NONBLOCK | libc::O_NOCTTY,
        );
        let path = if path.starts_with(b"/") {
            path.to_vec()
        } else {
            [self.current_directory, path].join(&b'/')
        };
        options.open(os_path(&path)).ok()
    }
}

/// A locale as its parts are written, `language_territory.codeset`.
struct Locale<'a> {
    whole: &'a [u8],
    language: &'a [u8],
    territory: &'a [u8],
    codeset: &'a [u8],
}

impl Locale<'_> {
    /// The locale that `LANG` names, or `C`.
    fn new(lang: Option<&[u8]>) -> Locale<'_> {
        let whole = lang.filter(|lang| !lang.is_empty()).unwrap_or(b"C");
        let (place, codeset) = split_once(whole, b'.');
        let (language, territory) = split_once(place, b'_');
        Locale {
            whole,
            language,
            territory,
            codeset,
        }
    }

    /// The path that `pattern` gives for the catalog `name`; `None` when the pattern names no file.
    fn fill(&self, pattern: &[u8], name: &[u8]) -> Option<Vec<u8>> {
        if pattern.is_empty() {
            return Some(name.to_vec());
        }
        let mut path = Vec::with_capacity(pattern.len() + self.whole.len() + name.len());
        let mut rest = pattern.iter();
        while let Some(byte) = rest.next() {
            if *byte != b'%' {
                path.push(*byte);
                continue;
            }
            path.extend_from_slice(match rest.next()? {
                b'N' => name,
                b'L' => self.whole,
                b'l' => self.language,
                b't' => self.territory,
                b'c' => self.codeset,
                b'%' => b"%",
                _ => return None,
            });
        }
        Some(path)
    }
}

/// The parts of `text` before and after the first `mark`; the second is empty when there is none.
fn split_once(text: &[u8], mark: u8) -> (&[u8], &[u8]) {
    match text.iter().position(|byte| *byte == mark) {
        Some(at) => (&text[..at], &text[at + 1..]),
        None => (text, b""),
    }
}

/// Why a catalog gives no message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    /// The file is no catalog.
    NoCatalog,
    Damaged,
    /// The catalog doesn't have the message.
    NoMessage,
}

/// The message `number` of the set `set` in the catalog `file`, in the format of this system's
/// `gencat`.
pub(super) fn message(file: &File, set: i32, number: i32) -> Result<Vec<u8>, Refusal> {
    #[cfg(target_vendor = "apple")]
    return bsd::message(file, set, number);
    #[cfg(not(target_vendor = "apple"))]
    linux_message(file, set, number)
}

/// The message `number` of the set `set` in the catalog `file`, in the format of `gencat` on Linux.
///
/// The sizes in the file may be anything, so nothing is reserved for them: the table is read in pieces, and
/// only once it is known to fit in the file.
#[cfg_attr(
    all(target_vendor = "apple", not(test)),
    expect(dead_code, reason = "the format of Linux, tested on every system")
)]
fn linux_message(file: &File, set: i32, number: i32) -> Result<Vec<u8>, Refusal> {
    let metadata = file.metadata().map_err(|_| Refusal::NoCatalog)?;
    if !metadata.is_file() {
        return Err(Refusal::NoCatalog);
    }
    let length = metadata.len();
    let mut header = [0; HEADER];
    read_at(file, &mut header, 0).map_err(|_| Refusal::NoCatalog)?;
    let little = match word(&header, 0) {
        magic if magic == MAGIC => true,
        magic if magic.swap_bytes() == MAGIC => false,
        _ => return Err(Refusal::NoCatalog),
    };
    let size = |at| {
        let size = word(&header, at);
        u64::from(if little { size } else { size.swap_bytes() })
    };
    let (buckets, planes) = (size(1), size(2));
    let entries = buckets * planes;
    let table = u128::from(entries) * u128::cast_from(ENTRY);
    let messages = u64::try_from(u128::cast_from(HEADER) + 2 * table)
        .ok()
        .filter(|messages| entries > 0 && *messages <= length)
        .ok_or(Refusal::Damaged)?;
    let table = Table {
        // The table with the least significant byte first is in front.
        start: if cfg!(target_endian = "little") {
            u64::cast_from(HEADER)
        } else {
            (u64::cast_from(HEADER) + messages) / 2
        },
        entries,
        buckets,
    };
    let offset = table
        .look_up(file, length - messages, Key::new(set, number))
        .map_err(|_| Refusal::Damaged)?;
    let mut last = [0; 1];
    if read_at(file, &mut last, length - 1).is_err() || last != [0] {
        return Err(Refusal::Damaged);
    }
    let offset = offset.ok_or(Refusal::NoMessage)?;
    let text = text_at(file, messages + offset, length).map_err(|_| Refusal::Damaged)?;
    if text.is_empty() {
        return Err(Refusal::NoMessage);
    }
    Ok(text)
}

/// The numbers of a message as an entry of the table holds them.
struct Key {
    set: u32,
    number: u32,
}

impl Key {
    /// `None` for numbers that no catalog has a message for.
    fn new(set: i32, number: i32) -> Option<Key> {
        match (u32::try_from(set), u32::try_from(number)) {
            (Ok(set @ 1..), Ok(number @ 1..)) => Some(Key {
                set: set + 1,
                number,
            }),
            _ => None,
        }
    }
}

/// The table of a catalog in the byte order of this machine.
struct Table {
    /// Where in the file it starts.
    start: u64,
    entries: u64,
    buckets: u64,
}

impl Table {
    /// The offset of the message `key`, where the table has it. Every entry has to give an offset below
    /// `limit`, whether it holds a message or not.
    fn look_up(&self, file: &File, limit: u64, key: Option<Key>) -> io::Result<Option<u64>> {
        // The entry of the message in the first plane that hasn't been read.
        let mut candidate = key
            .as_ref()
            .map(|key| u64::from(key.set) * u64::from(key.number) % self.buckets);
        let mut found = None;
        let piece_size = |left: u64| {
            usize::try_from(left).map_or(ENTRIES_AT_ONCE, |left| left.min(ENTRIES_AT_ONCE))
        };
        let mut piece = vec![0; ENTRY * piece_size(self.entries)];
        let mut first = 0;
        while first < self.entries {
            let count = piece_size(self.entries - first);
            let piece = &mut piece[..ENTRY * count];
            read_at(file, piece, self.start + first * u64::cast_from(ENTRY))?;
            let largest = piece
                .as_chunks::<ENTRY>()
                .0
                .iter()
                .map(|entry| word(entry, 2))
                .max();
            if largest.is_some_and(|offset| u64::from(offset) >= limit) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            while let (Some(at), Some(key), None) = (candidate, &key, found)
                && let Some(index) = usize::try_from(at - first).ok().filter(|at| *at < count)
            {
                let entry = &piece[ENTRY * index..][..ENTRY];
                if (word(entry, 0), word(entry, 1)) == (key.set, key.number) {
                    found = Some(u64::from(word(entry, 2)));
                }
                candidate = Some(at + self.buckets);
            }
            first += u64::cast_from(count);
        }
        Ok(found)
    }
}

/// The word at `index` of `words`, in the byte order of this machine.
fn word(words: &[u8], index: usize) -> u32 {
    let bytes = &words[4 * index..][..4];
    u32::from_ne_bytes(bytes.try_into().expect("four bytes"))
}

/// The bytes of `file` from `start` to the next NUL. The last byte of the file is one.
fn text_at(file: &File, start: u64, length: u64) -> io::Result<Vec<u8>> {
    let mut text = Vec::new();
    let mut at = start;
    let mut size = MESSAGE_START;
    while at < length {
        let left = usize::try_from(length - at).unwrap_or(usize::MAX);
        let before = text.len();
        text.resize(before + size.min(left), 0);
        read_at(file, &mut text[before..], at)?;
        if let Some(end) = text[before..].iter().position(|byte| *byte == 0) {
            text.truncate(before + end);
            return Ok(text);
        }
        at = start + u64::cast_from(text.len());
        size = text.len();
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

/// Fills `buffer` with the bytes of `file` at `start`.
#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], start: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buffer, start)
}

/// Fills `buffer` with the bytes of `file` at `start`.
#[cfg(not(unix))]
fn read_at(mut file: &File, buffer: &mut [u8], start: u64) -> io::Result<()> {
    use std::io::{Read as _, Seek as _};
    file.seek(io::SeekFrom::Start(start))?;
    file.read_exact(buffer)
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
