//! Message catalogs in the format that `gencat` makes on macOS (`util.sysgetmessage.macos`): a
//! header, a chain of sets, and for each set a table of its messages and a block of their texts.
//! Every number is stored with its most significant byte first.

use std::fs::File;

use correxxt_cast::CastFrom;

use super::{Refusal, read_at, text_at};

/// The first eight bytes of a catalog.
const MAGIC: &[u8; 8] = b"*nazgul*";

/// The version of the format that the catalog's major version names.
const MAJOR_VERSION: i32 = 1;

/// The bytes of the header: the magic, the major and minor versions, the flags, the number of
/// sets and the offset of the first set.
const HEADER: usize = 32;

/// The bytes of a set: its number, the offset of the next set, the offset of its table of
/// messages, the offset and the length of its texts, the number of its messages and whether it is
/// invalid.
const SET: usize = 40;

/// The bytes of an entry of a set's table of messages: its number, the offset of its text within
/// the set's texts, and whether it is invalid.
const MESSAGE: usize = 16;

/// The message `number` of the set `set` in the catalog `file`.
///
/// The counts and offsets in the file may be anything, so each is checked against the file's length
/// before anything is read or reserved for it. As ooRexx on macOS answers, a catalog whose header or
/// chain of sets is damaged is not found, and a message of a set whose table or texts are damaged is
/// not found, as is a message with an empty text.
pub(super) fn message(file: &File, set: i32, number: i32) -> Result<Vec<u8>, Refusal> {
    let metadata = file.metadata().map_err(|_| Refusal::NoCatalog)?;
    if !metadata.is_file() {
        return Err(Refusal::NoCatalog);
    }
    let length = metadata.len();
    let mut header = [0; HEADER];
    read_at(file, &mut header, 0).map_err(|_| Refusal::NoCatalog)?;
    if &header[..MAGIC.len()] != MAGIC {
        return Err(Refusal::NoCatalog);
    }
    let sets = signed(&header, 20);
    if signed(&header, 8) != MAJOR_VERSION || sets <= 0 {
        return Err(Refusal::NoCatalog);
    }
    // Each set takes its own bytes, so a chain longer than the file can hold loops.
    let most = length / u64::cast_from(SET);
    let mut at = wide(&header, 24);
    let (mut valid, mut read) = (0, 0);
    let mut wanted = None;
    while valid < sets {
        if read >= most {
            return Err(Refusal::NoCatalog);
        }
        let mut entry = [0; SET];
        within(at, u64::cast_from(SET), length).map_err(|_| Refusal::NoCatalog)?;
        read_at(file, &mut entry, at).map_err(|_| Refusal::NoCatalog)?;
        read += 1;
        at = wide(&entry, 4);
        if signed(&entry, 36) != 0 {
            continue;
        }
        valid += 1;
        if wanted.is_none() && signed(&entry, 0) == set {
            wanted = Some(entry);
        }
    }
    let entry = wanted
        .filter(|_| set > 0 && number > 0)
        .ok_or(Refusal::NoMessage)?;
    let (table, texts, texts_length, count) = (
        wide(&entry, 12),
        wide(&entry, 20),
        signed(&entry, 28),
        signed(&entry, 32),
    );
    let (Ok(texts_length), Ok(count)) = (u64::try_from(texts_length), u64::try_from(count)) else {
        return Err(Refusal::NoMessage);
    };
    within(texts, texts_length, length)?;
    within(table, count * u64::cast_from(MESSAGE), length)?;
    let mut offset = None;
    let mut record = [0; MESSAGE];
    for index in 0..count {
        read_at(file, &mut record, table + index * u64::cast_from(MESSAGE))
            .map_err(|_| Refusal::NoMessage)?;
        if signed(&record, 0) == number && signed(&record, 12) == 0 {
            offset = Some(wide(&record, 4));
            break;
        }
    }
    let offset = offset.ok_or(Refusal::NoMessage)?;
    if offset >= texts_length {
        return Err(Refusal::NoMessage);
    }
    // The text runs to its NUL, which has to be inside the set's texts.
    let text =
        text_at(file, texts + offset, texts + texts_length).map_err(|_| Refusal::NoMessage)?;
    if text.is_empty() {
        return Err(Refusal::NoMessage);
    }
    Ok(text)
}

/// Refuses the bytes from `start` for `size` that don't lie within a file of `length` bytes, as a
/// set whose messages are not found.
fn within(start: u64, size: u64, length: u64) -> Result<(), Refusal> {
    match start.checked_add(size) {
        Some(end) if end <= length => Ok(()),
        _ => Err(Refusal::NoMessage),
    }
}

/// The signed 32-bit number at `at` of `bytes`.
fn signed(bytes: &[u8], at: usize) -> i32 {
    i32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

/// The 64-bit offset at `at` of `bytes`.
fn wide(bytes: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

#[cfg(test)]
mod tests;
