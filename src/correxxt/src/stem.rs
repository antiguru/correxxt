//! Stems and compound variables: four measured behaviours an obvious
//! model gets wrong.

use crate::plan::{CompoundName, TailPiece};
use crate::{Code, Failure, Interp, Novalue};
use correxxt_core::{BehaviourId, Body, Decoded, HeldBytes, ObjRef, SlotFrame};
use correxxt_parse::SymbolId;

/// Names a `Body` variant without printing it.
fn body_variant_name(body: &Body) -> &'static str {
    match body {
        Body::Text { .. } => "Body::Text",
        Body::Num { .. } => "Body::Num",
        Body::Stem { .. } => "Body::Stem",
        Body::Array { .. } => "Body::Array",
        Body::Instance { .. } => "Body::Instance",
        Body::WeakRef(_) => "Body::WeakRef",
        Body::Class { .. } => "Body::Class",
        Body::Native(_) => "Body::Native",
        Body::VarRef(_) => "Body::VarRef",
        Body::Cell(..) => "Body::Cell",
        Body::Hash(_) => "Body::Hash",
    }
}

/// A tail a read found holding a value: the stem, the tail's ordinal, and
/// the epoch of the stem's tails that ordinal is numbered under
/// ([`Interp::stem_set_held`]).
pub(crate) type HeldTail = (ObjRef, usize, u64);

/// From how many bytes on a string that is a compound's whole tail is looked
/// up where it lies ([`Interp::find_long_tail`]), neither copied nor hashed
/// again, and that a lookup serves a posted halt behind.
const LONG_TAIL: usize = 4096;

/// The stem an `EXPOSE` made `key` of a stem whose exposed tails are
/// `exposed` belong to, if one did.
#[inline(always)]
pub(crate) fn exposed_home(
    exposed: &Option<Box<correxxt_core::KeyedNameMap<Vec<u8>, ObjRef>>>,
    key: &[u8],
) -> Option<ObjRef> {
    exposed
        .as_deref()
        .and_then(|exposed| exposed.get(key))
        .copied()
}

impl Interp {
    /// Resolves a compound's tail pieces into the one key its tails map is
    /// keyed by: each piece verbatim and case-sensitively, joined by
    /// `.`. `TailPiece::Constant` stands for itself; `TailPiece::Variable` is
    /// a plain variable name whose *current value* supplies the piece, read
    /// through the ordinary variable path (deriving its own name if unset,
    /// the same as any read) and rendered with `to_text`.
    pub(crate) fn take_key_buffer(&mut self) -> Vec<u8> {
        let mut buffer = std::mem::take(&mut self.key_buffer);
        buffer.clear();
        buffer
    }

    /// Hands the buffer back for the next builder. The reference that built
    /// the key is done with it, so a signal's halt posted while it hashed a
    /// long one is served here (`r[conc.halt.signal.work]`); a short key takes
    /// less time than the post.
    pub(crate) fn give_key_buffer(&mut self, buffer: Vec<u8>) {
        let long = buffer.len() >= LONG_TAIL;
        self.key_buffer = buffer;
        if long {
            self.serve_posted_halt();
        }
    }

    /// [`Interp::tail_key`], building into a caller's buffer rather than a
    /// fresh one. The buffer is cleared first, so a caller may pass one that
    /// still holds an earlier key.
    pub(crate) fn tail_key_into(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        out: &mut Vec<u8>,
    ) -> Result<(), Failure> {
        out.clear();
        self.append_tail_key::<false>(code, id, out).map(|_| ())
    }

    /// [`Interp::tail_key_into`], but answering a tail that is one very long
    /// string, for [`Interp::find_long_tail`], in place of building its key.
    pub(crate) fn tail_key_or_long(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        out: &mut Vec<u8>,
    ) -> Result<Option<ObjRef>, Failure> {
        out.clear();
        self.append_tail_key::<true>(code, id, out)
    }

    /// [`Interp::tail_key`]'s body, appending to a caller's buffer.
    #[inline]
    fn append_tail_key<const LONG: bool>(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        out: &mut Vec<u8>,
    ) -> Result<Option<ObjRef>, Failure> {
        match code.compound(id) {
            Some(entry) => self.append_tails::<LONG>(&entry.tails, out),
            None => {
                self.append_tails::<LONG>(&CompoundName::split(code.symbols.name(id)).tails, out)
            }
        }
    }

    pub(crate) fn tail_key(&mut self, code: &Code<'_>, id: SymbolId) -> Result<Vec<u8>, Failure> {
        match code.compound(id) {
            Some(entry) => self.join_tails(&entry.tails),
            None => self.join_tails(&CompoundName::split(code.symbols.name(id)).tails),
        }
    }

    /// A compound-shaped name's stem, its trailing period included, and the
    /// key its tail pieces resolve to in the running activation.
    pub(crate) fn split_compound(&mut self, name: &[u8]) -> Result<(Box<[u8]>, Vec<u8>), Failure> {
        let compound = CompoundName::split(&String::from_utf8_lossy(name));
        let key = self.join_tails(&compound.tails)?;
        Ok((compound.stem, key))
    }

    /// Joins one compound's tail pieces into the key its stem's tails map is
    /// keyed by, resolving each `Variable` piece against the current frame.
    fn join_tails(&mut self, tails: &[TailPiece]) -> Result<Vec<u8>, Failure> {
        let mut key = Vec::new();
        self.append_tails::<false>(tails, &mut key)?;
        Ok(key)
    }

    /// [`Interp::join_tails`], appending to a caller's buffer. Where `LONG`
    /// holds, a tail that is one very long string is answered, and nothing
    /// appended.
    fn append_tails<const LONG: bool>(
        &mut self,
        tails: &[TailPiece],
        key: &mut Vec<u8>,
    ) -> Result<Option<ObjRef>, Failure> {
        for (index, piece) in tails.iter().enumerate() {
            if index > 0 {
                key.push(b'.');
            }
            match piece {
                TailPiece::Constant(text) => key.extend_from_slice(text),
                TailPiece::Variable { name, at } => {
                    // **The tripwire for pieces resolved against a plan that
                    // is not the running activation's.** A slot lands on a
                    // piece because `Plan::slot_for` put its name in that
                    // plan's own name map, and `Interp::slot_of` reads that
                    // map before it reads `extra` -- so the two agree for as
                    // long as the entry and the activation come from one
                    // plan, and `Code::plan` is what pairs them. Mismatched,
                    // this reads whatever else lives at that index rather
                    // than failing, which is a wrong value found by chasing
                    // it.
                    debug_assert!(
                        at.is_none() || self.bound_slot_of(name) == *at,
                        "a compound tail piece names a slot this activation's plan does not \
                         give its name"
                    );
                    let value = self.read_by_name_at(name, *at);
                    // **A substituted tail is a `reqstr` context**, and its own
                    // one: the conversion is the string request rather than a
                    // rendering. For example, `a.MS = 'hit'; i = .K; say a.i`
                    // with a class-side `makeString` returning `'MS'` prints
                    // `hit`.
                    let value = self.required_string_value(value)?;
                    if LONG
                        && let Decoded::Heap { .. } = value.decode()
                        && tails.len() == 1
                        && self.is_long_text(value)
                    {
                        return Ok(Some(value));
                    }
                    self.write_text(value, key);
                }
            }
        }
        Ok(None)
    }

    /// Whether `value` is a string of [`LONG_TAIL`] bytes or more.
    fn is_long_text(&self, value: ObjRef) -> bool {
        matches!(
            self.heap.get(value).map(|object| &object.body),
            Some(Body::Text { bytes, .. }) if bytes.len() >= LONG_TAIL
        )
    }

