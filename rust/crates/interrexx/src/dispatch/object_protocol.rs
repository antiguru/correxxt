//! `Object`'s own methods: identity, hashing, the operators, `objectName`,
//! `setMethod`, `copy`, `request`, and `run`/`send`/`start` with the `Message`
//! readers.

use interrexx_core::HashSeed;

use crate::scheduler::{First, ParkReason, Scheduler, StartedSend};

use super::{
    Behaviour, BehaviourId, Body, Cleared, DEFAULTNAME, Failure, Interp, Loud, MESSAGE_ARGUMENTS,
    MESSAGE_CONDITION, MESSAGE_NAME, MESSAGE_PARTIES, MESSAGE_RESULT, MESSAGE_SCOPE,
    MESSAGE_TARGET, NativeStarted, OBJECTNAME, ObjRef, ObjectMethod, ObjectMethodWrite, Operator,
    Primitive, Raised, Resolution, SourceTaker, Started, Then, UNNAMED_METHOD, class_argument,
    compile_method_source, is_enhanced_instance, method_name_argument, pointer_address,
    required_string_argument, required_string_named_argument, scoped_method,
};

/// It takes no arguments, does nothing, and answers nothing.
pub(super) fn native_no_op(
    _interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(None)
}

/// `Object~hasMethod(name)`: whether the receiver's behaviour answers `name`.
pub(super) fn native_has_method(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let argument = required_string_argument(interp, argument, 1)?;
    let name = String::from_utf8_lossy(&interp.to_text(argument).to_ascii_uppercase()).into_owned();
    // **The object's own dictionary answers first**, so a `setMethod` name
    // reports `.true` and a hidden one reports `.false` even where the class
    // defines it -- the first answers `.true` and a send after the second raises.
    if let Some(entry) = interp.own_method_entry(receiver, name.as_bytes()) {
        return Ok(Some(crate::eval::logical(entry.is_some())));
    }
    // **A receiver with no class here is loud, not `.false`.** `send_message`
    // screens for it before any method runs, so this arm is unreachable today;
    // answering `.false` from it anyway would make this the one place in the module
    // where a gap becomes an answer, and the answer would be wrong. **Which
    // dictionary is asked follows the receiver**: with `::class K` plus
    // `::method m class`: `.K~hasMethod('M')` is `.true` and
    // `.K~hasMethod('LENGTH')` is `.false`, so a class object is asked about its
    // class behaviour and not about `.Class`'s instances.
    let behaviour = match interp.receiver_behaviour(receiver) {
        Ok(behaviour) => behaviour,
        Err(kind) => return Err(Loud::unknown_receiver(kind).into()),
    };
    let classes = &interp.object_model().classes;
    let answers = match behaviour {
        Behaviour::Instance { methods, .. } => classes.has_method_at(methods, &name),
        Behaviour::ClassSide(class) => classes.class_has_method(class, &name),
    };
    Ok(Some(crate::eval::logical(answers)))
}

/// `Object~defaultName`: the receiver's class id with an article in front.
pub(super) fn native_default_name(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(class) = native_class(interp, cleared, receiver, &[])? else {
        return Err(Loud::unknown_receiver("a value with no class of its own").into());
    };
    // **An enhanced object takes no article**, returning before the `a`/`an`
    // choice. For example, `.Object~subclass('K')~enhanced(t)~defaultName` is
    // `enhanced K`.
    let enhanced = is_enhanced_instance(interp, receiver);
    let id = interp.classes().id_string(class);
    let name = if enhanced {
        crate::value::enhanced_object_name(id)
    } else {
        crate::environment::default_object_name(id)
    };
    Ok(Some(interp.text_built(name.into_bytes())))
}

/// `Object~class`: the class whose behaviour answers this receiver's messages
/// -- the behaviour's owning class.
pub(super) fn native_class(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let kind = match interp.receiver_kind(receiver) {
        Ok(kind) => kind,
        Err(gap) => return Err(Loud::unknown_receiver(gap).into()),
    };
    let model = interp.object_model();
    Ok(Some(match kind {
        Primitive::String | Primitive::SmallInt => model.string,
        Primitive::Object => model.object,
        Primitive::Array => model.array,
        Primitive::Package => model.package,
        Primitive::Method => model.method,
        Primitive::Routine => model.routine,
        Primitive::Context => model.context,
        Primitive::StackFrame => model.stack_frame,
        Primitive::RexxInfo => model.rexx_info,
        Primitive::Message => model.message,
        Primitive::VariableReference => model.variable_reference,
        Primitive::Stem => model.stem,
        Primitive::Class(class) => model.classes.class_of(class),
        Primitive::Instance { class, .. } => class,
    }))
}

/// `Object~isA(class)`: whether the receiver's **class** is `class` or a
/// subclass of it. It asks the class and not the receiver.
pub(super) fn native_is_a(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let other = class_argument(interp, args)?;
    // `native_class` answers a class object for every receiver kind, so the
    // `None` a `NativeMethod` may now answer is not one of its outcomes -- and
    // a refusal rather than an `expect`, this crate's rule for an internal
    // inconsistency.
    let Some(own) = native_class(interp, cleared, receiver, &[])? else {
        return Err(Loud::unknown_receiver("a value with no class of its own").into());
    };
    let answer = interp.classes().is_a(own, other);
    Ok(Some(crate::eval::logical(answer)))
}

/// `Object~identityHash`.
pub(super) fn native_identity_hash(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let bits = receiver.bits().to_string().into_bytes();
    Ok(Some(interp.text_built(bits)))
}

/// `RexxNilObject::getHashValue`, whose member is stamped with this sentinel
/// rather than derived from anything.
const NIL_HASH: u64 = 0xdead_beef;

/// A string's hash value: the keyed hash of its characters under the
/// interpreter's `seed` (`r[class.string.hashcode]`). Strings that collide
/// under one seed do not in general collide under another, which is what
/// keeps a program from choosing keys that share one probe path.
#[inline]
pub(super) fn string_hash(seed: HashSeed, bytes: &[u8]) -> u64 {
    seed.hash(bytes)
}

/// A class's hash value: an unkeyed hash of its id, the same in every run.
/// Only a string's hash code takes the seed.
fn class_hash(id: &[u8]) -> u64 {
    let mut hash: u64 = 0;
    for byte in id {
        hash = hash
            .wrapping_mul(31)
            .wrapping_add(i64::from(byte.cast_signed()).cast_unsigned());
    }
    hash
}

/// `Object~hashCode`: the hash value rendered as its own eight bytes,
/// little-endian.
pub(super) fn native_hash_code(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let value = hash_value(interp, receiver);
    Ok(Some(interp.text_built(value.to_le_bytes().to_vec())))
}

/// The hash value as a number, which is what [`native_hash_code`] renders and
/// what the mapped collections' store hashes an index by. Split out for the
/// second caller, not changed.
pub(super) fn hash_value(interp: &mut Interp, receiver: ObjRef) -> u64 {
    if receiver == ObjRef::NIL {
        return NIL_HASH;
    }
    match interp.receiver_kind(receiver) {
        Ok(Primitive::String | Primitive::SmallInt) => {
            string_hash(interp.hash_seed, &interp.to_text(receiver))
        }
        Ok(Primitive::Class(class)) => class_hash(interp.classes().id_string(class).as_bytes()),
        // A string's hash value is the bytes' hash for a subclass instance as
        // well, and a copy of `.nil` keeps `.nil`'s member.
        Ok(Primitive::Instance { behaviour, .. }) => {
            let nil = interp.object_model().nil_behaviour;
            match super::string::subclass_text(interp, receiver) {
                Some(text) => string_hash(interp.hash_seed, text),
                None if behaviour == nil => NIL_HASH,
                None => receiver.bits(),
            }
        }
        _ => receiver.bits(),
    }
}

/// The one operand every `Object` operator method requires, or 93.903.
pub(super) fn operator_argument(args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    match args.first().copied() {
        Some(Some(argument)) => Ok(argument),
        _ => Err(Raised::missing_method_argument(1).into()),
    }
}

/// `Object~"="` and `Object~"=="`: each a direct identity test rather than a
/// comparison of renderings.
pub(super) fn native_object_identical(
    _interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let other = operator_argument(args)?;
    Ok(Some(crate::eval::logical(receiver == other)))
}

/// `Object~"\="`, `"\=="`, `"<>"` and `"><"`: [`native_object_identical`]'s
/// negation.
pub(super) fn native_object_different(
    _interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let other = operator_argument(args)?;
    Ok(Some(crate::eval::logical(receiver != other)))
}

/// `Object~"||"` and `Object~""`: the string request on the receiver and then
/// that string's own concatenation.
pub(super) fn native_object_concat(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    concat_through_string_value(interp, Operator::Concatenate, receiver, args)
}

/// `Object~" "`: [`native_object_concat`] with the one separating space.
pub(super) fn native_object_concat_blank(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    concat_through_string_value(interp, Operator::Blank, receiver, args)
}

/// The shared body of the two above: the receiver's string value, then
/// [`Interp::apply_binary`] on it, which concatenates the receiver's string
/// with the other operand and converts the other operand exactly as every
/// other concatenation does.
fn concat_through_string_value(
    interp: &mut Interp,
    op: Operator,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let other = operator_argument(args)?;
    let frame = interp.roots.activity_mut().push_frame();
    let joined = interp
        .required_string_value(receiver)
        .and_then(|alias| {
            interp.roots.activity_mut().push_temp(alias);
            interp.apply_binary(op, alias, other)
        })
        .map(Some);
    interp.roots.activity_mut().pop_frame(frame);
    joined
}

