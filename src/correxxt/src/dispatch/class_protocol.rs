//! `Class`'s own methods: its identity and graph readers, `define`, `subclass`,
//! `new`, `inherit`, the metaclass factory, and a package's `addClass`.

use super::{
    BehaviourId, Body, ClassKind, Cleared, Failure, INIT, InheritRefusal, Interp, Loud,
    NativeStarted, ObjRef, Object, ObjectMethods, OwnEntry, Primitive, Raised, Started, Then, hash,
    required_string_named_argument,
};

mod method_table;
#[cfg(test)]
mod tests;

use method_table::method_table_pairs;
pub(super) use method_table::native_define_methods;

/// `Class~baseClass`, bound as a method of `.Class`.
pub(super) fn native_base_class(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    Ok(Some(interp.classes().base_class(class)))
}

/// The class object a receiver whose messages resolve against a class's
/// **class** behaviour is, or the refusal for one that is not a class object.
pub(super) fn class_receiver(interp: &Interp, receiver: ObjRef) -> Result<ObjRef, Failure> {
    match interp.receiver_kind(receiver) {
        Ok(Primitive::Class(class)) => Ok(class),
        Ok(_) => Err(crate::Raised::receiver_kind("Class").into()),
        Err(kind) => Err(Loud::unknown_receiver(kind).into()),
    }
}

/// The argument a method that requires a class object was given, which refuses
/// an omitted argument with 88.901 and a value that is not a class object with
/// 88.914.
pub(super) fn class_argument(interp: &Interp, args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("class").into());
    };
    match interp.heap.is_class(argument) {
        true => Ok(argument),
        false => Err(Raised::argument_not_a_class("class").into()),
    }
}

/// `Class~id`: the name the class was declared with, case unmodified.
pub(super) fn native_id(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    let id = interp.class_id_text(class).to_vec();
    Ok(Some(interp.text_built(id)))
}

/// `Class~defaultName`: `The <id> class`.
pub(super) fn native_class_default_name(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    let name = interp.classes().default_name(class).to_vec();
    Ok(Some(interp.text_built(name)))
}

/// `Class~metaClass`.
pub(super) fn native_metaclass(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    Ok(Some(interp.classes().metaclass(class)))
}

/// `Class~superClass`: the class's own direct superclass, or `.nil` for
/// `.Object`. It reads the **first** entry of the superclass list and not its
/// last.
pub(super) fn native_superclass(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    Ok(Some(
        interp.classes().superclass(class).unwrap_or(ObjRef::NIL),
    ))
}

/// `Class~superClasses`: a **fresh** array of the class's own direct
/// superclasses, so it hands out a copy rather than the class's own list.
pub(super) fn native_superclasses(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    let items: Vec<Option<ObjRef>> = interp
        .classes()
        .superclasses(class)
        .iter()
        .map(|class| Some(*class))
        .collect();
    // Every item is a class identity, which lives outside the arena
    // (`correxxt_core::CLASS_SLOT_BASE`), so the allocation below cannot collect
    // one of them out from under this array.
    Ok(Some(
        interp.alloc_charged(BehaviourId::ARRAY, Body::array(items)),
    ))
}

/// `Class~isSubclassOf(class)`: whether the receiver **is** `class` or derives
/// from it, so the receiver counts as compatible with itself.
pub(super) fn native_is_subclass_of(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let other = class_argument(interp, args)?;
    let class = class_receiver(interp, receiver)?;
    let answer = interp.classes().is_a(class, other);
    Ok(Some(crate::eval::logical(answer)))
}

/// `Class~annotation(name)`, and the same method at `Method`, `Routine` and
/// `Package`: the annotation `name` holds, or `.nil`.
pub(super) fn native_annotation(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let argument = required_string_named_argument(interp, argument, "name")?;
    let name = interp.to_text(argument).to_ascii_uppercase();
    let table = interp.annotations_of(receiver)?;
    Ok(Some(
        interp.native_entry(table, &name).unwrap_or(ObjRef::NIL),
    ))
}

/// `Class~annotations`, and the same method at `Method`, `Routine` and
/// `Package`: the receiver's own annotation table.
pub(super) fn native_annotations(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.annotations_of(receiver)?))
}

/// `Class~method(name)`: the method object `name` names **in this class's own
/// instance dictionary**, and 97.1 for anything else.
pub(super) fn native_method(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("method name").into());
    };
    let argument = required_string_named_argument(interp, argument, "method name")?;
    let name = interp.to_text(argument).to_ascii_uppercase();
    let class = class_receiver(interp, receiver)?;
    match interp.classes().own_entry(class, &name) {
        None | Some(OwnEntry::Withdrawn) => {
            let target = interp.class_default_name(class).to_vec();
            Err(Raised::no_method(&target, &name).into())
        }
        Some(OwnEntry::Hidden) => Ok(Some(ObjRef::NIL)),
        Some(OwnEntry::Method(method)) => {
            let record = crate::ExecutableRecord {
                source: interp.installed_executable_source(method),
                installed: Some(method),
                routine: None,
                owns_installed: false,
            };
            Ok(Some(
                interp.method_object(class, false, &name, class, record)?,
            ))
        }
    }
}

