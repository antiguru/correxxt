//! A host over a bare heap that serves the callback tables, for tests that
//! call a slot directly.

use std::borrow::Cow;

use correxxt_core::{
    BehaviourHandle, Body, BufferState, Bytes, Decoded, Heap, NativeState, ObjRef, ScopePools,
};

use super::Surface;
use crate::handles::Table;
use crate::layout::POINTER;
use crate::values::{Class, Constants, Host, Numeric, Raised};

/// Stands in for the interpreter: strings are text bodies, numbers are read
/// from their text, and an array is an array body.
pub(crate) struct FakeHost {
    pub(crate) heap: Heap,
    pub(crate) locals: Table,
    /// How often [`Surface::clear_condition`] ran.
    pub(crate) cleared: usize,
    /// Whether [`Host::surface`] answers this host.
    pub(crate) serves: bool,
    /// The condition held: a `SYNTAX` number and its substitution array, or
    /// a condition's name and its description, additional and result.
    pub(crate) held: Option<Held>,
    /// What [`Surface::condition_object`] answers while a condition is held.
    pub(crate) condition: ObjRef,
    /// The entries [`Surface::directory_entry`] answers, by directory.
    pub(crate) entries: Vec<(ObjRef, Vec<u8>, ObjRef)>,
    /// What [`Surface::display_condition`] answers.
    pub(crate) displayed: isize,
    /// The calling activation's variables, by name as the extension spelled
    /// it.
    pub(crate) variables: Vec<(Vec<u8>, ObjRef)>,
    /// The lines that [`Surface::read_redirected`] has left.
    pub(crate) input: std::collections::VecDeque<Vec<u8>>,
    /// Every object [`Surface::global_reference`] was asked to hold.
    pub(crate) globals: Vec<ObjRef>,
    /// The same objects as handles, which [`Host::resolve`] consults after
    /// the locals.
    pub(crate) global_handles: crate::handles::Counted,
    /// The receiver's object variables, by pool name.
    pub(crate) object_variables: Vec<(Vec<u8>, ObjRef)>,
    /// The buffers [`Surface::allocate_object_memory`] made and not freed.
    pub(crate) memory: Vec<ObjRef>,
    /// The buffer [`Host::cself`] and [`Surface::object_cself`] answer the
    /// bytes of.
    pub(crate) cself: Option<ObjRef>,
    /// The command handlers registered, by name as the extension spelled it.
    pub(crate) handlers: Vec<(Vec<u8>, crate::load::CommandHandler)>,
    /// Whether the running activity has abandoned every native frame, which
    /// [`Host::runs_frame`] then answers it no longer has.
    pub(crate) abandons: bool,
    /// How many temporary roots the host holds: a conversion takes one, as
    /// the interpreter's do.
    pub(crate) temporaries: usize,
}

/// A condition a [`FakeHost`] holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Held {
    Syntax(usize, Option<ObjRef>),
    Named(Vec<u8>, [Option<ObjRef>; 3]),
}

impl FakeHost {
    pub(crate) fn new() -> FakeHost {
        // One space for both tables, as an interpreter has.
        // One space for every fake host, as one interpreter's tables share
        // one: tests enter one thread context from fake hosts on several
        // threads, and its constants' handles must agree between them.
        #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
        static SPACE: std::sync::OnceLock<crate::handles::HandleSpace> = std::sync::OnceLock::new();
        let space = SPACE.get_or_init(crate::handles::HandleSpace::new).clone();
        FakeHost {
            heap: Heap::new(),
            locals: Table::new(&space),
            cleared: 0,
            serves: true,
            held: None,
            condition: ObjRef::NIL,
            entries: Vec::new(),
            displayed: 0,
            variables: Vec::new(),
            input: std::collections::VecDeque::new(),
            globals: Vec::new(),
            global_handles: crate::handles::Counted::new(&space),
            object_variables: Vec::new(),
            memory: Vec::new(),
            cself: None,
            handlers: Vec::new(),
            abandons: false,
            temporaries: 0,
        }
    }

    pub(crate) fn text(&mut self, bytes: &[u8]) -> ObjRef {
        self.heap.alloc(Body::Text {
            bytes: Bytes::from_slice(bytes),
            num: None,
        })
    }

    /// `object`'s bytes, where it is a text body.
    pub(crate) fn bytes(&self, object: ObjRef) -> Option<Vec<u8>> {
        self.string_bytes(object).map(Cow::into_owned)
    }

    /// The items of an array body.
    pub(crate) fn items(&self, object: ObjRef) -> Option<Vec<Option<ObjRef>>> {
        match &self.heap.get(object)?.body {
            Body::Array { slots, .. } => Some(slots.to_vec()),
            _ => None,
        }
    }