/// `Object~string`: the receiver's readable string representation, which is an
/// `OBJECTNAME` send, except for a `String`, whose own override answers
/// itself.
pub(super) fn native_string(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // A `String` subclass instance answers its bytes, and a `Stem` subclass
    // instance its stem's.
    if super::string::subclass_text(interp, receiver).is_some() {
        return Ok(Some(super::string::base_string(interp, receiver)));
    }
    if let Some(store) = interp.stem_subclass_store(receiver) {
        let text = interp.stem_string_representation(store)?;
        return Ok(Some(interp.text_built(text)));
    }
    // `Pointer` overrides the send below: `p~objectName = 'zzz'` leaves
    // `p~string` answering the address.
    if pointer_address(interp, receiver).is_some() {
        let text = interp.default_string_value_text(receiver);
        return Ok(Some(interp.text_built(text)));
    }
    // **Sent rather than shortcut for an instance**, whose `OBJECTNAME` a
    // program can replace: `::METHOD defaultName` returning `overridden` makes
    // `o~string` answer `overridden`.
    let sent = match interp.receiver_kind(receiver) {
        Ok(Primitive::Instance { .. }) => true,
        Ok(Primitive::Class(class)) => declared_class(interp, class),
        _ => false,
    };
    if sent {
        let caller = interp.caller();
        let send =
            |interp: &mut Interp| interp.send_message(receiver, OBJECTNAME, None, &[], caller);
        // A level of its own where the send reaches a Rexx method.
        let own_name = interp.answers_by_method(receiver, OBJECTNAME);
        let answered = if own_name || interp.answers_by_method(receiver, DEFAULTNAME) {
            interp.primitive_level(receiver, b"STRING", &[], send)?
        } else {
            send(interp)?
        };
        if let Some(answered) = answered {
            let text = match own_name {
                true => interp.object_name_answer_text(receiver, answered)?,
                false => interp.default_string_value_text(answered),
            };
            return Ok(Some(interp.text_built(text)));
        }
        let text = interp.default_string_value_text(receiver);
        return Ok(Some(interp.text_built(text)));
    }
    let text = match interp.is_stem_object(receiver) {
        true => interp.stem_string_representation(receiver)?,
        false => interp.string_value_text(receiver)?,
    };
    Ok(Some(interp.text_built(text)))
}

/// Whether `class` is one a program made rather than one of the language's
/// own. Only such a class can carry its own `DEFAULTNAME` on its class side
/// (98.985 refuses additions to the language's classes), so only its rendering
/// sends one, as `objectName` does for a class whose behaviour is not
/// primitive.
fn declared_class(interp: &mut Interp, class: ObjRef) -> bool {
    let id = interp.classes().id_string(class).to_string();
    interp.classes().system_lookup(&id) != Some(class)
}

/// `DEFAULTNAME` sent to `receiver` by the primitive `OBJECTNAME`, under its
/// level where that reaches a Rexx method.
fn default_name_sent(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let caller = interp.caller();
    let send = |interp: &mut Interp| interp.send_message(receiver, DEFAULTNAME, None, &[], caller);
    if interp.answers_by_method(receiver, DEFAULTNAME) {
        interp.primitive_level(receiver, OBJECTNAME, &[], send)
    } else {
        send(interp)
    }
}

/// `Object~objectName`: the name something gave this object, or the default
/// name for one nothing has named.
pub(super) fn native_object_name(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let kind = interp
        .receiver_kind(receiver)
        .map_err(|kind| Failure::from(Loud::unknown_receiver(kind)))?;
    let name = match kind {
        // `defaultName` from `.String`'s own id; `native_object_name_set`
        // names no string.
        Primitive::String | Primitive::SmallInt => b"a String".to_vec(),
        // **A set name, or the answer to a `DEFAULTNAME` send.** The object's
        // own `Object`-scope variable is read and, for anything that is not a
        // base class, `DEFAULTNAME` is sent rather than derived -- so a class
        // overriding `defaultName` decides what an unnamed instance answers,
        // and a name set afterwards wins over it.
        Primitive::Instance { .. } => match interp.instance_name(receiver) {
            Some(held) => held,
            None => {
                let answered = default_name_sent(interp, receiver)?;
                match answered {
                    Some(answered) => interp.default_string_value_text(answered),
                    None => interp.default_string_value_text(receiver),
                }
            }
        },
        // Derived from the class id rather than read through
        // `string_value_text`, which for this receiver answers the *referenced*
        // value: `~objectName` is the reference's own and is one of the names
        // its `UNKNOWN` never sees. For example, `vr = 5; o = >vr; say
        // o~objectName` is `a VariableReference` where `say o~string` is `5`.
        Primitive::VariableReference => match interp.heap.object_name(receiver) {
            Some(name) => name.to_vec(),
            None => crate::environment::default_object_name("VariableReference").into_bytes(),
        },
        // The object's own `rendered` bytes rather than `string_value_text`,
        // which for this receiver answers the **traceback line**:
        // `StackFrameClass` overrides `stringValue()` and leaves
        // `defaultName()` alone, the split `NativeObject::string_value`
        // carries. For example, six renderings of one frame: `say f`,
        // `~string`, `~makeString` and an `Array` join are the traceback line
        // where `~objectName` and `~defaultName` are `a StackFrame`. Read
        // rather than derived, so a name `~objectName=` has set still wins --
        // measured, `f~objectName = 'tagged'` then `f~objectName` is `tagged`
        // while `say f` is unchanged.
        Primitive::StackFrame => match interp.heap.get(receiver).map(|held| &held.body) {
            Some(Body::Native(native)) => native.rendered().to_vec(),
            _ => return Err(Loud::receiver_class("a stack frame this crate did not build").into()),
        },
        // Derived for the same reason, and the two answers part here too: a
        // stem's `string_value_text` is its default. For example, `s. = 'dflt';
        // o = s.; say o~objectName` is `a Stem` where `say o~string` is `dflt`.
        Primitive::Stem => match interp.heap.object_name(receiver) {
            Some(name) => name.to_vec(),
            None => crate::environment::default_object_name("Stem").into_bytes(),
        },
        Primitive::Class(class) if declared_class(interp, class) => {
            match interp.classes().set_name(class) {
                Some(held) => held.as_bytes().to_vec(),
                None => match default_name_sent(interp, receiver)? {
                    Some(answered) => interp.default_string_value_text(answered),
                    None => interp.default_string_value_text(receiver),
                },
            }
        }
        Primitive::Object
        | Primitive::Array
        | Primitive::Class(_)
        | Primitive::Package
        | Primitive::Method
        | Primitive::Routine
        | Primitive::Context
        | Primitive::RexxInfo
        | Primitive::Message => interp.default_string_value_text(receiver),
    };
    Ok(Some(interp.text_built(name)))
}

/// `Object~objectName=`: replaces what `~objectName` answers, and with it
/// every rendering of the object. It answers nothing.
pub(super) fn native_object_name_set(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let argument = required_string_argument(interp, argument, 1)?;
    let name = interp.to_text(argument).into_owned();
    let kind = interp
        .receiver_kind(receiver)
        .map_err(|kind| Failure::from(Loud::unknown_receiver(kind)))?;
    match kind {
        Primitive::Class(class) => {
            let name = String::from_utf8_lossy(&name).into_owned();
            interp.classes().set_object_name(class, &name);
        }
        Primitive::Instance { .. } => {
            let Some(object) = interp.heap.get_mut(receiver) else {
                return Err(
                    Loud::unknown_receiver("a value whose object is no longer live").into(),
                );
            };
            match &mut object.body {
                Body::Instance { name: held, .. } => *held = Some(name.as_slice().into()),
                other => unreachable!("an instance receiver is Body::Instance, got {other:?}"),
            }
        }
        Primitive::Package
        | Primitive::Method
        | Primitive::Routine
        | Primitive::Context
        | Primitive::StackFrame
        | Primitive::RexxInfo
        | Primitive::Message => {
            let Some(object) = interp.heap.get_mut(receiver) else {
                return Err(
                    Loud::unknown_receiver("a value whose object is no longer live").into(),
                );
            };
            match &mut object.body {
                Body::Native(native) => native.set_rendered(&name),
                other => {
                    unreachable!("each of these receivers is Body::Native, got {other:?}")
                }
            }
        }
        Primitive::Array | Primitive::VariableReference | Primitive::Stem => {
            interp.heap.set_object_name(receiver, &name);
        }
        // A String is value-based (Deviation 36).
        Primitive::String | Primitive::SmallInt => {
            return Err(Loud::object_name_of_a_value().into());
        }
        // `.nil`'s own behaviour hides `OBJECTNAME=`, so only a scope
        // override reaches it here.
        Primitive::Object => interp.set_nil_name(&name),
    }
    Ok(None)
}

/// `Object~setMethod(name, method, scope)`: attach one method to this object
/// alone.
pub(super) fn native_set_method(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let name = method_name_argument(interp, args)?;
    let source = match args.get(1).copied().flatten() {
        None => None,
        Some(source) if interp.receiver_kind(source) == Ok(Primitive::Method) => Some(source),
        Some(source) => Some(compile_method_source(
            interp,
            &name,
            source,
            "method",
            SourceTaker::Method,
        )?),
    };
    // The method object is built ahead of the checks, then the instance method
    // is defined over a fresh scope copy: the method's `.context~executable` is
    // not the object `setMethod` was given.
    let source = match source {
        None => None,
        Some(object) => {
            let (floated, _) = scoped_method(interp, object, ObjRef::NIL)?;
            interp.roots.activity_mut().push_temp(floated);
            Some(floated)
        }
    };
    let scope = set_method_scope(interp, receiver, args)?;
    check_restricted_method(interp, receiver, b"SETMETHOD")?;
    let entry = match source {
        None => None,
        Some(floated) => {
            let (executable, method) = scoped_method(interp, floated, scope)?;
            Some(ObjectMethod {
                method,
                scope,
                executable,
            })
        }
    };
    interp.write_object_method(receiver, &name, ObjectMethodWrite::Set(entry))?;
    Ok(None)
}

