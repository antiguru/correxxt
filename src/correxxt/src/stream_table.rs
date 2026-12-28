//! The streams the builtins have opened by name in one activation, and the
//! spellings that found one of them last.

use correxxt_core::{NameMap, ObjRef};

/// How many spellings a table remembers: enough for a loop that reads a file
/// or two and writes others, and few enough to compare one after another.
const SPELLINGS: usize = 4;

/// A named stream owned by an activation. A replacement may have its own
/// `CLOSE`, so the owner sends it before leaving (spec: env.security.stream.close).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamEntry {
    Opened(ObjRef),
    Replacement(ObjRef),
}

impl StreamEntry {
    pub(crate) fn object(self) -> ObjRef {
        match self {
            Self::Opened(object) | Self::Replacement(object) => object,
        }
    }
}

/// The streams by qualified name, and the last spellings that found one.
///
/// A spelling answers without being qualified again. It holds what its
/// qualified name follows from, the name as written and the current directory,
/// and answers only while both are the same bytes. It names a stream that
/// `entries` holds: whatever takes an entry out forgets the spellings, so they
/// need no roots of their own.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct StreamTable {
    entries: NameMap<Box<[u8]>, StreamEntry>,
    spellings: Vec<Spelling>,
    /// The spelling the next new one takes the place of, once there are
    /// [`SPELLINGS`].
    oldest: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Spelling {
    name: Vec<u8>,
    directory: Vec<u8>,
    stream: ObjRef,
}

impl StreamTable {
    /// The entry under a qualified name.
    pub(crate) fn get(&self, qualified: &[u8]) -> Option<StreamEntry> {
        self.entries.get(qualified).copied()
    }

    /// The stream that `name` found last from `directory`, or `None` where
    /// the name must be qualified.
    pub(crate) fn spelled(&self, name: &[u8], directory: &[u8]) -> Option<ObjRef> {
        self.spellings
            .iter()
            .find(|spelling| spelling.name == name && spelling.directory == directory)
            .map(|spelling| spelling.stream)
    }

    /// Remembers that `name`, qualified from `directory`, found `stream`, an
    /// entry of this table. A name that starts with `~` also follows from
    /// `HOME` or the accounts, so it is qualified each time.
    pub(crate) fn remember(&mut self, name: &[u8], directory: &[u8], stream: ObjRef) {
        if name.first() == Some(&b'~') {
            return;
        }
        if self.spellings.len() < SPELLINGS {
            self.spellings.push(Spelling {
                name: name.to_vec(),
                directory: directory.to_vec(),
                stream,
            });
            return;
        }
        let spelling = &mut self.spellings[self.oldest];
        spelling.name.clear();
        spelling.name.extend_from_slice(name);
        spelling.directory.clear();
        spelling.directory.extend_from_slice(directory);
        spelling.stream = stream;
        self.oldest = (self.oldest + 1) % SPELLINGS;
    }

    /// Puts `entry` under a qualified name.
    pub(crate) fn insert(&mut self, qualified: Box<[u8]>, entry: StreamEntry) {
        if self.entries.insert(qualified, entry).is_some() {
            self.spellings.clear();
        }
    }

    /// Takes out the entry under a qualified name.
    pub(crate) fn remove(&mut self, qualified: &[u8]) {
        if self.entries.remove(qualified).is_some() {
            self.spellings.clear();
        }
    }

    /// Takes out the replacements and answers them.
    pub(crate) fn take_replacements(&mut self) -> Vec<ObjRef> {
        let mut replacements = Vec::new();
        self.entries.retain(|_, entry| match *entry {
            StreamEntry::Opened(_) => true,
            StreamEntry::Replacement(object) => {
                replacements.push(object);
                false
            }
        });
        if !replacements.is_empty() {
            self.spellings.clear();
        }
        replacements
    }

    /// Whether a security manager put one of the streams here.
    pub(crate) fn has_replacements(&self) -> bool {
        self.entries
            .values()
            .any(|entry| matches!(entry, StreamEntry::Replacement(_)))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The streams, which only this table may hold.
    pub(crate) fn objects(&self) -> impl Iterator<Item = ObjRef> {
        self.entries.values().map(|entry| entry.object())
    }
}

#[cfg(test)]
mod tests {
    use super::{SPELLINGS, StreamEntry, StreamTable};
    use correxxt_core::ObjRef;

    /// Stands for a stream, told apart from another by its number.
    fn stream(number: u8) -> ObjRef {
        ObjRef::small_int(i64::from(number)).expect("a small integer")
    }

    /// `/d/f` holding stream 1, found as `f` from `/d`.
    fn table(entry: fn(ObjRef) -> StreamEntry) -> StreamTable {
        let mut table = StreamTable::default();
        table.insert(Box::from(&b"/d/f"[..]), entry(stream(1)));
        table.remember(b"f", b"/d", stream(1));
        assert_eq!(table.spelled(b"f", b"/d"), Some(stream(1)));
        table
    }

    #[test]
    fn a_spelling_answers_for_its_own_name_and_directory_only() {
        let mut table = table(StreamEntry::Opened);
        assert_eq!(table.spelled(b"F", b"/d"), None);
        assert_eq!(table.spelled(b"f", b"/e"), None);
        table.remember(b"~/f", b"/d", stream(1));
        assert_eq!(table.spelled(b"~/f", b"/d"), None);
    }

    /// A spelling never outlives its entry, which is what keeps its stream
    /// alive.
    #[test]
    fn a_spelling_ends_with_the_entries() {
        let mut removed = table(StreamEntry::Opened);
        removed.remove(b"/d/g");
        assert_eq!(removed.spelled(b"f", b"/d"), Some(stream(1)));
        removed.remove(b"/d/f");
        assert_eq!(removed.spelled(b"f", b"/d"), None);

        let mut replaced = table(StreamEntry::Opened);
        replaced.insert(Box::from(&b"/d/g"[..]), StreamEntry::Opened(stream(2)));
        assert_eq!(replaced.spelled(b"f", b"/d"), Some(stream(1)));
        replaced.insert(Box::from(&b"/d/f"[..]), StreamEntry::Opened(stream(3)));
        assert_eq!(replaced.spelled(b"f", b"/d"), None);

        let mut taken = table(StreamEntry::Replacement);
        assert!(taken.has_replacements());
        assert_eq!(taken.take_replacements(), [stream(1)]);
        assert_eq!(taken.spelled(b"f", b"/d"), None);
        assert!(taken.is_empty());
    }

    /// A new spelling takes the place of the oldest.
    #[test]
    fn a_table_remembers_the_last_spellings() {
        let mut table = StreamTable::default();
        let names: Vec<[u8; 1]> = (b'a'..).take(SPELLINGS + 2).map(|name| [name]).collect();
        for name in &names {
            table.remember(name, b"/d", stream(name[0]));
        }
        for (at, name) in names.iter().enumerate() {
            let found = (at >= 2).then(|| stream(name[0]));
            assert_eq!(table.spelled(name, b"/d"), found, "{at}");
        }
        assert_eq!(table.spellings.len(), SPELLINGS);
    }
}