/// `Method~scope`: the class the method object was defined at, `.nil` for a
/// method object no class has taken -- [`Interp::method_scope`] carries the
/// measurements.
pub(super) fn native_scope(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.method_scope(receiver)?))
}

/// Refuses to change a class of the library (`class.methods.library`). While the library itself is
/// installed, its own program changes them.
fn refuse_library_class(interp: &mut Interp, class: ObjRef) -> Result<(), Failure> {
    if !interp.library_bootstrap && interp.classes().is_library(class) {
        return Err(Raised::rexx_defined_class().into());
    }
    Ok(())
}

/// Who asks [`method_source_lines`] for a source, which decides what a value
/// that is neither a string nor an array raises.
#[derive(Copy, Clone)]
pub(super) enum SourceTaker {
    /// The class-creation arguments of `Package~new` take those two alone:
    /// 93.961.
    Executable,
    /// `Method~new` takes a `Method` object too: 93.974.
    Method,
    /// `Package~load`'s array argument is 88.913.
    Package,
}

pub(super) fn method_source_lines(
    interp: &mut Interp,
    source: ObjRef,
    position: &'static str,
    taker: SourceTaker,
) -> Result<Vec<Vec<u8>>, Failure> {
    // `Package~loadPackage` splits a string at its line ends, as the
    // string's `makeArray` does, so one string can hold several lines and the
    // null string none (`r[class.package.loadpackage]`); every other taker
    // reads a string as one line.
    if !matches!(taker, SourceTaker::Package) && is_source_line(interp, source) {
        return Ok(vec![interp.to_text(source).to_vec()]);
    }
    let array = if interp.array_slots_of(source).is_some() {
        Some(source)
    } else {
        let converted = interp.request_array_value(source)?;
        // An answer that is an instance of an `Array` subclass is the array
        // its slots are held in, and is sent nothing
        // (r[class.package.loadpackage.sends]).
        let converted = converted.map(|answer| array_store(interp, answer));
        // An answer that is neither an array nor `.nil` is refused as a source
        // that is neither a string nor an array, 93.961, with no
        // `REQUEST('STRING')` after it, when it came from `Object`'s own
        // `REQUEST`, that is from a `MAKEARRAY`; a `REQUEST` method of the
        // source's own that answers one is taken as having answered `.nil`
        // (`r[class.method.new.request-answer]`).
        if let Some(answer) = converted
            && answer != ObjRef::NIL
            && interp.array_slots_of(answer).is_none()
            && !interp.is_base_class(source)
            && !interp.answers_by_method(source, b"REQUEST")
        {
            return Err(Raised::source_not_string_or_array(position).into());
        }
        converted.filter(|array| interp.array_slots_of(*array).is_some())
    };
    if let Some(array) = array {
        interp.roots.activity_mut().push_temp(array);
        let slots = interp.array_slots_of(array).unwrap_or_default();
        let last_item = slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |at| at + 1);
        let mut lines = Vec::with_capacity(last_item);
        for slot in &slots[..last_item] {
            let Some(item) = *slot else {
                return Err(Raised::method_source_not_all_strings(position).into());
            };
            lines.push(array_item_line(interp, item, position)?);
        }
        return Ok(lines);
    }
    if !matches!(taker, SourceTaker::Package) && !interp.is_base_class(source) {
        let wanted = interp.text(b"STRING");
        interp.roots.activity_mut().push_temp(wanted);
        let caller = interp.caller();
        let answered = interp.send_message(source, b"REQUEST", None, &[Some(wanted)], caller)?;
        // An answer with a string value under the primitive conversion is the
        // line, and any other is no answer, with nothing sent to it
        // (`r[class.method.new.sends]`): a `MAKESTRING` answering an `Array`
        // compiles its items joined by a newline.
        if let Some(line) = answered
            && let Some(text) = interp.primitive_answer_text(line)?
        {
            return Ok(vec![text]);
        }
    }
    Err(match taker {
        SourceTaker::Executable => Raised::source_not_string_or_array(position),
        SourceTaker::Method => Raised::not_a_method_or_source(position),
        SourceTaker::Package => Raised::argument_not_single_dimensional(position),
    }
    .into())
}

/// The array that holds the slots of `value`: the store behind an instance of
/// an `Array` subclass, and `value` itself for anything else.
pub(crate) fn array_store(interp: &mut Interp, value: ObjRef) -> ObjRef {
    let plain_array = interp.object_model().held.array;
    let is_array = interp
        .class_of_value(value)
        .is_some_and(|held| interp.classes().is_a(held, plain_array));
    if is_array && interp.array_slots_of(value).is_none() {
        super::array::collection_store(interp, value)
    } else {
        value
    }
}

