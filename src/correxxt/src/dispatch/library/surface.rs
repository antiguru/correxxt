//! The [`Surface`] an extension's callbacks reach this interpreter through.

use correxxt_cast::CastFrom;
use std::borrow::Cow;

use correxxt_api::callbacks::{BufferKind, Surface};
use correxxt_api::layout::{POINTER, RexxObjectPtr};
use correxxt_api::redirect::{Taken, Written};
use correxxt_api::values::Numeric;
use correxxt_core::{
    BehaviourId, Body, BufferState, Bytes, Decoded, HeldBytes, NativeState, ObjRef, ScopePools,
    VarRef, VarRefHome,
};

use super::super::hash;
use super::is_environment_symbol;
use crate::Novalue;
use crate::builtin::datatype::{SymbolKind, classify};

use crate::error::{Raised, displayable};
use crate::plan::Package;
use crate::redirect::joined_lines;
use crate::{Failure, Interp};

impl Surface for Interp {
    fn clear_condition(&mut self) {
        // A refusal is not a Rexx condition, so clearing does not take it
        // back: the end of the run reports it whether or not the host cleared
        // it. A message an attached thread sent had its refusal kept when it
        // was held, so only the frames that were not kept then are kept now.
        let kept_when_held = self.activity.attached && self.activity.native_handles.len() == 1;
        if !kept_when_held && let Some(Failure::Loud(loud)) = &self.native_frame().raised {
            let loud = loud.clone();
            self.keep_late_failure(Failure::Loud(loud));
        }
        let frame = self.native_frame_mut();
        frame.raised = None;
        frame.additional = None;
        frame.result = None;
        frame.condition = None;
        frame.rc = None;
        frame.entries = None;
        frame.callee = false;
        frame.levels = None;
    }

    fn new_array(&mut self, items: &[Option<ObjRef>]) -> ObjRef {
        self.alloc_charged(
            BehaviourId::ARRAY,
            Body::Array {
                dimensions: None,
                slots: items.to_vec().into(),
            },
        )
    }

    fn raise_exception(&mut self, number: usize, substitutions: Option<ObjRef>) {
        // Each item's name, the default name where that raises, and
        // nothing for an empty slot, which is what message substitution does.
        let items = substitutions
            .and_then(|array| self.array_slots_of(array))
            .unwrap_or_default();
        let texts: Vec<Vec<u8>> = items
            .into_iter()
            .map(|item| {
                item.map(|object| self.native_found(object))
                    .unwrap_or_default()
            })
            .collect();
        let raised = crate::run::raised_for_code(u64::cast_from(number), texts);
        // An unknown code raises 98.941, whose one substitution is the code.
        let additional = if raised.number == 98 && raised.sub == 941 && number != 98_941 {
            None
        } else {
            substitutions
        };
        let frame = self.native_frame_mut();
        frame.raised = Some(raised.into());
        frame.additional = additional;
        frame.result = None;
        frame.condition = None;
        frame.rc = None;
        frame.entries = None;
        frame.callee = false;
        frame.levels = None;
    }

    fn raise_condition(
        &mut self,
        name: &[u8],
        description: Option<ObjRef>,
        additional: Option<ObjRef>,
        result: Option<ObjRef>,
    ) {
        let name = name.to_ascii_uppercase();
        // `RaiseCondition` has no error number to give a `SYNTAX` condition
        // (`r[native.calls.condition.syntax]`).
        if name == b"SYNTAX" {
            self.hold_raised(Raised::raise_condition_syntax(), None, None, None);
            return;
        }
        let description = description.map(|text| self.unsent_string_value_text(text));
        // The condition carries no return code (`r[instr.catch.code]`).
        let code = crate::ir::drive::RaisedCode::None;
        let keep: Vec<ObjRef> = [additional, result].into_iter().flatten().collect();
        match self.options_escalation(&name, description.as_deref(), result, code, &keep) {
            Ok(None) => {}
            Ok(Some(escalated)) => {
                self.hold_raised(escalated, None, None, None);
                return;
            }
            Err(failure) => {
                self.hold_native_condition(failure);
                return;
            }
        }
        let raised = Raised {
            description,
            ..Raised::condition(Cow::Owned(String::from_utf8_lossy(&name).into_owned()))
        };
        self.hold_raised(raised, additional, result, None);
    }

    fn has_condition(&mut self) -> bool {
        self.native_frame().raised.is_some()
    }

    fn condition_object(&mut self) -> Option<ObjRef> {
        let frame = self.native_frame();
        if let Some(object) = frame.condition {
            return Some(object);
        }
        let Some(Failure::Raised(raised)) = &frame.raised else {
            return None;
        };
        let (raised, additional, result) = (raised.clone(), frame.additional, frame.result);
        let levels = frame.levels.clone();
        // The frame keeps its `RC` object for the condition object the caller
        // builds once the call returns (`r[native.calls.condition-object]`).
        let (rc, entries) = (frame.rc, frame.entries);
        self.activity.pending_additional = additional;
        self.activity.pending_result = result;
        self.activity.pending_rc = rc;
        self.activity.pending_entries = entries;
        let object = self
            .build_native_condition_object(&raised, levels.as_ref())
            .ok()?;
        self.native_frame_mut().condition = Some(object);
        Some(object)
    }

    fn display_condition(&mut self) -> isize {
        let Some(object) = self.condition_object() else {
            return 0;
        };
        let condition = self.condition_entry(object, b"CONDITION");
        if condition
            .map(|name| self.unsent_string_value_text(name))
            .as_deref()
            != Some(b"SYNTAX")
        {
            return 0;
        }
        let report = self.condition_report(object);
        self.write_trace_report(&report);
        // The error number divided by 1000, where `RC` is not a number.
        self.condition_entry(object, b"RC")
            .and_then(|rc| {
                std::str::from_utf8(&self.unsent_string_value_text(rc))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            })
            .unwrap_or(49)
    }

    fn directory_entry(&mut self, directory: ObjRef, name: &[u8]) -> Option<ObjRef> {
        let index = self.text(name);
        self.roots.activity_mut().push_temp(index);
        let caller = self.caller();
        match self.send_message(directory, b"AT", None, &[Some(index)], caller) {
            Ok(answer) => answer.filter(|answer| *answer != ObjRef::NIL),
            // A directory that cannot be read, as one whose `init` has not
            // reached the collection class's own, raises its error in the
            // caller (r[class.collection.init.early]).
            Err(failure) => {
                self.hold_native_condition(failure);
                None
            }
        }
    }

    fn request_string(&mut self, object: ObjRef) -> Option<ObjRef> {
        let string = match self.required_string_value(object) {
            Ok(string) => string,
            Err(failure) => {
                self.hold_native_condition(failure);
                return None;
            }
        };
        if self.string_bytes_of(string) {
            return Some(string);
        }
        let bytes = self.to_text(string).into_owned();
        let string = self.text(&bytes);
        self.roots.activity_mut().push_temp(string);
        Some(string)
    }

    fn is_of_class(&mut self, object: ObjRef, id: &str) -> bool {
        let Some(class) = self.native_class(id) else {
            return false;
        };
        self.class_of_value(object) == Some(class)
    }

    fn is_instance(&mut self, object: ObjRef, id: &str) -> bool {
        self.native_class(id)
            .is_some_and(|class| self.receiver_has_scope(object, class))
    }