/// `Object~unsetMethod(name)`: take back a `setMethod` definition.
pub(super) fn native_unset_method(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let name = method_name_argument(interp, args)?;
    check_restricted_method(interp, receiver, b"UNSETMETHOD")?;
    interp.write_object_method(receiver, &name, ObjectMethodWrite::Remove)?;
    Ok(None)
}

/// `setMethod`'s third argument: which variable pool the new method's
/// `EXPOSE` reaches.
fn set_method_scope(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let Some(Some(option)) = args.get(2).copied() else {
        return Ok(ObjRef::NIL);
    };
    let option = required_string_named_argument(interp, option, "scope option")?;
    let text = interp.to_text(option).to_vec();
    if text.eq_ignore_ascii_case(b"OBJECT") {
        return interp
            .class_of_value(receiver)
            .ok_or_else(|| Loud::unknown_receiver("a value with no class of its own").into());
    }
    if text.eq_ignore_ascii_case(b"FLOAT") {
        return Ok(ObjRef::NIL);
    }
    Err(Raised::not_one_of(3, b"\"FLOAT\" or \"OBJECT\"", &text).into())
}

/// The fourth access check: `run`, `setMethod` and `unsetMethod` may be sent
/// only from a method of the receiving object itself or from a class method of
/// a class it is an instance of.
fn check_restricted_method(
    interp: &mut Interp,
    receiver: ObjRef,
    name: &[u8],
) -> Result<(), Failure> {
    let caller = interp.caller();
    // A routine or program context has no sender, which the private check
    // refuses first: `run`, `setMethod` and `unsetMethod` are each private, so
    // `check_private`'s own `caller.receiver()` arm has already answered for a
    // caller with no receiver.
    let Some(sender) = caller.receiver() else {
        return Err(Raised::restricted_method(name).into());
    };
    if sender == receiver {
        return Ok(());
    }
    // A class method of a class this object is an instance of.
    if interp.is_class_object(sender)
        && let Some(class) = interp.class_of_value(receiver)
        && interp.classes().is_a(class, sender)
    {
        return Ok(());
    }
    Err(Raised::restricted_method(name).into())
}

/// `Object~copy`: a new object with the receiver's methods and an equivalent
/// set of object variables holding the same values.
pub(super) fn native_copy(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    copy_object(interp, receiver).map(Some)
}

/// [`native_copy`]'s copy of `receiver`, left on the temps.
fn copy_object(interp: &mut Interp, receiver: ObjRef) -> Result<ObjRef, Failure> {
    // **An `Array` and a `Stem` are copyable too**, and each keeps its own
    // behaviour: `.Array~of('x','y')~copy~class~id` is `Array` and a stem's is
    // `Stem`. The clone below is what makes both deep -- the slots and the
    // tails travel with the body, so appending to the copy leaves the receiver
    // alone (`a~items` 2 against `b~items` 3) and a tail written on the copy
    // does not appear on the receiver.
    let behaviour = match interp.receiver_kind(receiver) {
        Ok(Primitive::Instance { .. } | Primitive::Message) => interrexx_core::BehaviourId::OBJECT,
        Ok(Primitive::Array) => interrexx_core::BehaviourId::ARRAY,
        Ok(Primitive::Stem) => interrexx_core::BehaviourId::STEM,
        // A value carried in its handle is its own copy (D15).
        Ok(Primitive::SmallInt) => return Ok(receiver),
        Ok(Primitive::String) if interp.heap.get(receiver).is_none() => return Ok(receiver),
        Ok(Primitive::String) => interrexx_core::BehaviourId::STRING,
        // `StackFrameClass` has no `copy` of its own: a frame's copy is a
        // different object answering the same `~type`, `~line` and `~context`.
        Ok(Primitive::StackFrame) => interrexx_core::BehaviourId::OBJECT,
        // For example, a copy reads and writes the variable the original names.
        Ok(Primitive::VariableReference) => interrexx_core::BehaviourId::OBJECT,
        Ok(Primitive::Method | Primitive::Routine) => {
            interp.roots.activity_mut().push_temp(receiver);
            let copy = interp
                .copy_method_object(receiver)
                .ok_or_else(|| Failure::from(Loud::unrecorded_executable()))?;
            return Ok(copy);
        }
        // A field copy, then the deep copy's tables.
        Ok(Primitive::Package) => interrexx_core::BehaviourId::OBJECT,
        // Reached only through a scope override, `.nil`'s own behaviour
        // hiding `COPY`.
        Ok(Primitive::Object) => return Ok(copy_nil(interp)),
        // rexxref forbids copying each of these on every route: `copy` raises
        // 93.970 for a plain send, and a scope override reaches the generic
        // copy, which copies.
        Ok(Primitive::Class(_) | Primitive::Context | Primitive::RexxInfo) => {
            let target = interp.string_value_text(receiver)?;
            return Err(Raised::copy_not_supported(&target).into());
        }
        Err(kind) => return Err(Loud::unknown_receiver(kind).into()),
    };
    // The allocation below collects first, and while the cloned body is a
    // local the collector does not walk, every value in it is reachable from
    // the receiver and from nowhere else.
    interp.roots.activity_mut().push_temp(receiver);
    let package = interp.package_data(receiver).is_some();
    if package {
        interp.build_package_shares(receiver)?;
    }
    let Some(source) = interp.heap.get(receiver) else {
        return Err(Loud::unknown_receiver("a value whose object is no longer live").into());
    };
    let mut body = source.body.clone();
    // A stem copy copies each tail's own value, so an exposed tail comes over
    // as one that holds none.
    if let Body::Stem { exposed, .. } = &mut body {
        *exposed = None;
    }
    // A `String` subclass instance's text is charged as `String~new` charges
    // it, since `Body::held_bytes` does not report it.
    let text = match &body {
        Body::Instance {
            native: Some(state),
            ..
        } => state.text().map_or(0, <[u8]>::len),
        _ => 0,
    };
    let copy = interp.alloc_charged(behaviour, body);
    interp.charge_unheld(text);
    interp.roots.activity_mut().push_temp(copy);
    duplicate_collection_stores(interp, copy);
    duplicate_stem_store(interp, copy);
    duplicate_executable(interp, receiver, copy);
    if package {
        duplicate_package_tables(interp, copy)?;
    }
    if let Some(name) = interp.heap.object_name(receiver).map(<[u8]>::to_vec) {
        interp.heap.set_object_name(copy, &name);
    }
    if interp.is_message(copy) {
        reset_copied_message(interp, copy);
    }
    if interp.answers_uninit(copy) {
        interp.heap.set_uninit(copy);
    }
    // An `EventSemaphore` copy is posted where the receiver is; its state is
    // not in the body. A `MutexSemaphore` copy starts free (Deviation 136).
    if interp.event_posted(receiver) {
        interp.set_event_posted(copy);
    }
    Ok(copy)
}

/// `.nil`'s copy, left on the temps: a distinct `Object` with `.nil`'s methods
/// and its name, as a generic copy clones it. For example, the copy is not
/// `.nil`, renders `The NIL object` and answers `an Object` for `~defaultName`.
fn copy_nil(interp: &mut Interp) -> ObjRef {
    let model = interp.object_model();
    let (class, behaviour) = (model.object, model.nil_behaviour);
    let body = Body::Instance {
        class,
        behaviour,
        name: Some(interp.nil_name().into()),
        pools: interrexx_core::ScopePools::new(),
        own: None,
        native: None,
    };
    let copy = interp.alloc_charged(BehaviourId::OBJECT, body);
    interp.roots.activity_mut().push_temp(copy);
    copy
}

/// A copy keeps no outcome and has its own array of the objects `~notify`
/// named.
fn reset_copied_message(interp: &mut Interp, copy: ObjRef) {
    interp.remove_native_entry(copy, MESSAGE_RESULT);
    interp.remove_native_entry(copy, MESSAGE_CONDITION);
    if let Some(parties) = interp.native_entry(copy, MESSAGE_PARTIES) {
        let slots = interp.array_slots_of(parties).unwrap_or_default();
        let parties = interp.alloc_charged(
            BehaviourId::ARRAY,
            Body::Array {
                dimensions: None,
                slots: slots.into(),
            },
        );
        interp.set_native_entry(copy, MESSAGE_PARTIES, parties);
    }
}

/// The pool entries a collection's CONTENTS live in, as (scope class, name).
pub(super) const COLLECTION_STORES: &[(&str, &[u8])] = &[
    ("Array", b"ITEMS"),
    ("List", b"CHAIN"),
    ("Table", b"HASHINDEXES"),
    ("Table", b"HASHITEMS"),
    ("Table", b"HASHNEXT"),
    ("Table", b"HASHBUCKETS"),
    // A `Directory`'s method table travels with the copy and is its own: the
    // copy duplicates it rather than sharing it. Measured: `g = f~copy` then
    // `g~unsetMethod('M')` leaves `f['M']` answering.
    ("Table", b"METHODINDEXES"),
    ("Table", b"METHODITEMS"),
    ("Table", b"METHODNEXT"),
    ("Table", b"METHODBUCKETS"),
];

/// Replaces each of [`COLLECTION_STORES`] on `copy` with an array of its own.
fn duplicate_collection_stores(interp: &mut Interp, copy: ObjRef) {
    for (scope_name, entry) in COLLECTION_STORES {
        let Some(scope) = interp.classes().lookup(scope_name) else {
            continue;
        };
        let held = match interp.heap.get(copy).map(|object| &object.body) {
            Some(Body::Instance { pools, .. }) => pools.get(scope, entry),
            _ => return,
        };
        let Some(held) = held else { continue };
        let Some(slots) = interp.array_slots_of(held) else {
            continue;
        };
        let fresh = interp.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
        interp.roots.activity_mut().push_temp(fresh);
        interp.set_pool_variable(copy, scope, entry, fresh);
    }
}

