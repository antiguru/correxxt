//! The browser's tree format (js/copies.js). Tags are followed by little-endian
//! u32 byte or element counts. Record keys are length-prefixed UTF-8. Only the
//! root crosses the session handle boundary. Temp roots live for one entry.

use std::collections::HashSet;

use correxxt_api::callbacks::Surface;
use correxxt_core::ObjRef;

use super::{Error, Object, Session, Value};
use crate::Interp;
use crate::dispatch::hash;

const DEPTH: usize = 32;
const SLOTS: usize = 16_384;
const BYTES: usize = 4 * 1024 * 1024;
const HOLE: u8 = 0;
const NIL: u8 = 1;
const TEXT: u8 = 2;
const ARRAY: u8 = 3;
const RECORD: u8 = 4;

fn invalid() -> Error {
    Error::Failed("invalid collection copy".into())
}

fn limit() -> Error {
    Error::Failed("collection copy limit exceeded".into())
}

impl Session {
    /// Build a detached Array or StringTable from a browser copy.
    pub fn import_collection(&mut self, bytes: &[u8]) -> Result<Value, Error> {
        if bytes.len() > BYTES {
            return Err(limit());
        }
        if !matches!(bytes.first(), Some(&ARRAY | &RECORD)) {
            return Err(invalid());
        }
        let mut reader = Reader {
            bytes,
            slots: SLOTS,
        };
        let mut failure = None;
        let value = self.enter(&[], |rx, _| match reader.value(rx, 0) {
            Ok(object) if reader.bytes.is_empty() => Some(object),
            Ok(_) => None,
            Err(error) => {
                failure = Some(error);
                None
            }
        })?;
        value.ok_or_else(|| failure.unwrap_or_else(invalid))
    }

    /// Copy a collection without running arbitrary receiver methods.
    pub fn export_collection(&mut self, object: &Object) -> Result<Vec<u8>, Error> {
        let root = self.resolve(object)?;
        let mut writer = Writer {
            bytes: Vec::new(),
            slots: SLOTS,
            path: Vec::new(),
        };
        let mut result = Ok(());
        self.enter(&[], |rx, _| {
            result = writer.value(rx, root);
            None
        })?;
        result?;
        Ok(writer.bytes)
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    slots: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (head, tail) = self.bytes.split_at_checked(n).ok_or_else(invalid)?;
        self.bytes = tail;
        Ok(head)
    }

    fn length(&mut self) -> Result<usize, Error> {
        let size = u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| invalid())?);
        usize::try_from(size).map_err(|_| invalid())
    }

    fn text(&mut self) -> Result<&'a [u8], Error> {
        let size = self.length()?;
        self.take(size)
    }

    fn value(&mut self, rx: &mut Interp, depth: usize) -> Result<ObjRef, Error> {
        let tag = self.take(1)?[0];
        let value = match tag {
            NIL => return Ok(ObjRef::NIL),
            TEXT => rx.text(self.text()?),
            ARRAY | RECORD => {
                if depth >= DEPTH {
                    return Err(limit());
                }
                let count = self.length()?;
                self.slots = self.slots.checked_sub(count).ok_or_else(limit)?;
                if tag == ARRAY {
                    let mut slots = Vec::with_capacity(count);
                    for _ in 0..count {
                        if self.bytes.first() == Some(&HOLE) {
                            self.take(1)?;
                            slots.push(None);
                        } else {
                            slots.push(Some(self.value(rx, depth + 1)?));
                        }
                    }
                    rx.new_array(&slots)
                } else {
                    let mut entries = Vec::with_capacity(count);
                    let mut keys = HashSet::new();
                    for _ in 0..count {
                        let key = self.text()?;
                        if std::str::from_utf8(key).is_err() || !keys.insert(key) {
                            return Err(invalid());
                        }
                        entries.push((key.into(), self.value(rx, depth + 1)?));
                    }
                    rx.string_table_of(entries).map_err(|_| invalid())?
                }
            }
            _ => return Err(invalid()),
        };
        rx.roots.activity_mut().push_temp(value);
        Ok(value)
    }
}

struct Writer {
    bytes: Vec<u8>,
    slots: usize,
    path: Vec<ObjRef>,
}

impl Writer {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > BYTES - self.bytes.len() {
            return Err(limit());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn length(&mut self, n: usize) -> Result<(), Error> {
        self.append(&u32::try_from(n).map_err(|_| limit())?.to_le_bytes())
    }

    fn text(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.length(bytes.len())?;
        self.append(bytes)
    }

    fn collection(&mut self, tag: u8, count: usize) -> Result<(), Error> {
        self.slots = self.slots.checked_sub(count).ok_or_else(limit)?;
        self.append(&[tag])?;
        self.length(count)
    }

    fn value(&mut self, rx: &mut Interp, object: ObjRef) -> Result<(), Error> {
        if object == ObjRef::NIL {
            return self.append(&[NIL]);
        }
        if rx.is_string(object) {
            self.append(&[TEXT])?;
            return self.text(&rx.to_text(object));
        }
        if self.path.len() >= DEPTH {
            return Err(limit());
        }
        if self.path.contains(&object) {
            return Err(Error::Failed("cyclic collection".into()));
        }
        self.path.push(object);
        if rx.is_of_class(object, "Array") {
            let (slots, dimensions) = rx.array_body(object).ok_or_else(invalid)?;
            if dimensions.is_some_and(|d| d.len() > 1) {
                return Err(Error::Failed("expected a one-dimensional Array".into()));
            }
            self.collection(ARRAY, slots.len())?;
            let slots = slots.to_vec();
            for slot in slots {
                if let Some(item) = slot {
                    self.value(rx, item)?;
                } else {
                    self.append(&[HOLE])?;
                }
            }
        } else if rx.is_of_class(object, "StringTable") {
            let count = hash::count_in_store(rx, object).map_err(|_| invalid())?;
            self.collection(RECORD, count)?;
            for (key, item) in hash::stored_pairs(rx, object).map_err(|_| invalid())? {
                let key = rx.to_text(key);
                std::str::from_utf8(&key)
                    .map_err(|_| Error::Failed("expected a UTF-8 record key".into()))?;
                self.text(&key)?;
                self.value(rx, item)?;
            }
        } else {
            return Err(Error::Failed(
                "unsupported Rexx object in collection".into(),
            ));
        }
        self.path.pop();
        Ok(())
    }
}