    fn is_string(&mut self, object: ObjRef) -> bool {
        // r[native.calls.isstring]: an instance of String itself, whatever
        // holds it, a number an operator made included (Deviation 173).
        self.is_of_class(object, "String")
    }

    fn new_raw_string(&mut self, length: usize) -> Option<ObjRef> {
        // A length past the heap limit (r[env.invocation.heap-limit.raise]), or
        // one the system can't allocate, fails the call rather than the
        // process.
        self.admit_bytes(length).ok()?;
        let mut zeros = Vec::new();
        zeros.try_reserve_exact(length).ok()?;
        zeros.resize(length, 0);
        let string = self.alloc_with(
            BehaviourId::STRING,
            Body::Text {
                bytes: Bytes::from_vec(zeros),
                num: None,
            },
        );
        self.roots.activity_mut().push_temp(string);
        self.charge_text(length);
        Some(string)
    }

    fn finish_string(&mut self, string: ObjRef, made: &[u8], length: usize) {
        if let Some(body) = self.heap.get_mut(string).map(|held| &mut held.body) {
            let before = body.held_bytes();
            if let Body::Text { bytes, num } = body {
                *bytes = Bytes::from_slice(&made[..length]);
                *num = None;
            }
            let after = body.held_bytes();
            self.heap.rehold_body_bytes(before, after);
        }
        // Rewritten where it lies, as string data is: a call may hold the
        // address `StringData` answered for the unfinished string. Every byte
        // made is copied and the terminator at the made length stays, as
        // finishing sets only the length.
        match self.kept_strings.get_mut(&string) {
            Some(kept) if made.len() < kept.len() => {
                kept[..made.len()].copy_from_slice(made);
            }
            _ => {
                self.kept_strings.remove(&string);
            }
        }
    }

    fn new_buffer(&mut self, length: usize) -> Option<ObjRef> {
        // A size past the heap limit (r[env.invocation.heap-limit.raise]), or
        // one the system can't allocate, fails the call rather than the
        // process.
        self.admit_bytes(length).ok()?;
        let buffer = self.native_state_instance("Buffer", NativeState::try_zeroed(length)?);
        // The bytes count toward the next collection and are held until the
        // buffer is swept; a native `Buffer` never grows.
        self.charge_growth(length);
        Some(buffer)
    }

    fn buffer_data(&mut self, buffer: ObjRef) -> Option<(POINTER, usize)> {
        let state = self.native_state_mut(buffer)?;
        let length = state.data()?.len();
        Some((state.data_address()?, length))
    }

    fn new_mutable_buffer(&mut self, capacity: usize) -> Option<ObjRef> {
        // An allocation this large, or one past the heap limit
        // (r[env.invocation.heap-limit.raise]), fails the call, as
        // it does for a `.Buffer`: a buffer that reported room it doesn't have
        // would let the extension write past it.
        self.admit_bytes(capacity).ok()?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(capacity).ok()?;
        let buffer = self.native_state_instance(
            "MutableBuffer",
            NativeState::Buffer(BufferState {
                bytes: bytes.into(),
                capacity,
                default_size: capacity,
            }),
        );
        self.charge_growth(capacity);
        Some(buffer)
    }

    fn mutable_buffer(&mut self, buffer: ObjRef) -> Option<(POINTER, usize, usize)> {
        let state = self.lent_buffer(buffer)?;
        let before = state.capacity;
        let (address, capacity) = state.writable();
        let length = state.bytes.len();
        // A failed reservation drops the capacity to what the storage holds.
        self.heap.rehold_body_bytes(before, capacity);
        Some((address.cast(), length, capacity))
    }

    fn set_mutable_buffer_length(&mut self, buffer: ObjRef, length: usize) -> Option<usize> {
        let state = self.buffer_mut(buffer)?;
        // Capped at the capacity, and padded with NULs where it grows.
        let length = length.min(state.capacity);
        state.bytes.resize(length, 0);
        Some(length)
    }

    fn set_mutable_buffer_capacity(&mut self, buffer: ObjRef, capacity: usize) -> Option<POINTER> {
        // A capacity past the heap limit, or room that can't be reserved, fails
        // the call and leaves the buffer as it was.
        self.admit_bytes(capacity).ok()?;
        let state = self.lent_buffer(buffer)?;
        // The capacity change, which asks for room for the difference over the
        // length.
        let grown = state.set_capacity(capacity).ok()?;
        let reserved = state.capacity;
        let address = state.writable().0.cast();
        let shrunk = reserved - state.capacity;
        let room = state.capacity;
        self.charge_growth(grown);
        // A failed reservation drops the capacity to what the storage holds,
        // which fails the call where that is less than was asked for: a copy's
        // storage holds only its contents until it is lent.
        self.heap.release_body_bytes(shrunk);
        (room >= capacity).then_some(address)
    }

    fn object_cself(&mut self, object: ObjRef, scope: Option<ObjRef>) -> Option<POINTER> {
        let owner = self.pool_owner(object).ok()?;
        let held = match scope {
            None => self.pools_of(owner)?.find(b"CSELF"),
            Some(mut scope) => loop {
                if scope == ObjRef::NIL {
                    break None;
                }
                if let Some(held) = self
                    .pools_of(owner)
                    .and_then(|pools| pools.get(scope, b"CSELF"))
                {
                    break Some(held);
                }
                scope = self.super_scope_of(object, scope)?;
            },
        }?;
        let state = self.native_state_mut(held)?;
        state.pointer().or_else(|| state.data_address())
    }