    /// The value of the tail that is the very long string `tail`, and, where it
    /// is the tail's own and not the stem's default, what
    /// [`Interp::set_long_tail`] writes it by. `None` where the lookup takes
    /// more than that: the stem is unused or has exposed tails, or the tail is
    /// unset. The string's bytes are compared where they lie, and hashed only
    /// where the last such tail was another string: a program that reads one
    /// long tail again and again would spend most of its time on both.
    #[cold]
    #[inline(never)]
    pub(crate) fn find_long_tail(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        tail: ObjRef,
    ) -> Option<(ObjRef, Option<HeldTail>)> {
        let slot = self.stem_slot(stem_name, at);
        let frame = self.activation().frame;
        let stem = self.variable(frame, slot)?;
        let Body::Stem {
            default,
            tails,
            exposed: None,
            ..
        } = &self.heap.get(stem)?.body
        else {
            return None;
        };
        let Body::Text { bytes, .. } = &self.heap.get(tail)?.body else {
            return None;
        };
        let key: &[u8] = bytes;
        // The length is part of what is kept because a concatenation may still
        // append to the string it is building, under the same handle.
        let hash = match self.long_tail_hash {
            Some((last, length, hash)) if last == tail && length == key.len() => hash,
            _ => tails.hash_of(key)?,
        };
        self.long_tail_hash = Some((tail, key.len(), hash));
        let found = match tails.lookup_hashed(hash, key) {
            Some((ordinal, value)) => {
                value.map(|value| (value, Some((stem, ordinal, tails.epoch()))))
            }
            None => default.map(|value| (value, None)),
        };
        // Hashing and comparing the string took as long as it is.
        self.serve_posted_halt();
        found
    }

    /// [`Interp::tail_key_into`] where no piece's value needs a string request
    /// to make it a key, and so where building the key runs no Rexx code:
    /// `false`, with `out` to be thrown away, where a piece's value is not a
    /// plain string or number (`Interp::plain_string`). An unset piece is its
    /// own name, as in [`Interp::append_tails`].
    #[cfg(feature = "jit")]
    pub(crate) fn quiet_tail_key_into(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        out: &mut Vec<u8>,
    ) -> bool {
        out.clear();
        let Some(entry) = code.compound(id) else {
            return false;
        };
        for (index, piece) in entry.tails.iter().enumerate() {
            if index > 0 {
                out.push(b'.');
            }
            match piece {
                TailPiece::Constant(text) => out.extend_from_slice(text),
                TailPiece::Variable { name, at } => {
                    // `append_tails`'s tripwire for a piece resolved against
                    // another plan, which would read some other variable.
                    debug_assert!(
                        at.is_none() || self.bound_slot_of(name) == *at,
                        "a compound tail piece names a slot this activation's plan does not \
                         give its name"
                    );
                    let value = self.read_by_name_at(name, *at);
                    if !self.plain_string(value) {
                        return false;
                    }
                    self.write_text(value, out);
                }
            }
        }
        true
    }

    /// `read_symbol`'s compound read where it runs no Rexx code: the tail is
    /// plain ([`Interp::quiet_tail_key_into`]) and the tail is set, so no
    /// NOVALUE hook runs. `None` anywhere else, having changed nothing but,
    /// on a stem never set, the stem the lookup creates in its slot, which
    /// the full path that follows would create the same. A `shared` read
    /// holds its key for the write after it, as `SymbolRead::CompoundShared`
    /// does untraced.
    #[cfg(feature = "jit")]
    pub(crate) fn read_compound_quiet(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        shared: bool,
    ) -> Option<ObjRef> {
        let (stem_name, stem_at) = code.stem(id);
        let mut key = self.take_key_buffer();
        if !self.quiet_tail_key_into(code, id, &mut key) {
            self.give_key_buffer(key);
            return None;
        }
        let (value, novalue, held) = self.stem_lookup::<false>(stem_name, stem_at, &key);
        if !matches!(novalue, Novalue::Set) {
            self.give_key_buffer(key);
            return None;
        }
        if shared {
            self.shared_key_for = Some(id);
            self.shared_key.clear();
            self.shared_key.extend_from_slice(&key);
            self.shared_tail = held;
        }
        self.give_key_buffer(key);
        Some(value)
    }

    /// Reads a variable by name alone, the same slot machinery `read` uses
    /// but with no `SymbolId` to try first: a tail piece from
    /// `compound_parts` is a borrowed `&str`, not a token, so there is no id
    /// for it (`NodeKind::Compound`'s doc comment in `exprs.rs`). Unset
    /// derives the name's own (already upcased) spelling, same as any
    /// uninitialised simple-variable read.
    pub(crate) fn read_by_name(&mut self, name: &[u8]) -> ObjRef {
        self.read_by_name_at(name, None)
    }

    /// [`Interp::read_by_name`] with the slot already in hand, which is what a
    /// tail piece carries when the plan that recorded it assigned one
    /// (`TailPiece::Variable`).
    fn read_by_name_at(&mut self, name: &[u8], at: Option<usize>) -> ObjRef {
        let slot = match at {
            Some(slot) => slot,
            None => self.slot_of(name),
        };
        let frame = self.activation().frame;
        match self.variable(frame, slot) {
            Some(value) => value,
            None => self.text(name),
        }
    }

    /// Reads a bare stem (`NodeKind::Stem`): the auto-vivification rule, which
    /// fires on any miss to the variable dictionary, reads included.
    pub(crate) fn read_stem(&mut self, name: &[u8]) -> ObjRef {
        self.read_stem_at(name, None)
    }

    /// The stem variable `name` names in the running activation, a period
    /// appended where it has none, or `None` where the name is not a stem
    /// symbol or the routine asking has no caller
    /// ([`Interp::routine_has_caller`]). Upcased first, as a variable
    /// retriever reads a name.
    pub(crate) fn context_stem_named(&mut self, name: &[u8]) -> Option<ObjRef> {
        use crate::builtin::datatype::{SymbolKind, classify};
        if !self.routine_has_caller() {
            return None;
        }
        let mut name = name.to_ascii_uppercase();
        if name.last() != Some(&b'.') {
            name.push(b'.');
        }
        if classify(&name) != SymbolKind::Stem {
            return None;
        }
        Some(self.read_stem(&name))
    }

    /// [`Interp::read_stem`] with the slot already in hand. Two callers have
    /// one and they do not take it from the same place: `crate::ir::Op::Load`
    /// carries the slot the chunk was compiled with, and a controlled loop's
    /// re-test reads its stem control's off the entry `Code::compound` holds.
    /// A read reached from `eval.rs` has none.
    pub(crate) fn read_stem_at(&mut self, name: &[u8], at: Option<usize>) -> ObjRef {
        let slot = match at {
            Some(slot) => {
                // `Interp::stem_slot`'s tripwire, on the reading side, for the
                // same premise and against the same map: a slot reaches either
                // caller because `Plan::slot_for` put this name in the plan's
                // own name map, so a slot that plan cannot reproduce came from
                // somewhere else and would read another variable's value
                // rather than fail.
                debug_assert_eq!(
                    self.bound_slot_of(name),
                    Some(slot),
                    "a stem read names a slot this activation has not bound to its name"
                );
                slot
            }
            None => self.slot_of(name),
        };
        let frame = self.activation().frame;
        if let Some(value) = self.variable(frame, slot) {
            return value;
        }
        self.create_stem_variable(frame, slot, name)
    }

    /// Binds a fresh stem named `stem_name`, with no default and no tails, to
    /// `slot` of `frame`, which holds no value. Every use of a stem variable or
    /// of a compound variable naming it creates the stem variable (rexxref,
    /// "Stems"), so after `say a.1` or `drop a.1` the stem `A.` is a
    /// variable.
    #[cold]
    #[inline(never)]
    pub(crate) fn create_stem_variable(
        &mut self,
        frame: SlotFrame,
        slot: usize,
        stem_name: &[u8],
    ) -> ObjRef {
        let stem = self.empty_stem(stem_name);
        self.set_variable(frame, slot, stem);
        stem
    }

    /// The frame slot a compound's stem is held in: the one the upfront pass
    /// recorded on the entry, or the full three-source resolution of
    /// `stem_name` when the entry carries none.
    fn stem_slot(&mut self, stem_name: &[u8], at: Option<usize>) -> usize {
        match at {
            Some(slot) => {
                // **The tripwire for an entry resolved against a plan that is
                // not the running activation's.** A slot lands on a
                // `CompoundName` because `Plan::slot_for` put its name in that
                // plan's own name map, and `Interp::slot_of` reads that map
                // before it reads `extra` -- so the two agree for as long as
                // the entry and the activation come from one plan, and
                // `Code::plan` is what pairs them. Mismatched, this reads or
                // writes whatever else lives at that index rather than
                // failing, which is a wrong value found by chasing it.
                debug_assert_eq!(
                    self.bound_slot_of(stem_name),
                    Some(slot),
                    "a stem names a slot this activation has not bound to its name"
                );
                slot
            }
            None => self.slot_of(stem_name),
        }
    }