/// The line one item of a source array gives: a string is its own line, and
/// any other item is sent `REQUEST('STRING')`, whose answer is the line when
/// it is a string -- a `MutableBuffer` and an instance with a `MAKESTRING`
/// answer one. An item that gives no string, `.nil` among them, is the
/// 93.952 a hole is.
fn array_item_line(
    interp: &mut Interp,
    item: ObjRef,
    position: &'static str,
) -> Result<Vec<u8>, Failure> {
    if is_source_line(interp, item) {
        return Ok(interp.to_text(item).to_vec());
    }
    if item != ObjRef::NIL {
        let wanted = interp.text(b"STRING");
        interp.roots.activity_mut().push_temp(wanted);
        let caller = interp.caller();
        let answered = interp.send_message(item, b"REQUEST", None, &[Some(wanted)], caller)?;
        if let Some(line) = answered.filter(|line| is_source_line(interp, *line)) {
            return Ok(interp.to_text(line).to_vec());
        }
    }
    Err(Raised::method_source_not_all_strings(position).into())
}

/// Whether one value is a source line: a string for the whole source, and its
/// string conversion for an array's items.
fn is_source_line(interp: &Interp, value: ObjRef) -> bool {
    matches!(
        interp.receiver_kind(value),
        Ok(Primitive::String | Primitive::SmallInt)
    )
}

/// `lines` parsed as a program, or restored where they are an encoded image, or
/// the `SYNTAX` condition they raise, positioned within them (for example `1`
/// for `.Routine~new('T', 'return arg(1')` on line 2 of its caller).
fn parse_source_lines(
    interp: &mut Interp,
    name: &[u8],
    lines: &[&[u8]],
) -> Result<correxxt_parse::Program, Failure> {
    let source = match crate::compiled::lines_source(lines, name) {
        Some(restored) => restored?,
        None => correxxt_parse::ProgramSource::from_lines(lines),
    };
    correxxt_parse::program_from(source)
        .map_err(|rejected| interp.raise_parse_failure(&rejected, Some(name)))
}

/// The package an executable compiled from `parsed` resolves names through
/// after its own: `parent`, or the caller's where it is `None`, and none for
/// a restored image, which inherits no context (measured, a restored routine
/// calling one its caller defines raises 43.1).
fn executable_parent(
    interp: &mut Interp,
    parsed: &correxxt_parse::Program,
    parent: Option<ObjRef>,
) -> Result<Option<ObjRef>, Failure> {
    if !parsed.source.is_traceable() {
        return Ok(None);
    }
    match parent {
        Some(parent) => Ok(Some(parent)),
        None => interp
            .running_program()
            .map(|program| interp.package_object(crate::plan::Package::Program(program)))
            .transpose(),
    }
}

/// The compiling arm of `Method~new`: the `Method` object a source text
/// becomes, carrying no scope, for a caller that is about to install it.
pub(super) fn compile_method_source(
    interp: &mut Interp,
    name: &[u8],
    source: ObjRef,
    position: &'static str,
    taker: SourceTaker,
) -> Result<ObjRef, Failure> {
    compile_method_source_in(interp, name, source, position, taker, |_| Ok(None))
}

/// [`compile_method_source`] whose directives install into a package whose
/// parent `parent` resolves, or the caller's where it answers `None`. The
/// source is checked before `parent` runs, so a bad source and a bad context
/// together raise the source's fault. Which of the two is raised is
/// unspecified (`r[class.method.new.order]`); this is the one ooRexx raises.
pub(super) fn compile_method_source_in(
    interp: &mut Interp,
    name: &[u8],
    source: ObjRef,
    position: &'static str,
    taker: SourceTaker,
    parent: impl FnOnce(&mut Interp) -> Result<Option<ObjRef>, Failure>,
) -> Result<ObjRef, Failure> {
    let lines = method_source_lines(interp, source, position, taker)?;
    let parent = parent(interp)?;
    let borrowed: Vec<&[u8]> = lines.iter().map(Vec::as_slice).collect();
    let parsed = parse_source_lines(interp, name, &borrowed)?;
    method_from_program(interp, name, parsed, parent)
}

/// The `Method` a parsed or restored program becomes, carrying no scope.
fn method_from_program(
    interp: &mut Interp,
    name: &[u8],
    parsed: correxxt_parse::Program,
    parent: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    let parent = executable_parent(interp, &parsed, parent)?;
    method_in_package(interp, name, parsed, parent)
}

/// The `Method` a parsed program becomes, its package's parent `parent`
/// and none where it is `None`.
pub(crate) fn method_in_package(
    interp: &mut Interp,
    name: &[u8],
    parsed: correxxt_parse::Program,
    parent: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    // The method generation installs them as routine generation does; see
    // [`compile_routine_source`].
    if !parsed.directives.is_empty() {
        let parsed = crate::loaded::ReadAs::executable(name, false).of(parsed);
        return interp.install_executable(parsed, false, parent, false, |interp, id| {
            interp.compiled_method_names.insert(id, name.into());
        });
    }
    let method_class = interp.method_class();
    let object = interp.native_instance(method_class);
    // Every `Method` object this crate builds carries an annotation table, so
    // that `~annotations` and `~annotation` answer from the object rather than
    // from a way back to a directive. A compiled method has no directive and
    // its table starts empty, so `.k~define("m", 'return 1')` then
    // `.k~method("M")~annotation('x')` is `The NIL object`.
    let site = crate::environment::Annotated::Compiled(interp.compiled_methods);
    interp.compiled_methods += 1;
    interp.attach_annotations(object, site);
    interp.record_compiled_body(object, name, parsed, parent)?;
    Ok(object)
}

