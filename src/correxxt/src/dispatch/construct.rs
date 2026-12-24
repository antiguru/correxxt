//! The native `~new` methods no class's own module holds, the capacity
//! `~init`, and `Pointer`'s and `WeakReference`'s methods.

use super::{
    Arity, ArrayArgument, Body, Cleared, Failure, Interp, Loud, MESSAGE_ARGUMENTS, MESSAGE_NAME,
    MESSAGE_SCOPE, MESSAGE_TARGET, NativeMethod, ObjRef, Raised, SourceTaker, array_argument,
    class_receiver, compile_method_source_in, compile_routine_source, decode_message_name, hash,
    native, new_instance, option_method_argument, optional_length_argument,
    required_string_argument, required_string_named_argument,
};

/// `Pointer`'s and `WeakReference`'s instance methods. Chained into
/// `ObjectModel::build` beside [`super::NATIVE_METHODS`].
pub(super) static NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    // `=` and `==` name one function and `\\=` and `\\==` name the other, each
    // a row rather than a second implementation for the reason `Object`'s
    // pairs give.
    ("Pointer", "=", Arity::Fixed(1), native_pointer_equal),
    ("Pointer", "==", Arity::Fixed(1), native_pointer_equal),
    ("Pointer", "\\=", Arity::Fixed(1), native_pointer_not_equal),
    ("Pointer", "\\==", Arity::Fixed(1), native_pointer_not_equal),
    ("Pointer", "ISNULL", Arity::Fixed(0), native_pointer_is_null),
    // `WeakReference`'s `Value` is bound with no arguments.
    (
        "WeakReference",
        "VALUE",
        Arity::Fixed(0),
        native_weak_reference_value,
    ),
];

/// `StringTable~new` and `Directory~new`: an empty hash collection, each of
/// which allocates and then sends `INIT` with the whole argument list.
pub(super) fn native_hash_collection_new(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    // **A `Directory` a program makes is a collection, not the environment.**
    // `NativeObject`'s map holds its keys already uppercased, by its callers,
    // and a `.Directory~new` does not: measured, `d['lower'] = 1` leaves
    // `allIndexes` reading `lower` and `d['LOWER']` answering `.nil`. So a
    // collection gets the object-keyed store with a string-key protocol on
    // top.
    hash::native_hash_new(interp, cleared, receiver, args)
}

/// `Directory~new`: the hash body above for `.Directory` itself, and
/// [`native_new`]'s plain instance for a subclass.
pub(super) fn native_directory_new(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    if class == interp.object_model().held.directory {
        native_hash_collection_new(interp, cleared, receiver, args)
    } else {
        super::class_protocol::native_collection_new(interp, cleared, receiver, args)
    }
}

/// A hash collection's `~init(size)`: the store sized for the initial-size
/// argument.
pub(super) fn native_capacity_init(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let capacity = optional_length_argument(interp, args, 0)?.unwrap_or(0);
    hash::initialize_store(interp, receiver, capacity)?;
    Ok(None)
}

/// `Message~new(target, message, ...)`: a message object whose send has not
/// been made.
pub(super) fn native_message_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    if args.len() < 2 {
        return Err(Raised::not_enough_method_arguments(2).into());
    }
    if args[0].is_none() {
        return Err(Raised::missing_named_argument("message target").into());
    }
    let (name, scope) = decode_message_name(interp, args[1])?;
    let arguments = match args.get(2) {
        None => Vec::new(),
        Some(None) => return Err(Raised::missing_named_argument("argument style").into()),
        Some(Some(_)) => match option_method_argument(interp, args, 2, "AI")? {
            Some(b'A') => {
                if args.len() < 4 {
                    return Err(Raised::not_enough_method_arguments(4).into());
                }
                if args.len() > 4 {
                    return Err(Raised::too_many_method_arguments(4).into());
                }
                let Some(array) = args[3] else {
                    return Err(Raised::missing_named_argument("message arguments").into());
                };
                array_argument(interp, array, ArrayArgument::Named("message arguments"))?
            }
            _ => args[3..].to_vec(),
        },
    };
    let object = if class == interp.object_model().held.message {
        interp.native_instance(class)
    } else {
        new_instance(interp, class)?
    };
    let target = args[0].expect("checked above");
    interp.set_native_entry(object, MESSAGE_TARGET, target);
    let name = interp.text(&name);
    interp.set_native_entry(object, MESSAGE_NAME, name);
    if let Some(scope) = scope {
        interp.set_native_entry(object, MESSAGE_SCOPE, scope);
    }
    let arguments = interp.security_arguments_array(&arguments);
    interp.set_native_entry(object, MESSAGE_ARGUMENTS, arguments);
    super::begin_init(interp, object, &[])
}