    /// Reads a tail: `stem_name` is the **read site's** own name (used only
    /// to find the slot), including its trailing period; `key` is
    /// `tail_key`'s output.
    /// ```text
    /// a.1='x'; b.=a.;             say b.2  ->  A.2   (not B.2)
    /// c.1='x'; d.=c.; drop d.1;   say d.1  ->  C.1   (not D.1)
    /// g.1='x'; h.=g.; k.=h.;      say k.9  ->  G.9   (two hops, still G)
    /// m.1='x'; n.2='y'; m.=n.;    say m.1  ->  N.1   (m.'s own object discarded)
    /// ```
    /// **Returns the `Novalue` flag alongside the value**, the same pair
    /// `Interp::read` returns and for the same reader: `SIGNAL ON NOVALUE`.
    /// `Novalue::Unset` is precisely the two derived-name exits below -- no
    /// object at all, or an object with nothing at this key -- and both count,
    /// since `signal on novalue` traps on `say zunset.1` whether or not the
    /// stem itself has ever been assigned. This read sends the `.local~novalue`
    /// hook nothing: it is an inquiry's (`SYMBOL`, `VALUE`, the native API's).
    pub(crate) fn stem_get(&mut self, stem_name: &[u8], key: &[u8]) -> (ObjRef, Novalue) {
        let (value, novalue, _) = self.stem_lookup::<false>(stem_name, None, key);
        (value, novalue)
    }

    /// [`Interp::stem_get`] with the stem's slot already in hand, which is
    /// what `CompoundName::stem_at` carries when the plan that recorded the
    /// entry assigned one. [`Interp::stem_slot`] is what `at` means here. An
    /// unset tail's value is [`Interp::novalue_answer`]'s: this is an
    /// expression's read.
    pub(crate) fn stem_get_at(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        key: &[u8],
    ) -> (ObjRef, Novalue) {
        let (value, novalue, _) = self.stem_lookup::<true>(stem_name, at, key);
        (value, novalue)
    }

    /// [`Interp::stem_get_at`], also answering the stem, the tail's ordinal
    /// and the epoch it is numbered under, where the tail holds a value of
    /// its own: what a later write of the same tail can use in place of the
    /// key ([`Interp::stem_set_held`]).
    pub(crate) fn stem_get_holding(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        key: &[u8],
    ) -> (ObjRef, Novalue, Option<HeldTail>) {
        self.stem_lookup::<true>(stem_name, at, key)
    }

    /// Writes `value` to the tail at `ordinal` of `stem`, the triple
    /// [`Interp::stem_get_holding`] answered, where that is still the tail
    /// `key` names: the stem variable still holds `stem` (the handle carries
    /// its generation), the stem's ordinals are still numbered under `epoch`,
    /// the tail is not exposed, and the slot still holds a value. Answers
    /// `false`, writing nothing, where any of that fails.
    pub(crate) fn stem_set_held(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        (stem, ordinal, epoch): HeldTail,
        key: &[u8],
        value: ObjRef,
    ) -> bool {
        let slot = self.stem_slot(stem_name, at);
        let frame = self.activation().frame;
        if self.variable(frame, slot) != Some(stem) {
            return false;
        }
        let Some(Body::Stem { tails, exposed, .. }) =
            self.heap.get_mut(stem).map(|object| &mut object.body)
        else {
            return false;
        };
        // A compaction or a clear since the read renumbered the ordinals, so
        // `ordinal` may now be another tail's. A tail dropped since the read
        // left a tombstone or hole, both of which `set_at` refuses.
        if exposed_home(exposed, key).is_some()
            || tails.epoch() != epoch
            || !tails.set_at(ordinal, Some(value))
        {
            return false;
        }
        self.stem_changed(stem);
        true
    }

    /// Writes `value` to the tail that is the very long string `tail`, where
    /// [`Interp::find_long_tail`] finds it holding a value of its own. Answers
    /// `false`, writing nothing, anywhere else.
    pub(crate) fn set_long_tail(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        tail: ObjRef,
        value: ObjRef,
    ) -> bool {
        let Some((_, Some((stem, ordinal, _)))) = self.find_long_tail(stem_name, at, tail) else {
            return false;
        };
        let Some(Body::Stem { tails, .. }) = self.heap.get_mut(stem).map(|object| &mut object.body)
        else {
            return false;
        };
        if !tails.set_at(ordinal, Some(value)) {
            return false;
        }
        self.stem_changed(stem);
        true
    }

    /// [`Interp::stem_get_at`], sending the hook only where `HOOK` holds.
    #[inline(always)]
    fn stem_lookup<const HOOK: bool>(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        key: &[u8],
    ) -> (ObjRef, Novalue, Option<HeldTail>) {
        let slot = self.stem_slot(stem_name, at);
        let frame = self.activation().frame;
        let stem_value = match self.variable(frame, slot) {
            Some(v) => v,
            None => {
                return (
                    self.tail_of_unused_stem::<HOOK>(stem_name, key),
                    Novalue::Unset,
                    None,
                );
            }
        };

        // `resolved` is computed, fully, before any further `self` call, so
        // the borrow on `self.heap` never has to overlap one.
        let resolved = {
            let object = self.heap.get(stem_value).expect("a live value");
            let Body::Stem {
                default,
                tails,
                exposed,
                ..
            } = &object.body
            else {
                unreachable!(
                    "a stem-named slot holds only Body::Stem, got {}",
                    body_variant_name(&object.body)
                );
            };
            if let Some(home) = exposed_home(exposed, key) {
                (self.tail_value(home, key), None)
            } else {
                match tails.lookup(key) {
                    Some((ordinal, Some(value))) => {
                        (Some(value), Some((stem_value, ordinal, tails.epoch())))
                    }
                    Some((_, None)) => (None, None), // the tombstone: absent from the default too
                    None => (*default, None),        // an untouched tail falls back to the default
                }
            }
        };

        match resolved {
            (Some(value), held) => (value, Novalue::Set, held),
            // An object exists but this key does not resolve: derive from
            // the OBJECT's own name, not the read site's -- see this
            // function's doc comment for why the two can differ.
            (None, _) => (
                self.unset_tail::<HOOK>(stem_value, key),
                Novalue::Unset,
                None,
            ),
        }
    }

    /// The value of an unset tail of `stem`, derived from the object's own
    /// name, as [`Interp::novalue_answer`] answers it where `HOOK` holds.
    #[cold]
    #[inline(never)]
    fn unset_tail<const HOOK: bool>(&mut self, stem: ObjRef, key: &[u8]) -> ObjRef {
        let object_name = {
            let object = self.heap.get(stem).expect("a live value");
            let Body::Stem { name, .. } = &object.body else {
                unreachable!("the stem a read found is a Body::Stem");
            };
            name.clone()
        };
        let derived = self.derived_tail_name(&object_name, key);
        if HOOK {
            self.novalue_answer(derived)
        } else {
            derived
        }
    }

    /// [`Interp::stem_lookup`] where the stem's slot holds no stem: the read
    /// creates the stem variable, and the read site's own spelling is all
    /// there is to derive from. The slot is found again by name, which
    /// [`Interp::stem_slot`]'s tripwire holds to the one the lookup used.
    #[cold]
    #[inline(never)]
    fn tail_of_unused_stem<const HOOK: bool>(&mut self, stem_name: &[u8], key: &[u8]) -> ObjRef {
        let slot = self.slot_of(stem_name);
        let frame = self.activation().frame;
        self.create_stem_variable(frame, slot, stem_name);
        let derived = self.derived_tail_name(stem_name, key);
        if HOOK {
            self.novalue_answer(derived)
        } else {
            derived
        }
    }

    /// Writes a tail: mutates the stem's existing object in place, or
    /// auto-vivifies one (`default: None`) if this is the first write the
    /// stem has ever seen (a tail assignment mutates, and measured,
    /// `q.1='x'` with `q.` never itself assigned still leaves `q.2`
    /// deriving its own name rather than falling back to anything).
    pub(crate) fn stem_set(&mut self, stem_name: &[u8], key: &[u8], value: ObjRef) {
        self.stem_set_at(stem_name, None, key, value);
    }