/// Replaces a `Stem` subclass instance's stem on `copy` with one of its own,
/// whose tails hold the same values.
fn duplicate_stem_store(interp: &mut Interp, copy: ObjRef) {
    let Some(store) = interp.stem_subclass_store(copy) else {
        return;
    };
    let Some(held) = interp.heap.get(store) else {
        return;
    };
    let mut body = held.body.clone();
    if let Body::Stem { exposed, .. } = &mut body {
        *exposed = None;
    }
    // A stem's body holds nothing outside its slot, so nothing is charged.
    let fresh = interp.alloc_with(BehaviourId::STEM, body);
    interp.roots.activity_mut().push_temp(fresh);
    let scope = interp.object_model().stem;
    interp.set_pool_variable(copy, scope, super::hash::stem::STEM_STORE, fresh);
}

/// Carries a `Method` or `Routine` subclass instance's executable records,
/// and an annotation table of its own, over to `copy`, as
/// [`Interp::copy_method_object`] does for a base one.
fn duplicate_executable(interp: &mut Interp, original: ObjRef, copy: ObjRef) {
    interp.copy_executable_records(original, copy);
    let model = interp.object_model();
    for scope in [model.method, model.routine] {
        let held = interp
            .pools_of(copy)
            .and_then(|pools| pools.get(scope, super::construct::SUBCLASS_ANNOTATIONS));
        let Some(body) = held.and_then(|table| interp.heap.get(table).map(|t| t.body.clone()))
        else {
            continue;
        };
        let fresh = interp.alloc_with(BehaviourId::OBJECT, body);
        interp.roots.activity_mut().push_temp(fresh);
        duplicate_collection_stores(interp, fresh);
        interp.set_pool_variable(copy, scope, super::construct::SUBCLASS_ANNOTATIONS, fresh);
    }
}

/// `copy`'s `.ROUTINES` table and annotation table become copies of their own.
/// Every other table the copy holds it shares, and its routine, class and
/// import fields are copies already, being the body's own.
fn duplicate_package_tables(interp: &mut Interp, copy: ObjRef) -> Result<(), Failure> {
    let routines = crate::environment::PackageTable::Routines.index();
    if let Some(table) = interp
        .package_data(copy)
        .and_then(|data| data.tables[routines])
    {
        let fresh = copy_object(interp, table)?;
        if let Some(data) = interp.package_data_mut(copy) {
            data.tables[routines] = Some(fresh);
        }
    }
    let scope = interp.object_model().package;
    let annotations = match interp.heap.get(copy).map(|held| &held.body) {
        Some(Body::Native(native)) => native.annotations(),
        Some(Body::Instance { pools, .. }) => {
            pools.get(scope, super::construct::SUBCLASS_ANNOTATIONS)
        }
        _ => None,
    };
    if let Some(table) = annotations {
        let fresh = copy_object(interp, table)?;
        match interp.heap.get_mut(copy).map(|held| &mut held.body) {
            Some(Body::Native(native)) => native.set_annotations(fresh),
            Some(Body::Instance { .. }) => {
                interp.set_pool_variable(
                    copy,
                    scope,
                    super::construct::SUBCLASS_ANNOTATIONS,
                    fresh,
                );
            }
            _ => {}
        }
    }
    Ok(())
}

/// `Object~run(method [, option [, argument ...]])`: run a method on this
/// object as if the object had defined it.
pub(super) fn native_run(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(source)) = args.first().copied() else {
        return Err(Raised::missing_named_argument("method").into());
    };
    let (executable, method) = run_method(interp, source)?;
    interp.roots.activity_mut().push_temp(executable);
    let values = run_arguments(interp, args)?;
    check_restricted_method(interp, receiver, b"RUN")?;
    // For example, `.context~executable` in a method `run` ran is the object
    // `run` was given the first time and a copy after.
    interp.primitive_level(receiver, b"RUN", args, |interp| {
        invoke_executable(
            interp,
            method,
            executable,
            receiver,
            UNNAMED_METHOD,
            &values,
        )
    })
}

/// Runs `method` on `receiver` under the `.nil` scope as the send of `name`,
/// where no dictionary entry names the `Method` object `executable` it runs
/// for: the activation carries that object for `.context~executable`.
pub(super) fn invoke_executable(
    interp: &mut Interp,
    method: interrexx_core::MethodId,
    executable: ObjRef,
    receiver: ObjRef,
    name: &[u8],
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let resolution = Resolution {
        scope: ObjRef::NIL,
        method,
    };
    if interp.security_armed {
        return invoke_armed_executable(interp, resolution, executable, receiver, name, args);
    }
    let started = interp.begin_invoke(resolution, None, receiver, name, args)?;
    if let Started::Entered = started
        && interp.method_bodies.contains_key(&method)
    {
        interp.activation_mut().cold_mut().executable = Some(executable);
    }
    interp.complete_send(started)
}

/// [`invoke_executable`] once a manager has been installed. `Method~run` is
/// not a send, so this call's pass through the seam asks no manager. The seam
/// consumes the mark on this call's own pass, so it reaches no other send.
#[cold]
#[inline(never)]
fn invoke_armed_executable(
    interp: &mut Interp,
    resolution: Resolution,
    executable: ObjRef,
    receiver: ObjRef,
    name: &[u8],
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    interp.unasked_run = true;
    let started = interp.begin_invoke(resolution, None, receiver, name, args);
    interp.unasked_run = false;
    let started = started?;
    if let Started::Entered = started
        && interp.method_bodies.contains_key(&resolution.method)
    {
        interp.activation_mut().cold_mut().executable = Some(executable);
    }
    interp.complete_send(started)
}

/// The `Method` object `~run`'s first argument becomes and the identity it
/// runs under: the name `RUN`, no scope and the kind `method`.
fn run_method(
    interp: &mut Interp,
    source: ObjRef,
) -> Result<(ObjRef, interrexx_core::MethodId), Failure> {
    let object = if interp.receiver_kind(source) == Ok(Primitive::Method) {
        source
    } else {
        compile_method_source(interp, b"RUN", source, "method", SourceTaker::Method)?
    };
    scoped_method(interp, object, ObjRef::NIL)
}

/// `~run`'s `Individual`/`Array` option and the arguments behind it.
fn run_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let Some(option) = args.get(1).copied() else {
        return Ok(Vec::new());
    };
    let Some(option) = option else {
        return Err(Raised::missing_named_argument("argument style").into());
    };
    let option = required_string_named_argument(interp, option, "argument style")?;
    let text = interp.to_text(option).to_vec();
    match text.first().map(u8::to_ascii_uppercase) {
        Some(b'I') => Ok(args[2..].to_vec()),
        // `argCount < 3` and `argCount > 3` are separate raises with separate
        // numbers. For example, `self~run('return 1', 'A')` is `88.901 ...
        // argument argument array is required.` at rc 168, and a fourth
        // argument is `93.902 ... 3 expected.` at rc 163.
        Some(b'A') => {
            let Some(Some(array)) = args.get(2).copied() else {
                return Err(Raised::missing_named_argument("argument array").into());
            };
            if args.len() > 3 {
                return Err(Raised::too_many_method_arguments(3).into());
            }
            array_argument(interp, array, ArrayArgument::Named("argument array"))
        }
        _ => Err(Raised::method_option_not_recognised("AI", &text).into()),
    }
}

/// `Object~send(messagename [, argument ...])`: invoke a method on this object
/// under a name built at run time.
pub(super) fn native_send(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let (name, scope) = decode_message_name(interp, args.first().copied().flatten())?;
    dynamic_send(interp, receiver, &name, scope, &args[1..])
}

/// `Object~sendWith(messagename, arguments)`: [`native_send`] with the
/// arguments in an array.
pub(super) fn native_send_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let (name, scope) = decode_message_name(interp, args.first().copied().flatten())?;
    let values = message_arguments(interp, args.get(1).copied().flatten())?;
    dynamic_send(interp, receiver, &name, scope, &values)
}

/// `Object~start(messagename [, argument ...])`: a `Message` object whose send
/// has been made.
pub(super) fn native_start(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let Some(message) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("message name").into());
    };
    started_message(interp, receiver, message, &args[1..])
}

/// `Object~startWith(messagename, arguments)`: [`native_start`] with the
/// arguments in an array.
pub(super) fn native_start_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let Some(message) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("message name").into());
    };
    let Some(arguments) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_method_argument(2).into());
    };
    let values = array_argument(interp, arguments, ArrayArgument::Positional)?;
    started_message(interp, receiver, message, &values)
}

/// The send `~send` and `~sendWith` make, once the name has been decoded.
fn dynamic_send(
    interp: &mut Interp,
    receiver: ObjRef,
    name: &[u8],
    scope: Option<ObjRef>,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    interp.validate_scope_override(receiver, scope)?;
    let caller = interp.caller();
    Ok(
        match interp.begin_send(receiver, name, scope, args, caller)? {
            Started::Ran(value) => NativeStarted::Ran(value),
            Started::Entered => NativeStarted::Entered(Then::Pass),
        },
    )
}

/// The `Message` object `~start` and `~startWith` answer, its send made by a
/// new activity.
fn started_message(
    interp: &mut Interp,
    receiver: ObjRef,
    message: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let (name, scope) = decode_message_name(interp, Some(message))?;
    interp.validate_scope_override(receiver, scope)?;
    let class = interp.object_model().message;
    let object = interp.native_instance(class);
    interp.set_native_entry(object, MESSAGE_TARGET, receiver);
    let held_name = interp.text(&name);
    interp.set_native_entry(object, MESSAGE_NAME, held_name);
    if let Some(scope) = scope {
        interp.set_native_entry(object, MESSAGE_SCOPE, scope);
    }
    let arguments = interp.security_arguments_array(args);
    interp.set_native_entry(object, MESSAGE_ARGUMENTS, arguments);
    interp.started_messages.insert(object);
    let caller = interp.caller();
    let send = StartedSend {
        receiver,
        name,
        scope,
        args: args.to_vec(),
        caller,
    };
    spawn_send(interp, send, object)?;
    Ok(NativeStarted::Ran(Some(object)))
}