/// `Method~new(name, source [, context] ...)` and `Routine~new(name, source [,
/// context] ...)`: the first two are required, the context is resolved as
/// `newFile`'s is, and `INIT` gets the arguments after it. The two
/// constructors share one argument handling.
pub(super) fn native_executable_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let name = executable_name_argument(interp, args)?;
    let Some(source) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_named_argument("source").into());
    };
    let (routine, base) = executable_base(interp, class);
    let context = args.get(2).copied().flatten();
    let parent = |interp: &mut Interp| match context {
        Some(context) => executable_context(interp, context, b"NEW", 3),
        None => Ok(None),
    };
    let name = interp.to_text(name).to_vec();
    // Its directives install under the method's own level.
    let object = interp.primitive_level(receiver, b"NEW", args, |interp| {
        if routine {
            compile_routine_source(interp, &name, source, "source", parent)
        } else {
            compile_method_source_in(
                interp,
                &name,
                source,
                "source",
                SourceTaker::Executable,
                parent,
            )
        }
    })?;
    if class != base {
        native_as_instance(interp, object, class, base)?;
    }
    super::begin_init(interp, object, args.get(3..).unwrap_or_default())
}

/// The scope-pool entry, under `Method`'s, `Routine`'s or `Package`'s scope,
/// that holds a subclass instance's annotation table.
pub(super) const SUBCLASS_ANNOTATIONS: &[u8] = b"ANNOTATIONS";

/// Completion of an executable or package `object` that `base`'s constructor
/// built: it becomes an instance of `class`, a subclass of `base`, keeping its
/// identity, so every record kept against the object still reaches it. An
/// object an earlier call already made an instance takes `class`'s behaviour.
pub(super) fn native_as_instance(
    interp: &mut Interp,
    object: ObjRef,
    class: ObjRef,
    base: ObjRef,
) -> Result<(), Failure> {
    if interp.classes().is_abstract(class) {
        let id = interp.classes().id_string(class).as_bytes().to_vec();
        return Err(Raised::abstract_class(&id).into());
    }
    let behaviour = interp.classes().instance_behaviour_handle(class);
    let Some(held) = interp.heap.get_mut(object) else {
        return Err(Loud::unknown_receiver("a value whose object is no longer live").into());
    };
    match &mut held.body {
        Body::Native(native) => {
            let mut pools = correxxt_core::ScopePools::new();
            if let Some(table) = native.annotations() {
                pools.set(base, SUBCLASS_ANNOTATIONS, table);
            }
            let state = match native.take_package() {
                Some(state) => Some(correxxt_core::NativeState::Package(state)),
                None => native
                    .executable_package()
                    .map(correxxt_core::NativeState::Executable),
            };
            held.body = Body::Instance {
                class,
                behaviour,
                name: None,
                pools,
                own: None,
                native: state.map(Box::new),
            };
        }
        Body::Instance {
            class: held_class,
            behaviour: held_behaviour,
            ..
        } => {
            *held_class = class;
            *held_behaviour = behaviour;
        }
        _ => return Err(Loud::unknown_receiver("an object this crate did not build").into()),
    }
    // See `Interp::reqstr_armed`, which `new_instance` arms for the same
    // reason.
    interp.reqstr_armed = true;
    if interp.classes().has_uninit(class) {
        interp.heap.set_uninit(object);
    }
    Ok(())
}

