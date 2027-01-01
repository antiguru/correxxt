use crate::bytes::Bytes;
use crate::held::kept;
use crate::{ArraySlots, HeldBytes, ObjRef, SlotRef};
use correxxt_cast::CastFrom;
use correxxt_num::{Form, Number};
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::collections::TryReserveError;
use std::rc::Rc;

/// Identifies the behaviour (class + method dictionary) an object responds to.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct BehaviourId(pub u16);

impl BehaviourId {
    pub const STRING: BehaviourId = BehaviourId(0);
    pub const ARRAY: BehaviourId = BehaviourId(1);
    pub const OBJECT: BehaviourId = BehaviourId(2);
    pub const STEM: BehaviourId = BehaviourId(3);
}

/// Names one flattened method dictionary in the class graph `correxxt-classes`
/// builds -- the behaviour object an object points at.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct BehaviourHandle(usize);

impl BehaviourHandle {
    pub const fn new(index: usize) -> BehaviourHandle {
        BehaviourHandle(index)
    }

    pub const fn index(self) -> usize {
        self.0
    }
}

/// A byte string that failed `Number::parse_bytes` (D15). One marker and no
/// cause, which is not a simplification paid for later: nothing observable
/// distinguishes one cause from another. A Rexx program that uses a
/// non-numeric value in arithmetic gets error 41.1, whose first insert is
/// the *value*; no insert says why it failed to parse. There is no separate `from_utf8` step
/// able to fail on its own either -- a parse over bytes either yields a
/// number or does not.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct NotNumeric;

/// The bytes one `Body::Array` slot holds.
pub const SLOT_BYTES: usize = size_of::<Option<ObjRef>>();