/// A started message's outcome recorded on it, and the message answered;
/// a failure that is not a condition is the start's own.
pub(super) fn record_started(
    interp: &mut Interp,
    object: ObjRef,
    sent: Result<Option<ObjRef>, Failure>,
) -> Result<Option<ObjRef>, Failure> {
    let outcome = match sent {
        Ok(None) => None,
        Ok(Some(value)) => {
            interp.set_native_entry(object, MESSAGE_RESULT, value);
            None
        }
        Err(Failure::Raised(raised)) => {
            interp.activity.failed_sends.push(object);
            Some(raised)
        }
        Err(other) => return Err(other),
    };
    let failed = outcome.is_some();
    interp.message_outcomes.insert(object, outcome);
    interp.message_completed(object);
    if !failed {
        interp.notify_parties(object)?;
    }
    Ok(Some(object))
}

/// `Message~send([receiver] [, argument ...])`: the send a `Message~new`
/// object holds, to a new receiver and with new arguments where given.
pub(super) fn native_message_send(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    if let Some(Some(target)) = args.first() {
        interp.set_native_entry(receiver, MESSAGE_TARGET, *target);
    }
    if args.len() > 1 {
        let arguments = interp.security_arguments_array(&args[1..]);
        interp.set_native_entry(receiver, MESSAGE_ARGUMENTS, arguments);
    }
    dispatch_held_message(interp, receiver, Then::Held(receiver))
}

/// `Message~sendWith(receiver, arguments)`: [`native_message_send`] with the
/// arguments required, in an array.
pub(super) fn native_message_send_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    if let Some(Some(target)) = args.first() {
        interp.set_native_entry(receiver, MESSAGE_TARGET, *target);
    }
    let values = message_arguments(interp, args.get(1).copied().flatten())?;
    let arguments = interp.security_arguments_array(&values);
    interp.set_native_entry(receiver, MESSAGE_ARGUMENTS, arguments);
    dispatch_held_message(interp, receiver, Then::Held(receiver))
}

/// The held send made, its answer or its condition recorded for `result`,
/// `completed` and `hasError`, and the condition raised here too. `then` is
/// the work left where the send enters a Rexx activation.
fn dispatch_held_message(
    interp: &mut Interp,
    message: ObjRef,
    then: Then,
) -> Result<NativeStarted, Failure> {
    if interp.started_messages.contains(&message) {
        return Err(Raised::message_reuse().into());
    }
    let (Some(target), Some(name), Some(arguments)) = (
        interp.native_entry(message, MESSAGE_TARGET),
        interp.native_entry(message, MESSAGE_NAME),
        interp.native_entry(message, MESSAGE_ARGUMENTS),
    ) else {
        return Err(crate::Raised::receiver_kind(NOT_A_MESSAGE).into());
    };
    let scope = interp.native_entry(message, MESSAGE_SCOPE);
    let name = interp.to_text(name).into_owned();
    let values = interp.array_slots_of(arguments).unwrap_or_default();
    clear_completion(interp, message);
    interp.validate_scope_override(target, scope)?;
    interp.set_notify_message(Some(message));
    interp.record_message_sender(message);
    let caller = interp.caller();
    let sent = match interp.begin_send(target, &name, scope, &values, caller) {
        Ok(Started::Entered) => return Ok(NativeStarted::Entered(then)),
        Ok(Started::Ran(value)) => Ok(value),
        Err(failure) => Err(failure),
    };
    record_held(interp, message, sent).map(NativeStarted::Ran)
}

/// A held send's outcome recorded on `message`, and the send's own answer.
pub(super) fn record_held(
    interp: &mut Interp,
    message: ObjRef,
    sent: Result<Option<ObjRef>, Failure>,
) -> Result<Option<ObjRef>, Failure> {
    match sent {
        Ok(answer) => {
            interp.set_notify_message(None);
            if let Some(answer) = answer {
                interp.set_native_entry(message, MESSAGE_RESULT, answer);
            }
            // An error a send of the same message made during this one stays:
            // the result-returned and raise-error flags are separate.
            interp.message_outcomes.entry(message).or_insert(None);
            interp.message_completed(message);
            interp.notify_parties(message)?;
            Ok(answer)
        }
        // Only a `SYNTAX` or a thrown condition notifies the message, and only
        // the one in the activation's single slot: a send made later from the
        // same activation took it over. Any other leaves the message
        // uncompleted. The message reads as not run until the failure is
        // settled (`r[class.message.send.settled]`): the slot keeps it for the
        // activation's trap search ([`Interp::notify_slot_failure`]).
        Err(Failure::Raised(raised))
            if raised.travels() && interp.notify_slot() == Some(message) =>
        {
            let Some(sender) = interp.activity.running.as_deref().map(|running| running.id) else {
                unreachable!("a notify slot belongs to a running activation")
            };
            interp.activity.failed_sends.push(message);
            interp
                .unsettled_sends
                .insert(message, (raised.clone(), sender));
            Err(Failure::Raised(raised))
        }
        Err(other) => Err(other),
    }
}

/// The outcome of an earlier send forgotten.
fn clear_completion(interp: &mut Interp, message: ObjRef) {
    interp.message_outcomes.remove(&message);
    // An earlier failed send this activity has not yet settled is forgotten
    // with its outcome: the message is settled by the new send alone
    // (`r[class.message.send.settled.again]`).
    // An earlier send another activation made whose entry is not in this
    // activity's list, because it is another activity's or set aside, is
    // marked, and dropped unsettled when that activation settles the sends
    // its condition ended. An entry in this list is dropped here, and a mark
    // for it would drop that activation's next failed send of the message.
    let running = interp.activity.running.as_deref().map(|running| running.id);
    let listed = interp.activity.failed_sends.contains(&message);
    interp
        .activity
        .waiting_sends
        .retain(|waiting| waiting.message != message);
    if let Some((_, sender)) = interp.unsettled_sends.remove(&message)
        && Some(sender) != running
        && !listed
    {
        interp.superseded_sends.insert((message, sender));
    }
    interp
        .activity
        .failed_sends
        .retain(|&failed| failed != message);
    interp.unnotified_messages.remove(&message);
    interp.remove_native_entry(message, MESSAGE_RESULT);
    interp.remove_native_entry(message, MESSAGE_CONDITION);
}

/// `Message~start([receiver] [, argument ...])`: the send a `Message~new`
/// object holds, made by a new activity, to a new receiver and with new
/// arguments where given.
pub(super) fn native_message_start(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if let Some(Some(target)) = args.first() {
        interp.set_native_entry(receiver, MESSAGE_TARGET, *target);
    }
    if args.len() > 1 {
        let arguments = interp.security_arguments_array(&args[1..]);
        interp.set_native_entry(receiver, MESSAGE_ARGUMENTS, arguments);
    }
    start_held_message(interp, receiver)
}

/// `Message~startWith(receiver, arguments)`: [`native_message_start`] with the
/// arguments required, in an array.
pub(super) fn native_message_start_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if let Some(Some(target)) = args.first() {
        interp.set_native_entry(receiver, MESSAGE_TARGET, *target);
    }
    let values = message_arguments(interp, args.get(1).copied().flatten())?;
    let arguments = interp.security_arguments_array(&values);
    interp.set_native_entry(receiver, MESSAGE_ARGUMENTS, arguments);
    start_held_message(interp, receiver)
}

/// The held send handed to a new activity, which records its outcome on
/// `message`.
fn start_held_message(interp: &mut Interp, message: ObjRef) -> Result<Option<ObjRef>, Failure> {
    if !interp.started_messages.insert(message) {
        return Err(Raised::message_reuse().into());
    }
    let (Some(target), Some(name), Some(arguments)) = (
        interp.native_entry(message, MESSAGE_TARGET),
        interp.native_entry(message, MESSAGE_NAME),
        interp.native_entry(message, MESSAGE_ARGUMENTS),
    ) else {
        return Err(crate::Raised::receiver_kind(NOT_A_MESSAGE).into());
    };
    let scope = interp.native_entry(message, MESSAGE_SCOPE);
    let name = interp.to_text(name).into_owned();
    let args = interp.array_slots_of(arguments).unwrap_or_default();
    clear_completion(interp, message);
    interp.validate_scope_override(target, scope)?;
    let caller = interp.caller();
    let send = StartedSend {
        receiver: target,
        name,
        scope,
        args,
        caller,
    };
    spawn_send(interp, send, message)?;
    Ok(None)
}

/// Starts `message`'s send on a new activity that delivers a trace line the
/// running activity wrote, nested as deep as the code that wrote it
/// (`r[instr.trace.delivery.depth]`), and answers that activity.
pub(crate) fn start_trace_delivery(
    interp: &mut Interp,
    message: ObjRef,
) -> Result<crate::scheduler::ActivityId, Failure> {
    debug_assert!(
        !interp.activity.delivering,
        "a delivery writes no trace lines"
    );
    interp.started_messages.insert(message);
    let (Some(target), Some(name), Some(arguments)) = (
        interp.native_entry(message, MESSAGE_TARGET),
        interp.native_entry(message, MESSAGE_NAME),
        interp.native_entry(message, MESSAGE_ARGUMENTS),
    ) else {
        return Err(crate::Raised::receiver_kind(NOT_A_MESSAGE).into());
    };
    let name = interp.to_text(name).into_owned();
    let args = interp.array_slots_of(arguments).unwrap_or_default();
    clear_completion(interp, message);
    let caller = interp.caller();
    let send = StartedSend {
        receiver: target,
        name,
        scope: None,
        args,
        caller,
    };
    let mut held = vec![message];
    send.object_roots(&mut held);
    for object in held {
        interp.roots.activity_mut().push_temp(object);
    }
    let spawner = interp.spawner_of_running()?;
    let mut idle = interp.unnumbered_activity();
    idle.activity.spawner = Some(spawner);
    idle.activity.delivering = true;
    idle.activity.delivers_for = Some(interp.running_activity());
    idle.activity.depth_base = interp.nesting_depth();
    idle.activity.first = Some(First::Send(Box::new(send)));
    idle.activity.root_then = Some(Then::Started(message));
    Ok(interp.spawn(idle))
}