    fn send(
        &mut self,
        receiver: ObjRef,
        name: &[u8],
        scope: Option<ObjRef>,
        arguments: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, ()> {
        let mut caller = self.caller();
        // The API send is issued by the top native frame. In particular, a
        // native method can call a private method of its own receiver even
        // when its Rexx caller has no receiver or a different one.
        if let Some(frame) = self.activity.native_handles.last() {
            caller.receiver = frame.method.then_some(frame.receiver);
        }
        // A scope that the receiver's classes don't include is refused, as for
        // `~name:scope`, before the search.
        let answered = match self.validate_scope_override(receiver, scope) {
            Ok(()) => self.send_message(receiver, name, scope, arguments, caller),
            Err(refused) => Err(refused),
        };
        self.sent(answered)
    }

    fn write_redirected(&mut self, error: bool, line: &[u8]) -> Written {
        let Some(io) = self.native_frame().redirection.clone() else {
            return Written::Kept;
        };
        let failure = match io.write_now(self, error, vec![line.to_vec()]) {
            Ok(kept) if kept.is_empty() => return Written::Taken,
            Ok(_) => return Written::Kept,
            Err(failure) => failure,
        };
        match self.hold_redirected(failure) {
            true => Written::Trapped,
            false => Written::Raised,
        }
    }

    fn read_redirected(&mut self, rest: bool) -> Taken {
        let Some(io) = self.native_frame().redirection.clone() else {
            return Taken::Nothing;
        };
        let read = match rest {
            false => io.read_line(self),
            true => io.read_rest(self).map(|read| {
                let read = read?;
                if let Some(raised) = read.raised {
                    self.hold_native_condition(raised);
                }
                Some(joined_lines(&read.lines))
            }),
        };
        match read {
            Ok(Some(text)) => Taken::Text(text),
            Ok(None) => Taken::Nothing,
            Err(failure) => match self.hold_redirected(failure) {
                true => Taken::Trapped,
                false => Taken::Nothing,
            },
        }
    }

    fn send_own(
        &mut self,
        receiver: ObjRef,
        id: &str,
        name: &[u8],
        arguments: &[Option<ObjRef>],
    ) -> Option<Result<Option<ObjRef>, ()>> {
        let class = self.native_class(id)?;
        if !self.receiver_has_scope(receiver, class) {
            return None;
        }
        // A search that starts at a class finds that class's method ahead of
        // a method of the same name a more derived class defines
        // (r[class.methods.scoped]). Starting at the most derived class of
        // the library run through `class` keeps a library subclass's own
        // methods, such as those of the supplier a stream answers, which
        // `class`'s methods would find uninitialised.
        let start = self.library_scope_through(receiver, class);
        let caller = self.caller();
        let answered = self.send_past_own(receiver, name, start, arguments, caller);
        Some(self.sent(answered))
    }

    fn store_get(&mut self, table: ObjRef, index: &[u8]) -> Option<Result<Option<ObjRef>, ()>> {
        if !hash::owns(self, table) {
            return None;
        }
        let index = self.text(index);
        self.roots.activity_mut().push_temp(index);
        let answered = hash::store_get(self, table, index);
        Some(self.served(answered))
    }

    fn store_put(
        &mut self,
        table: ObjRef,
        index: &[u8],
        item: Option<ObjRef>,
    ) -> Option<Result<(), ()>> {
        if !hash::owns(self, table) {
            return None;
        }
        let put = match item {
            Some(item) => hash::native_put(self, table, index, item),
            None => Err(Raised::missing_named_argument("item").into()),
        };
        match put {
            Ok(()) => Some(Ok(())),
            Err(failure) => {
                self.hold_native_condition(failure);
                Some(Err(()))
            }
        }
    }

    fn store_remove(&mut self, table: ObjRef, index: &[u8]) -> Option<Result<Option<ObjRef>, ()>> {
        if !hash::owns(self, table) {
            return None;
        }
        let index = self.text(index);
        self.roots.activity_mut().push_temp(index);
        let answered = hash::store_remove(self, table, index);
        Some(self.served(answered))
    }

    fn class_object(&mut self, id: &str) -> Option<ObjRef> {
        self.native_class(id)
    }

    fn context_variable(&mut self, name: &[u8]) -> Option<ObjRef> {
        if self.native_callerless() {
            return None;
        }
        let upper = name.to_ascii_uppercase();
        match classify(&upper) {
            SymbolKind::Bad => None,
            // An environment symbol names no variable.
            SymbolKind::Literal if is_environment_symbol(&upper) => None,
            // A constant symbol is its own value.
            SymbolKind::Numeric | SymbolKind::Literal => Some(self.text(&upper)),
            SymbolKind::LiteralDot => self.dot_variable(&upper).ok(),
            SymbolKind::Name => {
                let slot = self.slot_of(&upper);
                let frame = self.activation().frame;
                self.variable(frame, slot)
            }
            SymbolKind::Stem => Some(self.read_stem(&upper)),
            SymbolKind::CompoundName => {
                let (stem, key) = self.compound_parts(&upper);
                match self.stem_get(&stem, &key) {
                    (value, Novalue::Set) => Some(value),
                    _ => None,
                }
            }
        }
    }

    fn set_context_variable(&mut self, name: &[u8], value: ObjRef) {
        if self.native_callerless() {
            return;
        }
        let upper = name.to_ascii_uppercase();
        match classify(&upper) {
            SymbolKind::Name => {
                let slot = self.slot_of(&upper);
                let frame = self.activation().frame;
                self.set_variable(frame, slot, value);
            }
            SymbolKind::Stem => self.stem_assign(&upper, value),
            SymbolKind::CompoundName => {
                let (stem, key) = self.compound_parts(&upper);
                self.stem_set(&stem, &key, value);
            }
            _ => {}
        }
    }

    fn drop_context_variable(&mut self, name: &[u8]) {
        if self.native_callerless() {
            return;
        }
        let upper = name.to_ascii_uppercase();
        match classify(&upper) {
            SymbolKind::Name => {
                let slot = self.slot_of(&upper);
                let frame = self.activation().frame;
                self.clear_variable(frame, slot);
            }
            SymbolKind::Stem => self.stem_drop(&upper),
            SymbolKind::CompoundName => {
                let (stem, key) = self.compound_parts(&upper);
                self.stem_drop_tail(&stem, &key);
            }
            _ => {}
        }
    }

    fn context_variables(&mut self) -> Option<ObjRef> {
        let listed = match self.native_callerless() {
            true => crate::dispatch::hash::new_directory(self, 0),
            false => crate::dispatch::context::local_variables(self, 0),
        };
        match listed {
            Ok(directory) => Some(directory),
            Err(failure) => {
                self.hold_native_condition(failure);
                None
            }
        }
    }

    fn variable_pool(
        &mut self,
        request: correxxt_api::callbacks::PoolRequest<'_>,
    ) -> correxxt_api::callbacks::PoolAnswer {
        self.pool_request(request)
    }

    fn pool_variables(&mut self) -> Vec<(Vec<u8>, Vec<u8>)> {
        Interp::pool_variables(self)
    }

    fn call_back(
        &mut self,
        label: &[u8],
        arguments: &[Option<Vec<u8>>],
    ) -> correxxt_api::callbacks::CallBack {
        Interp::call_back(self, label, arguments)
    }

    fn share_session_queue(&mut self) {
        let shared = Interp::share_session_queue(self);
        self.held(shared);
    }

    fn in_caller(&mut self, frame: u64, serve: &mut dyn FnMut(&mut dyn Surface)) {
        match self.suspended_caller(frame) {
            Some(index) => serve(&mut *CallerSwap::new(self, index)),
            None => serve(self),
        }
    }

    fn object_variable(&mut self, name: &[u8]) -> Option<ObjRef> {
        let name = super::pool_variable_name(name)?;
        let frame = self.native_frame();
        let (owner, scope) = (frame.owner, frame.scope);
        if let Some(value) = self.pools_of(owner)?.get(scope, &name) {
            return Some(value);
        }
        // A stem variable always has a value, made on first read.
        if crate::run::shape_of(&name) != crate::run::NameShape::Stem {
            return None;
        }
        let fresh = self.empty_stem(&name);
        self.set_pool_variable(owner, scope, &name, fresh);
        Some(fresh)
    }

    fn set_guard(&mut self, on: bool) {
        if let Err(failure) = self.native_guard(on) {
            self.hold_native_condition(failure);
        }
    }

    fn guard_when_updated(&mut self, name: &[u8], on: bool) -> Option<ObjRef> {
        if !self.native_frame().method {
            return None;
        }
        let upper = name.to_ascii_uppercase();
        if !matches!(classify(&upper), SymbolKind::Name | SymbolKind::Stem) {
            return None;
        }
        let frame = self.native_frame();
        let (owner, scope) = (frame.owner, frame.scope);
        self.watch_variable(owner, scope, &upper);
        let waited = self
            .native_guard(on)
            .and_then(|()| self.native_guard_wait());
        self.unwatch_variable(owner, scope, &upper);
        if let Err(failure) = waited {
            self.hold_native_condition(failure);
            return None;
        }
        self.object_variable(&upper)
    }

    fn variable_reference(&mut self, name: &[u8], object: bool) -> Option<ObjRef> {
        let upper = name.to_ascii_uppercase();
        if !matches!(classify(&upper), SymbolKind::Name | SymbolKind::Stem) {
            return None;
        }
        if !object && self.native_callerless() {
            return None;
        }
        let home = if object {
            let frame = self.native_frame();
            VarRefHome::Instance {
                owner: frame.owner,
                scope: frame.scope,
            }
        } else {
            let slot = self.slot_of(&upper);
            let frame = self.activation().frame;
            match self.exposure(frame, slot) {
                Some(var) => VarRefHome::Instance {
                    owner: var.owner,
                    scope: var.scope,
                },
                None => VarRefHome::Cell(self.promote_slot(frame, slot, &upper)),
            }
        };
        let reference = self.alloc_with(
            BehaviourId::OBJECT,
            Body::VarRef(Box::new(VarRef {
                name: upper.into(),
                home,
            })),
        );
        self.roots.activity_mut().push_temp(reference);
        // As `variable_reference` arms it for every reference.
        self.reqstr_armed = true;
        Some(reference)
    }

    fn find_class(&mut self, name: &[u8], executable: bool) -> Option<ObjRef> {
        let frame = self.native_frame();
        // A routine a library registered has no package of its own.
        let unpackaged = executable
            && !frame.method
            && frame
                .code
                .is_none_or(|code| self.library_code_package_path(code).is_none());
        if unpackaged {
            let found = self.system_symbol(name)?;
            return self.is_class_object(found).then_some(found);
        }
        // A method's executable is its own package's, which is the package
        // that defined its scope.
        if frame.method
            && let Some(crate::plan::ClassPackage::Program(program)) =
                self.class_packages.get(&frame.scope).copied()
        {
            let lookup = self.class_in_program(program, name);
            let found = self.held(lookup)??;
            return self.is_class_object(found).then_some(found);
        }
        self.class_named(name)
    }

    fn environment(&mut self, local: bool) -> Option<ObjRef> {
        let name: &[u8] = if local { b".LOCAL" } else { b".ENVIRONMENT" };
        self.dot_variable(name).ok()
    }

    fn executable(&mut self) -> Option<ObjRef> {
        let row = self.activity.native_handles.len().checked_sub(1)?;
        self.executable_at(row)
    }

    fn kept_numeric(&mut self, frame: u64) -> Option<Numeric> {
        self.with_native_owner(frame, |interp| {
            let activation = interp.running_activation()?;
            Some(super::numeric_of(&activation.settings))
        })
    }

    fn kept_executable(&mut self, frame: u64) -> Option<ObjRef> {
        let object = self.with_native_owner(frame, |interp| {
            let running = interp.running_activation()?.id;
            let top = interp.activity.native_handles.len().checked_sub(1);
            match top.filter(|&row| interp.activity.native_handles[row].caller == Some(running)) {
                Some(row) => interp.executable_at(row),
                None => crate::dispatch::context::executable_at(interp, 0).ok(),
            }
        })?;
        self.roots.activity_mut().push_temp(object);
        Some(object)
    }

    fn caller_context(&mut self) -> Option<ObjRef> {
        self.context_object_at(0)
    }

    fn array_items(&mut self, array: ObjRef) -> Option<Vec<Option<ObjRef>>> {
        self.array_slots_of(array)
    }

    fn load_package(&mut self, name: &[u8]) -> Option<ObjRef> {
        let loaded = self.load_package_global(name);
        let program = self.held(loaded)?;
        self.loaded_package(program)
    }

    fn load_package_source(&mut self, name: &[u8], lines: &[Vec<u8>]) -> Option<ObjRef> {
        let loaded = self.package_from_source(name, lines, None, true);
        let program = self.held(loaded)?;
        let package = self.package_object(Package::Program(program));
        self.held(package)
    }

    fn compile_buffer(
        &mut self,
        kind: BufferKind,
        name: &[u8],
        data: &[u8],
        lines: &[Vec<u8>],
    ) -> Option<Option<ObjRef>> {
        let source = match kind {
            // Method creation from a buffer parses even lines `.Method~new`
            // would restore.
            BufferKind::Method => {
                let borrowed: Vec<&[u8]> = lines.iter().map(Vec::as_slice).collect();
                Ok(correxxt_parse::ProgramSource::from_lines(&borrowed))
            }
            BufferKind::Routine => crate::compiled::program_source(data.to_vec(), name),
            // A package this instance already loaded under the name, from
            // data or a file, is answered as it is, once its prologue has ended.
            BufferKind::Package if let Some(&program) = self.required_packages.get(name) => {
                return Some(self.loaded_package(program));
            }
            BufferKind::Package => match crate::compiled::restore(data) {
                crate::compiled::Restore::Source => return None,
                _ => crate::compiled::program_source(data.to_vec(), name),
            },
        };
        Some(self.compile_buffer_source(kind, name, source))
    }

    fn load_library(&mut self, name: &[u8]) -> bool {
        match self.resolve_library(name) {
            crate::LibraryLoad::Loaded(_) => true,
            crate::LibraryLoad::Missing => false,
            crate::LibraryLoad::Version => {
                let raised = Raised::library_version(name);
                self.hold_native_condition(raised.into());
                false
            }
            crate::LibraryLoad::Raised(failure) => {
                self.hold_native_condition(failure);
                false
            }
        }
    }

    fn call_program(&mut self, name: &[u8], arguments: &[Option<ObjRef>]) -> Option<ObjRef> {
        let Some(path) = self.resolve_program_name(None, name, false) else {
            let raised = Raised::syntax(3, 901, vec![name.to_vec()]);
            self.hold_native_condition(raised.into());
            return None;
        };
        // The table the install's prologues leave is the program's alone: one
        // a failed install left, or an earlier call's, is dropped (#1615).
        let outermost = self.nothing_below(0);
        if outermost {
            self.activity.outer_streams = None;
        }
        let routine = self.new_file_executable(&path, true, None, true);
        let routine = self.held(routine);
        let answered =
            routine.and_then(|routine| {
                self.roots.activity_mut().push_temp(routine);
                let (program, directive) = self.executable_sources.get(&routine)?.routine?;
                let installed = crate::InstalledRoutine { program, directive };
                Some(self.on_api_base(|interp| {
                    interp.run_routine_as_program(installed, arguments.to_vec())
                }))
            });
        if outermost {
            self.activity.outer_streams = None;
        }
        self.held(answered?).flatten()
    }

    fn call_routine(&mut self, routine: ObjRef, arguments: Option<ObjRef>) -> Option<ObjRef> {
        let answered = self.on_api_base(|interp| {
            crate::dispatch::executable::call_routine_directly(interp, routine, arguments)
        });
        let answer = self.held(answered).flatten();
        if let Some(answer) = answer {
            self.roots.activity_mut().push_temp(answer);
        }
        answer
    }

    fn global_reference(&mut self, object: ObjRef) {
        self.global_references.register(object);
    }

    fn release_global_reference(&mut self, handle: RexxObjectPtr) {
        let heap = &self.heap;
        self.global_references
            .release(handle, |object| super::lives(heap, object));
    }

    fn allocate_object_memory(&mut self, size: usize) -> Option<POINTER> {
        // Memory that can't be allocated answers `NULL`, as `NewBuffer` answers
        // `NULLOBJECT`.
        let buffer = Surface::new_buffer(self, size)?;
        let mut table = self.object_memory()?;
        table.push(Some(buffer));
        self.set_object_memory(table)?;
        self.native_state_mut(buffer)?.data_address()
    }

    fn free_object_memory(&mut self, pointer: POINTER) {
        let Some(mut table) = self.object_memory() else {
            return;
        };
        table.retain(|buffer| {
            buffer.and_then(|buffer| self.buffer_address(buffer)) != Some(pointer)
        });
        self.set_object_memory(table);
    }

    fn reallocate_object_memory(&mut self, pointer: POINTER, size: usize) -> Option<POINTER> {
        let table = self.object_memory()?;
        let old = table
            .iter()
            .flatten()
            .copied()
            .find(|buffer| self.buffer_address(*buffer) == Some(pointer))?;
        let bytes = self.native_state_mut(old)?.data()?.to_vec();
        if size <= bytes.len() {
            return Some(pointer);
        }
        let grown = Surface::allocate_object_memory(self, size)?;
        let buffer = self.object_memory()?.last().copied().flatten()?;
        if let Some(NativeState::Data(data)) = self.native_state_mut(buffer) {
            data.write(0, &bytes);
        }
        Surface::free_object_memory(self, pointer);
        Some(grown)
    }

    fn register_library(
        &mut self,
        name: &[u8],
        library: Result<Option<correxxt_api::load::Library>, correxxt_api::load::Refused>,
    ) -> bool {
        if self.libraries.get(name).is_some() {
            return false;
        }
        // A library a host registers is native code from outside that may start threads that
        // attach later, as a loaded one may (Deviation 20). The instance's own root library is
        // the interpreter's.
        if !matches!(library, Ok(None)) && name != crate::INSTANCE_LIBRARY {
            self.note_external_library();
        }
        match self.settle_library(name, library) {
            crate::LibraryLoad::Loaded(_) => true,
            crate::LibraryLoad::Missing => false,
            crate::LibraryLoad::Version => {
                let raised = Raised::library_version(name);
                self.hold_native_condition(raised.into());
                false
            }
            crate::LibraryLoad::Raised(failure) => {
                self.hold_native_condition(failure);
                false
            }
        }
    }

    /// the handler replaces whatever the name had, stacked handlers included.
    fn add_command_handler(&mut self, name: &[u8], handler: correxxt_api::load::CommandHandler) {
        let upper = name.to_ascii_uppercase();
        self.environments.replace(&upper);
        self.command_handlers
            .insert(upper.into_boxed_slice(), std::rc::Rc::new(handler));
    }

    /// Covers the handler in use under `name`, as `.CommandHandler~register`
    /// covers it: what uncovers it again is `.CommandHandler~deregister`'s.
    fn stack_command_handler(&mut self, name: &[u8], handler: correxxt_api::load::CommandHandler) {
        self.stack_native_environment(name, handler);
    }

    fn halt(&mut self, all: bool) {
        if all {
            self.halt_all();
        } else {
            self.halt_running();
        }
    }

    /// The running Rexx frame's external trace, `TRACE ?R` on and `TRACE O`
    /// off. An idle activity's frame is not reached. From the first such request on, every
    /// body compiles without settling a clause's trace setting, as after a `SetTrace`
    /// ([`Interp::make_trace_switchable`], `r[native.threads.trace.deviation.166]`).
    ///
    /// A `SetThreadTrace` (not `all`) takes effect from the activity's next clause, as a
    /// request from another thread does: the clause that called it ends under the setting it
    /// started with, and that clause's boundary serves it (`r[native.threads.trace]`). The
    /// request is kept on the calling activity, not posted to the interpreter's inbox, so that
    /// another activity that runs while the call has the baton vacated does not serve it. Where
    /// the activity runs no Rexx code, nothing is reached.
    fn set_trace(&mut self, all: bool, on: bool) {
        if all || self.program_frame_depth().is_none() {
            self.make_trace_switchable();
            self.set_external_trace(on);
            return;
        }
        self.trace_from_next_clause(on);
    }

    /// The condition a copy of `condition` describes, with its description,
    /// additional information, result and `RC`; a `SYNTAX` one by its `CODE`,
    /// with the `RC`, `ERRORTEXT` and `MESSAGE` that follow from it. An object
    /// that describes no condition is 93.983
    /// (`r[native.calls.condition-object.checks]`). `thrown`, for `ThrowObject`, the
    /// condition is thrown and the calling activation's `::OPTIONS` do not
    /// turn it into an error (`r[native.calls.throw-object]`); an error the
    /// object is, is raised.
    fn raise_condition_object(&mut self, condition: ObjRef, thrown: bool) -> bool {
        if !Surface::is_of_class(self, condition, "Directory") {
            return false;
        }
        let entry =
            |interp: &mut Interp, name: &[u8]| Surface::directory_entry(interp, condition, name);
        let Some(name) = entry(self, b"CONDITION").filter(|&name| self.is_string(name)) else {
            self.hold_raised(Raised::condition_object_no_name(), None, None, None);
            return true;
        };
        let name = self.unsent_string_value_text(name).to_ascii_uppercase();
        let description_object = entry(self, b"DESCRIPTION");
        let object_description = description_object.is_some_and(|value| !self.is_string(value));
        let description = description_object.map(|text| self.unsent_string_value_text(text));
        let additional = entry(self, b"ADDITIONAL");
        let result = entry(self, b"RESULT");
        let mut rc_object = None;
        let raised = if name == b"SYNTAX" {
            let code = entry(self, b"CODE")
                .filter(|&code| self.is_string(code))
                .map(|code| self.unsent_string_value_text(code));
            let Some((major, minor)) = code.as_deref().and_then(valid_error_code) else {
                self.hold_raised(Raised::syntax_condition_code(), None, None, None);
                return true;
            };
            let substitutions = match additional {
                None => Vec::new(),
                Some(array) => match self.array_slots_of(array) {
                    Some(items) if Surface::is_of_class(self, array, "Array") => items
                        .into_iter()
                        .map(|item| {
                            item.map(|object| self.native_found(object))
                                .unwrap_or_default()
                        })
                        .collect(),
                    _ => {
                        let raised = Raised::syntax_condition_additional();
                        self.hold_raised(raised, None, None, None);
                        return true;
                    }
                },
            };
            // r[native.calls.condition-object]: a code no error has is 98.941, as RAISE
            // SYNTAX raises it.
            if correxxt_inventory::errors::lookup(major, minor).is_none() {
                let code = u64::from(major) * 1000 + u64::from(minor);
                let raised = crate::run::raised_for_code(code, Vec::new());
                self.hold_raised(raised, None, None, None);
                return true;
            }
            Raised {
                description,
                rare: code.map(|code| {
                    Box::new(crate::error::RaisedRare {
                        original_code: Some(Bytes::from_vec(code)),
                        rc_object: None,
                    })
                }),
                ..Raised::syntax_named(major, minor, substitutions)
            }
        } else {
            // The `RC` object goes on to the condition object as it is
            // (`r[native.calls.condition-object]`). An ERROR or FAILURE
            // carries it as the code a CATCH clause compares: its text where
            // it is a string, the object itself where it is not
            // (`r[instr.catch.code]`, `r[instr.catch.code.object]`).
            rc_object = entry(self, b"RC");
            let rc = rc_object.map(|rc| self.unsent_string_value_text(rc));
            if !thrown {
                let code = match name.as_slice() {
                    b"ERROR" | b"FAILURE" => self.return_code(rc_object, rc.as_deref()),
                    _ => crate::ir::drive::RaisedCode::None,
                };
                let keep: Vec<ObjRef> = [rc_object, result, additional, description_object]
                    .into_iter()
                    .flatten()
                    .collect();
                match self.options_escalation(&name, description.as_deref(), result, code, &keep) {
                    Ok(None) => {}
                    Ok(Some(escalated)) => {
                        self.hold_raised(escalated, None, None, None);
                        return true;
                    }
                    // A condition the clause's `==` raises is raised in place
                    // of this one (`r[instr.catch.code.object]`).
                    Err(failure) => {
                        self.hold_native_condition(failure);
                        return true;
                    }
                }
            }
            // The condition object keeps a description that is not a string
            // as the object it is; a thrown condition carries no text for
            // it, so taken by nothing it is reported as having none
            // (`r[native.calls.condition-object.description]`). A raised one
            // keeps the text, which an untrapped NOMETHOD names its message by.
            Raised {
                description: description.filter(|_| !(thrown && object_description)),
                rc,
                ..Raised::condition(Cow::Owned(String::from_utf8_lossy(&name).into_owned()))
            }
        };
        let mut raised = raised;
        raised.delivery.marks.set_thrown(thrown);
        let entries = match self.condition_entries_copy(condition) {
            Ok(entries) => entries,
            Err(failure) => {
                self.hold_native_condition(failure);
                return true;
            }
        };
        self.hold_raised(raised, additional, result, None);
        let frame = self.native_frame_mut();
        frame.rc = rc_object;
        frame.entries = Some(entries);
        true
    }

    /// `Throw`: the condition `name` names thrown, as `THROW` throws it, where
    /// its arguments are those of a `THROW` that accepts them; otherwise the
    /// error they are is raised, one of 93.979 to 93.982 where `THROW` would not take them and
    /// the error `THROW SYNTAX` gives for a code it does not take
    /// (`r[native.calls.throw]`).
    fn throw(
        &mut self,
        name: Option<&[u8]>,
        rc: Option<ObjRef>,
        description: Option<ObjRef>,
        additional: Option<ObjRef>,
    ) {
        let thrown = self.api_thrown(name, rc, description, additional);
        if let Some((raised, additional, rc)) = self.held(thrown) {
            self.hold_raised(raised, additional, None, None);
            self.native_frame_mut().rc = rc;
        }
    }
}

/// `code` as an error number, a major part from 1 to 99 and a minor part from
/// 0 to 999.
fn valid_error_code(code: &[u8]) -> Option<(u16, u16)> {
    let whole = |part: &[u8]| {
        correxxt_num::Number::parse_bytes(part).and_then(|number| number.int64_value(9))
    };
    let (major, minor) = match code.iter().position(|&byte| byte == b'.') {
        Some(point) => (&code[..point], Some(&code[point + 1..])),
        None => (code, None),
    };
    let major = u16::try_from(whole(major)?)
        .ok()
        .filter(|major| (1..100).contains(major))?;
    let minor = match minor {
        Some(minor) => u16::try_from(whole(minor)?)
            .ok()
            .filter(|&minor| minor < 1000)?,
        None => 0,
    };
    Some((major, minor))
}

/// The conditions `Throw` can throw besides `USER` ones: those `THROW` names.
const THROWABLE: &[&[u8]] = &[
    b"ERROR",
    b"FAILURE",
    b"HALT",
    b"LOSTDIGITS",
    b"NOMETHOD",
    b"NOSTRING",
    b"NOTREADY",
    b"NOVALUE",
    b"SYNTAX",
];

impl Interp {
    /// What `Throw` throws, with the object its `ADDITIONAL` entry holds, or
    /// the error its arguments are (`r[native.calls.throw]`): the name is
    /// checked first, then the RC, then the description, then a `SYNTAX`
    /// code and its additional information, as `THROW SYNTAX` checks them.
    fn api_thrown(
        &mut self,
        name: Option<&[u8]>,
        rc: Option<ObjRef>,
        description: Option<ObjRef>,
        additional: Option<ObjRef>,
    ) -> Result<(Raised, Option<ObjRef>, Option<ObjRef>), Failure> {
        let Some(name) = name else {
            return Err(Raised::invalid_condition_name(b"").into());
        };
        let upper = name.to_ascii_uppercase();
        let words: Vec<&[u8]> = upper
            .split(|byte| matches!(byte, b' ' | b'\t'))
            .filter(|word| !word.is_empty())
            .collect();
        let name = match words.as_slice() {
            [b"USER", user] => [b"USER ".as_slice(), user].concat(),
            [single] if THROWABLE.contains(single) => single.to_vec(),
            _ => return Err(Raised::invalid_condition_name(name).into()),
        };
        let coded = matches!(name.as_slice(), b"ERROR" | b"FAILURE" | b"SYNTAX");
        let rc = match (rc, coded) {
            (None, true) => return Err(Raised::condition_rc_missing(&name).into()),
            (Some(_), false) => return Err(Raised::condition_rc_extra(&name).into()),
            (rc, _) => rc,
        };
        let description = match description {
            Some(object) if !Surface::is_string(self, object) => {
                let found = self.native_found(object);
                return Err(Raised::condition_description_not_string(&found).into());
            }
            Some(object) => Some(self.unsent_string_value_text(object)),
            None => None,
        };
        if name == b"SYNTAX" {
            let code = rc.expect("checked above");
            return self
                .api_thrown_syntax(code, description, additional)
                .map(|(raised, additional)| (raised, additional, None));
        }
        let mut raised = Raised {
            description,
            rc: rc.map(|rc| self.unsent_string_value_text(rc)),
            ..Raised::condition(Cow::Owned(String::from_utf8_lossy(&name).into_owned()))
        };
        raised.delivery.marks.set_thrown(true);
        Ok((raised, additional, rc))
    }