/// The compiling arm of `Routine~new`: [`compile_method_source_in`] answering
/// a `Routine` instead.
pub(super) fn compile_routine_source(
    interp: &mut Interp,
    name: &[u8],
    source: ObjRef,
    position: &'static str,
    parent: impl FnOnce(&mut Interp) -> Result<Option<ObjRef>, Failure>,
) -> Result<ObjRef, Failure> {
    let lines = method_source_lines(interp, source, position, SourceTaker::Executable)?;
    let parent = parent(interp)?;
    let borrowed: Vec<&[u8]> = lines.iter().map(Vec::as_slice).collect();
    let parsed = parse_source_lines(interp, name, &borrowed)?;
    routine_from_program(interp, name, parsed, parent)
}

/// The `Routine` a parsed or restored program becomes, its directives
/// installed in a package of its own.
fn routine_from_program(
    interp: &mut Interp,
    name: &[u8],
    parsed: correxxt_parse::Program,
    parent: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    // Routine generation installs them into the routine's own package, whose
    // parent is the caller's: `.Routine~new('T', .array~of('::class
    // a1'))~package~classes~hasIndex('A1')` is `1`.
    let parent = executable_parent(interp, &parsed, parent)?;
    routine_in_package(interp, name, parsed, parent)
}

/// [`method_in_package`] answering a `Routine`.
pub(crate) fn routine_in_package(
    interp: &mut Interp,
    name: &[u8],
    parsed: correxxt_parse::Program,
    parent: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    if !parsed.directives.is_empty() {
        let parsed = crate::loaded::ReadAs::executable(name, true).of(parsed);
        return interp.install_executable(parsed, true, parent, false, |interp, id| {
            interp.compiled_method_names.insert(id, name.into());
        });
    }
    let routine_class = interp.routine_class();
    let object = interp.native_instance(routine_class);
    let site = crate::environment::Annotated::Compiled(interp.compiled_methods);
    interp.compiled_methods += 1;
    interp.attach_annotations(object, site);
    interp.record_compiled_routine(object, name, parsed, parent)?;
    Ok(object)
}

/// [`Interp::scoped_method`] as a `Result`.
pub(super) fn scoped_method(
    interp: &mut Interp,
    method: ObjRef,
    scope: ObjRef,
) -> Result<(ObjRef, correxxt_core::MethodId), Failure> {
    interp
        .scoped_method(method, scope)
        .ok_or_else(|| Failure::from(Loud::unrecorded_executable()))
}

/// The `method name` argument `~define`, `~delete` and `~method` share:
/// required, string-valued, and upcased before it reaches a dictionary.
pub(super) fn method_name_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<Vec<u8>, Failure> {
    Ok(method_name_pair(interp, args)?.1)
}

/// [`method_name_argument`] with the spelling the caller wrote kept beside
/// the dictionary key.
fn method_name_pair(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, Vec<u8>), Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("method name").into());
    };
    let argument = required_string_named_argument(interp, argument, "method name")?;
    let written = interp.to_text(argument).to_vec();
    let key = written.to_ascii_uppercase();
    Ok((written, key))
}

/// `Class~define(name, method)`: install one instance method on the receiver.
pub(super) fn native_define(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    refuse_library_class(interp, class)?;
    let (written, name) = method_name_pair(interp, args)?;
    match args.get(1).copied().flatten() {
        None => {
            interp.classes().define(class, &[(&name, OwnEntry::Hidden)]);
            interp.drop_method_object(class, &name);
        }
        Some(ObjRef::NIL) => {
            interp
                .classes()
                .define(class, &[(&name, OwnEntry::Withdrawn)]);
            interp.drop_method_object(class, &name);
        }
        Some(source) => {
            let source = if interp.receiver_kind(source) == Ok(Primitive::Method) {
                source
            } else {
                compile_method_source(interp, &written, source, "method", SourceTaker::Method)?
            };
            interp
                .define_method_object(class, &name, source)
                .ok_or_else(|| Failure::from(Loud::unrecorded_executable()))?;
        }
    }
    Ok(None)
}

pub(super) fn native_subclass(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    class_factory(interp, receiver, args, ClassKind::Regular)
}

pub(super) fn native_mixin_class_factory(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    class_factory(interp, receiver, args, ClassKind::Mixin)
}

/// `Class~new(id, ...)` (`class.class.new`).
pub(super) fn native_new_class(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let metaclass = class_receiver(interp, receiver)?;
    let Some((id, rest)) = args.split_first() else {
        return Err(Raised::not_enough_method_arguments(1).into());
    };
    let id = id.ok_or_else(|| Raised::missing_named_argument("class id"))?;
    let id = required_string_named_argument(interp, id, "class id")?;
    let name = interp.to_text(id).to_vec();
    let object = interp.object_model().held.object;
    let class = interp.mint_class();
    interp
        .classes()
        .define_plain_class(class, name, metaclass, object);
    interp.copy_class_package(metaclass, class);
    charge_class(interp, class);
    interp.flag_class_uninit(class);
    begin_init(interp, class, rest)
}