    fn number<T: std::str::FromStr>(&self, object: ObjRef) -> Option<T> {
        if let Decoded::SmallInt(small) = object.decode() {
            return small.to_string().parse().ok();
        }
        String::from_utf8(self.bytes(object)?)
            .ok()?
            .trim()
            .parse()
            .ok()
    }
}

impl Host for FakeHost {
    fn is_method(&self) -> bool {
        true
    }

    fn runs_frame(&self, _frame: u64) -> bool {
        !self.abandons
    }

    fn string_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Raised> {
        Ok(Some(object))
    }

    fn string_bytes(&self, object: ObjRef) -> Option<Cow<'_, [u8]>> {
        if let Decoded::SmallInt(small) = object.decode() {
            return Some(Cow::Owned(small.to_string().into_bytes()));
        }
        match &self.heap.get(object)?.body {
            Body::Text { bytes, .. } => Some(Cow::Borrowed(bytes.as_slice())),
            _ => None,
        }
    }

    fn cself(&mut self) -> Result<Option<POINTER>, Raised> {
        let Some(buffer) = self.cself else {
            return Ok(None);
        };
        Ok(self.state(buffer).and_then(|state| state.data_address()))
    }

    fn constants(&mut self) -> Constants<ObjRef> {
        Constants {
            nil: ObjRef::NIL,
            true_object: ObjRef::inline_byte(b'1'),
            false_object: ObjRef::inline_byte(b'0'),
            null_string: ObjRef::inline_text(b"").expect("the null string is inline"),
        }
    }

    fn set_object_variable(&mut self, name: &[u8], value: Option<ObjRef>) {
        let name = name.to_ascii_uppercase();
        self.object_variables.retain(|(bound, _)| *bound != name);
        if let Some(value) = value {
            self.object_variables.push((name, value));
        }
    }

    fn drop_object_variable(&mut self, name: &[u8]) {
        self.set_object_variable(name, None);
    }

    fn whole_number(&mut self, value: i64) -> ObjRef {
        match ObjRef::small_int(value) {
            Some(object) => object,
            None => self.text(value.to_string().as_bytes()),
        }
    }

    fn new_pointer(&mut self, _value: POINTER) -> ObjRef {
        unreachable!("no test here makes a pointer")
    }

    fn numeric(&self) -> Numeric {
        Numeric {
            digits: 9,
            fuzz: 0,
            engineering: false,
        }
    }

    fn double_value(&mut self, object: ObjRef) -> Result<Option<f64>, Raised> {
        Ok(self.number(object))
    }

    fn signed_integer(
        &mut self,
        object: ObjRef,
        min: i64,
        max: i64,
    ) -> Result<Option<i64>, Raised> {
        self.temporaries += 1;
        Ok(self
            .number(object)
            .filter(|number| (min..=max).contains(number)))
    }

    fn unsigned_integer(&mut self, object: ObjRef, max: u64) -> Result<Option<u64>, Raised> {
        self.temporaries += 1;
        Ok(self.number(object).filter(|number| *number <= max))
    }

    fn logical(&mut self, object: ObjRef) -> Result<Result<bool, ObjRef>, Raised> {
        self.temporaries += 1;
        let constants = self.constants();
        Ok(if object == constants.true_object {
            Ok(true)
        } else if object == constants.false_object {
            Ok(false)
        } else {
            Err(object)
        })
    }

    fn array_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Raised> {
        Ok(self.items(object).map(|_| object))
    }

    fn is_stem(&self, _object: ObjRef) -> bool {
        false
    }

    fn context_stem(&mut self, _object: ObjRef) -> Result<Option<ObjRef>, Raised> {
        Ok(None)
    }

    fn is_instance_of(&mut self, _object: ObjRef, _class: Class) -> bool {
        false
    }

    fn pointer_value(&self, _object: ObjRef) -> Option<POINTER> {
        None
    }

    fn string_value_text(&mut self, object: ObjRef) -> Vec<u8> {
        self.bytes(object).unwrap_or_default()
    }

    fn receiver(&mut self) -> ObjRef {
        ObjRef::NIL
    }

    fn scope(&mut self) -> ObjRef {
        ObjRef::NIL
    }

    fn super_scope(&mut self) -> ObjRef {
        ObjRef::NIL
    }

    fn arguments(&mut self) -> ObjRef {
        self.new_array(&[])
    }

    fn message_name(&mut self) -> Vec<u8> {
        b"FAKE".to_vec()
    }

    fn unsigned_number(&mut self, value: u64) -> ObjRef {
        match i64::try_from(value).ok().and_then(ObjRef::small_int) {
            Some(object) => object,
            None => self.text(value.to_string().as_bytes()),
        }
    }

    fn new_string(&mut self, bytes: &[u8]) -> ObjRef {
        self.temporaries += 1;
        self.text(bytes)
    }

    fn double_object(&mut self, value: f64, precision: usize) -> ObjRef {
        self.text(format!("{value} at {precision}").as_bytes())
    }

    fn locals(&mut self) -> &mut Table {
        &mut self.locals
    }

    fn mark_temporaries(&mut self) -> usize {
        self.temporaries
    }

    fn release_temporaries(&mut self, mark: usize) {
        self.temporaries = mark;
    }

    fn surface(&mut self) -> Option<&mut dyn Surface> {
        if self.serves { Some(self) } else { None }
    }

    fn resolve(&mut self, handle: crate::layout::RexxObjectPtr) -> Option<ObjRef> {
        self.locals
            .resolve(handle)
            .or_else(|| self.global_handles.resolve(handle))
    }
}