/// Files a new activity whose first step is `send`, recording its outcome on
/// `message`.
fn spawn_send(interp: &mut Interp, send: StartedSend, message: ObjRef) -> Result<(), Failure> {
    let mut held = vec![message];
    send.object_roots(&mut held);
    for object in held {
        interp.roots.activity_mut().push_temp(object);
    }
    let spawner = interp.spawner_of_running()?;
    let mut idle = interp.new_activity();
    idle.activity.spawner = Some(spawner);
    idle.activity.first = Some(First::Send(Box::new(send)));
    idle.activity.root_then = Some(Then::Started(message));
    interp.spawn(idle);
    Ok(())
}

/// `Message~reply([receiver] [, argument ...])`: a copy of the message whose
/// send a new activity makes, to a new receiver and with new arguments where
/// given.
pub(super) fn native_message_reply(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if let Some(Some(target)) = args.first() {
        interp.set_native_entry(receiver, MESSAGE_TARGET, *target);
    }
    if args.len() > 1 {
        let arguments = interp.security_arguments_array(&args[1..]);
        interp.set_native_entry(receiver, MESSAGE_ARGUMENTS, arguments);
    }
    reply_held_message(interp, receiver)
}

/// `Message~replyWith(receiver, arguments)`: [`native_message_reply`] with the
/// arguments required, in an array.
pub(super) fn native_message_reply_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if let Some(Some(target)) = args.first() {
        interp.set_native_entry(receiver, MESSAGE_TARGET, *target);
    }
    let values = message_arguments(interp, args.get(1).copied().flatten())?;
    let arguments = interp.security_arguments_array(&values);
    interp.set_native_entry(receiver, MESSAGE_ARGUMENTS, arguments);
    reply_held_message(interp, receiver)
}

/// The held send started on a copy of `message`, which is answered; `message`
/// itself stays reusable.
fn reply_held_message(interp: &mut Interp, message: ObjRef) -> Result<Option<ObjRef>, Failure> {
    if interp.started_messages.contains(&message) {
        return Err(Raised::message_reuse().into());
    }
    clear_completion(interp, message);
    let Some(target) = interp.native_entry(message, MESSAGE_TARGET) else {
        return Err(crate::Raised::receiver_kind(NOT_A_MESSAGE).into());
    };
    let scope = interp.native_entry(message, MESSAGE_SCOPE);
    interp.validate_scope_override(target, scope)?;
    let copy = copy_object(interp, message)?;
    start_held_message(interp, copy)?;
    Ok(Some(copy))
}

/// `Message~notify(target)`: `target` is sent `messageComplete` when the send
/// completes, and at once where it already has.
pub(super) fn native_message_notify(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    const ARGUMENT: &str = "notification target";
    let Some(target) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument(ARGUMENT).into());
    };
    let Some(notification) = interp.rexx_package_class(b"MESSAGENOTIFICATION") else {
        return Err(Loud::environment_symbol(b".MESSAGENOTIFICATION").into());
    };
    let notifiable = interp
        .class_of_value(target)
        .is_some_and(|class| interp.classes().is_a(class, notification));
    if !notifiable {
        return Err(Raised::argument_not_an_instance(ARGUMENT, "MessageNotification").into());
    }
    let parties = match interp.native_entry(receiver, MESSAGE_PARTIES) {
        Some(parties) => parties,
        None => {
            let parties = interp.alloc_charged(
                BehaviourId::ARRAY,
                Body::Array {
                    dimensions: None,
                    slots: Vec::new().into(),
                },
            );
            interp.set_native_entry(receiver, MESSAGE_PARTIES, parties);
            parties
        }
    };
    if let Some(Body::Array { slots, .. }) = interp.heap.get_mut(parties).map(|held| &mut held.body)
    {
        let before = slots.capacity();
        slots.push(Some(target));
        let grown = slots.capacity() - before;
        interp.charge_growth(grown * interrexx_core::SLOT_BYTES);
    }
    let notified = interp.message_outcomes.contains_key(&receiver)
        && !interp.unnotified_messages.contains(&receiver);
    if notified {
        let caller = interp.caller();
        interp.send_message(target, MESSAGE_COMPLETE, None, &[Some(receiver)], caller)?;
    }
    Ok(None)
}

/// `Message~messageComplete(source)` and `Message~triggered(source)`: the held
/// send made, answering nothing. `source` is ignored.
pub(super) fn native_message_message_complete(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    Ok(
        match dispatch_held_message(interp, receiver, Then::Triggered(receiver))? {
            NativeStarted::Ran(_) => NativeStarted::Ran(None),
            entered => entered,
        },
    )
}

/// The message each object `~notify` named is sent.
const MESSAGE_COMPLETE: &[u8] = b"MESSAGECOMPLETE";

/// What a receiver with no held send is not: every `Message`, a subclass
/// instance included, has its entries from `NEW`.
const NOT_A_MESSAGE: &str = "a value that is not a message";

impl Interp {
    /// Puts `message` in the running activation's notify slot and answers what
    /// it held; a native call above that activation has no slot, and neither
    /// has an activity with no activation.
    fn set_notify_message(&mut self, message: Option<ObjRef>) -> Option<ObjRef> {
        if !self.has_notify_slot() {
            return None;
        }
        let running = self.activity.running.as_deref_mut()?;
        std::mem::replace(&mut running.notify_message, message)
    }

    /// What the running activation's notify slot holds.
    fn notify_slot(&self) -> Option<ObjRef> {
        if !self.has_notify_slot() {
            return None;
        }
        self.activity.running.as_deref()?.notify_message
    }

    /// Whether the top frame is a Rexx activation, which has a notify slot.
    fn has_notify_slot(&self) -> bool {
        let Some(running) = self.activity.running.as_deref() else {
            return false;
        };
        !self
            .activity
            .native_handles
            .last()
            .is_some_and(|native| native.caller == Some(running.id))
    }

    /// Settles the sends the running activation made that `raised`, a
    /// `SYNTAX` or thrown failure, ended (`r[class.message.send.settled]`): each is
    /// completed, given the condition object, and its notifiers run, the
    /// levels the failure left below them. A message the slot no longer holds,
    /// because a later send from the activation took it over, is settled too
    /// ([Deviation 189](r:class.message.deviation.189)). A send whose
    /// condition `raised`, of any kind, replaced is settled with its own
    /// object (`r[class.message.send.settled.replaced]`). A notifier's failure
    /// is answered, to be offered in place of this one.
    pub(crate) fn notify_slot_failure(&mut self, raised: &Raised) -> Option<Failure> {
        self.settle_sends(Some(raised))
    }