/// `Object~new` for a collection class whose contents its own `INIT` sets up
/// (r[class.collection.init.early]).
pub(super) fn native_collection_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let object = new_instance(interp, class)?;
    begin_collection_init(interp, object, args)
}

/// `Object~new`: what every class that declares no `NEW` of its own answers,
/// and 93.967 for a class whose instances only a `NEW` of its own makes
/// (r[class.object.new.own-kind]).
pub(super) fn native_object_new(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    if interp.classes().has_own_kind(class) {
        let id = interp.class_id_text(class).to_vec();
        return Err(Raised::unsupported_new_method(&id).into());
    }
    native_new(interp, cleared, receiver, args)
}

/// An instance of the receiver's class, and its `INIT`.
pub(super) fn native_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let object = new_instance(interp, class)?;
    begin_init(interp, object, args)
}

/// `object`'s `INIT` send with `args`, answering `object` once it has run.
pub(super) fn begin_init(
    interp: &mut Interp,
    object: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let caller = interp.caller();
    Ok(match interp.begin_init_send(object, args, caller)? {
        Started::Ran(_) => NativeStarted::Ran(Some(object)),
        Started::Entered => NativeStarted::Entered(Then::Answer(object)),
    })
}

/// [`begin_init`] for a collection, which is listed in
/// [`Interp::init_pending`] while its `INIT` runs, so that a method that needs
/// the contents the collection class's own `INIT` sets up refuses an object
/// that `INIT` has not reached (r[class.collection.init.early]).
pub(super) fn begin_collection_init(
    interp: &mut Interp,
    object: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    interp.init_pending.push(object);
    let caller = interp.caller();
    match interp.begin_init_send(object, args, caller) {
        Ok(Started::Entered) => Ok(NativeStarted::Entered(Then::Initialized(object))),
        Ok(Started::Ran(_)) => {
            interp.init_pending.retain(|pending| *pending != object);
            Ok(NativeStarted::Ran(Some(object)))
        }
        Err(failure) => {
            interp.init_pending.retain(|pending| *pending != object);
            Err(failure)
        }
    }
}

/// The refusal of a collection method on an object whose `INIT` is running
/// and has not reached the collection class's own (SYNTAX 98.901).
pub(super) fn refuse_pending_init(interp: &mut Interp, receiver: ObjRef) -> Result<(), Failure> {
    if !interp.init_pending.contains(&receiver) {
        return Ok(());
    }
    let shown = interp.error_name_text(receiver)?;
    Err(Raised::not_initialized(&shown).into())
}

/// Takes `receiver` off the list [`begin_collection_init`] keeps: the
/// collection class's own `INIT` has been reached.
pub(super) fn init_reached(interp: &mut Interp, receiver: ObjRef) {
    if !interp.init_pending.is_empty() {
        interp.init_pending.retain(|pending| *pending != receiver);
    }
}

/// Object completion up to but not including the `INIT` send: the abstract
/// check, the behaviour, the rooting and the `UNINIT` registration, in that
/// order.
pub(super) fn new_instance(interp: &mut Interp, class: ObjRef) -> Result<ObjRef, Failure> {
    if interp.classes().is_abstract(class) {
        let id = interp.classes().id_string(class).to_vec();
        return Err(Raised::abstract_class(&id).into());
    }
    // The object's behaviour is set from the class here, once. What the class
    // holds later is a different behaviour or the same one rebuilt, and an
    // instance dispatches against the one its class held at construction.
    let behaviour = interp.classes().instance_view(class);
    let object = interp.alloc_with(
        correxxt_core::BehaviourId::OBJECT,
        Body::Instance {
            class,
            behaviour,
            name: None,
            pools: correxxt_core::ScopePools::new(),
            own: None,
            native: None,
        },
    );
    // Rooted for the `INIT` send, which allocates while nothing else holds
    // the object until it returns.
    interp.roots.activity_mut().push_temp(object);
    // See `Interp::reqstr_armed` for why an instance arms the protocol
    // outright rather than by the name a directive installed.
    interp.reqstr_armed = true;
    if interp.classes().answers_uninit(class) {
        interp.heap.set_uninit(object);
    }
    Ok(object)
}