    /// [`Interp::stem_set`] with the stem's slot already in hand, which is
    /// what `CompoundName::stem_at` carries when the plan that recorded the
    /// entry assigned one. [`Interp::stem_slot`] is what `at` means here.
    pub(crate) fn stem_set_at(
        &mut self,
        stem_name: &[u8],
        at: Option<usize>,
        key: &[u8],
        value: ObjRef,
    ) {
        let slot = self.stem_slot(stem_name, at);
        let frame = self.activation().frame;
        match self.variable(frame, slot) {
            Some(stem_value) => {
                let object = self.heap.get_mut(stem_value).expect("a live value");
                let Body::Stem { tails, exposed, .. } = &mut object.body else {
                    unreachable!(
                        "a stem-named slot holds only Body::Stem, got {}",
                        body_variant_name(&object.body)
                    );
                };
                if let Some(home) = exposed_home(exposed, key) {
                    self.set_tail(home, key, Some(value));
                    return;
                }
                let before = tails.held_bytes();
                tails.set(self.hash_seed, key, Some(value));
                let after = tails.held_bytes();
                self.rehold_charged(before, after);
                self.stem_changed(stem_value);
            }
            None => {
                let mut tails = correxxt_core::Tails::new();
                tails.set(self.hash_seed, key, Some(value));
                let held = tails.held_bytes();
                let stem = self.alloc_with(
                    BehaviourId::STEM,
                    Body::Stem {
                        name: stem_name.into(),
                        default: None,
                        tails,
                        exposed: None,
                    },
                );
                self.charge_body_bytes(held);
                self.set_variable(frame, slot, stem);
            }
        }
    }

    /// Drops one tail so it reads as unset. A stem never used before is
    /// created first, as any use of a compound creates it.
    pub(crate) fn stem_drop_tail(&mut self, stem_name: &[u8], key: &[u8]) {
        self.stem_drop_tail_at(stem_name, None, key);
    }

    /// [`Interp::stem_drop_tail`] with the stem's slot already in hand, which
    /// is what `CompoundName::stem_at` carries when the plan that recorded
    /// the entry assigned one. [`Interp::stem_slot`] is what `at` means here.
    pub(crate) fn stem_drop_tail_at(&mut self, stem_name: &[u8], at: Option<usize>, key: &[u8]) {
        let slot = self.stem_slot(stem_name, at);
        let frame = self.activation().frame;
        let stem_value = match self.variable(frame, slot) {
            Some(stem_value) => stem_value,
            None => self.create_stem_variable(frame, slot, stem_name),
        };
        let object = self.heap.get(stem_value).expect("a live value");
        let Body::Stem { exposed, .. } = &object.body else {
            unreachable!(
                "a stem-named slot holds only Body::Stem, got {}",
                body_variant_name(&object.body)
            );
        };
        let home = exposed_home(exposed, key).unwrap_or(stem_value);
        self.set_tail(home, key, None);
    }

    /// `stem. = expr`: replaces the whole object and rebinds the variable.
    pub(crate) fn stem_assign(&mut self, stem_name: &[u8], value: ObjRef) {
        self.stem_assign_at(stem_name, None, value);
    }

    /// [`Interp::stem_assign`] with the stem's slot already in hand, which is
    /// what a `NodeKind::Stem` assignment target carries: the symbol whose
    /// spelling `stem_name` is was bound to that slot by `Plan::bind`.
    /// [`Interp::stem_slot`] is what `at` means here.
    pub(crate) fn stem_assign_at(&mut self, stem_name: &[u8], at: Option<usize>, value: ObjRef) {
        if self.is_stem(value) {
            let slot = self.stem_slot(stem_name, at);
            let frame = self.activation().frame;
            self.set_variable(frame, slot, value);
        } else {
            self.replace_stem(stem_name, at, Some(value));
        }
    }

    /// `drop stem.`: replaces the whole object with a fresh, empty one
    /// (`default: None`, no tails) and rebinds the variable -- the same
    /// "replace and rebind" `stem_assign` uses, with nothing to wrap.
    pub(crate) fn stem_drop(&mut self, stem_name: &[u8]) {
        // `None`: every caller reaches this from a plain string naming a
        // variable -- `drop_by_name`, which serves an already-upcased `DROP`
        // target and every word of an indirect subsidiary list alike -- and
        // has no slot to hand over.
        self.replace_stem(stem_name, None, None);
    }

    /// The shared half of `stem_assign`'s "wrap" branch and `stem_drop`:
    /// build a fresh `Body::Stem` with the given default and rebind the
    /// variable to it, leaving any old object exactly where aliases into it
    /// already point (aliases such as `r.`/`u` need the *old* object left
    /// untouched rather than mutated).
    fn replace_stem(&mut self, stem_name: &[u8], at: Option<usize>, default: Option<ObjRef>) {
        let slot = self.stem_slot(stem_name, at);
        let frame = self.activation().frame;
        let stem = self.alloc_with(
            BehaviourId::STEM,
            Body::Stem {
                name: stem_name.into(),
                default,
                tails: correxxt_core::Tails::new(),
                exposed: None,
            },
        );
        self.set_variable(frame, slot, stem);
    }

    /// What an expose does past resolving the tail: `key` of `home` (the
    /// object's stem or the caller's) becomes the same tail of the stem the
    /// running activation names `stem_name`, so one value is read and written
    /// through both. If `home` has a default, an absent tail is made in it
    /// first, holding that default.
    pub(crate) fn expose_tail(&mut self, home: ObjRef, stem_name: &[u8], key: &[u8]) {
        // The tail's own stem when `home`'s is already another's, so that
        // every exposed tail names the stem that holds the value.
        let home = match self.heap.get(home).map(|object| &object.body) {
            Some(Body::Stem { exposed, .. }) => exposed_home(exposed, key).unwrap_or(home),
            _ => home,
        };
        if let Some(Body::Stem {
            default: Some(default),
            tails,
            ..
        }) = self.heap.get_mut(home).map(|object| &mut object.body)
        {
            let before = tails.held_bytes();
            tails.insert_if_absent(self.hash_seed, key, Some(*default));
            let after = tails.held_bytes();
            self.rehold_charged(before, after);
        }
        let local = self.read_stem(stem_name);
        // `expose a. a.1`: the local stem is the object's own.
        if local == home {
            return;
        }
        if let Some(Body::Stem { tails, exposed, .. }) =
            self.heap.get_mut(local).map(|object| &mut object.body)
        {
            // Held as a tail with no value of its own, which keeps its place
            // among the stem's tails and leaves it out of `items`.
            let before = tails.held_bytes();
            tails.insert_if_absent(self.hash_seed, key, None);
            let after = tails.held_bytes();
            let seed = self.hash_seed;
            exposed
                .get_or_insert_with(|| {
                    Box::new(correxxt_core::KeyedNameMap::with_hasher(
                        correxxt_core::KeyedHasher::of(seed),
                    ))
                })
                .insert(key.to_vec(), home);
            self.rehold_charged(before, after);
        }
        self.record_exposer(home, local);
    }

    /// The stem a weak reference `cell` still reaches, if any.
    fn weak_target(&self, cell: ObjRef) -> Option<ObjRef> {
        match self.heap.peek(cell).map(|object| &object.body) {
            Some(Body::WeakRef(target)) if *target != ObjRef::NIL => Some(*target),
            _ => None,
        }
    }

    /// Notes that `local` exposes tails of `home`. Notes whose stems have been
    /// collected are dropped whenever a list, or the table, doubles.
    fn record_exposer(&mut self, home: ObjRef, local: ObjRef) {
        let cell = self.alloc_with(BehaviourId::OBJECT, Body::WeakRef(local));
        let heap = &self.heap;
        let live = |cell: &ObjRef| {
            matches!(heap.peek(*cell).map(|object| &object.body),
                Some(Body::WeakRef(target)) if *target != ObjRef::NIL)
        };
        let fresh = !self.stem_exposers.contains_key(&home);
        let cells = self.stem_exposers.entry(home).or_default();
        cells.push(cell);
        if cells.len() >= 8 && cells.len().is_power_of_two() {
            cells.retain(live);
        }
        let size = self.stem_exposers.len();
        if fresh && size >= 64 && size.is_power_of_two() {
            self.stem_exposers.retain(|_, cells| cells.iter().any(live));
        }
    }