/// `Method~newFile(name [, context])` and `Routine~newFile(name [, context])`:
/// the executable a file's own text becomes, then `INIT` with no arguments.
pub(super) fn native_new_file(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let name = executable_name_argument(interp, args)?;
    let (routine, base) = executable_base(interp, class);
    let parent = match args.get(1).copied().flatten() {
        Some(context) => executable_context(interp, context, b"NEWFILE", 2)?,
        None => None,
    };
    let name = interp.to_text(name).to_vec();
    let object = interp.new_file_executable(&name, routine, parent, false)?;
    if class != base {
        native_as_instance(interp, object, class, base)?;
    }
    super::begin_init(interp, object, &[])
}

/// Whether `class` is `Routine` or a subclass of it, and the base class,
/// `Routine` or `Method`, whose executable it builds.
fn executable_base(interp: &mut Interp, class: ObjRef) -> (bool, ObjRef) {
    let routine_class = interp.routine_class();
    if interp.classes().is_a(class, routine_class) {
        (true, routine_class)
    } else {
        (false, interp.method_class())
    }
}

/// `newFile`'s and `new`'s context argument, at `position` of `method`,
/// resolved to the package the executable resolves names against. `None` is
/// the caller's own package, which is what an absent argument and
/// `"PROGRAMSCOPE"` both mean -- measured, the two answer the caller's
/// `::ROUTINE` alike at rc 0.
fn executable_context(
    interp: &mut Interp,
    context: ObjRef,
    method: &[u8],
    position: usize,
) -> Result<Option<ObjRef>, Failure> {
    let class = interp.class_of_value(context);
    let resolved = if class == Some(interp.package_class()) {
        interp.package_data(context).map(|_| context)
    } else if class == Some(interp.routine_class()) || class == Some(interp.method_class()) {
        interp.executable_context_package(context)?
    } else if class == Some(interp.string_class())
        && interp
            .to_text(context)
            .eq_ignore_ascii_case(b"PROGRAMSCOPE")
    {
        return Ok(None);
    } else {
        None
    };
    match resolved {
        Some(package) => Ok(Some(package)),
        // The found value is its string *conversion*, not its string value:
        // measured, `.array~of(1)` reports `found "1"` where `.NIL` reports
        // `found "The NIL object"`.
        None => {
            let found = interp.to_text(context).to_vec();
            Err(Raised::argument_not_in_list(
                method,
                position,
                "\"PROGRAMSCOPE\", Method, Routine, or Package object",
                &found,
            )
            .into())
        }
    }
}