    /// Holds `raised` on the running native frame, with the objects its
    /// condition object names, for the call to raise once it returns.
    fn hold_raised(
        &mut self,
        raised: Raised,
        additional: Option<ObjRef>,
        result: Option<ObjRef>,
        condition: Option<ObjRef>,
    ) {
        let frame = self.native_frame_mut();
        frame.raised = Some(raised.into());
        frame.additional = additional;
        frame.result = result;
        frame.rc = None;
        frame.entries = None;
        frame.condition = condition;
        frame.callee = false;
        frame.levels = None;
    }

    /// the `SYNTAX` error the calling activation's `::OPTIONS` make of the
    /// condition `name` a native call raises, with its description and, for
    /// `ERROR` and `FAILURE`, its result as the return code. A CATCH clause
    /// that takes the condition, raised with the code `code`, answers it
    /// first, and the option does not act (`r[instr.catch.options]`); a
    /// condition that a clause's `==` raises while the clauses are asked is
    /// the error instead (`r[instr.catch.code.object]`). `keep` are the
    /// values the caller holds while `==` runs. A command handler's
    /// condition is left to the command, which asks the CATCH clauses itself.
    fn options_escalation(
        &mut self,
        name: &[u8],
        description: Option<&[u8]>,
        result: Option<ObjRef>,
        code: crate::ir::drive::RaisedCode<'_>,
        keep: &[ObjRef],
    ) -> Result<Option<Raised>, Failure> {
        let options = matches!(
            name,
            b"ERROR" | b"FAILURE" | b"LOSTDIGITS" | b"NOSTRING" | b"NOTREADY"
        );
        if !options
            || self.native_callerless()
            || self.native_frame().handler
            || !self.condition_raises_syntax(name)
            || self.caught_by_catch(name, code, keep)?
        {
            return Ok(None);
        }
        let rc = match result {
            Some(result) if matches!(name, b"ERROR" | b"FAILURE") => {
                self.unsent_string_value_text(result)
            }
            _ => Vec::new(),
        };
        Ok(Some(crate::command::escalated(
            name,
            description.unwrap_or_default(),
            &rc,
        )))
    }