/// `subclass` and `mixinClass` (`class.class.subclass`, `class.class.mixinclass`), as `kind` says.
///
/// An error from anything but the second `init` leaves the receiver as it was, because the new class
/// gets its superclass after everything else that can fail.
fn class_factory(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    kind: ClassKind,
) -> Result<Option<ObjRef>, Failure> {
    let superclass = class_receiver(interp, receiver)?;
    let metaclass = metaclass_argument(interp, superclass, args.get(1).copied().flatten())?;
    let name = match class_id_argument(interp, args.first().copied().flatten()) {
        Ok(name) => name,
        Err(failure) => {
            let id = args.get(..1).unwrap_or_default();
            interp.blame_native_method(b"NEW", "Class", metaclass, id);
            return Err(failure);
        }
    };
    let plain = if builds_in_place(interp, metaclass) {
        None
    } else {
        Some(send_new(interp, superclass, &name, metaclass)?)
    };
    let methods = match args.get(2).copied().flatten() {
        Some(collection) => method_objects(interp, collection)?,
        None => Vec::new(),
    };
    // A mixin class is a plain subclass until its second `init` is over (`class.class.mixinclass`).
    let class = match plain {
        Some(class) => {
            interp.classes().place(class, superclass, metaclass);
            class
        }
        None => enter_subclass(interp, superclass, &name, metaclass, ClassKind::Regular),
    };
    for (name, method) in methods {
        match method {
            Some(method) => interp
                .define_class_method_object(class, &name, method)
                .ok_or_else(Loud::unrecorded_executable)?,
            None => interp.classes().hide_class_method(class, &name),
        }
    }
    charge_class(interp, class);
    complete_class(interp, class)?;
    if kind == ClassKind::Mixin {
        interp.classes().make_mixin(class);
    }
    Ok(Some(class))
}

/// The bytes of the id for a new class (`class.class.subclass`).
fn class_id_argument(interp: &mut Interp, id: Option<ObjRef>) -> Result<Vec<u8>, Failure> {
    let id = id.ok_or_else(|| Raised::missing_named_argument("class id"))?;
    let id = required_string_named_argument(interp, id, "class id")?;
    Ok(interp.to_text(id).to_vec())
}

/// The metaclass for a new subclass of `superclass`: the one that was named, or that of the
/// superclass.
fn metaclass_argument(
    interp: &mut Interp,
    superclass: ObjRef,
    named: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    let Some(named) = named else {
        return Ok(interp.classes().metaclass(superclass));
    };
    let is_class = matches!(interp.receiver_kind(named), Ok(Primitive::Class(_)));
    if is_class && interp.classes().is_metaclass(named) {
        return Ok(named);
    }
    let shown = interp.error_name_text(named)?;
    Err(Raised::bad_metaclass(&shown).into())
}

/// The methods of a collection as method objects, each with its name in upper case and held until
/// the clause ends. `None` stands for `.nil`.
fn method_objects(
    interp: &mut Interp,
    collection: ObjRef,
) -> Result<Vec<(Vec<u8>, Option<ObjRef>)>, Failure> {
    let pairs = method_table_pairs(interp, collection)?;
    // Making one method can run others, which can change what the collection holds.
    for &(_, item) in &pairs {
        interp.roots.activity_mut().push_temp(item);
    }
    let mut methods = Vec::with_capacity(pairs.len());
    for (name, item) in pairs {
        let method = if item == ObjRef::NIL {
            None
        } else if interp.receiver_kind(item) == Ok(Primitive::Method) {
            Some(item)
        } else {
            let taker = SourceTaker::Method;
            let method = compile_method_source(interp, &name, item, "method source", taker)?;
            interp.roots.activity_mut().push_temp(method);
            Some(method)
        };
        methods.push((name.to_ascii_uppercase(), method));
    }
    Ok(methods)
}

/// What `subclass` does once the new class stands below its superclass and has its class methods:
/// the package `.nil` and the second `init` (`class.class.subclass.sends`).
fn complete_class(interp: &mut Interp, class: ObjRef) -> Result<(), Failure> {
    interp.record_packageless_class(class);
    interp.flag_class_uninit(class);
    let caller = interp.caller();
    interp.send_message(class, INIT, None, &[], caller)?;
    Ok(())
}

/// The body bytes a class is charged toward the next collection, per name its
/// two behaviours resolve, and again per method of its own: about 20 kB for a
/// subclass of `Object` with no methods of its own, and 82 kB more for ten.
/// Measured on classes that `subclass` made and an array holds, such a class
/// weighs about 1 kB, and one with ten methods given as source 65 kB. The charge
/// is more than that because a loop that makes classes and drops them has to
/// come to a collection soon.
const CLASS_BYTES_PER_NAME: usize = 200;
const CLASS_BYTES_PER_OWN_METHOD: usize = 8 << 10;

/// A new class with the id `name`, a subclass or mixin class of `class`, as `kind` says, made by
/// sending `new` to `metaclass` (`class.class.subclass.sends`) and held until the clause ends. It has
/// no class methods yet and has received only the `init` that `new` sends.
pub(crate) fn new_subclass(
    interp: &mut Interp,
    class: ObjRef,
    name: &[u8],
    metaclass: ObjRef,
    kind: ClassKind,
) -> Result<ObjRef, Failure> {
    if builds_in_place(interp, metaclass) {
        return Ok(enter_subclass(interp, class, name, metaclass, kind));
    }
    let new = send_new(interp, class, name, metaclass)?;
    interp.classes().place(new, class, metaclass);
    if kind == ClassKind::Mixin {
        interp.classes().make_mixin(new);
    }
    Ok(new)
}