    /// The running activation's failed sends whose condition another
    /// replaced, settled with their own object as that code ends by anything
    /// but a condition (`r[class.message.send.settled.replaced]`). A
    /// notifier's failure is answered.
    pub(crate) fn settle_replaced_at_end(&mut self) -> Result<(), Failure> {
        if self.activity.waiting_sends.is_empty() {
            return Ok(());
        }
        match self.settle_sends(None) {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    /// [`Interp::notify_slot_failure`], or with no condition
    /// [`Interp::settle_replaced_at_end`].
    fn settle_sends(&mut self, raised: Option<&Raised>) -> Option<Failure> {
        // A send's own failure is a `SYNTAX` condition or a thrown one: those
        // alone end a send and leave it unsettled (`record_held`).
        let own = raised.is_some_and(Raised::travels);
        let running = self.activity.running.as_deref_mut()?;
        if own {
            running.notify_message.take();
        }
        self.drop_superseded_sends();
        let replaced = self.replaced_sends();
        let plain: Vec<ObjRef> = self
            .activity
            .failed_sends
            .iter()
            .copied()
            .filter(|&message| self.settles_here(message) && !replaced.contains(&message))
            .collect();
        // A failed send's own condition, `SYNTAX` or thrown, is the one that
        // leaves the code that made it until another replaces it, and a
        // replaced send waits for its own object: no other condition, and no
        // other end of that code, finds a send still to settle with the condition that ends it
        // (`r[class.message.send.settled.replaced]`).
        debug_assert!(
            own || plain.is_empty(),
            "a failed send waits unsettled while a condition other than its own \
             leaves the code that made it (r[class.message.send.settled.replaced])"
        );
        if replaced.is_empty() && plain.is_empty() {
            return None;
        }
        let messages: Vec<ObjRef> = replaced.iter().chain(&plain).copied().collect();
        // The condition goes on to a trap or a report, which builds its own
        // object from what the raise supplied: the messages' object shares it.
        let activity = &self.activity;
        let supplied = [
            activity.pending_additional,
            activity.pending_result,
            activity.pending_description,
            activity.pending_rc,
            activity.pending_entries,
        ];
        let frame = self.roots.activity_mut().push_frame();
        for &object in messages.iter().chain(supplied.iter().flatten()) {
            self.roots.activity_mut().push_temp(object);
        }
        let mut notified = match raised {
            Some(raised) => self.settle_failed_sends(raised),
            None => {
                self.settle_replaced_sends();
                Ok(())
            }
        };
        for &message in &messages {
            if notified.is_err() {
                break;
            }
            if self.native_entry(message, MESSAGE_PARTIES).is_some() {
                notified = self.notify_failed_send(message, true);
            }
        }
        if notified.is_ok() {
            let [additional, result, description, rc, entries] = supplied;
            let activity = &mut self.activity;
            activity.pending_additional = additional;
            activity.pending_result = result;
            activity.pending_description = description;
            activity.pending_rc = rc;
            activity.pending_entries = entries;
        }
        self.roots.activity_mut().pop_frame(frame);
        notified.err()
    }

    /// Whether `object` is a `Message` this crate built.
    pub(crate) fn is_message(&mut self, object: ObjRef) -> bool {
        let message = self.object_model().message;
        matches!(
            self.heap.get(object).map(|held| &held.body),
            Some(Body::Native(native)) if native.class() == message
        ) || self.message_entry_scope(object).is_some()
    }

    /// The annotation table a `Method` or `Routine` subclass instance holds
    /// in `pools`, or `None` for any other instance.
    pub(crate) fn executable_subclass_annotations(
        &self,
        pools: &interrexx_core::ScopePools,
    ) -> Option<ObjRef> {
        let model = self.object_model.as_ref()?;
        let entry = super::construct::SUBCLASS_ANNOTATIONS;
        pools
            .get(model.method, entry)
            .or_else(|| pools.get(model.routine, entry))
    }

    /// [`Interp::executable_subclass_annotations`], or the table a `Package`
    /// subclass instance holds.
    pub(crate) fn subclass_annotations(
        &self,
        pools: &interrexx_core::ScopePools,
    ) -> Option<ObjRef> {
        let model = self.object_model.as_ref()?;
        self.executable_subclass_annotations(pools)
            .or_else(|| pools.get(model.package, super::construct::SUBCLASS_ANNOTATIONS))
    }

    /// The scope a `Message` subclass instance keeps its message's entries
    /// under, or `None` for any other value.
    pub(crate) fn message_entry_scope(&self, object: ObjRef) -> Option<ObjRef> {
        let model = self.object_model.as_ref()?;
        match &self.heap.get(object)?.body {
            Body::Instance { class, .. } if model.classes.is_a(*class, model.message) => {
                Some(model.message)
            }
            _ => None,
        }
    }

    /// The notification once the waiters are woken: `messageComplete` sent to
    /// each object `~notify` had named when it began, in order. `message`
    /// stays unnotified where one of them fails.
    pub(crate) fn notify_parties(&mut self, message: ObjRef) -> Result<(), Failure> {
        if let Some(parties) = self.native_entry(message, MESSAGE_PARTIES) {
            self.unnotified_messages.insert(message);
            let frame = self.roots.activity_mut().push_frame();
            self.roots.activity_mut().push_temp(message);
            self.roots.activity_mut().push_temp(parties);
            let count = self.array_slots(parties).map_or(0, <[_]>::len);
            let mut sent = Ok(None);
            for index in 0..count {
                let party = self
                    .array_slots(parties)
                    .and_then(|slots| slots.get(index).copied().flatten());
                let Some(party) = party else {
                    continue;
                };
                let caller = self.caller();
                sent = pinned!(
                    self,
                    crate::pinning::PinKind::Notification,
                    self.send_message(party, MESSAGE_COMPLETE, None, &[Some(message)], caller)
                );
                if sent.is_err() {
                    break;
                }
            }
            self.roots.activity_mut().pop_frame(frame);
            sent?;
            self.unnotified_messages.remove(&message);
        }
        Ok(())
    }
}

/// `Message~result`: the value the send answered, `.nil` for one that answered
/// none, and the send's own condition raised again where it failed. A send not
/// yet completed parks the activity until it is.
pub(super) fn native_message_result(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    park_point!(interp, crate::pinning::ParkKind::MessageResult);
    if interp.message_outcomes.contains_key(&receiver) {
        return message_result(interp, receiver).map(NativeStarted::Ran);
    }
    check_message_deadlock(interp, receiver)?;
    let id = interp.activities.message_id(receiver);
    interp.park_native(ParkReason::MessageResult(id), message_result, receiver)
}

/// 98.905 where the activity running `message`'s send waits, through a chain
/// of waits, on the running one.
fn check_message_deadlock(interp: &Interp, message: ObjRef) -> Result<(), Failure> {
    match interp.message_runner(message) {
        // Where the running activity runs that send itself, the wait parks
        // like any other, so the other activities still run, and it is
        // refused once nothing else can run, whatever was loaded
        // ([`Interp::waits_on_its_own_message`], Deviation 20).
        Some(runner) if runner != interp.running_activity() && interp.deadlocks(runner) => {
            Err(crate::error::Raised::deadlock().into())
        }
        _ => Ok(()),
    }
}

impl Interp {
    /// The condition object's `TRACEBACK` lines, which `Activity::display`
    /// prints.
    pub(crate) fn traceback_lines(&mut self, object: ObjRef) -> Result<Vec<Vec<u8>>, Failure> {
        let lines = match self.condition_entry(object, b"TRACEBACK") {
            Some(traceback) => super::collection::list_items(self, traceback)?,
            None => Vec::new(),
        };
        lines
            .into_iter()
            .map(|line| self.string_value_text(line))
            .collect()
    }
}

impl Interp {
    /// The SYNTAX condition a kept condition object stands for once Rexx code
    /// may have changed it, made again from its `CODE` and `ADDITIONAL` as
    /// `RAISE SYNTAX` makes one: `RC`, `ERRORTEXT` and `MESSAGE` are set
    /// from them in `object`, the copy `result` raises and never the object
    /// `errorCondition` answers (`r[class.message.errorcondition.fixed]`),
    /// and a `CODE` that is not a string naming a valid error
    /// number, or an `ADDITIONAL` that is not an `Array`, is 93.900 here
    /// instead (`r[class.message.result.changed]`). A code with no message is
    /// raised as `RAISE SYNTAX` raises it, 98.941.
    pub(crate) fn rebuilt_kept_syntax(
        &mut self,
        raised: Raised,
        object: ObjRef,
    ) -> Result<Raised, Failure> {
        let code = self
            .condition_entry_held(object, b"CODE")
            .filter(|code| {
                matches!(
                    self.receiver_kind(*code),
                    Ok(Primitive::String | Primitive::SmallInt)
                )
            })
            .and_then(|code| crate::run::raised::syntax_code(&self.to_text(code)));
        let Some(code) = code else {
            return Err(Raised::method_user_defined(
                "the CODE of a SYNTAX condition object must be a valid error number",
            )
            .into());
        };
        let items = match self.condition_entry_held(object, b"ADDITIONAL") {
            // A SYNTAX condition always has the entry: one Rexx code removed
            // is an empty `Array` again.
            None => {
                let empty = self.additional_array(&[]);
                self.condition_put(object, b"ADDITIONAL", empty)?;
                Vec::new()
            }
            Some(additional) => match self.array_slots_of(additional) {
                Some(items) => items,
                None => {
                    return Err(Raised::method_user_defined(
                        "the ADDITIONAL of a SYNTAX condition object must be an array",
                    )
                    .into());
                }
            },
        };
        let mut substitutions = Vec::with_capacity(items.len());
        for item in items {
            substitutions.push(match item {
                Some(item) => self.string_value_text(item)?,
                None => Vec::new(),
            });
        }
        let made = crate::run::raised::raised_for_code(code, substitutions);
        if (made.number, made.sub) == (98, 941) {
            return Err(made.into());
        }
        let rc = self.text(made.number.to_string().as_bytes());
        self.condition_put(object, b"RC", rc)?;
        let errortext = self.text_built(made.message(made.number, 0));
        self.condition_put(object, b"ERRORTEXT", errortext)?;
        let message = match made.sub {
            0 => ObjRef::NIL,
            sub => self.text_built(made.message(made.number, sub)),
        };
        self.condition_put(object, b"MESSAGE", message)?;
        Ok(Raised {
            number: made.number,
            sub: made.sub,
            additional: made.additional,
            rc: made.rc,
            ..raised
        })
    }
}

/// [`native_message_result`] once the send has completed. A send made again
/// between the wake and this read has cleared the outcome, which answers
/// `.nil`.
fn message_result(interp: &mut Interp, message: ObjRef) -> Result<Option<ObjRef>, Failure> {
    match interp.message_outcomes.get(&message) {
        Some(Some(raised)) => {
            let raised = raised.clone();
            let Some(object) = interp.native_entry(message, MESSAGE_CONDITION) else {
                return Err(Failure::Raised(raised));
            };
            // A copy, which the rebuild below and the trap that takes it
            // change in place of the object `errorCondition` answers
            // (`r[class.message.errorcondition.fixed]`).
            let copy = interp.condition_copy(object)?;
            let raised = if raised.condition == "SYNTAX" {
                interp.rebuilt_kept_syntax(*raised, copy)?
            } else {
                *raised
            };
            let lines = interp.traceback_lines(copy)?;
            interp.reraise_kept_condition(raised, copy, lines)
        }
        Some(None) => {
            let held = interp.native_entry(message, MESSAGE_RESULT);
            Ok(Some(held.unwrap_or(ObjRef::NIL)))
        }
        None => Ok(Some(ObjRef::NIL)),
    }
}

/// `Message~wait`: nothing, once the send has completed.
pub(super) fn native_message_wait(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    park_point!(interp, crate::pinning::ParkKind::MessageWait);
    if interp.message_outcomes.contains_key(&receiver) {
        return Ok(NativeStarted::Ran(None));
    }
    check_message_deadlock(interp, receiver)?;
    let id = interp.activities.message_id(receiver);
    interp.park_native(ParkReason::MessageWait(id), |_, _| Ok(None), receiver)
}

/// `Message~completed`: whether the send has ended, with a result or with an
/// error.
pub(super) fn native_message_completed(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let completed = interp.message_outcomes.contains_key(&receiver);
    Ok(Some(crate::eval::logical(completed)))
}

/// `Message~hasError`: whether the send ended by raising.
pub(super) fn native_message_has_error(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let failed = matches!(interp.message_outcomes.get(&receiver), Some(Some(_)));
    Ok(Some(crate::eval::logical(failed)))
}

/// `Message~halt(description)`: asks the activity a start gave the message to
/// raise `HALT`.
pub(super) fn native_message_halt(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let description = match args.first().copied().flatten() {
        Some(value) => {
            let text = required_string_named_argument(interp, value, "description")?;
            Some(interp.to_text(text).into_owned())
        }
        None => None,
    };
    let halted = interp.halt_message(receiver, description);
    Ok(Some(crate::eval::logical(halted)))
}

/// `Message~hasResult`: whether the send has answered a value.
pub(super) fn native_message_has_result(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let answered = interp.native_entry(receiver, MESSAGE_RESULT).is_some();
    Ok(Some(crate::eval::logical(answered)))
}

/// `Message~errorCondition`: the condition object the send failed with, or
/// `.nil`.
pub(super) fn native_message_error_condition(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.hash_entry_read(receiver, MESSAGE_CONDITION)))
}