    /// `buffer`'s state, lent to the innermost native call: its storage is
    /// not reallocated in place until that call ends.
    fn lent_buffer(&mut self, buffer: ObjRef) -> Option<&mut BufferState> {
        self.buffer(buffer)?;
        let mut lend = false;
        if let Some(frame) = self.activity.native_handles.last_mut()
            && !frame.lent.contains(&buffer)
        {
            frame.lent.push(buffer);
            lend = true;
        }
        let state = self.buffer_mut(buffer)?;
        if lend {
            state.bytes.lend();
        }
        Some(state)
    }

    /// A send's answer as the surface reports it, rooted, or its condition
    /// held.
    fn sent(&mut self, answered: Result<Option<ObjRef>, Failure>) -> Result<Option<ObjRef>, ()> {
        match answered {
            Ok(answer) => {
                if let Some(answer) = answer {
                    self.roots.activity_mut().push_temp(answer);
                }
                Ok(answer)
            }
            // A send retried for a guard lock leaves nothing behind.
            Err(_) if self.send_retried() => Err(()),
            Err(failure) => {
                self.hold_native_condition(failure);
                Err(())
            }
        }
    }

    /// A direct collection member's answer as the surface reports it, rooted,
    /// or its condition held.
    fn served(&mut self, answered: Result<Option<ObjRef>, Failure>) -> Result<Option<ObjRef>, ()> {
        match answered {
            Ok(answer) => {
                if let Some(answer) = answer {
                    self.roots.activity_mut().push_temp(answer);
                }
                Ok(answer)
            }
            Err(failure) => {
                self.hold_native_condition(failure);
                Err(())
            }
        }
    }