impl Surface for FakeHost {
    fn clear_condition(&mut self) {
        self.cleared += 1;
        self.held = None;
    }

    fn new_array(&mut self, items: &[Option<ObjRef>]) -> ObjRef {
        self.heap.alloc(Body::Array {
            dimensions: None,
            slots: items.to_vec().into(),
        })
    }

    fn raise_exception(&mut self, number: usize, substitutions: Option<ObjRef>) {
        self.held = Some(Held::Syntax(number, substitutions));
    }

    fn raise_condition(
        &mut self,
        name: &[u8],
        description: Option<ObjRef>,
        additional: Option<ObjRef>,
        result: Option<ObjRef>,
    ) {
        self.held = Some(Held::Named(
            name.to_vec(),
            [description, additional, result],
        ));
    }

    fn has_condition(&mut self) -> bool {
        self.held.is_some()
    }

    fn condition_object(&mut self) -> Option<ObjRef> {
        self.held.as_ref().map(|_| self.condition)
    }

    fn display_condition(&mut self) -> isize {
        self.displayed
    }

    fn directory_entry(&mut self, directory: ObjRef, name: &[u8]) -> Option<ObjRef> {
        self.entries
            .iter()
            .find(|(held, key, _)| *held == directory && key == name)
            .map(|(_, _, value)| *value)
    }

    fn request_string(&mut self, object: ObjRef) -> Option<ObjRef> {
        Some(object)
    }

    fn is_of_class(&mut self, _object: ObjRef, _id: &str) -> bool {
        false
    }

    fn is_instance(&mut self, _object: ObjRef, _id: &str) -> bool {
        false
    }

    fn is_string(&mut self, object: ObjRef) -> bool {
        matches!(
            self.heap.get(object).map(|held| &held.body),
            Some(Body::Text { .. })
        )
    }

    fn new_raw_string(&mut self, length: usize) -> Option<ObjRef> {
        Some(self.text(&vec![0; length]))
    }

    fn finish_string(&mut self, string: ObjRef, made: &[u8], length: usize) {
        if let Some(Body::Text { bytes, .. }) = self.heap.get_mut(string).map(|held| &mut held.body)
        {
            *bytes = Bytes::from_slice(&made[..length]);
        }
    }

    fn new_buffer(&mut self, length: usize) -> Option<ObjRef> {
        Some(self.native(NativeState::try_zeroed(length)?))
    }

    fn buffer_data(&mut self, buffer: ObjRef) -> Option<(POINTER, usize)> {
        let state = self.state(buffer)?;
        let length = state.data()?.len();
        Some((state.data_address()?, length))
    }

    fn new_mutable_buffer(&mut self, capacity: usize) -> Option<ObjRef> {
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(capacity).ok()?;
        Some(self.native(NativeState::Buffer(BufferState {
            bytes: bytes.into(),
            capacity,
            default_size: capacity,
        })))
    }

    fn mutable_buffer(&mut self, buffer: ObjRef) -> Option<(POINTER, usize, usize)> {
        let state = self.state(buffer)?.buffer_mut()?;
        let (address, capacity) = state.writable();
        Some((address.cast(), state.bytes.len(), capacity))
    }

    fn set_mutable_buffer_length(&mut self, buffer: ObjRef, length: usize) -> Option<usize> {
        let state = self.state(buffer)?.buffer_mut()?;
        let length = length.min(state.capacity);
        state.bytes.resize(length, 0);
        Some(length)
    }

    fn set_mutable_buffer_capacity(&mut self, buffer: ObjRef, capacity: usize) -> Option<POINTER> {
        let state = self.state(buffer)?.buffer_mut()?;
        state.set_capacity(capacity).ok()?;
        Some(state.writable().0.cast())
    }