    /// The table clear over `home`: the elements another stem exposes stay with
    /// that stem, holding what they hold now, and `home` no longer has them.
    /// Called before `home`'s tails are cleared. The exposers are reached
    /// through the exposer table, which still reaches one a returned
    /// `PROCEDURE` left as garbage until a collection, so they are read
    /// untagged.
    pub(crate) fn detach_exposed_tails(&mut self, home: ObjRef) {
        let Some(cells) = self.stem_exposers.get(&home) else {
            return;
        };
        let exposers: Vec<ObjRef> = cells
            .iter()
            .filter_map(|cell| self.weak_target(*cell))
            .filter(|local| {
                matches!(self.heap.peek(*local).map(|object| &object.body),
                    Some(Body::Stem { exposed: Some(exposed), .. })
                        if exposed.values().any(|value| *value == home))
            })
            .collect();
        let Some(cells) = self.stem_exposers.remove(&home) else {
            return;
        };
        if exposers.is_empty() {
            return;
        }
        let Some(Body::Stem {
            name,
            default,
            tails,
            ..
        }) = self.heap.get(home).map(|object| &object.body)
        else {
            return;
        };
        let body = Body::Stem {
            name: name.clone(),
            default: *default,
            tails: tails.clone(),
            exposed: None,
        };
        // The cells go back in before the allocation, which can collect.
        self.stem_exposers.insert(home, cells);
        let orphan = self.alloc_charged(BehaviourId::STEM, body);
        self.roots.activity_mut().push_temp(orphan);
        for local in exposers {
            if let Some(Body::Stem {
                exposed: Some(exposed),
                ..
            }) = self.heap.peek_mut(local).map(|object| &mut object.body)
            {
                for value in exposed.values_mut() {
                    if *value == home {
                        *value = orphan;
                    }
                }
            }
        }
        if let Some(cells) = self.stem_exposers.remove(&home) {
            self.stem_exposers.insert(orphan, cells);
        }
    }

    /// One tail of the stem object `stem` as it is answered with no activation:
    /// the tail's value, the default for a tail never held, and otherwise the
    /// stem's own name with `key` appended.
    pub(crate) fn stem_object_compound(&mut self, stem: ObjRef, key: &[u8]) -> ObjRef {
        let (resolved, name) = match self.heap.get(stem).map(|object| &object.body) {
            Some(Body::Stem { exposed, name, .. }) => {
                let home = exposed_home(exposed, key).unwrap_or(stem);
                (self.tail_value(home, key), name.clone())
            }
            _ => (None, Box::default()),
        };
        match resolved {
            Some(value) => value,
            None => self.derived_tail_name(&name, key),
        }
    }

    /// What `key` holds in `stem`, the default where the tail is absent.
    pub(crate) fn tail_value(&self, stem: ObjRef, key: &[u8]) -> Option<ObjRef> {
        match self.heap.get(stem).map(|object| &object.body) {
            Some(Body::Stem { default, tails, .. }) => match tails.get(key) {
                Some(value) => value,
                None => *default,
            },
            _ => None,
        }
    }

    /// Writes `key` of `stem`, keeping a dropped tail only if it must
    /// shadow the default.
    #[inline(always)]
    pub(crate) fn set_tail(&mut self, stem: ObjRef, key: &[u8], value: Option<ObjRef>) {
        if let Some(Body::Stem { default, tails, .. }) =
            self.heap.get_mut(stem).map(|object| &mut object.body)
        {
            let before = tails.held_bytes();
            if value.is_none() && default.is_none() {
                tails.remove(key);
            } else {
                tails.set(self.hash_seed, key, value);
            }
            let after = tails.held_bytes();
            self.rehold_charged(before, after);
            self.stem_changed(stem);
        }
    }

    /// The derived name for a tail with no value to answer: the stem's own
    /// name (which already carries its trailing period) with the key
    /// appended, e.g. `NEVER_TOUCHED.` + `5` -> `NEVER_TOUCHED.5`. Never
    /// called with an empty `key` -- a *bare* stem's derived name is the
    /// ordinary uninitialised-variable path in `read`, not this function.
    fn derived_tail_name(&mut self, stem_name: &[u8], key: &[u8]) -> ObjRef {
        let mut name = stem_name.to_vec();
        name.extend_from_slice(key);
        self.text(&name)
    }

    /// A fresh stem named `stem_name`, with no default and no tails.
    pub(crate) fn empty_stem(&mut self, stem_name: &[u8]) -> ObjRef {
        self.alloc_with(
            BehaviourId::STEM,
            Body::Stem {
                name: stem_name.into(),
                default: None,
                tails: correxxt_core::Tails::new(),
                exposed: None,
            },
        )
    }

    /// What a stem-shaped name is *worth* when `value` is assigned to it:
    /// `value` itself when it is already a stem, and otherwise a fresh stem
    /// object carrying it as the new default.
    pub(crate) fn stem_assignment_value(&mut self, stem_name: &[u8], value: ObjRef) -> ObjRef {
        if self.is_stem(value) {
            return value;
        }
        self.alloc_with(
            BehaviourId::STEM,
            Body::Stem {
                name: stem_name.into(),
                default: Some(value),
                tails: correxxt_core::Tails::new(),
                exposed: None,
            },
        )
    }