    /// The buffers the running method's receiver keeps for
    /// `AllocateObjectMemory`, which are kept in the receiver's `Object`-scope
    /// pool under the empty name, or `None` outside a method.
    fn object_memory(&mut self) -> Option<Vec<Option<ObjRef>>> {
        let frame = self.native_frame();
        if !frame.method {
            return None;
        }
        let owner = frame.owner;
        let scope = self.object_model().held.object;
        match self.pools_of(owner).and_then(|pools| pools.get(scope, b"")) {
            Some(table) => self.array_slots_of(table),
            None => Some(Vec::new()),
        }
    }

    /// Replaces [`Interp::object_memory`]'s buffers.
    fn set_object_memory(&mut self, buffers: Vec<Option<ObjRef>>) -> Option<()> {
        let owner = self.native_frame().owner;
        let scope = self.object_model().held.object;
        let table = Surface::new_array(self, &buffers);
        self.roots.activity_mut().push_temp(table);
        self.set_pool_variable(owner, scope, b"", table);
        Some(())
    }

    /// The address of a `Buffer`'s bytes.
    fn buffer_address(&mut self, buffer: ObjRef) -> Option<POINTER> {
        self.native_state_mut(buffer)?.data_address()
    }

    /// [`Surface::compile_buffer`] past its choice of source: the executable
    /// or package `source` becomes, or `None` with the condition held.
    #[cold]
    #[inline(never)]
    fn compile_buffer_source(
        &mut self,
        kind: BufferKind,
        name: &[u8],
        source: Result<correxxt_parse::ProgramSource, Raised>,
    ) -> Option<ObjRef> {
        let form = match kind {
            BufferKind::Method => crate::loaded::ReadAs::executable(name, false),
            BufferKind::Routine => crate::loaded::ReadAs::executable(name, true),
            BufferKind::Package => crate::loaded::ReadAs::Program,
        };
        let parsed = match source {
            Ok(source) => crate::loaded::read(source, form)
                .map_err(|rejected| self.raise_parse_failure(&rejected, Some(name))),
            Err(raised) => Err(raised.into()),
        };
        // `NewMethod` and `NewRoutine` translate with no source context, so
        // the executable's package has no parent.
        let built = parsed.and_then(|parsed| match kind {
            BufferKind::Method => {
                super::super::class_protocol::method_in_package(self, name, parsed, None)
            }
            BufferKind::Routine => {
                super::super::class_protocol::routine_in_package(self, name, parsed, None)
            }
            BufferKind::Package => self
                .package_from_program(name, std::rc::Rc::new(parsed), None, true)
                .and_then(|program| self.package_object(Package::Program(program))),
        });
        self.held(built)
    }