/// The external-method and external-routine loaders. Neither completes a
/// subclass's object: sent to one, each answers the base class's.
pub(super) fn native_load_external(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver_class = class_receiver(interp, receiver)?;
    let name = executable_name_argument(interp, args)?;
    let (routine, class) = executable_base(interp, receiver_class);
    let Some(descriptor) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_named_argument("descriptor").into());
    };
    let descriptor = required_string_named_argument(interp, descriptor, "descriptor")?;
    let descriptor = interp.to_text(descriptor).to_vec();
    let name = interp.to_text(name).to_vec();
    let Some((library, entry)) = external_specification(&descriptor, &name) else {
        return Err(Raised::bad_external_specification(&descriptor).into());
    };
    // **The keyword is case-insensitive and the library name is not**, so
    // `library REXX file_separator` and `LiBrArY REXX file_separator` each
    // answer a `Method`, while `LIBRARY rexx file_separator` and `LIBRARY Rexx
    // file_separator` answer `.nil`.
    if let Some(package) = crate::internal_routines::Package::named(&library) {
        // An internal package's routine table is not this registry.
        if routine {
            let Some(row) = crate::internal_routines::package_routine(package, &entry) else {
                return Ok(Some(ObjRef::NIL));
            };
            let index = crate::internal_routines::index_of(row);
            return Ok(Some(interp.internal_routine_object(index)));
        }
        let Some(external) = native::package_entry_point(package, &entry) else {
            return Ok(Some(ObjRef::NIL));
        };
        let object = interp.native_instance(class);
        interp.attach_empty_annotations(object);
        interp.record_rexx_external_method(object, external);
        return Ok(Some(object));
    }
    // The procedure the shared code is keyed by, as [`crate::LibraryCodeKey`]
    // documents, or `None` where nothing answers the name. **Neither a library
    // that is not there nor a procedure it does not export raises**:
    // `.Method~loadExternalMethod('x', 'LIBRARY zorkolib RegExp_Parse')` and
    // the same naming `rxregexp NoSuchEntry` both answer `The NIL object`, and
    // `.Routine~loadExternalRoutine` answers it for the same two.
    let procedure = match interp.resolve_library(&library) {
        crate::LibraryLoad::Loaded(loaded) => {
            if routine {
                loaded.routine(&entry).map(|row| row.name.clone())
            } else {
                loaded.method(&entry).map(|_| entry.clone())
            }
        }
        crate::LibraryLoad::Missing => None,
        // For example, 98.982 on the first ask, as `Package~loadLibrary` raises
        // it.
        crate::LibraryLoad::Version => {
            return Err(Raised::library_version(&library).into());
        }
        crate::LibraryLoad::Raised(failure) => return Err(failure),
    };
    let Some(procedure) = procedure else {
        return Ok(Some(ObjRef::NIL));
    };
    let code = interp.library_code(crate::LibraryCodeKey {
        library,
        procedure,
        routine,
    });
    // A routine is the library's own object for the row, the one an
    // imported-routine table answers.
    if routine {
        return Ok(Some(interp.library_routine_object(code)));
    }
    let object = interp.native_instance(class);
    interp.attach_empty_annotations(object);
    interp.record_loaded_executable(object, code);
    Ok(Some(object))
}

/// A `loadExternal*` descriptor split into its library and its entry point,
/// or `None` for one that is not an external name specification.
fn external_specification(descriptor: &[u8], name: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut words = descriptor
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|word| !word.is_empty());
    if !words.next()?.eq_ignore_ascii_case(b"LIBRARY") {
        return None;
    }
    let library = words.next()?.to_vec();
    let entry = words.next().map_or_else(|| name.to_vec(), <[u8]>::to_vec);
    if words.next().is_some() {
        return None;
    }
    Some((library, entry))
}

/// The `name` argument `Method` and `Routine` share:
/// `stringArgument(pgmname, "name")`.
fn executable_name_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    match args.first().copied().flatten() {
        Some(name) => required_string_named_argument(interp, name, "name"),
        None => Err(Raised::missing_named_argument("name").into()),
    }
}

/// `String~new(value, ...)`: a string carrying `value`'s own bytes.
pub(super) fn native_string_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let Some(Some(value)) = args.first().copied() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let text = required_string_argument(interp, value, 1)?;
    if class != interp.object_model().held.string {
        let bytes: Box<[u8]> = interp.to_text(text).into();
        let held = bytes.len();
        let object = new_instance(interp, class)?;
        let Some(correxxt_core::Object {
            body: Body::Instance { native, .. },
            ..
        }) = interp.heap.get_mut(object)
        else {
            unreachable!("new_instance allocates a Body::Instance")
        };
        *native = Some(Box::new(correxxt_core::NativeState::Text(bytes)));
        interp.charge_unheld(held);
        return super::begin_init(interp, object, &args[1..]);
    }
    let bytes = interp.to_text(text).to_vec();
    let object = interp.text_built(bytes);
    interp.roots.activity_mut().push_temp(object);
    super::begin_init(interp, object, &args[1..])
}