/// `Message~target`.
pub(super) fn native_message_target(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.hash_entry_read(receiver, MESSAGE_TARGET)))
}

/// `Message~messageName`.
pub(super) fn native_message_name(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.hash_entry_read(receiver, MESSAGE_NAME)))
}

/// `Message~arguments`: a copy of the argument array.
pub(super) fn native_message_arguments(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let held = interp.hash_entry_read(receiver, MESSAGE_ARGUMENTS);
    let slots = interp.array_slots_of(held).unwrap_or_default();
    Ok(Some(interp.security_arguments_array(&slots)))
}

/// A message name, or a two-item array of a name and the class to start the
/// method search from.
pub(super) fn decode_message_name(
    interp: &mut Interp,
    message: Option<ObjRef>,
) -> Result<(Vec<u8>, Option<ObjRef>), Failure> {
    let Some(message) = message else {
        return Err(Raised::missing_named_argument("message name").into());
    };
    // A string names the message directly and gets no conversion messages.
    if matches!(
        interp.receiver_kind(message),
        Ok(Primitive::String | Primitive::SmallInt)
    ) {
        return Ok((interp.to_text(message).to_ascii_uppercase(), None));
    }
    // An instance of a `String` subclass is a name made of its characters
    // (Deviation 109).
    if interp.is_string_valued(message) {
        let text = interp.required_string_value(message)?;
        return Ok((interp.to_text(text).to_ascii_uppercase(), None));
    }
    // A plain `Array` is read as it stands, holes and all. Any other object
    // is sent `request('ARRAY')`, so an `Array` subclass and an object that
    // answers an array name a message too.
    let plain_array = interp.object_model().array;
    let answered = if interp.array_body(message).is_some()
        && interp.class_of_value(message) == Some(plain_array)
    {
        Some(message)
    } else {
        interp.request_array_value(message)?
    };
    let slots = answered.and_then(|answered| {
        interp.roots.activity_mut().push_temp(answered);
        interp.array_slots_of(answered)
    });
    let Some(slots) = slots else {
        // Preserve array precedence, including for objects with both
        // conversions. A non-array can still supply an unscoped name.
        let is_array = interp
            .class_of_value(message)
            .is_some_and(|class| interp.classes().is_a(class, plain_array));
        if !is_array && let Some(text) = interp.blamed_string_conversion(message)? {
            return Ok((interp.to_text(text).to_ascii_uppercase(), None));
        }
        let rendered = interp.string_value_text(message)?;
        return Err(Raised::message_name_shape(&rendered).into());
    };
    // `messageArgCount() != 2`, which is `lastItem` and not the slot count: a
    // trailing empty slot is not an element. For example, `o~send(('M',))` is
    // 93.946 where the same array is `~size` 2.
    let slots = &slots[..message_argument_count(&slots)];
    if slots.len() != 2 {
        return Err(Raised::message_array_shape().into());
    }
    // `stringArgument` distinguishes an empty slot from a value with no string
    // value. For example, `o~send((, .K))` is `88.901`, naming `message name`,
    // and `o~send((.nil, .K))` is `88.909`, naming the same, both rc 168.
    let Some(name) = slots[0] else {
        return Err(Raised::missing_named_argument("message name").into());
    };
    let name = required_string_named_argument(interp, name, "message name")?;
    let name = interp.to_text(name).to_ascii_uppercase();
    let scope = slots[1].filter(|scope| interp.is_class_object(*scope));
    if scope.is_none() {
        return Err(Raised::argument_not_a_class("SCOPE").into());
    }
    Ok((name, scope))
}

/// The message's argument count, which is the array's `lastItem`: the position
/// of the last filled slot, so a trailing empty slot is not an argument and an
/// interior one is an omitted argument.
fn message_argument_count(slots: &[Option<ObjRef>]) -> usize {
    slots
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |at| at + 1)
}

/// The argument array `~sendWith` requires -- `arrayArgument(args, "message
/// arguments")`.
fn message_arguments(
    interp: &mut Interp,
    arguments: Option<ObjRef>,
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let Some(arguments) = arguments else {
        return Err(Raised::missing_named_argument("message arguments").into());
    };
    array_argument(interp, arguments, ArrayArgument::Named("message arguments"))
}

/// Which `arrayArgument` overload a site calls, which is what decides the
/// refusal a multi-dimensional array takes.
pub(super) enum ArrayArgument {
    /// `arrayArgument(object, const char *name)`, whose raise names the
    /// argument.
    Named(&'static str),
    /// `arrayArgument(object, size_t position)`, whose raise renders the
    /// object.
    Positional,
}

/// `arrayArgument`: an argument's message-argument slots, through
/// `requestArray` where it is not already an array.
///
/// A conversion answering an object that is not an array raises what `.nil`
/// does, 98.913, as in the reference run (`corpus/oracle-crashes.txt` entry
/// 34, dropped).
pub(super) fn array_argument(
    interp: &mut Interp,
    value: ObjRef,
    overload: ArrayArgument,
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let array = array_argument_object(interp, value, overload)?;
    let slots = interp.array_slots(array).unwrap_or_default();
    Ok(slots[..message_argument_count(slots)].to_vec())
}

/// [`array_argument`]'s converted array itself, rooted: `value` where it
/// already is one.
#[inline]
pub(super) fn array_argument_object(
    interp: &mut Interp,
    value: ObjRef,
    overload: ArrayArgument,
) -> Result<ObjRef, Failure> {
    if let Some((_, dimensions)) = interp.array_body(value)
        && single_dimensional(dimensions)
    {
        interp.roots.activity_mut().push_temp(value);
        return Ok(value);
    }
    converted_array_argument(interp, value, overload)
}

/// Whether an array's dimensions array leaves it single-dimensional.
fn single_dimensional(dimensions: Option<&[usize]>) -> bool {
    dimensions.is_none_or(|held| held.len() == 1)
}

/// [`array_argument_object`] for a `value` that is not a single-dimensional
/// array.
#[inline(never)]
fn converted_array_argument(
    interp: &mut Interp,
    value: ObjRef,
    overload: ArrayArgument,
) -> Result<ObjRef, Failure> {
    let array = match interp.array_body(value) {
        Some(_) => Some(value),
        None => interp.request_array_value(value)?,
    };
    if let Some(array) = array {
        interp.roots.activity_mut().push_temp(array);
        // An answer that is an `Array` subclass instance holds its slots in
        // the store behind it.
        let plain_array = interp.object_model().array;
        let is_array = interp
            .class_of_value(array)
            .is_some_and(|held| interp.classes().is_a(held, plain_array));
        let store = if is_array {
            super::array::collection_store(interp, array)
        } else {
            array
        };
        if let Some((_, dimensions)) = interp.array_body(store)
            && single_dimensional(dimensions)
        {
            return Ok(store);
        }
    }
    Err(match overload {
        ArrayArgument::Named(argument) => Raised::argument_not_single_dimensional(argument).into(),
        ArrayArgument::Positional => {
            let found = interp.string_value_text(value)?;
            Raised::object_not_single_dimensional(&found).into()
        }
    })
}

/// `Object~request(class)`: the receiver converted to `class`, or `.nil`.
pub(super) fn native_request(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(argument)) = args.first().copied() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    // The class name is read as an upcased required string, which is the
    // request's own first step -- so a class name with no string value is
    // 88.909 here and not `.nil`.
    let argument = required_string_argument(interp, argument, 1)?;
    let wanted = interp.to_text(argument).to_ascii_uppercase();
    let mut make = b"MAKE".to_vec();
    make.extend_from_slice(&wanted);
    if interp.lookup(receiver, &make, None).is_some() {
        // `resultOrNil`: a `MAKE` method that returns nothing answers `.nil`
        // rather than leaving the send with no value.
        let sent = interp.primitive_level(receiver, b"REQUEST", args, |interp| {
            let caller = interp.caller();
            interp.send_message(receiver, &make, None, &[], caller)
        })?;
        return Ok(Some(sent.unwrap_or(ObjRef::NIL)));
    }
    Ok(Some(match interp.receiver_class_id(receiver) {
        Some(id) if id.as_bytes().to_ascii_uppercase() == wanted => receiver,
        Some(_) | None => ObjRef::NIL,
    }))
}

/// `Object~isNil`: `.true` for `.nil` and `.false` for everything else.
pub(super) fn native_is_nil(
    _interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(crate::eval::logical(receiver == ObjRef::NIL)))
}