    /// The package object of `program`, which a callback's load found, once no
    /// other activity runs its prologue (`r[env.search.required]`).
    fn loaded_package(&mut self, program: crate::plan::ProgramId) -> Option<ObjRef> {
        let package = self.package_object(Package::Program(program));
        let package = self.held(package)?;
        // Only the weak cache may reach the package during the wait.
        self.roots.activity_mut().push_temp(package);
        let waited = self.await_prologue_pinned(program);
        self.held(waited)?;
        Some(package)
    }

    /// The value `result` carries, or `None` with its condition held on the
    /// running native call.
    pub(super) fn held<T>(&mut self, result: Result<T, Failure>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(failure) => {
                self.hold_native_condition(failure);
                None
            }
        }
    }
}

impl Interp {
    /// Runs `run`, the code a `CallRoutine` or `CallProgram` call runs, on a
    /// fresh activation stack ([`crate::activity::ApiBase`]).
    fn on_api_base<T>(&mut self, run: impl FnOnce(&mut Interp) -> T) -> T {
        let below = self.running_activation().map(|activation| activation.id);
        let native = self.activity.native_handles.len() - 1;
        self.activity
            .api_bases
            .push(crate::activity::ApiBase { below, native });
        let ran = run(self);
        self.activity.api_bases.pop();
        ran
    }

    /// The class `.name` resolves to from the calling activation, or `None`
    /// where it resolves to something that is not a class or the lookup
    /// raised, whose condition is then held for the native call.
    fn class_named(&mut self, name: &[u8]) -> Option<ObjRef> {
        let mut dotted = Vec::with_capacity(name.len() + 1);
        dotted.push(b'.');
        dotted.extend_from_slice(name);
        let lookup = self.dot_variable(&dotted);
        let found = self.held(lookup)?;
        self.is_class_object(found).then_some(found)
    }