    /// Whether `value` is currently a heap `Body::Stem`, which is what
    /// `stem_assign` needs to decide "share the same object" from "wrap as
    /// my new default" (see its doc comment). `.nil` and `SmallInt` are
    /// never stems, and are rejected before the only heap lookup this makes.
    fn is_stem(&self, value: ObjRef) -> bool {
        match value.decode() {
            Decoded::Heap { .. } => matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(Body::Stem { .. })
            ),
            _ => false,
        }
    }

    /// Whether `value` is a stem named `name` holding no content: no default,
    /// and no tail that still has a value (the aliasable test, whose stem's
    /// value is its own name).
    /// ```text
    /// (nothing)                    -> referenceable   (slot is None)
    /// say q.                       -> referenceable   (read_stem vivifies an empty stem)
    /// q.1='x'; drop q.             -> referenceable   (stem_drop leaves an empty stem)
    /// q.1='x'; drop q.1            -> referenceable   (a tombstone is not content)
    /// q.1='x'; q.2='y'; drop q.1;
    ///          drop q.2            -> referenceable   (all tails tombstoned)
    /// q.1='local'                  -> 98.995
    /// q.='dflt'                    -> 98.995
    /// q.1='x'; q.2='y'; drop q.1   -> 98.995          (one live tail left)
    /// q.='dflt'; drop q.1          -> 98.995          (the default is content)
    /// q. = p.                      -> 98.995          (named P.)
    /// ```
    pub(crate) fn is_uninitialised_stem(&self, value: ObjRef, name: &[u8]) -> bool {
        match value.decode() {
            Decoded::Heap { .. } => matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(Body::Stem {
                    name: own,
                    default: None,
                    tails,
                    ..
                }) if **own == *name && tails.values().all(|tail| tail.is_none())
            ),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loaded::LoadedProgram;
    use crate::plan::{BodyKind, Plan};
    use crate::{Activation, BodyKey};
    use correxxt_num::{Form, Number};
    use correxxt_parse::{InstructionKind, NodeKind, Program, parse_program};
    use std::rc::Rc;

    #[test]
    fn dropping_distinct_tails_keeps_a_defaultless_stem_small() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let value = interp.text(b"held");
        interp.stem_set(b"S.", b"first", value);
        for at in 0..10_000 {
            let key = at.to_string();
            interp.stem_set(b"S.", key.as_bytes(), value);
            interp.stem_drop_tail(b"S.", key.as_bytes());
        }
        interp.stem_set(b"S.", b"last", value);
        let stem = interp.read_stem(b"S.");
        let Some(Body::Stem { tails, .. }) = interp.heap.get(stem).map(|object| &object.body)
        else {
            panic!("S. holds a stem");
        };
        assert_eq!(
            tails.in_order(),
            [(&b"first"[..], Some(value)), (b"last", Some(value))]
        );
        assert!(tails.slab_len() <= 4);
        assert_eq!(interp.stem_get(b"S.", b"9999").1, Novalue::Unset);
    }

    #[test]
    fn dropping_an_exposed_tail_shadows_its_homes_default() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let value = interp.text(b"default");
        interp.stem_assign(b"HOME.", value);
        let home = interp.read_stem(b"HOME.");
        interp.expose_tail(home, b"LOCAL.", b"1");
        assert_eq!(interp.stem_get(b"LOCAL.", b"1").0, value);
        interp.stem_drop_tail(b"LOCAL.", b"1");
        assert_eq!(interp.stem_get(b"LOCAL.", b"1").1, Novalue::Unset);
        assert_eq!(interp.stem_get(b"HOME.", b"1").1, Novalue::Unset);
        assert_eq!(interp.stem_get(b"HOME.", b"2").0, value);
        interp.stem_set(b"LOCAL.", b"1", value);
        assert_eq!(interp.stem_get(b"HOME.", b"1").0, value);
    }

    /// The table of a stem's exposed tails hashes the tails with the run's
    /// seed, because a program chooses the tails at run time: it lists them
    /// in an order that differs from seed to seed, where an unkeyed hash
    /// would list them alike for every seed.
    #[test]
    fn the_exposed_tails_hash_with_the_seed() {
        let order = |seed: u64| {
            let mut interp = Interp::new();
            interp.hash_seed = correxxt_core::HashSeed::from_u64(seed);
            activated(&mut interp);
            let home = interp.read_stem(b"HOME.");
            for at in 0..64 {
                interp.expose_tail(home, b"LOCAL.", at.to_string().as_bytes());
            }
            let local = interp.read_stem(b"LOCAL.");
            let Some(Body::Stem {
                exposed: Some(exposed),
                ..
            }) = interp.heap.get(local).map(|object| &object.body)
            else {
                panic!("LOCAL. holds a stem with exposed tails");
            };
            exposed.keys().cloned().collect::<Vec<Vec<u8>>>()
        };
        assert_eq!(order(1).len(), 64);
        assert_eq!(order(1), order(1));
        assert_ne!(order(1), order(2));
    }

    #[test]
    fn exposing_an_unset_tail_still_links_to_a_defaultless_stem() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let home = interp.read_stem(b"HOME.");
        interp.expose_tail(home, b"LOCAL.", b"1");
        assert_eq!(interp.stem_get(b"LOCAL.", b"1").1, Novalue::Unset);
        let value = interp.text(b"held");
        interp.stem_set(b"HOME.", b"1", value);
        assert_eq!(interp.stem_get(b"LOCAL.", b"1").0, value);
        interp.stem_drop_tail(b"LOCAL.", b"1");
        assert_eq!(interp.stem_get(b"HOME.", b"1").1, Novalue::Unset);
        interp.stem_set(b"LOCAL.", b"1", value);
        assert_eq!(interp.stem_get(b"HOME.", b"1").0, value);
    }

    /// Pushes a fresh top-level activation for `program`, the same setup
    /// `Interp::run` does inline, but stopping short of calling
    /// `run_activation` -- these tests call stem functions directly rather
    /// than through the instruction loop.
    /// Never popped: the whole `Interp` drops at the end of the test, and
    /// nothing here needs the frame released early.
    fn activate(interp: &mut Interp, program: Program) -> Rc<LoadedProgram> {
        let program = Rc::new(LoadedProgram::from(program));
        let program_id = interp.programs.insert(Rc::clone(&program));
        let plan = interp.plan_for(
            BodyKey {
                program: program_id,
                directive: None,
            },
            &program.main,
            &program.symbols,
            &program.source,
        );
        let frame = interp.roots.push_slots(plan.len());
        let id = interp.next_activation_id();
        interp.push_activation(Activation::new(
            id,
            Rc::clone(&program),
            program_id,
            plan,
            frame,
        ));
        program
    }

    /// A trivial activated program, for tests that only need `stem_get`,
    /// `stem_set`, `stem_drop_tail`, `stem_assign` and `stem_drop` -- none
    /// of which need a real `SymbolId`, only the stem's name and a key as
    /// bytes.
    fn activated(interp: &mut Interp) {
        activate(
            interp,
            parse_program(b"nop".to_vec()).expect("a trivial program parses"),
        );
    }

    /// A read that found a tail's own value answers the stem and the
    /// ordinal, and a write by that pair lands on the same tail.
    #[test]
    fn a_held_tail_is_written_by_its_ordinal() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let one = interp.text(b"one");
        let two = interp.text(b"two");
        interp.stem_set(b"T.", b"A", one);
        interp.stem_set(b"T.", b"B", one);
        let (_, _, held) = interp.stem_get_holding(b"T.", None, b"B");
        let held = held.expect("a tail with a value is held");
        assert!(interp.stem_set_held(b"T.", None, held, b"B", two));
        assert_eq!(interp.stem_get(b"T.", b"B").0, two);
        assert_eq!(interp.stem_get(b"T.", b"A").0, one);
    }

    /// A miss holds nothing: an unset tail, a tail read through the
    /// default, and a dropped tail.
    #[test]
    fn a_tail_without_its_own_value_is_not_held() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let zero = interp.text(b"0");
        assert_eq!(interp.stem_get_holding(b"T.", None, b"A").2, None);
        interp.stem_assign(b"T.", zero);
        assert_eq!(interp.stem_get_holding(b"T.", None, b"A").2, None);
        interp.stem_set(b"T.", b"A", zero);
        interp.stem_drop_tail(b"T.", b"A");
        assert_eq!(interp.stem_get_holding(b"T.", None, b"A").2, None);
    }

    /// A very long string of one letter, and the stem `T.` it is a tail of
    /// where `value` says so.
    fn long_tail(interp: &mut Interp, letter: u8, value: Option<ObjRef>) -> ObjRef {
        let bytes = vec![letter; LONG_TAIL];
        if let Some(value) = value {
            interp.stem_set(b"T.", &bytes, value);
        }
        interp.text(&bytes)
    }

    /// A very long tail is found holding what the same key finds, and is
    /// written in place of what it held.
    #[test]
    fn a_very_long_tail_is_read_and_written_where_it_lies() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let one = interp.text(b"one");
        let two = interp.text(b"two");
        let held = long_tail(&mut interp, b'A', Some(one));
        let other = long_tail(&mut interp, b'B', Some(two));
        for (tail, value) in [(held, one), (other, two), (other, two), (held, one)] {
            let (found, ordinal) = interp.find_long_tail(b"T.", None, tail).expect("found");
            assert_eq!(found, value);
            assert!(ordinal.is_some());
        }
        assert!(interp.set_long_tail(b"T.", None, held, two));
        assert_eq!(interp.stem_get(b"T.", &[b'A'; LONG_TAIL]).0, two);
        assert_eq!(interp.stem_get(b"T.", &[b'B'; LONG_TAIL]).0, two);
    }

    /// The hash kept for a very long string is not taken for the same handle's
    /// once a concatenation has appended to it, and is gone after a collection.
    #[test]
    fn the_hash_of_a_very_long_tail_is_not_kept_for_other_bytes() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let one = interp.text(b"one");
        let two = interp.text(b"two");
        let tail = long_tail(&mut interp, b'A', Some(one));
        interp.stem_set(b"T.", &[b'A'; LONG_TAIL + 1], two);
        let found = interp.find_long_tail(b"T.", None, tail);
        assert_eq!(found.map(|(value, _)| value), Some(one));
        assert!(interp.long_tail_hash.is_some());
        let letter = interp.text(b"A");
        interp.fresh_concat = tail;
        let grown = interp.concat_onto(correxxt_parse::Operator::Abuttal, tail, letter);
        assert!(matches!(grown, Ok(same) if same == tail));
        let found = interp.find_long_tail(b"T.", None, tail);
        assert_eq!(found.map(|(value, _)| value), Some(two));
        interp.collect_now();
        assert_eq!(interp.long_tail_hash, None);
    }

    /// A program finds no difference between a short tail and a very long one.
    #[test]
    fn a_program_uses_a_very_long_tail_as_any_other() {
        let outcome = crate::run_program(
            "/t.rex",
            b"do n over .array~of(3, 5000)\n\
              c = copies('x', n); s. = 0; other.c = 7\n\
              s.c = 1; s.c = s.c + 1; say s.c s.d\n\
              c = c || 'y'; say s.c; s.c = 5\n\
              c = left(c, n); say s.c other.c symbol('OTHER.C')\n\
              call inner; say s.c\n\
              t = .tail~new(c); say s.t; s.t = 8; say s.c\n\
              drop s.c; say (s.c == 'S.'c)\n\
              call unset\n\
              end\n\
              exit\n\
              inner: procedure expose s. c; s.c = s.c * 3; return\n\
              unset: procedure expose c; signal on novalue; say other.c; return\n\
              novalue: say condition('D') == 'OTHER.'c; return\n\
              ::class tail\n\
              ::method init; expose text; use arg text\n\
              ::method makeString; expose text; return text\n"
                .to_vec(),
            crate::Invocation::none(),
        );
        let printed = String::from_utf8_lossy(&outcome.stdout);
        eprintln!("{printed} {}", String::from_utf8_lossy(&outcome.stderr));
        assert_eq!(outcome.exit_code, 0);
        let lines: Vec<&str> = printed.lines().collect();
        let (short, long) = lines.split_at(lines.len() / 2);
        assert_eq!(short, long);
        assert_eq!(short, ["2 0", "0", "2 7 VAR", "6", "6", "8", "1", "1"]);
    }

    /// Where a very long tail has no value of its own, the lookup answers the
    /// stem's default or leaves the tail to the lookup by key, and the write is
    /// left to the write by key.
    #[test]
    fn a_very_long_tail_without_its_own_value_is_left_to_its_key() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let zero = interp.text(b"0");
        let one = interp.text(b"one");
        let tail = long_tail(&mut interp, b'A', None);
        // No stem at all, and a stem with neither the tail nor a default.
        assert_eq!(interp.find_long_tail(b"T.", None, tail), None);
        interp.stem_set(b"T.", b"B", one);
        assert_eq!(interp.find_long_tail(b"T.", None, tail), None);
        assert!(!interp.set_long_tail(b"T.", None, tail, one));
        // The default, and a dropped tail that hides it.
        interp.stem_assign(b"T.", zero);
        interp.stem_set(b"T.", b"B", one);
        assert_eq!(interp.find_long_tail(b"T.", None, tail), Some((zero, None)));
        assert!(!interp.set_long_tail(b"T.", None, tail, one));
        interp.stem_set(b"T.", &[b'A'; LONG_TAIL], one);
        interp.stem_drop_tail(b"T.", &[b'A'; LONG_TAIL]);
        assert_eq!(interp.find_long_tail(b"T.", None, tail), None);
        assert!(!interp.set_long_tail(b"T.", None, tail, one));
        assert_eq!(interp.stem_get(b"T.", &[b'A'; LONG_TAIL]).1, Novalue::Unset);
    }

    /// The write by ordinal refuses, writing nothing, where the pair no
    /// longer names the tail: the stem variable holds another stem, the
    /// tail was dropped, or the stem was emptied in place.
    #[test]
    fn a_held_tail_that_changed_is_not_written_by_its_ordinal() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let one = interp.text(b"one");
        let two = interp.text(b"two");

        interp.stem_set(b"T.", b"A", one);
        let held = interp.stem_get_holding(b"T.", None, b"A").2.expect("held");
        interp.stem_assign(b"T.", one);
        assert!(!interp.stem_set_held(b"T.", None, held, b"A", two));
        assert_eq!(interp.stem_get(b"T.", b"A").0, one);

        interp.stem_set(b"T.", b"A", one);
        let held = interp.stem_get_holding(b"T.", None, b"A").2.expect("held");
        interp.stem_drop_tail(b"T.", b"A");
        assert!(!interp.stem_set_held(b"T.", None, held, b"A", two));
        assert_eq!(interp.stem_get(b"T.", b"A").1, Novalue::Unset);

        interp.stem_set(b"T.", b"A", one);
        let held = interp.stem_get_holding(b"T.", None, b"A").2.expect("held");
        let stem = held.0;
        if let Some(Body::Stem { tails, .. }) = interp.heap.get_mut(stem).map(|o| &mut o.body) {
            tails.clear();
        }
        assert!(!interp.stem_set_held(b"T.", None, held, b"A", two));
    }

    /// The write by ordinal refuses, writing nothing, where the stem was
    /// emptied in place since the read and another tail was assigned at the
    /// held ordinal.
    #[test]
    fn a_held_tail_is_not_written_after_a_clear_reused_its_ordinal() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let one = interp.text(b"one");
        let two = interp.text(b"two");
        interp.stem_set(b"T.", b"A", one);
        let held = interp.stem_get_holding(b"T.", None, b"A").2.expect("held");
        let stem = held.0;
        if let Some(Body::Stem { tails, .. }) = interp.heap.get_mut(stem).map(|o| &mut o.body) {
            tails.clear();
        }
        // B is the first tail after the clear, so it takes A's held ordinal.
        interp.stem_set(b"T.", b"B", one);
        assert!(!interp.stem_set_held(b"T.", None, held, b"A", two));
        assert_eq!(interp.stem_get(b"T.", b"B").0, one);
        assert_eq!(interp.stem_get(b"T.", b"A").1, Novalue::Unset);
    }

    /// The write by ordinal refuses, writing nothing, where the stem's tails
    /// were renumbered since the read: a compaction between them may have
    /// moved another tail to the held ordinal.
    #[test]
    fn a_held_tail_is_not_written_after_compaction() {
        let mut interp = Interp::new();
        activated(&mut interp);
        let one = interp.text(b"one");
        let two = interp.text(b"two");
        let others: [&[u8]; 5] = [b"B", b"C", b"D", b"E", b"F"];
        interp.stem_set(b"T.", b"B", one);
        interp.stem_set(b"T.", b"A", one);
        for other in &others[1..] {
            interp.stem_set(b"T.", other, one);
        }
        let held = interp.stem_get_holding(b"T.", None, b"A").2.expect("held");
        let stem = held.0;
        let epoch = |interp: &Interp| match interp.heap.get(stem).map(|o| &o.body) {
            Some(Body::Stem { tails, .. }) => tails.epoch(),
            _ => unreachable!("T. is a stem"),
        };
        let before = epoch(&interp);
        // B, ahead of A, goes to the end and leaves a hole, so the compaction
        // moves A down and some other tail onto A's held ordinal.
        let mut cycles = 0;
        while epoch(&interp) == before {
            interp.stem_drop_tail(b"T.", b"B");
            interp.stem_set(b"T.", b"B", one);
            cycles += 1;
            assert!(cycles < 1_000, "no compaction after {cycles} cycles");
        }
        assert!(!interp.stem_set_held(b"T.", None, held, b"A", two));
        assert_eq!(interp.stem_get(b"T.", b"A").0, one);
        for other in others {
            assert_eq!(interp.stem_get(b"T.", other).0, one);
        }
    }

    /// Parses `text` (one `SAY` of a compound expression) and returns its
    /// `Compound` `SymbolId`, with no activation pushed -- for a test that
    /// needs a second compound's `SymbolId` while keeping the *first*
    /// activation (and its frame, where a piece variable's value lives) on
    /// top, rather than shadowing it with a fresh, empty one.
    fn parse_compound(text: &[u8]) -> (Program, SymbolId) {
        let program = parse_program(text.to_vec()).expect("test program parses");
        let id = match &program.main.instructions[0].kind {
            InstructionKind::Say {
                expression: Some(expr),
            } => match program.main.exprs.node(*expr).kind() {
                NodeKind::Compound(id) => *id,
                other => panic!("expected a compound expression, got {other:?}"),
            },
            other => panic!("expected a SAY with an expression, got {other:?}"),
        };
        (program, id)
    }

    /// `parse_compound`, activated: for a test that only ever needs one
    /// compound expression and is happy for its program to also be the
    /// activation's own.
    fn compound_id(interp: &mut Interp, text: &[u8]) -> (Rc<LoadedProgram>, SymbolId) {
        let (program, id) = parse_compound(text);
        (activate(interp, program), id)
    }

    // The seven transcripts, each encoded as an expected transcript.

    #[test]
    fn a_dropped_tail_is_a_tombstone_that_does_not_take_the_default() {
        // u. = 'd' ; u.1 = 'one' ; drop u.1 ; say u.1 -> U.1 ; say u.2 -> d
        let mut interp = Interp::new();
        activated(&mut interp);

        let d = interp.text(b"d");
        interp.stem_assign(b"U.", d);
        let one = interp.text(b"one");
        interp.stem_set(b"U.", b"1", one);
        interp.stem_drop_tail(b"U.", b"1");

        let u1 = interp.stem_get(b"U.", b"1").0;
        assert_eq!(&*interp.to_text(u1), b"U.1");
        let u2 = interp.stem_get(b"U.", b"2").0;
        assert_eq!(&*interp.to_text(u2), b"d");
    }

    #[test]
    fn bare_stem_assignment_shares_the_object_when_the_value_is_already_a_stem() {
        // a. = 1 ; b. = a. ; a.1 = 2 ; say b.1 -> 2
        // a. = 9 (afterward) ; say b. -> 1 ; say b.1 -> 2  (b. keeps the OLD object)
        let mut interp = Interp::new();
        activated(&mut interp);

        let one = interp.number(Number::parse("1").unwrap(), 9, Form::Scientific);
        interp.stem_assign(b"A.", one);
        let a_value = interp.read_stem(b"A.");
        interp.stem_assign(b"B.", a_value);

        let two = interp.number(Number::parse("2").unwrap(), 9, Form::Scientific);
        interp.stem_set(b"A.", b"1", two);

        let b1 = interp.stem_get(b"B.", b"1").0;
        assert_eq!(&*interp.to_text(b1), b"2");

        let nine = interp.number(Number::parse("9").unwrap(), 9, Form::Scientific);
        interp.stem_assign(b"A.", nine);

        let b_bare = interp.read_stem(b"B.");
        assert_eq!(&*interp.to_text(b_bare), b"1");
        let b1_again = interp.stem_get(b"B.", b"1").0;
        assert_eq!(&*interp.to_text(b1_again), b"2");
    }

    #[test]
    fn dropping_the_whole_stem_leaves_an_old_alias_intact() {
        // r. = 'rd' ; u = r. ; drop r. ; say u -> rd
        let mut interp = Interp::new();
        activated(&mut interp);

        let rd = interp.text(b"rd");
        interp.stem_assign(b"R.", rd);
        let r_value = interp.read_stem(b"R.");
        // `u = r.`: an ordinary simple-variable assignment, aliasing whatever
        // `r.`'s slot currently holds -- no stem function involved, because
        // the target is not a stem.
        let u_slot = interp.slot_of(b"U");
        let frame = interp.activation().frame;
        interp.roots.set_frame_slot(frame, u_slot, r_value);

        interp.stem_drop(b"R.");

        let u_value = interp.roots.frame_slot(frame, u_slot).expect("u was set");
        assert_eq!(&*interp.to_text(u_value), b"rd");
    }

    #[test]
    fn reassigning_the_whole_stem_leaves_an_old_alias_intact() {
        // s. = 'def' ; t = s. ; s. = 'other' ; say t -> def
        let mut interp = Interp::new();
        activated(&mut interp);

        let def = interp.text(b"def");
        interp.stem_assign(b"S.", def);
        let s_value = interp.read_stem(b"S.");
        let t_slot = interp.slot_of(b"T");
        let frame = interp.activation().frame;
        interp.roots.set_frame_slot(frame, t_slot, s_value);

        let other = interp.text(b"other");
        interp.stem_assign(b"S.", other);

        let t_value = interp.roots.frame_slot(frame, t_slot).expect("t was set");
        assert_eq!(&*interp.to_text(t_value), b"def");
    }

    #[test]
    fn an_untouched_stem_derives_its_own_name_with_the_period() {
        // say q. -> Q.
        let mut interp = Interp::new();
        activated(&mut interp);
        let q = interp.read_stem(b"Q.");
        assert_eq!(&*interp.to_text(q), b"Q.");
    }

    #[test]
    fn reading_an_untouched_stem_auto_vivifies_a_shared_object() {
        // b. = a. (a. never touched) ; a.1 = 5 ; say b.1 -> 5 ; say b.7 -> A.7
        let mut interp = Interp::new();
        activated(&mut interp);

        let a_value = interp.read_stem(b"A.");
        interp.stem_assign(b"B.", a_value);

        let five = interp.number(Number::parse("5").unwrap(), 9, Form::Scientific);
        interp.stem_set(b"A.", b"1", five);

        let b1 = interp.stem_get(b"B.", b"1").0;
        assert_eq!(&*interp.to_text(b1), b"5");
        let b7 = interp.stem_get(b"B.", b"7").0;
        assert_eq!(&*interp.to_text(b7), b"A.7");
    }

    #[test]
    fn an_unset_tail_piece_variable_still_derives_its_own_name_not_a_stem() {
        // i = (unset) ; v.i = 'x' ; say v.I -> x (measured: `I` is v.'s
        // upcased own spelling, exactly what an uninitialised simple
        // variable derives -- never a stem object, since a tail piece is
        // always a plain variable, `compound_parts`/`Tail::Variable`'s own
        // contract). `read_by_name` -- not `read_stem` -- is what
        // `tail_key` calls for a piece, and this pins that it still takes
        // the plain, non-vivifying path after F4 split the two functions
        // apart: a mutation that merged them back into one auto-vivifying
        // function would make `i`'s unset read allocate a `Body::Stem`
        // named `I` instead of deriving the text `I`, which this test
        // cannot observe going wrong through rendering alone -- so it
        // additionally checks that no slot was bound for `I` at all.
        let mut interp = Interp::new();
        let (program, id) = compound_id(&mut interp, b"say v.i");

        let plan = Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            BodyKind::Plain,
        );
        let code = crate::planned_code(&program, &plan);
        let key = interp
            .tail_key(&code, id)
            .expect("the tail pieces are strings");
        assert_eq!(key, b"I");

        let x = interp.text(b"x");
        interp.stem_set(b"V.", &key, x);
        let v_i = interp.stem_get(b"V.", b"I").0;
        assert_eq!(&*interp.to_text(v_i), b"x");

        let i_slot = interp.slot_of(b"I");
        let frame = interp.activation().frame;
        assert!(
            interp.roots.frame_slot(frame, i_slot).is_none(),
            "an unset tail piece must not bind anything into its own slot"
        );
    }

    #[test]
    fn tail_keys_are_verbatim_and_case_sensitive() {
        // i = 'abc' ; v.i = 'val' ; say v.i v.ABC -> val V.ABC
        let mut interp = Interp::new();
        let (program, id) = compound_id(&mut interp, b"say v.i");
        let abc = interp.text(b"abc");
        let i_slot = interp.slot_of(b"I");
        let frame = interp.activation().frame;
        interp.roots.set_frame_slot(frame, i_slot, abc);

        let plan = Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            BodyKind::Plain,
        );
        let code = crate::planned_code(&program, &plan);
        let key = interp
            .tail_key(&code, id)
            .expect("the tail pieces are strings");
        assert_eq!(key, b"abc");

        let val = interp.text(b"val");
        interp.stem_set(b"V.", &key, val);

        let v_i = interp.stem_get(b"V.", &key).0;
        assert_eq!(&*interp.to_text(v_i), b"val");
        // The literal piece "ABC" stands for itself, verbatim -- a
        // different key from the resolved "abc", so this is genuinely a
        // different tail, not a case-insensitive hit on the same one.
        let v_abc = interp.stem_get(b"V.", b"ABC").0;
        assert_eq!(&*interp.to_text(v_abc), b"V.ABC");
    }

    #[test]
    fn a_multi_level_tail_joins_its_pieces_with_a_period() {
        // i = 1 ; j = 2 ; a.i.j = 'deep' ; say a.1.2 -> deep
        let mut interp = Interp::new();
        let (program, id) = compound_id(&mut interp, b"say a.i.j");

        let one = interp.text(b"1");
        let two = interp.text(b"2");
        let frame = interp.activation().frame;
        let i_slot = interp.slot_of(b"I");
        interp.roots.set_frame_slot(frame, i_slot, one);
        let j_slot = interp.slot_of(b"J");
        interp.roots.set_frame_slot(frame, j_slot, two);

        let plan = Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            BodyKind::Plain,
        );
        let code = crate::planned_code(&program, &plan);
        let key = interp
            .tail_key(&code, id)
            .expect("the tail pieces are strings");
        assert_eq!(key, b"1.2");

        let deep = interp.text(b"deep");
        interp.stem_set(b"A.", &key, deep);

        // The discriminating check: `a.1.2` (a literal key, resolved through
        // the SAME `tail_key` machinery on a second compound expression)
        // must land on the identical key `a.i.j` did, not a tuple of pieces.
        // Parsed only, not activated: activating a second program would push
        // a second frame, shadowing the one `i`/`j` were just bound in.
        let (program2, id2) = parse_compound(b"say a.1.2");
        let plan2 = Plan::build(
            &program2.main,
            &program2.symbols,
            Some(&program2.source),
            BodyKind::Plain,
        );
        let code2 = crate::planned_code(&program2, &plan2);
        let key2 = interp
            .tail_key(&code2, id2)
            .expect("the tail pieces are strings");
        assert_eq!(key2, key);

        let value = interp.stem_get(b"A.", &key2).0;
        assert_eq!(&*interp.to_text(value), b"deep");
    }

    #[test]
    fn a_tail_on_a_completely_untouched_stem_derives_its_name() {
        // say never_touched.5 -> NEVER_TOUCHED.5
        let mut interp = Interp::new();
        activated(&mut interp);
        let value = interp.stem_get(b"NEVER_TOUCHED.", b"5").0;
        assert_eq!(&*interp.to_text(value), b"NEVER_TOUCHED.5");
    }
}