/// The payload of a heap object.
#[derive(Clone, Debug, HeldBytes)]
pub enum Body {
    /// A value whose identity is its bytes (D15). `num` is a tri-state cache
    /// of the one parse those bytes ever get: `None` is "not yet asked", and
    /// must keep meaning exactly that -- treating it as "definitely not a
    /// number" after some other value has been filled in answers wrongly for
    /// a value nobody has asked about yet. The two `Result` arms tell "is a
    /// number" from "is not" apart so a non-numeric string is not re-parsed
    /// on every comparison.
    Text {
        #[held(count)]
        bytes: Bytes,
        #[held(with = parse_held_bytes)]
        num: Option<Result<Box<Number>, NotNumeric>>,
    },
    /// A value whose identity is its number (D15). `created_digits` and
    /// `created_form` are the `NUMERIC DIGITS`/`NUMERIC FORM` in force when
    /// this value was produced, and `text` -- formatted under exactly those,
    /// never the settings in force when it is later read -- is fixed for the
    /// object's whole lifetime once filled in.
    Num {
        #[held(count)]
        value: Number,
        #[held(plain)]
        created_digits: u32,
        #[held(plain)]
        created_form: Form,
        #[held(with = counted_rendering)]
        text: Option<Vec<u8>>,
    },
    /// A stem: its own name, an optional default, and its tails keyed by the
    /// tail's value verbatim. A tail entry present and mapped to
    /// `None` is a tombstone -- an explicitly dropped tail, which must not
    /// fall back to the default -- and is distinct from the key being
    /// absent, which does.
    Stem {
        #[held(skip = "fixed with the stem, whose making charges nothing")]
        name: Box<[u8]>,
        #[held(plain)]
        default: Option<ObjRef>,
        /// **Each tail's insertion ordinal is load-bearing.** `allIndexes`,
        /// `supplier` and the other listings answer the tails in assignment
        /// order (`r[class.stem.deviation.1]`), and a
        /// `HashMap` cannot say which came first, so [`crate::Tails`] keeps
        /// the ordinal with the value.
        #[held(count)]
        tails: crate::Tails,
        /// The tails an `EXPOSE` or `PROCEDURE EXPOSE` made another stem's,
        /// each naming that stem: an exposed compound element's real element.
        /// Such a tail is also in `tails`, as a tombstone, so that it keeps its
        /// place and holds no value of its own.
        #[held(skip = "grows and shrinks unrecorded with the names a program exposes")]
        exposed: Option<Box<crate::KeyedNameMap<Vec<u8>, ObjRef>>>,
    },
    /// An array's slots, in index order, `None` for a slot that holds no
    /// object at all.
    Array {
        #[held(count)]
        slots: ArraySlots,
        #[held(skip = "a word for each dimension")]
        dimensions: Option<Box<[usize]>>,
    },
    /// A user-defined object: the class it belongs to, the behaviour it
    /// dispatches against, the name something gave it, and its instance
    /// variables, one pool per scope.
    Instance {
        #[held(plain)]
        class: ObjRef,
        #[held(plain)]
        behaviour: BehaviourHandle,
        #[held(skip = "`objectName=` replaces it unrecorded")]
        name: Option<Box<[u8]>>,
        #[held(skip = "a variable's first assignment grows it unrecorded")]
        pools: ScopePools,
        #[held(skip = "`setMethod` grows it unrecorded")]
        own: Option<Box<ObjectMethods>>,
        #[held(with = native_held_bytes)]
        native: Option<Box<NativeState>>,
    },
    /// An object the interpreter builds for itself rather than one a program
    /// constructs: `.environment`, `.local`, a package's `.methods` table and
    /// an activation's `.context`.
    Native(#[held(skip = "one of the interpreter's own structures")] Box<NativeObject>),
    /// A reference that does not keep its target alive. Traces to nothing --
    /// that is the whole point -- and the collector rewrites the target to
    /// `ObjRef::NIL` once it dies.
    WeakRef(#[held(plain)] ObjRef),
    /// A class object.
    Class {
        #[held(skip = "one of the interpreter's own structures")]
        owned: Vec<ObjRef>,
    },
    /// The object a `>name` term answers: a variable named rather than read.
    VarRef(#[held(skip = "a variable's name and where it is")] Box<VarRef>),
    /// A hash collection's store, bound in its owner's pool: the entries of a
    /// `Table`, `Set`, `Bag`, `Relation` or `Directory`, or a `Directory`'s
    /// method table. No program reaches it.
    Hash(#[held(count)] crate::HashTable),
    /// What keeps the storage of a variable a `>name` reference was taken
    /// to: the index of that storage in [`crate::RootSet`]'s cells, which the
    /// collector frees with this object, and the name of the variable that
    /// owned it.
    Cell(
        #[held(plain)] u32,
        #[held(skip = "a variable's name")] Box<[u8]>,
    ),
}

// A heap value names no borrowed frame.
const _: () = {
    const fn require_static<T: 'static>() {}
    require_static::<Body>();
};

/// What [`Body::detach`] leaves alone holds no `Rc`, nor anything else that only one thread may
/// use, but for an `ObjRef`, which this build lets change threads.
#[cfg(sendable_refs)]
const _: fn(&Body) = |body| {
    fn sendable<T: Send>(_: &T) {}
    match body {
        Body::Text { bytes, num } => {
            sendable(bytes);
            sendable(num);
        }
        Body::Num {
            value,
            created_digits,
            created_form,
            text,
        } => {
            sendable(value);
            sendable(created_digits);
            sendable(created_form);
            sendable(text);
        }
        Body::Stem {
            name,
            default,
            tails,
            exposed,
        } => {
            sendable(name);
            sendable(default);
            sendable(tails);
            sendable(exposed);
        }
        Body::Array { slots, dimensions } => {
            sendable(slots);
            sendable(dimensions);
        }
        Body::Instance {
            class,
            behaviour,
            name,
            pools: ScopePools { entries },
            own,
            native,
        } => {
            sendable(class);
            sendable(behaviour);
            sendable(name);
            for PoolEntry {
                scope,
                // Made anew.
                name: _,
                value,
            } in entries
            {
                sendable(scope);
                sendable(value);
            }
            sendable(own);
            match native.as_deref() {
                None => {}
                Some(NativeState::Buffer(state)) => sendable(state),
                Some(NativeState::Data(bytes)) => sendable(bytes),
                Some(NativeState::Text(bytes)) => sendable(bytes),
                Some(NativeState::Package(state)) => sendable(state),
                Some(NativeState::Executable(package)) => sendable(package),
                Some(NativeState::Stream(state)) => sendable(state),
                // Refused.
                Some(NativeState::Pointer(_) | NativeState::Extension(_)) => {}
            }
        }
        Body::Native(object) => {
            let NativeObject {
                class,
                rendered,
                // Made anew.
                string_value: _,
                entries,
                annotations,
                bound,
            } = &**object;
            sendable(class);
            sendable(rendered);
            sendable(entries);
            sendable(annotations);
            sendable(bound);
        }
        Body::WeakRef(target) => sendable(target),
        Body::Class { owned } => sendable(owned),
        Body::VarRef(variable) => sendable(variable),
        Body::Hash(table) => sendable(table),
        Body::Cell(cell, name) => {
            sendable(cell);
            sendable(name);
        }
    }
};

/// The variable one [`Body::VarRef`] names.
#[derive(Clone, Debug)]
pub struct VarRef {
    pub name: Box<[u8]>,
    pub home: VarRefHome,
}

/// Where the variable a [`VarRef`] names keeps its value.
#[derive(Clone, Debug)]
pub enum VarRefHome {
    /// Storage outside every frame, which the variable itself also reads and
    /// writes through for as long as it exists.
    Cell(SlotRef),
    /// A name in one of `owner`'s scope pools -- what an `EXPOSE`d variable
    /// has instead of storage of its own. The object keeps it alive, so
    /// there is nothing to promote.
    Instance { owner: ObjRef, scope: ObjRef },
}

/// The native state an instance carries in its own body, for the classes whose
/// native counterparts keep a `CSELF` block. [`NativeState::Package`] and
/// [`NativeState::Executable`] hold [`ObjRef`]s.
#[derive(Clone, Debug, HeldBytes)]
pub enum NativeState {
    /// A `MutableBuffer`'s contents.
    Buffer(#[held(count)] BufferState),
    /// A `Stream`'s open file, positions and state. **Not the object's string
    /// value**: `Stream~string` answers the name a Rexx `expose`d variable
    /// holds, so the readers that render a buffer as its contents must answer
    /// for [`NativeState::Buffer`] alone. Boxed so that every other native
    /// state stays its size.
    Stream(#[held(with = stream_held_bytes)] Box<StreamState>),
    /// A `.Pointer`'s address. Its string value is the address rendered, so it
    /// answers for the reader [`NativeState::Buffer`] answers for.
    Pointer(#[held(plain)] *mut std::ffi::c_void),
    /// A `Buffer`'s bytes, which an extension writes through the address
    /// `BufferData` handed it for as long as the object lives, so the storage is
    /// never resized.
    Data(#[held(count)] AlignedBytes),
    /// A `String` subclass instance's bytes, the string body that carries the
    /// subclass's behaviour.
    Text(#[held(count)] Box<[u8]>),
    /// A `Package` subclass instance's package state.
    Package(#[held(skip = "one of the interpreter's own structures")] PackageState),
    /// The package a `Method` or `Routine` subclass instance's code belongs
    /// to, which the instance keeps alive.
    Executable(#[held(plain)] ObjRef),
    /// An extension library's own state for the instance, the block its native
    /// counterpart keeps behind `CSELF`. It holds no object.
    Extension(#[held(count)] ExtensionState),
}

/// The state an extension library keeps for an instance. Its type is the
/// interpreter's own, so the heap reaches it through this trait alone.
pub trait ExtensionFields: std::any::Any + std::fmt::Debug + HeldBytes {
    /// A copy of this state.
    fn clone_fields(&self) -> Box<dyn ExtensionFields>;
}

/// An instance's [`ExtensionFields`]. Cloning it clones the fields.
#[derive(Debug)]
pub struct ExtensionState(Box<dyn ExtensionFields>);

impl Clone for ExtensionState {
    fn clone(&self) -> ExtensionState {
        ExtensionState(self.0.clone_fields())
    }
}

/// What the fields count. It changes only where the instance's state is
/// replaced, which records the change as [`crate::Heap::get_mut`] asks.
impl HeldBytes for ExtensionState {
    fn held_bytes(&self) -> usize {
        self.0.held_bytes()
    }
}

impl ExtensionState {
    pub fn new(fields: Box<dyn ExtensionFields>) -> ExtensionState {
        ExtensionState(fields)
    }

    /// The fields as `T`, or `None` for fields of another type.
    pub fn downcast_ref<T: ExtensionFields>(&self) -> Option<&T> {
        let fields: &dyn std::any::Any = &*self.0;
        fields.downcast_ref()
    }

    /// [`ExtensionState::downcast_ref`] for a caller that changes them.
    pub fn downcast_mut<T: ExtensionFields>(&mut self) -> Option<&mut T> {
        let fields: &mut dyn std::any::Any = &mut *self.0;
        fields.downcast_mut()
    }
}

/// The state a `Package` object holds. Its fields are the interpreter's own
/// types, so the heap reaches them through this trait alone.
pub trait PackageFields: std::any::Any + std::fmt::Debug {
    /// Appends every object these fields hold.
    fn trace(&self, out: &mut Vec<ObjRef>);
    /// A copy of these fields, holding the same objects.
    fn clone_fields(&self) -> Box<SomePackageFields>;
}

/// The fields a [`PackageState`] holds.
#[cfg(not(sendable_refs))]
pub type SomePackageFields = dyn PackageFields;
/// The fields a [`PackageState`] holds, which the check of [`Body::detach`] can't look into.
#[cfg(sendable_refs)]
pub type SomePackageFields = dyn PackageFields + Send;

/// A `Package` object's [`PackageFields`]. Cloning it clones the fields.
#[derive(Debug)]
pub struct PackageState(Box<SomePackageFields>);

impl Clone for PackageState {
    fn clone(&self) -> PackageState {
        PackageState(self.0.clone_fields())
    }
}

impl PackageState {
    pub fn new(fields: Box<SomePackageFields>) -> PackageState {
        PackageState(fields)
    }

    /// The fields as `T`, or `None` for fields of another type.
    #[inline]
    pub fn downcast_ref<T: PackageFields>(&self) -> Option<&T> {
        let fields: &dyn std::any::Any = &*self.0;
        fields.downcast_ref()
    }

    /// [`PackageState::downcast_ref`] for a caller that changes them.
    #[inline]
    pub fn downcast_mut<T: PackageFields>(&mut self) -> Option<&mut T> {
        let fields: &mut dyn std::any::Any = &mut *self.0;
        fields.downcast_mut()
    }

    /// Appends every object the fields hold.
    pub fn trace(&self, out: &mut Vec<ObjRef>) {
        self.0.trace(out);
    }
}

/// One 16-byte unit of [`AlignedBytes`], aligned as `malloc` aligns on
/// x86-64, which is what an extension may store any C object in.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(16))]
pub struct Word(u128);

/// Bytes whose first one is 16-byte aligned, with a length of their own.
#[derive(Clone, Debug, HeldBytes)]
pub struct AlignedBytes {
    #[held(skip = "counted by the length, which leaves out the last word's padding")]
    words: Vec<Word>,
    #[held(with = kept)]
    len: usize,
}

impl AlignedBytes {
    /// `len` zero bytes, in at least one word, so that even an empty run has
    /// an address no other shares.
    pub fn zeroed(len: usize) -> AlignedBytes {
        AlignedBytes {
            words: vec![Word::default(); len.div_ceil(16).max(1)],
            len,
        }
    }

    /// [`AlignedBytes::zeroed`], or `None` where the room can't be allocated.
    pub fn try_zeroed(len: usize) -> Option<AlignedBytes> {
        let count = len.div_ceil(16).max(1);
        let mut words = Vec::new();
        words.try_reserve_exact(count).ok()?;
        words.resize(count, Word::default());
        Some(AlignedBytes { words, len })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A copy of the bytes.
    pub fn to_vec(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = self
            .words
            .iter()
            .flat_map(|word| word.0.to_ne_bytes())
            .collect();
        bytes.truncate(self.len);
        bytes
    }

    /// Writes `bytes` from `at`, as far as the length reaches.
    pub fn write(&mut self, at: usize, bytes: &[u8]) {
        for (offset, byte) in bytes.iter().enumerate() {
            let index = at + offset;
            if index >= self.len {
                break;
            }
            let word = &mut self.words[index / 16];
            let mut raw = word.0.to_ne_bytes();
            raw[index % 16] = *byte;
            word.0 = u128::from_ne_bytes(raw);
        }
    }

    /// The address of the first byte.
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.words.as_mut_ptr().cast()
    }
}

/// A `Box<NativeState>` is the size of the largest variant, so a variant that
/// grows grows every native object's box, a `MutableBuffer`'s among them.
const _: () = assert!(size_of::<NativeState>() <= 72);

impl NativeState {
    /// A `Buffer`'s `length` zero bytes, at an address no other buffer shares,
    /// which an empty `Vec` would not give: an empty buffer is an object of its
    /// own.
    pub fn zeroed(length: usize) -> NativeState {
        NativeState::Data(AlignedBytes::zeroed(length))
    }

    /// [`NativeState::zeroed`], or `None` where the bytes can't be allocated.
    pub fn try_zeroed(length: usize) -> Option<NativeState> {
        AlignedBytes::try_zeroed(length).map(NativeState::Data)
    }

    /// The buffer this state holds, or `None` for state of another kind.
    pub fn buffer(&self) -> Option<&BufferState> {
        match self {
            NativeState::Buffer(state) => Some(state),
            NativeState::Stream(_)
            | NativeState::Pointer(_)
            | NativeState::Data(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// [`NativeState::buffer`] for a caller that changes the contents.
    pub fn buffer_mut(&mut self) -> Option<&mut BufferState> {
        match self {
            NativeState::Buffer(state) => Some(state),
            NativeState::Stream(_)
            | NativeState::Pointer(_)
            | NativeState::Data(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// The stream this state holds, or `None` for state of another kind.
    pub fn stream(&self) -> Option<&StreamState> {
        match self {
            NativeState::Stream(state) => Some(&**state),
            NativeState::Buffer(_)
            | NativeState::Pointer(_)
            | NativeState::Data(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// [`NativeState::stream`] for a caller that opens, reads, writes or
    /// positions it.
    pub fn stream_mut(&mut self) -> Option<&mut StreamState> {
        match self {
            NativeState::Stream(state) => Some(&mut **state),
            NativeState::Buffer(_)
            | NativeState::Pointer(_)
            | NativeState::Data(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// The address this state holds, or `None` for state of another kind.
    ///
    /// A null address is a `.Pointer` that answers `1` to `~isNull`, not the
    /// absence of one, so the two `None`s never mean the same thing.
    pub fn pointer(&self) -> Option<*mut std::ffi::c_void> {
        match self {
            NativeState::Pointer(address) => Some(*address),
            NativeState::Buffer(_)
            | NativeState::Stream(_)
            | NativeState::Data(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// A `Buffer`'s bytes, or `None` for state of another kind.
    pub fn data(&self) -> Option<&AlignedBytes> {
        match self {
            NativeState::Data(bytes) => Some(bytes),
            NativeState::Buffer(_)
            | NativeState::Stream(_)
            | NativeState::Pointer(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// The address of a `Buffer`'s first byte, which stays valid while the
    /// object does, or `None` for state of another kind.
    pub fn data_address(&mut self) -> Option<*mut std::ffi::c_void> {
        match self {
            NativeState::Data(bytes) => Some(bytes.as_mut_ptr().cast()),
            NativeState::Buffer(_)
            | NativeState::Stream(_)
            | NativeState::Pointer(_)
            | NativeState::Text(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// A `String` subclass instance's bytes, or `None` for state of another
    /// kind.
    pub fn text(&self) -> Option<&[u8]> {
        match self {
            NativeState::Text(bytes) => Some(bytes),
            NativeState::Buffer(_)
            | NativeState::Stream(_)
            | NativeState::Pointer(_)
            | NativeState::Data(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => None,
        }
    }

    /// A `Package` subclass instance's package state, or `None` for state of
    /// another kind.
    pub fn package(&self) -> Option<&PackageState> {
        match self {
            NativeState::Package(state) => Some(state),
            _ => None,
        }
    }

    /// [`NativeState::package`] for a caller that changes it.
    pub fn package_mut(&mut self) -> Option<&mut PackageState> {
        match self {
            NativeState::Package(state) => Some(state),
            _ => None,
        }
    }

    /// Appends every object this state holds.
    pub fn trace(&self, out: &mut Vec<ObjRef>) {
        match self {
            NativeState::Package(state) => state.trace(out),
            NativeState::Executable(package) => out.push(*package),
            NativeState::Buffer(_)
            | NativeState::Stream(_)
            | NativeState::Pointer(_)
            | NativeState::Data(_)
            | NativeState::Text(_)
            | NativeState::Extension(_) => {}
        }
    }

    /// Whether the object holding this state renders its string value from the
    /// state itself, as a `MutableBuffer` and a `.Pointer` do, rather than from
    /// the name every other instance answers with.
    ///
    /// Matched over the variants rather than asked of one of them, so that a
    /// state added here has to decide.
    pub fn renders_its_own_string_value(&self) -> bool {
        match self {
            NativeState::Buffer(_) | NativeState::Pointer(_) | NativeState::Text(_) => true,
            NativeState::Stream(_)
            | NativeState::Data(_)
            | NativeState::Package(_)
            | NativeState::Executable(_)
            | NativeState::Extension(_) => false,
        }
    }
}

/// The string value of a `.Pointer`, which is `0x0` for a null address and the
/// platform's `%p` rendering otherwise.
pub fn pointer_to_string(address: *mut std::ffi::c_void) -> Vec<u8> {
    if address.is_null() {
        return b"0x0".to_vec();
    }
    format!("{address:p}").into_bytes()
}

/// What a stream is, once `~init` has named it. `Unknown` is what a stream that
/// has never been opened -- or has been closed -- answers.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum StreamStatus {
    /// Never opened, or closed since.
    Unknown,
    /// Open and usable.
    Ready,
    /// A read found the end of the stream.
    NotReady,
    /// The last operation failed, carrying the errno reported.
    Error(i32),
}

/// Which of the three standard streams an object stands for, when it is one.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum StandardStream {
    In,
    Out,
    Err,
}

/// Which way a stream was opened, from the options the open parsed.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenMode {
    pub read_only: bool,
    pub write_only: bool,
    pub read_write: bool,
    pub append: bool,
    pub record_based: bool,
    /// `RECLENGTH`, or the file's own size for a `BINARY` open that gave none.
    pub record_length: u64,
}

mod open_file;
pub use open_file::{Lookahead, OpenFile, STREAM_BUFFER, WriteStop};

/// A `Stream`'s own state. The name is kept as the program wrote it, because
/// `~string` answers it verbatim; the qualified path is what anything touching
/// the file system uses.
#[derive(Debug, HeldBytes)]
pub struct StreamState {
    /// The name as given, which `~qualify` resolves and `~string` does not.
    #[held(count)]
    pub name: Vec<u8>,
    /// The name resolved against the interpreter's current directory, filled
    /// in when the stream is initialised so a later `DIRECTORY()` cannot move
    /// an already-named stream.
    #[held(skip = "replaced unrecorded when the stream is opened")]
    pub qualified: Box<[u8]>,
    /// Set by `!std_set` for `STDIN`, `STDOUT` and `STDERR`, with or without a
    /// trailing colon.
    #[held(plain)]
    pub standard: Option<StandardStream>,
    /// Set by `!handle_set` for `HANDLE:0`, `HANDLE:1` and `HANDLE:2`, which
    /// read and write through the standard stream of that number. `standard`
    /// is set with it.
    #[held(plain)]
    pub handle: Option<StandardStream>,
    /// Set by `!handle_set` for `HANDLE:n` with any other `n`, which the name
    /// holds: an open reads and writes a duplicate of descriptor `n`, which
    /// shares its file offset and which a close closes alone.
    #[held(plain)]
    pub descriptor: bool,
    #[held(plain)]
    pub status: StreamStatus,
    /// `None` until something opens the stream, and again after a close for
    /// named files. An owned persistent standard output keeps its duplicate
    /// and per-stream positions across close and reopen, gated by `status`.
    #[held(skip = "the file's buffers come and go unrecorded with each open and close")]
    pub open: Option<OpenFile>,
    #[held(plain)]
    pub mode: OpenMode,
    /// Set for `.local`'s `.STDIN`, `.STDOUT` and `.STDERR`, which write
    /// through the interpreter's own buffers and never own a descriptor.
    #[held(plain)]
    pub local: bool,
    /// What few streams have, behind a thin pointer that keeps the state at
    /// its size.
    #[held(skip = "a few words, made unrecorded by a write or an open")]
    rare: Option<Box<RareStreamState>>,
}

/// The part of a stream's state that few streams have.
#[derive(Debug, Default)]
struct RareStreamState {
    append_extent: u64,
    line_outs: LineOuts,
}

/// The lines that a stream on standard output has written with LINEOUT, one
/// after the other.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LineOuts {
    /// How many there are, from the start of the file.
    pub count: i64,
    /// The write position after the last of them, or 0 on a stream that has no
    /// position of its own.
    pub end: i64,
    /// Whether a query has told the program that `count` lines end before
    /// `end`, which needn't be the last LINEOUT's then.
    pub told: bool,
}

/// Measured by callgrind, a state eight bytes larger cost `intcall` +5.8%
/// whole process, all of it in libc's allocator.
#[cfg(not(windows))]
const _: () = assert!(size_of::<StreamState>() <= 232);

// `OpenFile` stores a Windows HANDLE in place of a Unix file descriptor.
#[cfg(windows)]
const _: () = assert!(size_of::<StreamState>() <= 240);

/// A copy is an **unopened** stream carrying the same name: a descriptor cannot
/// be cloned without either sharing a file position or a `dup(2)` that can fail
/// where `Clone` cannot. There is no answer to match: `~copy` of a stream
/// aborts the reference run (oracle defect, `corpus/oracle-crashes.txt` entry
/// 13), so this is a licensed divergence rather than a shape being reproduced.
impl Clone for StreamState {
    fn clone(&self) -> StreamState {
        StreamState {
            name: self.name.clone(),
            qualified: self.qualified.clone(),
            standard: self.standard,
            handle: self.handle,
            descriptor: self.descriptor,
            status: StreamStatus::Unknown,
            open: None,
            mode: OpenMode::default(),
            local: false,
            rare: None,
        }
    }
}

impl StreamState {
    /// The state `~init` leaves behind: named, resolved, and unopened.
    pub fn new(name: Vec<u8>, qualified: Box<[u8]>) -> StreamState {
        StreamState {
            name,
            qualified,
            standard: None,
            handle: None,
            descriptor: false,
            status: StreamStatus::Unknown,
            open: None,
            mode: OpenMode::default(),
            local: false,
            rare: None,
        }
    }

    /// The size of the file when an APPEND open opened it, and 0 for any
    /// other open: the write position cannot move to a byte within it
    /// (rexxref funct.xml, STREAM OPEN APPEND).
    pub fn append_extent(&self) -> u64 {
        self.rare.as_ref().map_or(0, |rare| rare.append_extent)
    }

    /// Sets what [`StreamState::append_extent`] answers.
    pub fn set_append_extent(&mut self, extent: u64) {
        if extent != 0 || self.rare.is_some() {
            self.rare.get_or_insert_default().append_extent = extent;
        }
    }

    /// The lines that the stream has written with LINEOUT, where it is one on
    /// standard output.
    pub fn line_outs(&self) -> LineOuts {
        self.rare
            .as_ref()
            .map_or_else(LineOuts::default, |rare| rare.line_outs)
    }

    /// Sets what [`StreamState::line_outs`] answers.
    pub fn set_line_outs(&mut self, lines: LineOuts) {
        self.rare.get_or_insert_default().line_outs = lines;
    }

    /// `state`'s own word, which `~state` answers and `~description` opens
    /// with.
    pub fn state_word(&self) -> &'static [u8] {
        match self.status {
            StreamStatus::Unknown => b"UNKNOWN",
            StreamStatus::Ready => b"READY",
            StreamStatus::NotReady => b"NOTREADY",
            StreamStatus::Error(_) => b"ERROR",
        }
    }
}

/// A `MutableBuffer`'s state: its contents, buffer length and default size.
#[derive(Clone, Debug, HeldBytes)]
pub struct BufferState {
    #[held(skip = "counted by the capacity, which a copy's bytes may not have yet")]
    pub bytes: BufferBytes,
    #[held(with = kept)]
    pub capacity: usize,
    #[held(plain)]
    pub default_size: usize,
}

/// A `MutableBuffer`'s bytes, whose address native calls in flight may hold
/// While any does ([`BufferBytes::lend`]), growth
/// moves the bytes to new storage and keeps the old until the last of those
/// calls ends ([`BufferBytes::release`]); a shrink keeps the storage.
///
/// Only the growth methods here may reallocate: the slice it dereferences to
/// cannot, and [`BufferBytes::edit`] refuses to.
#[derive(Debug)]
pub struct BufferBytes {
    bytes: Vec<u8>,
    lent: usize,
    retired: Vec<Vec<u8>>,
}

impl BufferBytes {
    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }

    /// Room for `additional` bytes past the length.
    pub fn try_reserve_exact(&mut self, additional: usize) -> Result<(), TryReserveError> {
        if self.bytes.capacity() - self.bytes.len() >= additional {
            return Ok(());
        }
        if self.lent == 0 {
            return self.bytes.try_reserve_exact(additional);
        }
        let mut moved = Vec::new();
        moved.try_reserve_exact(self.bytes.len().saturating_add(additional))?;
        moved.extend_from_slice(&self.bytes);
        self.retired.push(std::mem::replace(&mut self.bytes, moved));
        Ok(())
    }

    /// [`BufferBytes::try_reserve_exact`], aborting where `Vec`'s own growth
    /// would.
    fn reserve_exact(&mut self, additional: usize) {
        if self.try_reserve_exact(additional).is_err() {
            std::alloc::handle_alloc_error(std::alloc::Layout::new::<u8>());
        }
    }

    pub fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.reserve_exact(bytes.len());
        self.bytes.extend_from_slice(bytes);
    }

    pub fn resize(&mut self, length: usize, value: u8) {
        self.reserve_exact(length.saturating_sub(self.bytes.len()));
        self.bytes.resize(length, value);
    }

    pub fn truncate(&mut self, length: usize) {
        self.bytes.truncate(length);
    }

    pub fn clear(&mut self) {
        self.bytes.clear();
    }

    /// `Vec::shrink_to`, which keeps lent storage where it is.
    pub fn shrink_to(&mut self, capacity: usize) {
        if self.lent == 0 {
            self.bytes.shrink_to(capacity);
        }
    }

    /// Runs `edit` over the bytes as a `Vec` that it may shorten or rewrite
    /// but not grow past its capacity.
    ///
    /// # Panics
    /// Where `edit` reallocated lent storage.
    pub fn edit<R>(&mut self, edit: impl FnOnce(&mut Vec<u8>) -> R) -> R {
        let address = self.bytes.as_ptr();
        let answer = edit(&mut self.bytes);
        assert!(
            self.lent == 0 || std::ptr::eq(address, self.bytes.as_ptr()),
            "a buffer edit reallocated lent storage"
        );
        answer
    }

    /// One more native call holds the bytes' address.
    pub fn lend(&mut self) {
        self.lent += 1;
    }

    /// One call that held the bytes' address has ended; the last frees the
    /// storage growth moved them out of.
    pub fn release(&mut self) {
        self.lent = self.lent.saturating_sub(1);
        if self.lent == 0 {
            self.retired.clear();
        }
    }

    /// How many storages growth has moved the bytes out of while lent.
    pub fn retired(&self) -> usize {
        self.retired.len()
    }
}

impl Clone for BufferBytes {
    /// A copy's bytes, which no call holds.
    fn clone(&self) -> BufferBytes {
        BufferBytes::from(self.bytes.clone())
    }
}

impl From<Vec<u8>> for BufferBytes {
    fn from(bytes: Vec<u8>) -> BufferBytes {
        BufferBytes {
            bytes,
            lent: 0,
            retired: Vec::new(),
        }
    }
}

impl std::ops::Deref for BufferBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl std::ops::DerefMut for BufferBytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

impl BufferState {
    /// Room for `added` more bytes, taking the larger of what is needed and
    /// twice the capacity. Answers how far the capacity grew.
    pub fn ensure_capacity(&mut self, added: usize) -> Result<usize, TryReserveError> {
        let needed = self.bytes.len().saturating_add(added);
        if needed > self.capacity {
            let capacity = needed.max(self.capacity.saturating_mul(2));
            self.bytes.try_reserve_exact(capacity - self.bytes.len())?;
            let grown = capacity - self.capacity;
            self.capacity = capacity;
            return Ok(grown);
        }
        Ok(0)
    }

    /// Room for `length` bytes in all. Only a length past the capacity grows it,
    /// by [`Self::ensure_capacity`] for the bytes beyond the contents, so the
    /// doubling rule still applies. Answers how far the capacity grew.
    pub fn set_capacity(&mut self, length: usize) -> Result<usize, TryReserveError> {
        if length > self.capacity {
            return self.ensure_capacity(length.saturating_sub(self.bytes.len()));
        }
        Ok(0)
    }

    /// The bytes' address, writable up to the capacity answered with it.
    ///
    /// A copy's `Vec` holds only its length, so the allocation is grown to
    /// the capacity here; where that fails the capacity drops to what the
    /// allocation holds.
    pub fn writable(&mut self) -> (*mut u8, usize) {
        if self.bytes.capacity() < self.capacity
            && self
                .bytes
                .try_reserve_exact(self.capacity.saturating_sub(self.bytes.len()))
                .is_err()
        {
            self.capacity = self.bytes.capacity();
        }
        (self.bytes.as_mut_ptr(), self.capacity)
    }

    /// Zero empties the contents and takes the capacity back to `default_size`;
    /// any other size becomes the capacity and truncates contents longer than
    /// it. Answers how far the capacity grew.
    pub fn set_buffer_size(&mut self, size: usize) -> Result<usize, TryReserveError> {
        let before = self.capacity;
        if size == 0 {
            self.bytes.clear();
            if self.capacity > self.default_size {
                self.capacity = self.default_size;
                self.bytes.shrink_to(self.default_size);
            }
        } else if size != self.capacity {
            self.bytes.truncate(size);
            if size > self.bytes.capacity() {
                self.bytes.try_reserve_exact(size - self.bytes.len())?;
            } else {
                self.bytes.shrink_to(size);
            }
            self.capacity = size;
        }
        Ok(self.capacity.saturating_sub(before))
    }
}

/// Where one exposed name last sat in a [`ScopePools`]: the index of its
/// entry. Only ever a guess, which the pools check against the scope and the
/// name before trusting it, so an entry dropped or moved since costs a search
/// and never a wrong variable.
#[derive(Clone, Debug)]
pub struct PoolHint(std::cell::Cell<u32>);

impl Default for PoolHint {
    fn default() -> PoolHint {
        PoolHint(std::cell::Cell::new(u32::MAX))
    }
}

impl PoolHint {
    #[inline]
    fn get(&self) -> usize {
        usize::cast_from(self.0.get())
    }

    /// Records `entry`, or nothing where it is too wide to pack.
    #[inline]
    fn set(&self, entry: usize) {
        if let Ok(entry) = u32::try_from(entry) {
            self.0.set(entry);
        }
    }
}

/// One name a [`ScopePools`] binds: the scope it is bound in, its name, and
/// its value.
#[derive(Clone, Debug)]
pub struct PoolEntry {
    pub scope: ObjRef,
    pub name: Rc<[u8]>,
    pub value: ObjRef,
}

/// The variable pools of one object, held as one list of entries so that an
/// object with a single scope costs one allocation.
///
/// **Each scope's entries are contiguous**, in binding order, and scopes
/// follow one another in the order they first bound a name, **including a
/// scope that has dropped every name and binds again**, which goes back where
/// it was. A new name for a scope that already has entries is inserted after
/// that scope's last entry, which keeps [`ScopePools::entries`] a slice and
/// [`ScopePools::find`]'s "created last" order.
///
/// What remembers a scope's place once it has no entries is a tail of **order
/// records**, written the first time a scope drops its last name and absent
/// until then: one entry per scope that has bound a name, in first-binding
/// order, with `ObjRef::MARKER` as their scope, no name, and the scope they
/// stand for as their value. They are never read as variables, and sit after
/// every real entry. The marker is not nil because a real scope can be: a
/// method run by `~run` exposes in the nil scope.
/// They are kept in the list, not beside it, because a field here would widen
/// every object.
///
/// A name with no value is **absent** rather than present-and-empty: `DROP`
/// removes the entry, and a reader cannot tell the two apart -- measured, a
/// class method exposing `v`, assigning it, and dropping it leaves a later
/// `expose v` reading the derived name `V`, which is what a never-bound name
/// reads as. A name is shared rather than owned so that a caller binding the
/// same names on many objects (a hash store's five) can hand over a copy of
/// one it keeps instead of allocating each afresh.
#[derive(Clone, Debug, Default)]
pub struct ScopePools {
    entries: Vec<PoolEntry>,
}

impl ScopePools {
    pub fn new() -> ScopePools {
        ScopePools {
            entries: Vec::new(),
        }
    }

    /// The value `name` holds in `scope`'s pool, or `None` when the pool does
    /// not hold it -- which is the uninitialised state and not an error.
    pub fn get(&self, scope: ObjRef, name: &[u8]) -> Option<ObjRef> {
        self.entries
            .iter()
            .find(|entry| entry.scope == scope && *entry.name == *name)
            .map(|entry| entry.value)
    }

    /// [`ScopePools::get`], tried first where `hint` says the name last was.
    #[inline]
    pub fn get_hinted(&self, scope: ObjRef, name: &[u8], hint: &PoolHint) -> Option<ObjRef> {
        if let Some(entry) = self.entries.get(hint.get())
            && entry.scope == scope
            && *entry.name == *name
        {
            return Some(entry.value);
        }
        let at = self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && *entry.name == *name)?;
        hint.set(at);
        Some(self.entries[at].value)
    }

    /// [`ScopePools::set`], tried first where `hint` says the name last was.
    #[inline]
    pub fn set_hinted(&mut self, scope: ObjRef, name: &[u8], value: ObjRef, hint: &PoolHint) {
        if let Some(entry) = self.entries.get_mut(hint.get())
            && entry.scope == scope
            && *entry.name == *name
        {
            entry.value = value;
            return;
        }
        let at = self.bind(scope, name, value);
        hint.set(at);
    }

    /// Binds `name` in `scope`'s pool, creating the pool and the entry if
    /// this is the first write to either.
    pub fn set(&mut self, scope: ObjRef, name: &[u8], value: ObjRef) {
        self.bind(scope, name, value);
    }

    /// Binds `name` to `value` in `scope`'s pool, and answers where its entry
    /// is.
    fn bind(&mut self, scope: ObjRef, name: &[u8], value: ObjRef) -> usize {
        match self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && *entry.name == *name)
        {
            Some(at) => {
                self.entries[at].value = value;
                at
            }
            None => self.insert(scope, name.into(), value),
        }
    }

    /// Adds an entry the pool does not hold, after the last entry of `scope`'s
    /// run, and answers where it went. A scope with no entries goes ahead of
    /// the first scope that follows it in first-binding order, or at the end.
    fn insert(&mut self, scope: ObjRef, name: Rc<[u8]>, value: ObjRef) -> usize {
        let at = match self.entries.iter().rposition(|entry| entry.scope == scope) {
            Some(last) => last + 1,
            None if self
                .entries
                .last()
                .is_none_or(|last| !is_order_record(last)) =>
            {
                self.entries.len()
            }
            None => self.place_new_run(scope),
        };
        self.entries.insert(at, PoolEntry { scope, name, value });
        at
    }

    /// Where the first entry of `scope`, which has none, goes when order
    /// records exist: ahead of the run of the first scope after it in
    /// first-binding order that still has entries, or after the last real
    /// entry. Records `scope` as bound if it is new.
    #[cold]
    #[inline(never)]
    fn place_new_run(&mut self, scope: ObjRef) -> usize {
        let real = self
            .entries
            .iter()
            .rposition(|entry| !is_order_record(entry))
            .map_or(0, |last| last + 1);
        let Some(rank) = self.entries[real..]
            .iter()
            .position(|record| record.value == scope)
        else {
            // Order records exist here, so the last entry is one, and its
            // empty name is shared rather than allocated afresh.
            let empty = self.entries.last().map(|last| Rc::clone(&last.name));
            self.entries.push(order_record(
                scope,
                empty.unwrap_or_else(|| Rc::from(&b""[..])),
            ));
            return real;
        };
        self.entries[real + rank + 1..]
            .iter()
            .find_map(|later| {
                self.entries[..real]
                    .iter()
                    .position(|entry| entry.scope == later.value)
            })
            .unwrap_or(real)
    }

    /// [`Self::set`] for each of `entries` in turn, with each name a copy of
    /// the caller's own, and, on an empty list, room for all of them made at
    /// once.
    pub fn set_all(&mut self, scope: ObjRef, entries: &[(&Rc<[u8]>, ObjRef)]) {
        if self.entries.is_empty() {
            self.entries.reserve_exact(entries.len());
        }
        for &(name, value) in entries {
            match self
                .entries
                .iter_mut()
                .find(|entry| entry.scope == scope && *entry.name == **name)
            {
                Some(entry) => entry.value = value,
                None => {
                    self.insert(scope, Rc::clone(name), value);
                }
            }
        }
    }

    /// Binds `value` to the entry of `scope`'s pool whose name is `name`
    /// itself, the same allocation rather than equal bytes, and answers
    /// whether there was one. A caller that bound a name from a copy it keeps
    /// finds its entry this way without comparing any name's bytes.
    #[inline]
    pub fn set_shared(&mut self, scope: ObjRef, name: &Rc<[u8]>, value: ObjRef) -> bool {
        match self
            .entries
            .iter_mut()
            .find(|entry| entry.scope == scope && Rc::ptr_eq(&entry.name, name))
        {
            Some(entry) => {
                entry.value = value;
                true
            }
            None => false,
        }
    }

    /// Returns `name` to the uninitialised state in `scope`'s pool, which is
    /// what `DROP` on an exposed variable does. A name the pool never held is
    /// a no-op, exactly as `DROP` on a never-assigned local is.
    pub fn clear(&mut self, scope: ObjRef, name: &[u8]) {
        let Some(at) = self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && *entry.name == *name)
        else {
            return;
        };
        let shares_run = (at > 0 && self.entries[at - 1].scope == scope)
            || self
                .entries
                .get(at + 1)
                .is_some_and(|next| next.scope == scope);
        if !shares_run
            && self
                .entries
                .last()
                .is_none_or(|last| !is_order_record(last))
        {
            self.write_order_records();
        }
        self.entries.remove(at);
    }

    /// Appends the order records, from the list as it stands, which still
    /// holds the scope about to leave it.
    #[cold]
    #[inline(never)]
    fn write_order_records(&mut self) {
        let mut seen: Vec<ObjRef> = Vec::new();
        for entry in &self.entries {
            if seen.last() != Some(&entry.scope) {
                seen.push(entry.scope);
            }
        }
        let empty: Rc<[u8]> = Rc::from(&b""[..]);
        self.entries.extend(
            seen.into_iter()
                .map(|scope| order_record(scope, Rc::clone(&empty))),
        );
    }

    /// The value `name` holds in the pool created last that binds it, each new
    /// dictionary being chained at the head of the list.
    pub fn find(&self, name: &[u8]) -> Option<ObjRef> {
        self.entries
            .iter()
            .rev()
            .find(|entry| *entry.name == *name && !is_order_record(entry))
            .map(|entry| entry.value)
    }

    /// Every name `scope`'s pool binds, with its value, in binding order.
    #[inline]
    pub fn entries(&self, scope: ObjRef) -> &[PoolEntry] {
        let Some(start) = self.entries.iter().position(|entry| entry.scope == scope) else {
            return &[];
        };
        let run = self.entries[start..]
            .iter()
            .take_while(|entry| entry.scope == scope)
            .count();
        &self.entries[start..start + run]
    }

    /// The first `N` entries of `scope`'s run, when they all belong to
    /// `scope`, found without measuring the run.
    #[inline]
    pub fn leading<const N: usize>(&self, scope: ObjRef) -> Option<&[PoolEntry; N]> {
        let start = self.entries.iter().position(|entry| entry.scope == scope)?;
        let first = self.entries[start..].first_chunk::<N>()?;
        first
            .iter()
            .all(|entry| entry.scope == scope)
            .then_some(first)
    }

    /// `scope`'s whole run, when it is exactly `N` entries long: [`leading`]
    /// that also shows the scope binds nothing else.
    ///
    /// [`leading`]: Self::leading
    #[inline]
    pub fn only<const N: usize>(&self, scope: ObjRef) -> Option<&[PoolEntry; N]> {
        // **A run that opens the list is decided without searching**: an object
        // whose first binding was in `scope`, as a hash store's is, has that run
        // first, and since a scope's entries are contiguous it is the scope's whole
        // run. It is `N` long where its first `N` entries are the scope's and the
        // entry after them, if any, is not.
        if let Some(first) = self.entries.first_chunk::<N>()
            && first.first().is_some_and(|entry| entry.scope == scope)
        {
            let ends = self.entries.get(N).is_none_or(|next| next.scope != scope);
            return (ends && first.iter().all(|entry| entry.scope == scope)).then_some(first);
        }
        self.entries(scope).try_into().ok()
    }

    /// Appends every object these pools reach: each scope's own identity and
    /// every value bound in it.
    fn trace(&self, out: &mut Vec<ObjRef>) {
        let mut previous = None;
        for entry in &self.entries {
            if is_order_record(entry) {
                // The scope it stands for is reached through this record when it
                // has no entries. One that still has entries is pushed again
                // here, which the collector's marks absorb.
                out.push(entry.value);
                continue;
            }
            if previous != Some(entry.scope) {
                out.push(entry.scope);
                previous = Some(entry.scope);
            }
            out.push(entry.value);
        }
    }
}

/// Whether `entry` is an order record of a [`ScopePools`] rather than a
/// variable: no real scope is `ObjRef::MARKER`, which equals no handle a
/// program can hold.
fn is_order_record(entry: &PoolEntry) -> bool {
    entry.scope == ObjRef::MARKER
}

fn order_record(scope: ObjRef, empty: Rc<[u8]>) -> PoolEntry {
    PoolEntry {
        scope: ObjRef::MARKER,
        name: empty,
        value: scope,
    }
}

/// Names one method body in the dictionaries `correxxt-classes` builds.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MethodId(pub u32);

/// One method attached to a single object: the body it runs, the scope its
/// `EXPOSE` binds in, and the `Method` object it is, which the entry keeps
/// alive.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct ObjectMethod {
    pub method: MethodId,
    pub scope: ObjRef,
    pub executable: ObjRef,
}

/// The methods attached to one object rather than to its class, searched ahead
/// of the class behaviour (an instance method is added at the front of the
/// object's table).
#[derive(Clone, Debug, Default)]
pub struct ObjectMethods {
    set: Vec<(Box<[u8]>, Option<ObjectMethod>)>,
    /// The "Enhanced Subclass" `Class~enhanced` built this object from, whose
    /// instance behaviour the object dispatches against while its `class` is the
    /// receiver. Held so the object keeps it alive; the default name answers
    /// `enhanced <id>` for such an object.
    enhanced_by: Option<ObjRef>,
}

impl ObjectMethods {
    pub fn new() -> ObjectMethods {
        ObjectMethods {
            set: Vec::new(),
            enhanced_by: None,
        }
    }

    /// Marks the object one `Class~enhanced` built from `dummy`.
    pub fn mark_enhanced_by(&mut self, dummy: ObjRef) {
        self.enhanced_by = Some(dummy);
    }

    /// Whether `Class~enhanced` built this object.
    pub fn is_enhanced_instance(&self) -> bool {
        self.enhanced_by.is_some()
    }

    /// Every name `setMethod` defines, upper case, hidden entries excluded.
    pub fn defined_names(&self) -> Vec<Box<[u8]>> {
        self.set
            .iter()
            .filter(|(_, entry)| entry.is_some())
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// What this object answers for `name`: `None` when it holds no entry
    /// under it, `Some(None)` for a hidden name, and `Some(Some(method))` for
    /// one it defines.
    pub fn get(&self, name: &[u8]) -> Option<Option<ObjectMethod>> {
        Self::find(&self.set, name).copied()
    }

    /// Adds or replaces `setMethod`'s entry for `name`, in one step: any method
    /// added before under that name is removed and the new one put at the
    /// front.
    pub fn set(&mut self, name: &[u8], entry: Option<ObjectMethod>) {
        Self::write(&mut self.set, name, entry);
    }

    /// Removes `setMethod`'s entry for `name`.
    pub fn remove(&mut self, name: &[u8]) {
        self.set.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
    }

    /// Appends every object these entries reach, which is each defined
    /// method's scope and `Method` object, and the enhancing class, for
    /// [`ScopePools::trace`]'s reason.
    fn trace(&self, out: &mut Vec<ObjRef>) {
        for ObjectMethod {
            method: _,
            scope,
            executable,
        } in self.set.iter().filter_map(|(_, entry)| *entry)
        {
            out.push(scope);
            out.push(executable);
        }
        out.extend(self.enhanced_by);
    }

    fn find<'a, T>(level: &'a [(Box<[u8]>, T)], name: &[u8]) -> Option<&'a T> {
        level
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, entry)| entry)
    }

    fn write<T>(level: &mut Vec<(Box<[u8]>, T)>, name: &[u8], entry: T) {
        match level
            .iter_mut()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            Some(slot) => slot.1 = entry,
            None => level.push((name.to_ascii_uppercase().into(), entry)),
        }
    }
}

/// The payload of a [`Body::Native`]: what class the object answers to, the
/// text it renders as, and the name-to-value table it holds.
#[derive(Clone, Debug)]
pub struct NativeObject {
    class: ObjRef,
    rendered: Box<[u8]>,
    string_value: Option<Rc<[u8]>>,
    /// A name that is part of this program is borrowed, not copied for each
    /// object.
    entries: FxHashMap<Cow<'static, [u8]>, ObjRef>,
    /// `ObjRef::NIL` for an object whose builder gave it no table.
    annotations: ObjRef,
    bound: Bound,
}

/// What a `Method`, `Routine` or `Package` object is bound to, sharing one
/// slot so that every other native object stays its size.
#[derive(Clone, Debug)]
enum Bound {
    Nothing,
    /// A method object's scope.
    Scope(ObjRef),
    /// The package a `Method` or `Routine` object's code belongs to.
    Code(ObjRef),
    /// A method object's scope and the package its code belongs to.
    ScopedCode {
        scope: ObjRef,
        package: ObjRef,
    },
    /// The `INTERNAL_ROUTINES` row a routine object runs.
    RoutineRow(usize),
    /// A package object's state, boxed so that every other native object
    /// stays its size.
    Package(Box<PackageState>),
}

/// Measured: a field beside `Bound` moves every native object's box to the
/// next allocator size class, +0.19% of instructions on `hashnew.rex`.
const _: () = assert!(size_of::<NativeObject>() <= 104);

impl NativeObject {
    pub fn new(class: ObjRef, rendered: impl Into<Box<[u8]>>) -> NativeObject {
        NativeObject {
            class,
            rendered: rendered.into(),
            string_value: None,
            entries: FxHashMap::default(),
            annotations: ObjRef::NIL,
            bound: Bound::Nothing,
        }
    }

    /// The class this object answers to.
    pub fn class(&self) -> ObjRef {
        self.class
    }

    /// The bytes `SAY` prints for this object.
    pub fn rendered(&self) -> &[u8] {
        &self.rendered
    }

    /// What this object renders as in a conversion, which falls back to the
    /// default name when the class does not separate the two. See the field.
    pub fn string_value(&self) -> &[u8] {
        self.string_value.as_deref().unwrap_or(&self.rendered)
    }

    /// Gives this object a string value distinct from its default name.
    pub fn set_string_value(&mut self, bytes: &[u8]) {
        self.string_value = Some(bytes.into());
    }

    /// [`NativeObject::set_string_value`] with bytes another holder shares,
    /// so that objects rendering the same long text keep one copy of it.
    pub fn set_shared_string_value(&mut self, bytes: Rc<[u8]>) {
        self.string_value = Some(bytes);
    }

    /// `~objectName=`: replaces the answer to `~objectName`, and with it every
    /// rendering of this object, since the string value is a `~objectName`
    /// send.
    pub fn set_rendered(&mut self, rendered: &[u8]) {
        self.rendered = rendered.into();
    }

    /// The value stored under `key`, which callers hold already uppercased --
    /// every environment entry is stored under the upcased name and looked up
    /// by the upcased class name, so the case folding belongs to the caller
    /// that produced the key and not to each lookup.
    pub fn entry(&self, key: &[u8]) -> Option<ObjRef> {
        self.entries.get(key).copied()
    }

    pub fn set_entry(&mut self, key: &[u8], value: ObjRef) {
        self.entries.insert(Cow::Owned(key.to_vec()), value);
    }

    /// [`NativeObject::set_entry`] under a name that need not be copied.
    pub fn set_static_entry(&mut self, key: &'static [u8], value: ObjRef) {
        self.entries.insert(Cow::Borrowed(key), value);
    }

    /// Room for `additional` more entries, for a builder that knows how many
    /// it sets.
    pub fn reserve_entries(&mut self, additional: usize) {
        self.entries.reserve(additional);
    }

    pub fn remove_entry(&mut self, key: &[u8]) {
        self.entries.remove(key);
    }

    /// The `StringTable` this object's `~annotations` answers, or `None` for
    /// an object whose builder gave it none.
    pub fn annotations(&self) -> Option<ObjRef> {
        (self.annotations != ObjRef::NIL).then_some(self.annotations)
    }

    pub fn set_annotations(&mut self, annotations: ObjRef) {
        self.annotations = annotations;
    }

    /// The class this method object is installed on, or `None` for one nothing
    /// has installed yet.
    pub fn scope(&self) -> Option<ObjRef> {
        match self.bound {
            Bound::Scope(scope) | Bound::ScopedCode { scope, .. } => Some(scope),
            _ => None,
        }
    }

    pub fn set_scope(&mut self, scope: ObjRef) {
        self.bound = match self.bound {
            Bound::Code(package) | Bound::ScopedCode { package, .. } => {
                Bound::ScopedCode { scope, package }
            }
            _ => Bound::Scope(scope),
        };
    }

    /// The package a `Method` or `Routine` object's code belongs to, which
    /// the object keeps alive, or `None` for one that names none.
    pub fn executable_package(&self) -> Option<ObjRef> {
        match self.bound {
            Bound::Code(package) | Bound::ScopedCode { package, .. } => Some(package),
            _ => None,
        }
    }

    /// Records the package this `Method` or `Routine` object's code belongs
    /// to, keeping any scope.
    pub fn set_executable_package(&mut self, package: ObjRef) {
        self.bound = match self.bound {
            Bound::Scope(scope) | Bound::ScopedCode { scope, .. } => {
                Bound::ScopedCode { scope, package }
            }
            _ => Bound::Code(package),
        };
    }

    /// The `INTERNAL_ROUTINES` row this `Routine` object runs, which a copy
    /// carries too, or `None` for one that runs none.
    pub fn routine_row(&self) -> Option<usize> {
        match self.bound {
            Bound::RoutineRow(row) => Some(row),
            _ => None,
        }
    }

    /// Records the row this `Routine` object runs, in place of any scope.
    pub fn set_routine_row(&mut self, row: usize) {
        self.bound = Bound::RoutineRow(row);
    }

    /// The state this `Package` object holds, or `None` for another object.
    #[inline]
    pub fn package(&self) -> Option<&PackageState> {
        match &self.bound {
            Bound::Package(state) => Some(state),
            _ => None,
        }
    }

    /// [`NativeObject::package`] for a caller that changes it.
    #[inline]
    pub fn package_mut(&mut self) -> Option<&mut PackageState> {
        match &mut self.bound {
            Bound::Package(state) => Some(state),
            _ => None,
        }
    }

    /// Makes this object a package holding `state`.
    pub fn set_package(&mut self, state: PackageState) {
        self.bound = Bound::Package(Box::new(state));
    }

    /// Takes this object's package state, leaving it bound to nothing.
    pub fn take_package(&mut self) -> Option<PackageState> {
        match std::mem::replace(&mut self.bound, Bound::Nothing) {
            Bound::Package(state) => Some(*state),
            other => {
                self.bound = other;
                None
            }
        }
    }
}

/// **A `Body` is every object in the heap, and `Slot` is what the arena holds
/// one of per object**, so a variant that widens either widens the footprint of
/// programs that never construct it. Measured at 80 and 96 across a change that
/// took `Number` from 32 bytes to 40 -- `Body::Num`'s payload had headroom
/// against `Body::Stem`'s, which is what set the width then and sets it now.
const _: () = assert!(size_of::<Body>() <= 80);

impl Body {
    /// Gives this body, a clone of another one, `Rc`s of its own, and answers whether it then
    /// shares nothing with the other and holds nothing that only one thread may use.
    pub(crate) fn detach(
        &mut self,
        source: &Body,
        local: bool,
        copy_name: &mut impl FnMut(&[u8]) -> Rc<[u8]>,
    ) -> bool {
        // Each field is named, so that a new one is decided on here. Those left alone are checked
        // above, in a build with `--cfg sendable_refs`.
        match self {
            Body::Text { bytes: _, num: _ }
            | Body::Num {
                value: _,
                created_digits: _,
                created_form: _,
                text: _,
            }
            | Body::Stem {
                name: _,
                default: _,
                tails: _,
                exposed: _,
            }
            | Body::Array {
                slots: _,
                dimensions: _,
            }
            | Body::WeakRef(_)
            | Body::Class { owned: _ }
            | Body::VarRef(_)
            | Body::Hash(_)
            | Body::Cell(..) => true,
            Body::Instance {
                class: _,
                behaviour: _,
                name: _,
                pools: ScopePools { entries },
                own: _,
                native,
            } => {
                for PoolEntry {
                    scope: _,
                    name,
                    value: _,
                } in entries
                {
                    *name = copy_name(name);
                }
                match native.as_deref_mut() {
                    None
                    | Some(
                        NativeState::Buffer(_)
                        | NativeState::Data(_)
                        | NativeState::Text(_)
                        | NativeState::Package(_)
                        | NativeState::Executable(_),
                    ) => true,
                    Some(NativeState::Stream(copy)) if local => {
                        // Inspect the original: a StreamState's ordinary Clone
                        // clears the open resource and the local/ready flags.
                        let Body::Instance { native, .. } = source else {
                            return false;
                        };
                        let Some(NativeState::Stream(original)) = native.as_deref() else {
                            return false;
                        };
                        let name: &[u8] = match original.standard {
                            Some(StandardStream::In) => b"STDIN",
                            Some(StandardStream::Out) => b"STDOUT",
                            Some(StandardStream::Err) => b"STDERR",
                            None => return false,
                        };
                        if !original.local
                            || original.status != StreamStatus::Ready
                            || original.name != name
                            || original.qualified.as_ref() != name
                            || original.handle.is_some()
                            || original.descriptor
                            || original.open.is_some()
                            || original.mode != OpenMode::default()
                            || original.rare.is_some()
                        {
                            return false;
                        }
                        copy.local = true;
                        copy.status = StreamStatus::Ready;
                        true
                    }
                    Some(
                        NativeState::Stream(_)
                        | NativeState::Pointer(_)
                        | NativeState::Extension(_),
                    ) => false,
                }
            }
            Body::Native(object) => {
                let NativeObject {
                    class: _,
                    rendered: _,
                    string_value,
                    entries: _,
                    annotations: _,
                    bound: _,
                } = &mut **object;
                if let Some(text) = string_value {
                    *text = Rc::from(&**text);
                }
                true
            }
        }
    }

    /// A single-dimensional array over `slots`.
    pub fn array(slots: Vec<Option<ObjRef>>) -> Body {
        Body::Array {
            slots: ArraySlots::new(slots),
            dimensions: None,
        }
    }

    /// A `.Pointer` over `address`, an instance of `class` with no variables
    /// and no methods of its own (the object is marked as having no
    /// references).
    pub fn pointer(
        class: ObjRef,
        behaviour: BehaviourHandle,
        address: *mut std::ffi::c_void,
    ) -> Body {
        Body::Instance {
            class,
            behaviour,
            name: None,
            pools: ScopePools::new(),
            own: None,
            native: Some(Box::new(NativeState::Pointer(address))),
        }
    }

    /// The state a `Package` object holds, whether it is the class's own
    /// instance or a subclass's, or `None` for any other body.
    #[inline]
    pub fn package(&self) -> Option<&PackageState> {
        match self {
            Body::Native(native) => native.package(),
            Body::Instance {
                native: Some(state),
                ..
            } => state.package(),
            _ => None,
        }
    }

    /// [`Body::package`] for a caller that changes it.
    #[inline]
    pub fn package_mut(&mut self) -> Option<&mut PackageState> {
        match self {
            Body::Native(native) => native.package_mut(),
            Body::Instance {
                native: Some(state),
                ..
            } => state.package_mut(),
            _ => None,
        }
    }

    /// Appends every object this one can reach.
    pub fn trace(&self, out: &mut Vec<ObjRef>) {
        match self {
            // Neither reaches an `ObjRef`: a `Number` and a byte string are
            // both plain data, never a handle into the heap.
            // `Heap::collect`'s mark loop relies on this: it reads a `Text`
            // survivor's bytes and never calls `trace` on it.
            Body::Text { .. } => {}
            Body::Num { .. } => {}
            Body::Stem {
                default,
                tails,
                exposed,
                ..
            } => {
                out.extend(default.iter().copied());
                // A tombstone (`None`) reaches nothing, same as a weak
                // reference clearing to `.nil` -- it is present but dead.
                out.extend(tails.values().flatten());
                out.extend(exposed.iter().flat_map(|exposed| exposed.values().copied()));
            }
            // An empty slot reaches nothing, the same as a stem's tombstone
            // above.
            Body::Array { slots, .. } => out.extend(slots.iter().filter_map(|item| *item)),
            Body::Hash(table) => table.trace(out),
            // Every scope's pool, walked by the storage's own type -- see
            // [`ScopePools::trace`] for why the walk lives there.
            // The class handle is traced for the reason the `Native` arm
            // below traces its own: it names no arena slot today
            // ([`crate::CLASS_SLOT_BASE`]), and the arm stays correct on the
            // day a class object is allocated like anything else.
            Body::Instance {
                class,
                pools,
                own,
                native,
                ..
            } => {
                out.push(*class);
                pools.trace(out);
                if let Some(native) = native {
                    native.trace(out);
                }
                // A one-off method's scope, in the position the class handle
                // above is in and traced for the same reason.
                if let Some(own) = own {
                    own.trace(out);
                }
            }
            Body::Native(native) => {
                // The class handle travels with the values. It names no arena
                // slot today ([`crate::CLASS_SLOT_BASE`]), so the collector
                // drops it on the floor; tracing it anyway is what keeps this
                // arm correct on the day a class object is allocated like
                // anything else.
                out.push(native.class);
                out.extend(native.entries.values().copied());
                // A method object's scope, in the position the class handle
                // above is in and traced for the same reason.
                out.extend(native.scope());
                out.extend(native.executable_package());
                // Reachable from the object alone once a program holds the
                // table and drops every other handle on it.
                out.extend(native.annotations());
                if let Some(state) = native.package() {
                    state.trace(out);
                }
            }
            // Deliberately reaches nothing: a weak reference must not keep
            // its target alive.
            Body::WeakRef(_) => {}
            Body::Class { owned } => out.extend(owned.iter().copied()),
            // The owning object of an instance variable is traced because the
            // reference may be the only handle a program still has on it.
            Body::VarRef(reference) => match reference.home {
                VarRefHome::Cell(slot) => out.extend(slot.cell()),
                VarRefHome::Instance { owner, scope } => {
                    out.push(owner);
                    out.push(scope);
                }
            },
            // The value is in the root set's cell, which `Heap::collect`
            // marks when it marks this object.
            Body::Cell(..) => {}
        }
    }
}

#[derive(Clone, Debug)]
pub struct Object {
    pub behaviour: BehaviourId,
    pub body: Body,
    /// Set when the object defines an `UNINIT` method. Such an object is
    /// resurrected by the collector and reported through
    /// `CollectStats::pending_uninit` rather than swept, and is cleared
    /// through [`crate::Heap::clear_uninit_all`] once the caller reports the
    /// finalizer has run.
    pub(crate) has_uninit: bool,
    /// Set once the collector has reported this object through
    /// `CollectStats::pending_uninit`, so that a later collection resurrects it
    /// again without reporting it twice , the flag read when the pending
    /// uninits run.
    pub(crate) ready_for_uninit: bool,
    /// Set once a `GUARD WHEN` has watched one of this object's variables, and
    /// never cleared, as variable dependents stay once created: the one test a
    /// variable store or drop makes before looking for watchers.
    pub(crate) watched: bool,
    /// Set once the object has been handed to native code, and never
    /// cleared: a handle an extension kept from that call names the object
    /// from a later one for as long as it lives, as an ooRexx pointer does.
    pub(crate) lent: bool,
}

impl Object {
    /// Whether a `GUARD WHEN` has ever watched one of this object's
    /// variables. See the field.
    #[inline(always)]
    pub fn watched(&self) -> bool {
        self.watched
    }

    /// Marks this object as one whose variables a `GUARD WHEN` has watched.
    pub fn mark_watched(&mut self) {
        self.watched = true;
    }

    /// Whether the object has been handed to native code. See the field.
    #[inline(always)]
    pub fn lent(&self) -> bool {
        self.lent
    }

    /// Marks this object as one native code has been handed.
    #[inline(always)]
    pub fn mark_lent(&mut self) {
        self.lent = true;
    }

    /// Whether this object defines an `UNINIT` method. See the field.
    pub fn has_uninit(&self) -> bool {
        self.has_uninit
    }
}

/// What an instance's native state counts, kept out of line so that the check
/// for strings, numbers and collections, which are made and freed more often,
/// stays small where it is inlined.
#[inline(never)]
fn native_held_bytes(native: &Option<Box<NativeState>>) -> usize {
    native.held_bytes()
}

/// A stream's state with both boxes around it: many streams hold little else.
fn stream_held_bytes(state: &StreamState) -> usize {
    size_of::<NativeState>() + size_of::<StreamState>() + state.held_bytes()
}

/// The longest rendering of a `Num` that [`Body::held_bytes`] leaves out:
/// one that long is made where the body is only borrowed, and a longer one
/// is made only once the body is free, so that its bytes can be counted.
pub const UNCOUNTED_RENDERING: usize = 256;

/// The bytes of `text`, a `Num`'s rendering, that [`Body::held_bytes`]
/// counts: its capacity where it is longer than [`UNCOUNTED_RENDERING`].
#[inline]
fn counted_rendering(text: &Option<Vec<u8>>) -> usize {
    text.as_ref()
        .filter(|text| text.len() > UNCOUNTED_RENDERING)
        .map_or(0, Vec::capacity)
}

/// The bytes a string's kept parse holds: only the digits past the number's
/// inline buffer, which grow with the text. The box around a short parse is a
/// fixed few bytes, as the slot's own width is.
#[inline]
fn parse_held_bytes(num: &Option<Result<Box<Number>, NotNumeric>>) -> usize {
    match num {
        Some(Ok(number)) => number.heap_bytes(),
        _ => 0,
    }
}

#[cfg(test)]
mod aligned_tests {
    use super::{AlignedBytes, Word};

    /// **A buffer's bytes start 16-byte aligned**, and read back as written.
    #[test]
    fn aligned_bytes_are_aligned_and_read_back() {
        assert_eq!(std::mem::align_of::<Word>(), 16);
        let mut bytes = AlignedBytes::zeroed(20);
        assert_eq!(bytes.as_mut_ptr().addr() % 16, 0);
        bytes.write(15, b"abcdefgh");
        let read = bytes.to_vec();
        assert_eq!((read.len(), &read[15..20]), (20, &b"abcde"[..]));
    }
}