    /// A compound name's stem, with its period, and its tail resolved as
    /// `VALUE` resolves one: each piece that is a symbol replaced by the
    /// variable's value.
    pub(super) fn compound_parts(&mut self, upper: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let dot = upper
            .iter()
            .position(|&byte| byte == b'.')
            .expect("a compound name has a period");
        let stem = upper[..=dot].to_vec();
        let key = crate::builtin::datatype::resolve_compound_key(self, &upper[dot + 1..]);
        (stem, key)
    }

    /// [`Surface::executable`] for the native call at `row`, left on the
    /// temps.
    fn executable_at(&mut self, row: usize) -> Option<ObjRef> {
        let frame = &self.activity.native_handles[row];
        let (method, scope, name, code, ran) = (
            frame.method,
            frame.scope,
            frame.name.clone(),
            frame.code,
            frame.executable,
        );
        let object = if method {
            self.method_executable(scope, &name).ok()?
        } else {
            self.routine_executable(ran, code)?
        };
        self.roots.activity_mut().push_temp(object);
        Some(object)
    }

    /// `serve` with the activation `id` of this activity swapped in as the
    /// running one, as a native callback reaches its caller's variables, or
    /// `None` where this activity holds no
    /// such activation.
    pub(crate) fn in_activation<R>(
        &mut self,
        id: crate::activation::ActivationId,
        serve: impl FnOnce(&mut Interp) -> R,
    ) -> Option<R> {
        if self.activity.running.as_ref()?.id == id {
            return Some(serve(self));
        }
        let index = self
            .activity
            .suspended
            .iter()
            .position(|held| held.id == id)?;
        let mut swapped = CallerSwap::new(self, index);
        Some(serve(&mut swapped))
    }

    /// The index in [`Activity::suspended`] of the activation that made the
    /// native call [`Interp::native_token`] named `frame`, or `None` where it
    /// is the running one or that call has returned.
    ///
    /// [`Activity::suspended`]: crate::activity::Activity::suspended
    pub(crate) fn suspended_caller(&self, frame: u64) -> Option<usize> {
        let row = usize::try_from(frame >> 32).ok()?;
        let caller = self
            .activity
            .native_handles
            .get(row)
            .filter(|native| u64::from(native.id) == frame & u64::from(u32::MAX))?
            .caller?;
        if self.activity.running.as_ref()?.id == caller {
            return None;
        }
        self.activity
            .suspended
            .iter()
            .position(|held| held.id == caller)
    }
}

impl Interp {
    /// Whether `string` is a string's own value, which a tagged integer, an
    /// inline string and a string or number body are.
    fn string_bytes_of(&self, string: ObjRef) -> bool {
        match string.decode() {
            Decoded::SmallInt(_) | Decoded::Text(_) => true,
            Decoded::Heap { .. } => matches!(
                self.heap.get(string).map(|held| &held.body),
                Some(Body::Text { .. } | Body::Num { .. })
            ),
            _ => false,
        }
    }

    /// An instance of the native class `id` carrying `state`, made as the
    /// native constructors make one, with no `INIT` sent.
    fn native_state_instance(&mut self, id: &str, state: NativeState) -> ObjRef {
        let class = self
            .native_class(id)
            .unwrap_or_else(|| unreachable!("{id} is a native class"));
        let behaviour = self.classes().instance_view(class);
        let object = self.alloc_with(
            BehaviourId::OBJECT,
            Body::Instance {
                class,
                behaviour,
                name: None,
                pools: ScopePools::new(),
                own: None,
                native: Some(Box::new(state)),
            },
        );
        self.roots.activity_mut().push_temp(object);
        // As `new_instance` arms it for every instance.
        self.reqstr_armed = true;
        object
    }

    /// The native state `object` carries, for a caller that writes it.
    pub(super) fn native_state_mut(&mut self, object: ObjRef) -> Option<&mut NativeState> {
        match &mut self.heap.get_mut(object)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => Some(state),
            _ => None,
        }
    }
}

impl Interp {
    /// the condition object's traceback lines, then the error lines its
    /// entries spell.
    fn condition_report(&mut self, object: ObjRef) -> Vec<u8> {
        let mut report = Vec::new();
        if let Some(traceback) = self.condition_entry(object, b"TRACEBACK") {
            let caller = self.caller();
            let lines = self
                .send_message(traceback, b"MAKEARRAY", None, &[], caller)
                .ok()
                .flatten()
                .and_then(|array| self.array_slots_of(array))
                .unwrap_or_default();
            for line in lines.into_iter().flatten() {
                if line != ObjRef::NIL {
                    report.extend_from_slice(&self.unsent_string_value_text(line));
                    report.push(b'\n');
                }
            }
        }
        let entry = |interp: &mut Interp, name: &[u8]| {
            interp
                .condition_entry(object, name)
                .map(|value| interp.unsent_string_value_text(value))
        };
        let rc = entry(self, b"RC").unwrap_or_default();
        report.extend_from_slice(b"Error ");
        report.extend_from_slice(&rc);
        if let Some(program) = entry(self, b"PROGRAM").filter(|program| !program.is_empty()) {
            report.extend_from_slice(b" running ");
            report.extend_from_slice(&program);
            if let Some(position) = entry(self, b"POSITION") {
                report.extend_from_slice(b" line ");
                report.extend_from_slice(&position);
            }
        }
        report.extend_from_slice(b":  ");
        report.extend_from_slice(&entry(self, b"ERRORTEXT").unwrap_or_default());
        report.push(b'\n');
        if let Some(message) = entry(self, b"MESSAGE") {
            report.extend_from_slice(b"Error ");
            report.extend_from_slice(&entry(self, b"CODE").unwrap_or_default());
            report.extend_from_slice(b":  ");
            report.extend_from_slice(&message);
            report.push(b'\n');
        }
        displayable(&mut report);
        report
    }
}

/// The caller of a kept outer call swapped in as [`Activity::running`] for as
/// long as this lives, and swapped back when it drops, an unwind included.
/// Both activations stay in `running` and `suspended`, where the collector
/// reads them.
///
/// [`Activity::running`]: crate::activity::Activity::running
struct CallerSwap<'a> {
    interp: &'a mut Interp,
    index: usize,
}

impl<'a> CallerSwap<'a> {
    fn new(interp: &'a mut Interp, index: usize) -> CallerSwap<'a> {
        let running = interp
            .activity
            .running
            .as_mut()
            .expect("a native call has a caller");
        std::mem::swap(running, &mut interp.activity.suspended[index]);
        CallerSwap { interp, index }
    }
}

impl Drop for CallerSwap<'_> {
    fn drop(&mut self) {
        let running = self
            .interp
            .activity
            .running
            .as_mut()
            .expect("the swapped-in caller");
        std::mem::swap(running, &mut self.interp.activity.suspended[self.index]);
    }
}

impl std::ops::Deref for CallerSwap<'_> {
    type Target = Interp;
    fn deref(&self) -> &Interp {
        self.interp
    }
}

impl std::ops::DerefMut for CallerSwap<'_> {
    fn deref_mut(&mut self) -> &mut Interp {
        self.interp
    }
}