/// `Stem~new(name, ...)`: a stem object whose name is the optional argument.
pub(super) fn native_stem_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let name = match args.first().copied().flatten() {
        Some(value) => {
            let text = required_string_argument(interp, value, 1)?;
            interp.to_text(text).into_owned()
        }
        None => Vec::new(),
    };
    let stem_class = interp.object_model().held.stem;
    let object = interp.alloc_with(
        correxxt_core::BehaviourId::STEM,
        Body::Stem {
            name: name.into(),
            default: None,
            tails: correxxt_core::Tails::new(),
            exposed: None,
        },
    );
    interp.roots.activity_mut().push_temp(object);
    let object = if class == stem_class {
        object
    } else {
        let instance = new_instance(interp, class)?;
        interp.set_pool_variable(instance, stem_class, super::hash::stem::STEM_STORE, object);
        instance
    };
    let rest = args.get(1..).unwrap_or_default();
    super::begin_init(interp, object, rest)
}

/// `Pointer~new` and `Buffer~new`: the raise that is their whole body.
pub(super) fn native_unsupported_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    let id = interp.class_id_text(class).as_bytes().to_vec();
    Err(Raised::unsupported_new_method(&id).into())
}

/// The address a `.Pointer` holds, or `None` for anything else.
pub(crate) fn pointer_address(interp: &Interp, value: ObjRef) -> Option<*mut std::ffi::c_void> {
    match &interp.heap.get(value)?.body {
        Body::Instance {
            native: Some(state),
            ..
        } => state.pointer(),
        _ => None,
    }
}

/// Anything that is not a `.Pointer` compares unequal, and two `.Pointer`s
/// compare on their addresses.
fn pointers_are_equal(
    interp: &Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<bool, Failure> {
    let other = args
        .first()
        .copied()
        .flatten()
        .ok_or_else(|| Failure::from(Raised::missing_method_argument(1)))?;
    let Some(other) = pointer_address(interp, other) else {
        return Ok(false);
    };
    Ok(pointer_address(interp, receiver) == Some(other))
}

fn native_pointer_equal(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let equal = pointers_are_equal(interp, receiver, args)?;
    Ok(Some(crate::eval::logical(equal)))
}

fn native_pointer_not_equal(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let equal = pointers_are_equal(interp, receiver, args)?;
    Ok(Some(crate::eval::logical(!equal)))
}

fn native_pointer_is_null(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let null = pointer_address(interp, receiver).is_none_or(|address| address.is_null());
    Ok(Some(crate::eval::logical(null)))
}

/// The entry `WeakReference`'s scope pool binds the referent cell to, in the
/// position [`super::object_protocol::COLLECTION_STORES`]' entries are in.
pub(super) const WEAK_REFERENT: &[u8] = b"REFERENT";

/// The cell `WEAK_REFERENT` holds: a `Body::WeakRef` allocated for `referent`.
fn weak_referent_cell(interp: &mut Interp, referent: ObjRef) -> ObjRef {
    let cell = interp.alloc_with(correxxt_core::BehaviourId::OBJECT, Body::WeakRef(referent));
    interp.roots.activity_mut().push_temp(cell);
    cell
}

/// `WeakReference~new(value, ...)`: a reference that does not keep `value`
/// alive.
pub(super) fn native_weak_reference_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let Some(referent) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let scope = interp.object_model().held.weak_reference;
    let object = new_instance(interp, class)?;
    let cell = weak_referent_cell(interp, referent);
    interp.set_pool_variable(object, scope, WEAK_REFERENT, cell);
    let rest: Vec<Option<ObjRef>> = args.iter().skip(1).copied().collect();
    super::begin_init(interp, object, &rest)
}

/// `WeakReference~value`: the referent, or `.nil` once the collector has
/// cleared it.
fn native_weak_reference_value(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let scope = interp.object_model().held.weak_reference;
    let cell = interp
        .pools_of(receiver)
        .and_then(|pools| pools.get(scope, WEAK_REFERENT));
    let referent = match cell.and_then(|cell| interp.heap.get(cell).map(|object| &object.body)) {
        Some(Body::WeakRef(referent)) => *referent,
        _ => ObjRef::NIL,
    };
    Ok(Some(referent))
}