/// Makes a class below `superclass` at once, for a metaclass for which [`builds_in_place`] holds.
fn enter_subclass(
    interp: &mut Interp,
    superclass: ObjRef,
    name: &[u8],
    metaclass: ObjRef,
    kind: ClassKind,
) -> ObjRef {
    let class = interp.mint_class();
    interp
        .classes()
        .define_unregistered_class(class, name, Some(superclass), kind, metaclass)
}

/// Sends `new` to `metaclass` for a subclass of `superclass`, and answers the plain class that it
/// makes, held until the clause ends.
fn send_new(
    interp: &mut Interp,
    superclass: ObjRef,
    name: &[u8],
    metaclass: ObjRef,
) -> Result<ObjRef, Failure> {
    let id = interp.text(name);
    interp.roots.activity_mut().push_temp(id);
    let caller = interp.caller();
    let answer = interp.send_message(metaclass, b"NEW", None, &[Some(id)], caller)?;
    // `class.class.metaclass-new`
    let Some(class) = answer.filter(|&answer| interp.is_class_object(answer)) else {
        let shown = interp.error_name_text(metaclass)?;
        return Err(Raised::bad_metaclass(&shown).into());
    };
    interp.roots.activity_mut().push_temp(class);
    // `class.class.deviation.32`. A plain class that the superclass descends from is no new one either.
    let classes = interp.classes();
    if !classes.is_plain(class) || classes.is_a(superclass, class) {
        return Err(Loud::metaclass_new_reused_class().into());
    }
    Ok(class)
}

/// Charges a class a program built toward the next collection, which its
/// behaviours' weight would otherwise not reach.
pub(crate) fn charge_class(interp: &mut Interp, class: ObjRef) {
    let classes = interp.classes();
    let (own, names) = classes.weight(class);
    interp.charge_unheld(names * CLASS_BYTES_PER_NAME + own * CLASS_BYTES_PER_OWN_METHOD);
}

/// Whether making a class with `metaclass` runs nothing that a program wrote and sends nothing
/// that does anything, so that nothing can tell in which steps the class is made.
pub(crate) fn builds_in_place(interp: &mut Interp, metaclass: ObjRef) -> bool {
    let modelled = interp.object_model().held.metaclass;
    let object = interp.object_model().held.object;
    let classes = interp.classes();
    classes
        .lookup_class_method(metaclass, "NEW")
        .map(|(scope, _)| scope)
        == Some(modelled)
        && classes.lookup_instance_method(metaclass, "INIT")
            == classes.lookup_instance_method(object, "INIT")
}

/// `Class~delete(name)`: take one instance method back off the receiver.
pub(super) fn native_delete(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    refuse_library_class(interp, class)?;
    let name = method_name_argument(interp, args)?;
    interp.classes().delete(class, &name);
    interp.drop_method_object(class, &name);
    Ok(None)
}

/// `Class~inherit(mixin, position)`: add a mixin to the receiver's superclass
/// list. The `INHERIT` keyword of a `::CLASS` directive reaches the same
/// function by sending this message ([`Interp::inherit_mixin`]).
pub(super) fn native_class_inherit(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    refuse_library_class(interp, class)?;
    let mixin = mixin_class_argument(interp, args)?;
    // **The position is not type-checked.** It is used in one place, to find
    // the position in the superclass list, and a value that is not in the list
    // gives index 0 and the "has not inherited" error whatever kind of object
    // it was. With `::class K` inheriting `.M1`, `.K~inherit(.M2, "abc")` is
    // `98.945`, naming class K and the value `abc` -- the second argument's
    // error and not the first's.
    let position = args.get(1).copied().flatten();
    match interp.classes().inherit(class, mixin, position) {
        Ok(()) => Ok(None),
        Err(refusal) => Err(inherit_refusal(interp, class, mixin, refusal)),
    }
}

/// `Class~uninherit(mixin)`: take a mixin back out of the receiver's
/// superclass list.
pub(super) fn native_uninherit(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    refuse_library_class(interp, class)?;
    let mixin = mixin_class_argument(interp, args)?;
    match interp.classes().uninherit(class, mixin) {
        Ok(()) => Ok(None),
        Err(refusal) => Err(inherit_refusal(interp, class, mixin, refusal)),
    }
}

/// The `mixin class` argument `~inherit` and `~uninherit` share: required, and
/// a `MIXINCLASS` class object or 98.942 naming the value.
fn mixin_class_argument(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("mixin class").into());
    };
    class_receiver(interp, argument).map_err(|_| {
        let shown = match interp.error_name_text(argument) {
            Ok(shown) => shown,
            Err(failure) => return failure,
        };
        Failure::from(Raised::inherit_needs_a_mixinclass(&shown))
    })
}