    fn object_cself(&mut self, _object: ObjRef, _scope: Option<ObjRef>) -> Option<POINTER> {
        Host::cself(self).ok().flatten()
    }

    fn read_redirected(&mut self, rest: bool) -> crate::redirect::Taken {
        use crate::redirect::Taken;
        match rest {
            true => Taken::Text(
                self.input
                    .drain(..)
                    .flat_map(|line| [line, b"\n".to_vec()].concat())
                    .collect(),
            ),
            false => self.input.pop_front().map_or(Taken::Nothing, Taken::Text),
        }
    }

    /// Every line waits for the command's end.
    fn write_redirected(&mut self, _error: bool, _line: &[u8]) -> crate::redirect::Written {
        crate::redirect::Written::Kept
    }

    /// `ECHO` answers its first argument and `COUNT` how many it was sent;
    /// anything else fails as an unknown message does.
    fn send(
        &mut self,
        _receiver: ObjRef,
        name: &[u8],
        _scope: Option<ObjRef>,
        arguments: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, ()> {
        match name {
            b"ECHO" => Ok(arguments.first().copied().flatten()),
            b"COUNT" => Ok(i64::try_from(arguments.len())
                .ok()
                .and_then(ObjRef::small_int)),
            _ => Err(()),
        }
    }

    fn send_own(
        &mut self,
        _receiver: ObjRef,
        _id: &str,
        _name: &[u8],
        _arguments: &[Option<ObjRef>],
    ) -> Option<Result<Option<ObjRef>, ()>> {
        None
    }

    fn store_get(&mut self, _table: ObjRef, _index: &[u8]) -> Option<Result<Option<ObjRef>, ()>> {
        None
    }

    fn store_put(
        &mut self,
        _table: ObjRef,
        _index: &[u8],
        _item: Option<ObjRef>,
    ) -> Option<Result<(), ()>> {
        None
    }

    fn store_remove(
        &mut self,
        _table: ObjRef,
        _index: &[u8],
    ) -> Option<Result<Option<ObjRef>, ()>> {
        None
    }

    fn class_object(&mut self, _id: &str) -> Option<ObjRef> {
        None
    }

    fn context_variable(&mut self, name: &[u8]) -> Option<ObjRef> {
        self.variables
            .iter()
            .find(|(bound, _)| bound.as_slice() == name)
            .map(|(_, value)| *value)
    }

    fn set_context_variable(&mut self, name: &[u8], value: ObjRef) {
        self.drop_context_variable(name);
        self.variables.push((name.to_vec(), value));
    }

    fn drop_context_variable(&mut self, name: &[u8]) {
        self.variables.retain(|(bound, _)| bound.as_slice() != name);
    }

    fn context_variables(&mut self) -> Option<ObjRef> {
        None
    }

    fn in_caller(&mut self, _frame: u64, serve: &mut dyn FnMut(&mut dyn Surface)) {
        serve(self);
    }

    fn kept_numeric(&mut self, _frame: u64) -> Option<Numeric> {
        None
    }

    fn kept_executable(&mut self, _frame: u64) -> Option<ObjRef> {
        None
    }

    fn object_variable(&mut self, name: &[u8]) -> Option<ObjRef> {
        let name = name.to_ascii_uppercase();
        self.object_variables
            .iter()
            .find(|(bound, _)| *bound == name)
            .map(|(_, value)| *value)
    }

    fn set_guard(&mut self, _on: bool) {}

    fn guard_when_updated(&mut self, _name: &[u8], _on: bool) -> Option<ObjRef> {
        None
    }

    fn variable_reference(&mut self, _name: &[u8], _object: bool) -> Option<ObjRef> {
        None
    }

    fn find_class(&mut self, _name: &[u8], _executable: bool) -> Option<ObjRef> {
        None
    }

    fn environment(&mut self, _local: bool) -> Option<ObjRef> {
        None
    }

    fn executable(&mut self) -> Option<ObjRef> {
        None
    }

    fn caller_context(&mut self) -> Option<ObjRef> {
        None
    }

    fn array_items(&mut self, array: ObjRef) -> Option<Vec<Option<ObjRef>>> {
        self.items(array)
    }

    fn load_package(&mut self, _name: &[u8]) -> Option<ObjRef> {
        None
    }

    fn load_package_source(&mut self, _name: &[u8], _lines: &[Vec<u8>]) -> Option<ObjRef> {
        None
    }

    fn compile_buffer(
        &mut self,
        _kind: super::BufferKind,
        _name: &[u8],
        _data: &[u8],
        _lines: &[Vec<u8>],
    ) -> Option<Option<ObjRef>> {
        None
    }

    fn load_library(&mut self, _name: &[u8]) -> bool {
        false
    }

    fn call_program(&mut self, _name: &[u8], _arguments: &[Option<ObjRef>]) -> Option<ObjRef> {
        None
    }

    fn call_routine(&mut self, _routine: ObjRef, _arguments: Option<ObjRef>) -> Option<ObjRef> {
        None
    }

    fn global_reference(&mut self, object: ObjRef) {
        self.globals.push(object);
        self.global_handles.register(object);
    }

    fn release_global_reference(&mut self, handle: crate::layout::RexxObjectPtr) {
        self.global_handles.release(handle, |_| true);
    }

    fn allocate_object_memory(&mut self, size: usize) -> Option<POINTER> {
        let buffer = self.native(NativeState::zeroed(size));
        self.memory.push(buffer);
        self.state(buffer)?.data_address()
    }

    fn free_object_memory(&mut self, pointer: POINTER) {
        let held = std::mem::take(&mut self.memory);
        self.memory = held
            .into_iter()
            .filter(|buffer| self.address(*buffer) != Some(pointer))
            .collect();
    }

    fn reallocate_object_memory(&mut self, pointer: POINTER, size: usize) -> Option<POINTER> {
        let memory = self.memory.clone();
        let old = memory
            .into_iter()
            .find(|buffer| self.address(*buffer) == Some(pointer))?;
        let bytes = self.state(old)?.data()?.to_vec();
        if size <= bytes.len() {
            return Some(pointer);
        }
        let grown = Surface::allocate_object_memory(self, size)?;
        let buffer = *self.memory.last()?;
        if let Some(NativeState::Data(data)) = self.state(buffer) {
            data.write(0, &bytes);
        }
        Surface::free_object_memory(self, pointer);
        Some(grown)
    }

    fn register_library(
        &mut self,
        _name: &[u8],
        _library: Result<Option<crate::load::Library>, crate::load::Refused>,
    ) -> bool {
        false
    }

    fn add_command_handler(&mut self, name: &[u8], handler: crate::load::CommandHandler) {
        self.handlers.push((name.to_vec(), handler));
    }

    fn variable_pool(&mut self, _request: super::PoolRequest<'_>) -> super::PoolAnswer {
        super::PoolAnswer::BadName
    }

    fn pool_variables(&mut self) -> Vec<(Vec<u8>, Vec<u8>)> {
        Vec::new()
    }

    fn call_back(&mut self, _label: &[u8], _arguments: &[Option<Vec<u8>>]) -> super::CallBack {
        super::CallBack::NoLabel
    }

    fn share_session_queue(&mut self) {}

    fn halt(&mut self, _all: bool) {}

    fn set_trace(&mut self, _all: bool, _on: bool) {}

    fn raise_condition_object(&mut self, _condition: ObjRef, _thrown: bool) -> bool {
        false
    }

    fn throw(
        &mut self,
        _name: Option<&[u8]>,
        _rc: Option<ObjRef>,
        _description: Option<ObjRef>,
        _additional: Option<ObjRef>,
    ) {
    }

    fn stack_command_handler(&mut self, name: &[u8], handler: crate::load::CommandHandler) {
        self.handlers.push((name.to_vec(), handler));
    }
}

impl FakeHost {
    /// An instance carrying `state`.
    fn native(&mut self, state: NativeState) -> ObjRef {
        self.heap.alloc(Body::Instance {
            class: ObjRef::NIL,
            behaviour: BehaviourHandle::new(0),
            name: None,
            pools: ScopePools::new(),
            own: None,
            native: Some(Box::new(state)),
        })
    }

    /// A copy of `object`, as `Object~copy` makes one: its body cloned.
    pub(crate) fn copy(&mut self, object: ObjRef) -> Option<ObjRef> {
        let body = self.heap.get(object)?.body.clone();
        Some(self.heap.alloc(body))
    }

    /// The address of a buffer's bytes.
    fn address(&mut self, buffer: ObjRef) -> Option<POINTER> {
        self.state(buffer)?.data_address()
    }

    /// A `Buffer` of `length` zero bytes, for a test to make a `CSELF` of.
    pub(crate) fn buffer(&mut self, length: usize) -> ObjRef {
        self.native(NativeState::zeroed(length))
    }

    /// The state an instance carries.
    pub(crate) fn state(&mut self, object: ObjRef) -> Option<&mut NativeState> {
        match &mut self.heap.get_mut(object)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => Some(state),
            _ => None,
        }
    }
}
