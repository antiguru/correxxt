//! The method names in use, each held once and known by a number.

use correxxt_core::NameMap;
use std::borrow::Cow;
use std::sync::Arc;

/// A method name that some table holds. Two names that are the same in upper
/// case have the same number for as long as a table holds one of them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct NameId(u32);

#[derive(Clone)]
struct Entry {
    text: Arc<[u8]>,
    holders: usize,
}

/// See the module.
#[derive(Default, Clone)]
pub(super) struct Names {
    ids: NameMap<Arc<[u8]>, NameId>,
    /// By the number of the name. A number in `free` has a stale entry.
    entries: Vec<Entry>,
    free: Vec<NameId>,
}

impl Names {
    /// The number of `name`, which can be in any case, if a table holds it.
    #[inline]
    pub(super) fn get(&self, name: &[u8]) -> Option<NameId> {
        self.ids.get(&*upper(name)).copied()
    }

    /// The number of `name`, a new one where no table holds the name. The
    /// caller puts it into a table and calls [`Self::hold`], or asks whether it
    /// is in one before anything else is entered here.
    pub(super) fn enter(&mut self, name: &[u8]) -> NameId {
        let name = upper(name);
        if let Some(&id) = self.ids.get(&*name) {
            return id;
        }
        let text: Arc<[u8]> = Arc::from(&*name);
        let entry = Entry {
            text: Arc::clone(&text),
            holders: 0,
        };
        let id = match self.free.pop() {
            Some(id) => {
                self.entries[index(id)] = entry;
                id
            }
            None => {
                let next = u32::try_from(self.entries.len()).expect("fewer than 2^32 names");
                self.entries.push(entry);
                NameId(next)
            }
        };
        self.ids.insert(text, id);
        id
    }

    /// Counts one more table entry that has the name.
    pub(super) fn hold(&mut self, id: NameId) {
        self.entries[index(id)].holders += 1;
    }

    /// Counts one table entry less, and forgets the name with the last one.
    pub(super) fn release(&mut self, id: NameId) {
        let entry = &mut self.entries[index(id)];
        entry.holders -= 1;
        if entry.holders == 0 {
            self.ids.remove(&entry.text);
            self.free.push(id);
        }
    }

    /// The name in upper case.
    pub(super) fn text(&self, id: NameId) -> &[u8] {
        &self.entries[index(id)].text
    }

    /// How many table entries have the name.
    pub(super) fn holders(&self, id: NameId) -> usize {
        self.entries[index(id)].holders
    }
}

fn index(id: NameId) -> usize {
    usize::try_from(id.0).expect("a name's number is an index")
}

/// `name` with the letters a to z in upper case, and every other byte as it is.
#[inline]
fn upper(name: &[u8]) -> Cow<'_, [u8]> {
    if name.iter().any(u8::is_ascii_lowercase) {
        Cow::Owned(name.to_ascii_uppercase())
    } else {
        Cow::Borrowed(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_one_number_in_any_case() {
        let mut names = Names::default();
        assert_eq!(names.get(b"MAKE"), None);
        let make = names.enter(b"mAkE");
        names.hold(make);
        assert_eq!(names.enter(b"MAKE"), make);
        assert_eq!(names.get(b"make"), Some(make));
        assert_eq!(names.text(make), b"MAKE");
        let other = names.enter(b"\xe4\xffz");
        names.hold(other);
        assert_ne!(other, make);
        assert_eq!(names.text(other), b"\xe4\xffZ");
        assert_eq!(names.get(b"\xc4\xffZ"), None, "only a to z have a case");
    }

    #[test]
    fn the_last_holder_takes_the_name_along() {
        let mut names = Names::default();
        let first = names.enter(b"ONE");
        names.hold(first);
        names.hold(first);
        names.release(first);
        assert_eq!(names.get(b"ONE"), Some(first));
        assert_eq!(names.holders(first), 1);
        names.release(first);
        assert_eq!(names.get(b"ONE"), None);
        let second = names.enter(b"TWO");
        assert_eq!(second, first, "the number is given again");
        assert_eq!(names.text(second), b"TWO");
        assert_eq!(names.entries.len(), 1);
    }
}