/// One [`InheritRefusal`] as the condition reported in its place, with the
/// substitutions rendered the way the message renders an object,
/// by its `~objectName`, and so it follows a rename.
fn inherit_refusal(
    interp: &mut Interp,
    class: ObjRef,
    mixin: ObjRef,
    refusal: InheritRefusal,
) -> Failure {
    let class_name = match interp.error_name_text(class) {
        Ok(class_name) => class_name,
        Err(failure) => return failure,
    };
    let mixin_name = match interp.error_name_text(mixin) {
        Ok(mixin_name) => mixin_name,
        Err(failure) => return failure,
    };
    match refusal {
        InheritRefusal::NotAMixin => Raised::inherit_needs_a_mixinclass(&mixin_name).into(),
        InheritRefusal::Recursive => Raised::recursive_inherit(&class_name, &mixin_name).into(),
        InheritRefusal::BaseClass(base) => {
            let base_name = match interp.error_name_text(base) {
                Ok(base_name) => base_name,
                Err(failure) => return failure,
            };
            Raised::inherit_base_class(&class_name, &mixin_name, &base_name).into()
        }
        InheritRefusal::NotInherited(other) => {
            let other_name = match interp.error_name_text(other) {
                Ok(other_name) => other_name,
                Err(failure) => return failure,
            };
            Raised::not_inherited(&class_name, &other_name).into()
        }
    }
}

/// `Package~addClass(name, class)` and `Package~addPublicClass(name, class)`,
/// which differ only in the public flag they hand on.
pub(super) fn native_package_add_class(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    add_installed_class(interp, cleared, receiver, args, false)
}

/// `Package~addPublicClass` -- see [`native_package_add_class`].
pub(super) fn native_package_add_public_class(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    add_installed_class(interp, cleared, receiver, args, true)
}

/// The body both `~addClass` rows share, since a second implementation is
/// where the two could come to disagree.
fn add_installed_class(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    public: bool,
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(name)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    let name = interp.to_text(name).to_vec();
    let Some(Some(class)) = args.get(1).copied() else {
        return Err(Raised::missing_named_argument("class").into());
    };
    if !interp.heap.is_class(class) {
        return Err(Raised::argument_not_a_class("class").into());
    }
    if interp.package_data(receiver).is_none() {
        return Err(crate::Raised::receiver_kind("Package").into());
    }
    if interp.is_the_rexx_package(receiver) {
        return Err(Raised::rexx_package_addition().into());
    }
    interp.add_installed_class(receiver, &name, class, public);
    Ok(Some(receiver))
}

/// `Class~package`: the package the class was defined in.
pub(super) fn native_package(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    Ok(Some(interp.package_object_for(class)?))
}

/// `Class~copy`: the refusal put over [`super::native_copy`]; its whole body is
/// the raise.
pub(super) fn native_class_copy(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let target = interp.error_name_text(receiver)?;
    Err(Raised::copy_not_supported(&target).into())
}

/// `Class~enhanced(methods, ...)` (`class.class.enhanced`).
pub(super) fn native_enhanced(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    let Some((methods, rest)) = args.split_first() else {
        return Err(Raised::not_enough_method_arguments(1).into());
    };
    let methods = methods.ok_or_else(|| Raised::missing_named_argument("methods"))?;
    // `class.class.enhanced.class`: a class for this call alone has the methods.
    let metaclass = interp.classes().metaclass(class);
    let made = new_subclass(
        interp,
        class,
        b"Enhanced Subclass",
        metaclass,
        ClassKind::Regular,
    )?;
    complete_class(interp, made)?;
    let mut entries = Vec::new();
    for (name, method) in method_objects(interp, methods)? {
        let method = match method {
            None => None,
            Some(method) => {
                let (object, method) = scoped_method(interp, method, ObjRef::NIL)?;
                interp.hold_method_object(made, false, &name, object);
                Some(method)
            }
        };
        entries.push((name, method));
    }
    interp.classes().put_in_front(made, &entries);
    charge_class(interp, made);
    let caller = interp.caller();
    let answer = interp
        .send_message(made, b"NEW", None, rest, caller)?
        .ok_or_else(|| Raised::no_result(b"NEW"))?;
    mark_enhanced(interp, answer, made, class);
    Ok(Some(answer))
}

/// Makes `answer`, which `new` of `made`, the class made for an `enhanced`, answered, an object of
/// `class`. Does nothing to an object that `made` didn't make (`class.class.deviation.32`).
fn mark_enhanced(interp: &mut Interp, answer: ObjRef, made: ObjRef, class: ObjRef) {
    if interp.heap.is_class(answer) {
        if interp.classes().class_of(answer) == made {
            interp.classes().set_class_of(answer, class);
            interp.class_owns(answer, made);
        }
        return;
    }
    if let Some(Object {
        body: Body::Instance {
            class: held, own, ..
        },
        ..
    }) = interp.heap.get_mut(answer)
        && *held == made
    {
        *held = class;
        own.get_or_insert_with(|| Box::new(ObjectMethods::new()))
            .mark_enhanced_by(made);
    }
}

/// Whether `Class~enhanced` built `value`, which
/// [`crate::environment::default_object_name`] is not given because the
/// answer takes no article.
pub(super) fn is_enhanced_instance(interp: &Interp, value: ObjRef) -> bool {
    matches!(
        interp.heap.get(value).map(|object| &object.body),
        Some(Body::Instance { own: Some(own), .. }) if own.is_enhanced_instance()
    )
}
