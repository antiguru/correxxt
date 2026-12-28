//! `RexxContext`'s and `StackFrame`'s readers.

use super::{Arity, Cleared, Failure, Interp, Loud, NativeMethod, ObjRef, Raised, hash};
use crate::activation::{Activation, ActivationId, Entry};
use crate::plan::ProgramId;
use correxxt_cast::CastFrom;
use correxxt_core::{BehaviourId, Body};
use std::rc::Rc;

/// `RexxContext`'s and `StackFrame`'s instance methods. Chained into
/// `ObjectModel::build` beside [`super::NATIVE_METHODS`].
pub(super) static NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("RexxContext", "ARGS", Arity::Fixed(0), context_args),
    ("RexxContext", "COPY", Arity::Fixed(0), context_copy),
    (
        "RexxContext",
        "CONDITION",
        Arity::Fixed(0),
        context_condition,
    ),
    ("RexxContext", "DIGITS", Arity::Fixed(0), context_digits),
    (
        "RexxContext",
        "EXECUTABLE",
        Arity::Fixed(0),
        context_executable,
    ),
    ("RexxContext", "FORM", Arity::Fixed(0), context_form),
    ("RexxContext", "FUZZ", Arity::Fixed(0), context_fuzz),
    (
        "RexxContext",
        "INTERPRETER",
        Arity::Fixed(0),
        context_interpreter,
    ),
    (
        "RexxContext",
        "INVOCATION",
        Arity::Fixed(0),
        context_invocation,
    ),
    ("RexxContext", "LINE", Arity::Fixed(0), context_line),
    ("RexxContext", "NAME", Arity::Fixed(0), context_name),
    ("RexxContext", "PACKAGE", Arity::Fixed(0), context_package),
    ("RexxContext", "RS", Arity::Fixed(0), context_rs),
    (
        "RexxContext",
        "STACKFRAMES",
        Arity::Fixed(0),
        context_stack_frames,
    ),
    ("RexxContext", "THREAD", Arity::Fixed(0), context_thread),
    (
        "RexxContext",
        "VARIABLES",
        Arity::Fixed(0),
        context_variables,
    ),
    ("StackFrame", "ARGUMENTS", Arity::Fixed(0), frame_arguments),
    ("StackFrame", "CONTEXT", Arity::Fixed(0), frame_context),
    (
        "StackFrame",
        "EXECUTABLE",
        Arity::Fixed(0),
        frame_executable,
    ),
    (
        "StackFrame",
        "INVOCATION",
        Arity::Fixed(0),
        frame_invocation,
    ),
    ("StackFrame", "LINE", Arity::Fixed(0), frame_line),
    (
        "StackFrame",
        "MAKESTRING",
        Arity::Fixed(0),
        frame_trace_line,
    ),
    ("StackFrame", "NAME", Arity::Fixed(0), frame_name),
    ("StackFrame", "STRING", Arity::Fixed(0), frame_trace_line),
    ("StackFrame", "TARGET", Arity::Fixed(0), frame_target),
    ("StackFrame", "TRACELINE", Arity::Fixed(0), frame_trace_line),
    ("StackFrame", "TYPE", Arity::Fixed(0), frame_type),
];

/// `RexxContext`'s and `StackFrame`'s **class** methods, chained into
/// `ObjectModel::build` beside [`super::NATIVE_CLASS_METHODS`].
pub(super) static NATIVE_CLASS_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    (
        "RexxContext",
        "NEW",
        Arity::Counted,
        super::native_unsupported_new,
    ),
    (
        "StackFrame",
        "NEW",
        Arity::Counted,
        super::native_unsupported_new,
    ),
];

/// The entry keys one `StackFrame`'s snapshot is stored under, on the
/// `NativeObject` the frame is.
mod key {
    pub(super) const TYPE: &[u8] = b"TYPE";
    pub(super) const NAME: &[u8] = b"NAME";
    pub(super) const LINE: &[u8] = b"LINE";
    pub(super) const INVOCATION: &[u8] = b"INVOCATION";
    pub(super) const TARGET: &[u8] = b"TARGET";
    pub(super) const ARGUMENTS: &[u8] = b"ARGUMENTS";
    pub(super) const CONTEXT: &[u8] = b"CONTEXT";
    pub(super) const EXECUTABLE: &[u8] = b"EXECUTABLE";
    pub(super) const TRACE_LINE: &[u8] = b"TRACELINE";
}

/// One activation's fields as a `StackFrame` keeps them,
/// gathered before anything is allocated.
struct Snapshot {
    kind: &'static [u8],
    name: Vec<u8>,
    clause: crate::activation::ClauseSnapshot,
    body: Option<usize>,
    program: ProgramId,
    target: Option<ObjRef>,
    arguments: Vec<Option<ObjRef>>,
}

impl Interp {
    /// Where in the running activity's stack the `RexxContext` `receiver`
    /// belongs, counted from the innermost -- `0` is the running activation.
    fn context_depth(&self, receiver: ObjRef) -> Option<usize> {
        self.frames()
            .position(|activation| activation.context_object == Some(receiver))
    }

    /// This activation's `~invocation`, minted on the first ask.
    pub(crate) fn invocation_of(&mut self, depth: usize) -> Option<u32> {
        if let Some(found) = self.frame_at(depth)?.invocation {
            return Some(found);
        }
        self.next_invocation += 1;
        let minted = self.next_invocation;
        self.frame_at_mut(depth)?.invocation = Some(minted);
        Some(minted)
    }
}

/// `read`'s answer for the activation the `RexxContext` `receiver` names, at
/// its depth in its own activity, which is swapped in where it is idle.
/// The only test is that the activation has not ended, so
/// `98.981` is the answer where no activity holds it.
fn at_context(
    interp: &mut Interp,
    receiver: ObjRef,
    read: impl FnOnce(&mut Interp, usize) -> Result<Option<ObjRef>, Failure>,
) -> Result<Option<ObjRef>, Failure> {
    if let Some(depth) = interp.context_depth(receiver) {
        return read(interp, depth);
    }
    let owner = interp
        .idle_context_owner(receiver)
        .ok_or_else(|| Failure::from(Raised::context_not_active()))?;
    let answer = interp.with_idle_activity(owner, |interp| {
        let depth = interp
            .context_depth(receiver)
            .expect("the owner holds the context's activation");
        read(interp, depth)
    })?;
    if let Some(object) = answer {
        interp.roots.activity_mut().push_temp(object);
    }
    Ok(answer)
}

/// The activation at `depth`, or `98.981`.
fn frame(interp: &Interp, depth: usize) -> Result<&Activation, Failure> {
    interp
        .frame_at(depth)
        .ok_or_else(|| Failure::from(Raised::context_not_active()))
}

/// The digits setting **in force** at that context.
fn context_digits(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let digits = frame(interp, depth)?.settings.digits();
        Ok(Some(setting_value(interp, digits)))
    })
}

/// A `NUMERIC` setting as the whole number it is, on every target: a
/// setting is at most eighteen digits, which a `usize` need not hold.
fn setting_value(interp: &mut Interp, setting: u64) -> ObjRef {
    let setting = i64::try_from(setting).expect("a NUMERIC setting has at most eighteen digits");
    ObjRef::small_int(setting).unwrap_or_else(|| interp.text(setting.to_string().as_bytes()))
}

/// The fuzz setting in force -- see [`context_digits`].
fn context_fuzz(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let fuzz = frame(interp, depth)?.settings.fuzz();
        Ok(Some(setting_value(interp, fuzz)))
    })
}

/// The form as one of the two global names, in force -- see
/// [`context_digits`].
fn context_form(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let text: &[u8] = match frame(interp, depth)?.settings.form() {
            correxxt_num::Form::Scientific => b"SCIENTIFIC",
            correxxt_num::Form::Engineering => b"ENGINEERING",
        };
        Ok(Some(interp.text(text)))
    })
}

/// The line of the clause that context is **currently executing**.
fn context_line(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let line = interp.clause_of(depth).line;
        Ok(Some(interp.counted(line)))
    })
}

/// The name this context was invoked under, and the program's own path at the
/// top level.
fn context_name(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let name = frame(interp, depth)?.invoked_as().to_vec();
        Ok(Some(interp.text_built(name)))
    })
}

/// The identifier of the context's activation.
fn context_invocation(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let id = interp
            .invocation_of(depth)
            .ok_or_else(|| Failure::from(Raised::context_not_active()))?;
        Ok(Some(interp.counted(usize::cast_from(id))))
    })
}

/// The identifier of the context's activity.
fn context_thread(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, _| {
        let number = interp.activity_number();
        Ok(Some(interp.counted(usize::cast_from(number))))
    })
}

/// The identifier of the context's interpreter instance.
fn context_interpreter(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, _| Ok(Some(interp.counted(1))))
}

/// The return status, which is `.nil` unless one has been set.
fn context_rs(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let rs = frame(interp, depth)?.rs;
        Ok(Some(match rs {
            Some(rs) => interp.text(rs.to_string().as_bytes()),
            None => ObjRef::NIL,
        }))
    })
}

/// A **copy** of the condition object the activation is handling, and `.nil`
/// when it is handling none.
fn context_condition(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        match frame(interp, depth)?
            .condition()
            .and_then(|condition| condition.object)
        {
            Some(object) => interp.condition_copy(object).map(Some),
            None => Ok(Some(ObjRef::NIL)),
        }
    })
}

/// The package of the program **the receiver's own activation** belongs to.
fn context_package(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let program = frame(interp, depth)?.program_id;
        Ok(Some(
            interp.package_object(crate::plan::Package::Program(program))?,
        ))
    })
}

/// The arguments the context's activation was entered with, as a fresh
/// `Array`.
fn context_args(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        let arguments = frame(interp, depth)?.invoked_with().to_vec();
        Ok(Some(array_of_slots(interp, arguments)))
    })
}

/// A fresh `Directory` of the context's own variable pool.
fn context_variables(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        local_variables(interp, depth).map(Some)
    })
}

/// A `Directory` of every variable the activation at `depth` has set, a stem
/// under its name with the period.
pub(crate) fn local_variables(interp: &mut Interp, depth: usize) -> Result<ObjRef, Failure> {
    let entries = local_variable_entries(interp, depth)?;
    hash::directory_of(interp, entries)
}

/// [`local_variables`]'s pairs, name and value, with no `Directory` built.
pub(crate) fn local_variable_entries(
    interp: &Interp,
    depth: usize,
) -> Result<Vec<(Vec<u8>, ObjRef)>, Failure> {
    let activation = interp
        .frame_at(depth)
        .ok_or_else(|| Failure::from(Raised::context_not_active()))?;
    // The names made at run time come in the order they were made, which is
    // their slots' order: their table's own order depends on the run's seed.
    let mut extra: Vec<(&[u8], usize)> = activation
        .extra
        .iter()
        .map(|(name, slot)| (&**name, *slot))
        .collect();
    extra.sort_unstable_by_key(|(_, slot)| *slot);
    let named = activation
        .plan
        .names
        .iter()
        .map(|(name, slot)| (&**name, *slot))
        .chain(extra);
    let mut entries = Vec::new();
    for (name, slot) in named {
        if let Some(value) = interp.variable_in(activation, slot) {
            entries.push((name.to_vec(), value));
        }
    }
    Ok(entries)
}

/// `RexxContext~copy`, which only raises 93.970.
fn context_copy(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let target = interp.error_name_text(receiver)?;
    Err(Raised::copy_not_supported(&target).into())
}

/// The `Method` or `Routine` object this context is running.
fn context_executable(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, depth| {
        executable_at(interp, depth).map(Some)
    })
}

/// [`context_executable`]'s answer for the activation at `depth`.
pub(crate) fn executable_at(interp: &mut Interp, depth: usize) -> Result<ObjRef, Failure> {
    match interp.frame_at(depth) {
        Some(activation) if activation.entry == Entry::InternalCall => {
            internal_executable_at(interp, depth)
        }
        _ => caller_executable_at(interp, depth),
    }
}

/// [`executable_at`] for an internal call at `depth`.
#[cold]
#[inline(never)]
fn internal_executable_at(interp: &mut Interp, depth: usize) -> Result<ObjRef, Failure> {
    // An internal call runs its caller's code, and answers its caller's
    // executable: an internal routine called from a `::METHOD` answers that
    // `Method`. Each internal call keeps the answer, so a stack's frames, built
    // level by level, walk a chain of internal calls once.
    let mut found = depth;
    while let Some(activation) = interp.frame_at(found)
        && activation.entry == Entry::InternalCall
    {
        if let Some(kept) = activation.cold.as_deref().and_then(|cold| cold.executable) {
            return Ok(kept);
        }
        found += 1;
    }
    let executable = caller_executable_at(interp, found)?;
    let activity = &mut interp.activity;
    for activation in activity
        .running
        .iter_mut()
        .chain(activity.suspended.iter_mut().rev())
        .skip(depth)
        .take(found - depth)
    {
        activation.cold_mut().executable = Some(executable);
    }
    Ok(executable)
}

/// [`executable_at`] for the activation at `depth`, which is not an
/// internal call where there is one.
fn caller_executable_at(interp: &mut Interp, depth: usize) -> Result<ObjRef, Failure> {
    let activation = interp
        .frame_at(depth)
        .ok_or_else(|| Failure::from(Raised::context_not_active()))?;
    let program = activation.program_id;
    match (
        activation.entry,
        activation.body,
        &activation.method_identity,
    ) {
        (Entry::Method, Some(directive), Some(identity)) => {
            if let Some(executable) = activation.cold.as_deref().and_then(|cold| cold.executable) {
                return Ok(executable);
            }
            let (scope, name, receiver) =
                (identity.scope, identity.name.to_vec(), identity.receiver);
            let body = crate::InstalledMethodBody { program, directive };
            let executable = interp.running_method_executable(scope, &name, receiver, body)?;
            // Kept on the activation, which roots it: a method that unsets its
            // own entry answers the same object before and after a forced
            // collection.
            if let Some(activation) = interp.frame_at_mut(depth) {
                activation.cold_mut().executable = Some(executable);
            }
            Ok(executable)
        }
        // A `::CONSTANT` expression's level has no body and carries its own.
        (Entry::Method, None, _) => activation
            .cold
            .as_deref()
            .and_then(|cold| cold.executable)
            .ok_or_else(|| Loud::unknown_receiver("a method level with no body").into()),
        (Entry::Routine, Some(directive), _) => {
            if let Some(executable) = activation.cold.as_deref().and_then(|cold| cold.executable) {
                return Ok(executable);
            }
            // A routine built from source text is a synthetic directive in no
            // package table, and is its own executable: `.routine~new('r',
            // 'return .context~executable~class~id')~call` answers `Routine`.
            let synthetic = interp
                .programs
                .get(program)
                .and_then(|source| source.directives.get(directive))
                .is_some_and(|declared| declared.clause_span.is_empty());
            if synthetic && let Some(object) = routine_object_running(interp, program, directive) {
                return Ok(object);
            }
            let name = routine_entry_name(interp, program, directive)?;
            let table = interp
                .program_string_table(program, crate::environment::PackageTable::Routines)?
                .ok_or_else(|| Loud::unknown_receiver("a routine whose package has no table"))?;
            interp
                .native_entry(table, &name)
                .ok_or_else(|| Loud::unknown_receiver("a routine with no package entry").into())
        }
        _ => interp.program_routine_object(program),
    }
}

/// A live `Routine` object whose `~call` enters `directive` of `program`.
fn routine_object_running(interp: &Interp, program: ProgramId, directive: usize) -> Option<ObjRef> {
    interp
        .executable_sources
        .iter()
        .find(|(object, record)| {
            record.routine == Some((program, directive)) && interp.heap.peek(**object).is_some()
        })
        .map(|(object, _)| *object)
}

/// The `.ROUTINES` key one `::ROUTINE` directive is filed under: its declared
/// name, upcased, exactly as `package_table_entries` files it.
fn routine_entry_name(
    interp: &Interp,
    program: ProgramId,
    directive: usize,
) -> Result<Vec<u8>, Failure> {
    let source = interp
        .programs
        .get(program)
        .ok_or_else(|| Failure::from(Loud::missing_body()))?;
    match source.directives.get(directive).map(|found| &found.kind) {
        Some(correxxt_parse::DirectiveKind::Routine(routine)) => {
            Ok(routine.name.to_ascii_uppercase())
        }
        _ => Err(Loud::unknown_receiver("a routine activation with no directive").into()),
    }
}

/// Every frame of the stack of the context's activity, innermost first.
fn context_stack_frames(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    at_context(interp, receiver, |interp, _| {
        let levels = live_levels(interp);
        let frame = interp.roots.activity_mut().push_frame();
        let mut slots = Vec::with_capacity(levels.len());
        for level in levels {
            let object = build_live_frame(interp, level)?;
            interp.roots.activity_mut().push_temp(object);
            slots.push(Some(object));
        }
        slots.extend(owner_live_frames(interp)?.into_iter().map(Some));
        let array = interp.alloc_charged(
            BehaviourId::ARRAY,
            Body::Array {
                dimensions: None,
                slots: slots.into(),
            },
        );
        interp.roots.activity_mut().pop_frame(frame);
        interp.roots.activity_mut().push_temp(array);
        Ok(Some(array))
    })
}

/// One level of the running stack as `~stackFrames` walks
/// it: an activation, a native call, or an `INTERPRET` fragment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LiveLevel {
    /// The activation at this depth.
    Activation(usize),
    /// This row of [`Activity::native_handles`](crate::activity::Activity::native_handles).
    Native(usize),
    /// The message to a `Routine` object that ran the library routine in this
    /// row of [`Activity::native_handles`](crate::activity::Activity::native_handles).
    Sent(usize),
    /// This row of [`Activity::method_levels`](crate::activity::Activity::method_levels).
    Method(usize),
    /// This row of [`Activity::internal_levels`](crate::activity::Activity::internal_levels).
    Internal(usize),
    /// This row of [`Activity::fragments`](crate::activity::Activity::fragments).
    Fragment(usize),
    /// This row of [`Activity::native_tails`]: a sent primitive method that
    /// entered the activation listed before it.
    ///
    /// [`Activity::native_tails`]: crate::activity::Activity::native_tails
    Entering(usize),
}

/// The frames of the code whose trace line the running activity delivers,
/// innermost first, each rooted on the running activity; none where it
/// delivers none (`r[instr.trace.delivery.context]`).
pub(crate) fn owner_live_frames(interp: &mut Interp) -> Result<Vec<ObjRef>, Failure> {
    let Some(owner) = interp.delivery_owner() else {
        return Ok(Vec::new());
    };
    let frames = interp.with_idle_activity(owner, |interp| {
        let levels = live_levels(interp);
        let mut frames = Vec::with_capacity(levels.len());
        for level in levels {
            let frame = build_live_frame(interp, level)?;
            interp.roots.activity_mut().push_temp(frame);
            frames.push(frame);
        }
        Ok::<_, Failure>(frames)
    })?;
    for &frame in &frames {
        interp.roots.activity_mut().push_temp(frame);
    }
    Ok(frames)
}

/// One of the activity's tables of levels, read innermost first beside the
/// activations its rows belong to. Rows are pushed and popped with the levels,
/// so those of an inner activation follow those of an outer one, and one walk
/// down the table serves the walk down the stack.
struct Rows<'a, T, F> {
    /// The rows not yet passed.
    rest: &'a [T],
    /// The activation a row belongs to, or `None` for a row of none.
    owner: F,
}

impl<'a, T, F: Fn(&T) -> Option<ActivationId>> Rows<'a, T, F> {
    fn new(rows: &'a [T], owner: F) -> Rows<'a, T, F> {
        Rows { rest: rows, owner }
    }

    /// The rows of the activation `id`, innermost first, asked of each
    /// activation of the stack from the innermost out.
    fn of(&mut self, id: ActivationId) -> impl Iterator<Item = usize> {
        std::iter::from_fn(move || {
            while let Some((last, rest)) = self.rest.split_last() {
                let owner = (self.owner)(last);
                if owner.is_some_and(|owner| owner < id) {
                    return None;
                }
                self.rest = rest;
                if owner == Some(id) {
                    return Some(rest.len());
                }
            }
            None
        })
    }
}

/// Every level of the running stack, innermost first: before each
/// activation, the native calls it made and then the fragments running in
/// it, each innermost first, and after it the sent primitive methods that
/// entered it. Last come the calls that no activation made, those of a thread
/// a host attached. A primitive's level is listed only where its method is found
/// ([`Interp::running_primitive`]). The root of an embedding's instance is not
/// listed, nor the native frame its host's calls run in, as neither is code of
/// a program's (`r[native.calls.no-caller]`).
pub(crate) fn live_levels(interp: &mut Interp) -> Vec<LiveLevel> {
    live_levels_of(interp, 0, usize::MAX)
}

/// The part of [`live_levels`] that is `count` activations' from depth `from`
/// out. The calls that no activation made count as one activation more.
pub(crate) fn live_levels_of(interp: &mut Interp, from: usize, count: usize) -> Vec<LiveLevel> {
    let made_by = |caller: Option<ActivationId>| Some(caller.unwrap_or(ActivationId::HOST));
    let mut levels = Vec::new();
    let activity = &interp.activity;
    let mut internal = Rows::new(
        &activity.internal_levels[..activity.internal_depth],
        |level| made_by(level.caller),
    );
    let mut native = Rows::new(&activity.native_handles, |frame| made_by(frame.caller));
    let mut methods = Rows::new(&activity.method_levels, |level| made_by(level.caller));
    let mut fragments = Rows::new(&activity.fragments, |level| Some(level.owner));
    let mut entering = Rows::new(&activity.native_tails, |tail| {
        tail.entered.filter(|_| tail.blame.is_some())
    });
    // A native call's levels: its own, and that of the message that ran it.
    let called = |row: usize| {
        let frame = &activity.native_handles[row];
        let sent = matches!(frame.executable, crate::RoutineObject::Sent { .. });
        [
            (!frame.base).then_some(LiveLevel::Native(row)),
            (!frame.base && sent).then_some(LiveLevel::Sent(row)),
        ]
        .into_iter()
        .flatten()
    };
    let mut above_root = false;
    let mut asked = 0;
    for (depth, activation) in interp.frames().enumerate().skip(from).take(count) {
        asked += 1;
        let id = activation.id;
        levels.extend(internal.of(id).map(LiveLevel::Internal));
        levels.extend(native.of(id).flat_map(called));
        levels.extend(methods.of(id).map(LiveLevel::Method));
        // The instance's root is no Rexx code, only what its host called from it.
        if interp.is_instance_root(activation.program_id) {
            above_root = true;
            break;
        }
        levels.extend(fragments.of(id).map(LiveLevel::Fragment));
        levels.push(LiveLevel::Activation(depth));
        // The method that entered the activation has the first row, before those that sent it.
        let from = levels.len();
        levels.extend(entering.of(id).map(LiveLevel::Entering));
        levels[from..].reverse();
    }
    if !above_root && asked < count && from <= interp.frames().count() {
        let host = ActivationId::HOST;
        levels.extend(internal.of(host).map(LiveLevel::Internal));
        levels.extend(native.of(host).flat_map(called));
        levels.extend(methods.of(host).map(LiveLevel::Method));
    }
    if !interp.activity.method_levels.is_empty() {
        retain_found_primitives(interp, &mut levels);
    }
    levels
}

/// Drops from `levels` each primitive level whose method is not found.
#[cold]
#[inline(never)]
fn retain_found_primitives(interp: &mut Interp, levels: &mut Vec<LiveLevel>) {
    levels.retain(|level| match *level {
        LiveLevel::Method(row) => {
            let level = &interp.activity.method_levels[row];
            level.resolution.is_some() || {
                let (receiver, name) = (level.receiver, level.name.clone());
                interp.running_primitive(receiver, &name).is_some()
            }
        }
        _ => true,
    });
}

/// The `StackFrame` of one live level.
pub(crate) fn build_live_frame(interp: &mut Interp, level: LiveLevel) -> Result<ObjRef, Failure> {
    match level {
        LiveLevel::Activation(depth) => build_frame(interp, depth),
        LiveLevel::Native(row) => build_native_frame_at(interp, row),
        LiveLevel::Sent(row) => Ok(build_sent_level_frame(interp, row)),
        LiveLevel::Method(row) => build_method_level_frame(interp, row),
        LiveLevel::Internal(row) => build_internal_frame_at(interp, row),
        LiveLevel::Fragment(row) => build_fragment_frame(interp, row),
        LiveLevel::Entering(row) => interp
            .entering_frame_at(row)
            .ok_or_else(|| Loud::unknown_receiver("a native level no send made").into()),
    }
}

/// The `StackFrame` of the primitive method in row `row` of
/// [`Activity::method_levels`]: no line, no invocation and no context, and
/// its built-in method line as its traceback.
///
/// [`Activity::method_levels`]: crate::activity::Activity::method_levels
fn build_method_level_frame(interp: &mut Interp, row: usize) -> Result<ObjRef, Failure> {
    let level = &interp.activity.method_levels[row];
    let (resolution, receiver) = (level.resolution, level.receiver);
    let (name, arguments) = (level.name.clone(), level.arguments.clone());
    Ok(build_primitive_frame(
        interp, resolution, receiver, &name, &arguments,
    ))
}

/// The `StackFrame` of the message to a `Routine` object that ran the library
/// routine in row `row` of
/// [`Activity::native_handles`](crate::activity::Activity::native_handles), as
/// [`build_method_level_frame`] builds one.
///
/// # Panics
/// If no such message ran it.
fn build_sent_level_frame(interp: &mut Interp, row: usize) -> ObjRef {
    let native = &interp.activity.native_handles[row];
    let crate::RoutineObject::Sent {
        routine,
        message,
        array,
    } = native.executable
    else {
        unreachable!("only a row that a message ran has a level for it")
    };
    let arguments = match array {
        Some(_) => vec![array],
        None => native.arguments.clone(),
    };
    build_primitive_frame(interp, None, routine, message, &arguments)
}

/// The `StackFrame` of the primitive method `name`, run for `receiver` as
/// `resolution` where that is known already.
fn build_primitive_frame(
    interp: &mut Interp,
    resolution: Option<super::Resolution>,
    receiver: ObjRef,
    name: &[u8],
    arguments: &[Option<ObjRef>],
) -> ObjRef {
    let resolution = resolution.or_else(|| interp.running_primitive(receiver, name));
    let (scope_name, executable) = match resolution {
        Some(found) => (
            interp.scope_id(found.scope),
            interp
                .running_native_executable(found.scope, found.method, name, receiver)
                .or_else(|| interp.method_executable(found.scope, name).ok()),
        ),
        None => (interp.scope_id(ObjRef::NIL), None),
    };
    build_native_level_frame(
        interp,
        None,
        name,
        receiver,
        arguments,
        &Raised::compiled_method_line(name, &scope_name),
        executable,
    )
}

/// The `StackFrame` of the running fragment in row `row`, stopped on its
/// clause being stepped, or the one that entered the fragment above it.
fn build_fragment_frame(interp: &mut Interp, row: usize) -> Result<ObjRef, Failure> {
    let level = &interp.activity.fragments[row];
    let (line, owner) = (level.line, level.owner);
    let inner = interp.activity.fragments.get(row + 1);
    let clause = inner.map_or(interp.activity.fragment_clause, |inner| inner.outer_clause);
    // The fragment's own clause's indent: the `INTERPRET` clause of the
    // owner's next fragment, else the owner's clause, live or as it was left
    // for a call.
    let indent = match inner {
        Some(inner) if inner.owner == owner => inner.indent,
        _ => match interp.running_activation() {
            Some(running) if running.id == owner => {
                interp.activity.clause_state.current_value_indent
            }
            _ => interp
                .depth_of(owner)
                .and_then(|depth| interp.frame_at(depth))
                .map_or(0, |activation| activation.clause.indent),
        },
    };
    let level = &interp.activity.fragments[row];
    let text = level
        .fragment
        .as_ref()
        .and_then(|fragment| {
            let span = fragment.body.instructions.get(clause)?.clause_span.clone();
            fragment.source.join_span(span)
        })
        .map(std::borrow::Cow::into_owned)
        .unwrap_or_default();
    let owner = level.owner;
    let mut trace_text = Vec::new();
    crate::trace::push_clause(&mut trace_text, line, indent, &text);
    while trace_text.last() == Some(&b'\n') {
        trace_text.pop();
    }
    let depth = interp.depth_of(owner);
    let executable = depth.and_then(|depth| executable_at(interp, depth).ok());
    let invocation = fragment_invocation(interp, row);
    build_ended_frame(
        interp,
        b"INTERPRET",
        b"",
        line,
        &[],
        &trace_text,
        executable,
        Some(invocation),
    )
}

/// The `~invocation` of the fragment in row `row` of
/// [`Activity::fragments`], minted on the first ask and kept for the
/// fragment's life, as an interpret activation keeps its own.
///
/// [`Activity::fragments`]: crate::activity::Activity::fragments
fn fragment_invocation(interp: &mut Interp, row: usize) -> u32 {
    if let Some(minted) = interp.activity.fragments[row].invocation {
        return minted;
    }
    interp.next_invocation += 1;
    let minted = interp.next_invocation;
    interp.activity.fragments[row].invocation = Some(minted);
    minted
}

/// One `StackFrame` for the activation at `depth`.
pub(crate) fn build_frame(interp: &mut Interp, depth: usize) -> Result<ObjRef, Failure> {
    build_frame_with(interp, depth, true)
}

/// [`build_frame`], with the arguments left out where `arguments` is false: an
/// internal call a tail-less `RAISE` left has had its argument list cleared by
/// the time the frame is taken. For example, a call with two arguments reports
/// none in the condition object.
pub(crate) fn build_frame_with(
    interp: &mut Interp,
    depth: usize,
    arguments: bool,
) -> Result<ObjRef, Failure> {
    let invocation = interp.invocation_of(depth);
    // Created here when the activation never asked for one, which is what frame
    // creation does for the context object -- see `Interp::context_object_at`.
    let context = interp.context_object_at(depth);
    let executable = executable_at(interp, depth).ok();
    let mut snapshot = read_snapshot(interp, depth)?;
    if !arguments {
        snapshot.arguments.clear();
        // A RAISE unwinding through INTERPRET leaves its immediately
        // enclosing internal-call frame unnamed. Outer calls keep their names.
        let previous_kind = interp
            .activity
            .failure_frames
            .last()
            .and_then(|frame| frame_entry(interp, *frame, key::TYPE).ok());
        if previous_kind.is_some_and(|kind| {
            matches!(interp.heap.get(kind).map(|object| &object.body),
                Some(Body::Text { bytes, .. }) if bytes.as_slice() == b"INTERPRET")
        }) {
            snapshot.name.clear();
        }
    }
    let frame = interp.roots.activity_mut().push_frame();
    if let Some(executable) = executable {
        interp.roots.activity_mut().push_temp(executable);
    }
    let kind = interp.text(snapshot.kind);
    interp.roots.activity_mut().push_temp(kind);
    let name = interp.text_built(std::mem::take(&mut snapshot.name));
    interp.roots.activity_mut().push_temp(name);
    let line = interp.counted(snapshot.clause.line);
    let invocation = match invocation {
        // A zero id answers `.nil` for the invocation, which is the frame
        // kinds a native activation builds and which this crate has none of;
        // the id is minted here rather than left at zero.
        None => ObjRef::NIL,
        Some(id) => interp.counted(usize::cast_from(id)),
    };
    interp.roots.activity_mut().push_temp(invocation);
    let (trace_text, trace_line) = rendered_trace_line(interp, depth, &snapshot);
    let trace_line = if names_a_clause(interp, depth, &snapshot) {
        trace_line
    } else {
        ObjRef::NIL
    };
    interp.roots.activity_mut().push_temp(trace_line);
    let arguments = array_of_slots(interp, std::mem::take(&mut snapshot.arguments));
    interp.roots.activity_mut().push_temp(arguments);
    let entries = [
        (key::TYPE, kind),
        (key::NAME, name),
        (key::LINE, line),
        (key::INVOCATION, invocation),
        (key::TARGET, snapshot.target.unwrap_or(ObjRef::NIL)),
        (key::ARGUMENTS, arguments),
        (key::CONTEXT, context.unwrap_or(ObjRef::NIL)),
        (key::TRACE_LINE, trace_line),
        (key::EXECUTABLE, executable.unwrap_or(ObjRef::NIL)),
    ];
    let set = if executable.is_some() {
        &entries[..]
    } else {
        &entries[..entries.len() - 1]
    };
    Ok(frame_object(interp, frame, set, trace_text))
}

/// A `StackFrame` equal to `frame`, one that [`build_live_frame`] built, and
/// sharing nothing with it that another call would not have shared. It is
/// rooted as a temp.
pub(crate) fn copy_of_live_frame(interp: &mut Interp, frame: ObjRef) -> ObjRef {
    let temps = interp.roots.activity_mut().push_frame();
    // Only a fragment's frame has a context object of its own.
    let fragment = frame_entry(interp, frame, key::TYPE)
        .is_ok_and(|kind| interp.to_text(kind).as_ref() == b"INTERPRET");
    let mut entries = Vec::new();
    for name in [
        key::TYPE,
        key::NAME,
        key::LINE,
        key::INVOCATION,
        key::TARGET,
        key::ARGUMENTS,
        key::CONTEXT,
        key::TRACE_LINE,
        key::EXECUTABLE,
    ] {
        // Some frames have no `EXECUTABLE`.
        let Ok(value) = frame_entry(interp, frame, name) else {
            continue;
        };
        let value = match name {
            key::ARGUMENTS => {
                let slots = interp.array_slots_of(value).unwrap_or_default();
                array_of_slots(interp, slots)
            }
            key::CONTEXT if fragment => interp.ended_context_object(),
            key::TYPE | key::NAME | key::TRACE_LINE if value != ObjRef::NIL => {
                let text = interp.to_text(value).into_owned();
                interp.text(&text)
            }
            _ => value,
        };
        interp.roots.activity_mut().push_temp(value);
        entries.push((name, value));
    }
    let Some(Body::Native(native)) = interp.heap.get(frame).map(|held| &held.body) else {
        unreachable!("a StackFrame is a native object")
    };
    let trace_text = native.string_value().to_vec();
    frame_object(interp, temps, &entries, trace_text)
}

/// The `StackFrame` holding `entries`, whose values the caller rooted inside
/// `frame`, which this closes.
fn frame_object(
    interp: &mut Interp,
    frame: correxxt_core::FrameId,
    entries: &[(&'static [u8], ObjRef)],
    trace_text: impl Into<Rc<[u8]>>,
) -> ObjRef {
    let class = interp.object_model().held.stack_frame;
    let object = interp.native_instance(class);
    let held = interp
        .heap
        .get_mut(object)
        .expect("just allocated and rooted");
    let Body::Native(native) = &mut held.body else {
        unreachable!("allocated as Body::Native by native_instance")
    };
    native.reserve_entries(entries.len());
    for &(name, value) in entries {
        native.set_static_entry(name, value);
    }
    // `StackFrame` answers the traceback line for `string` and `makeString`
    // where `defaultName` answers `a StackFrame` -- the one native class in
    // this crate that separates the two. Without it an `Array` holding a frame
    // joins on the default name: `say .array~of(f)` is the traceback line where
    // `f~objectName` is `a StackFrame`.
    native.set_shared_string_value(trace_text.into());
    interp.roots.activity_mut().pop_frame(frame);
    // Re-pushed above the frame that has just closed, which is the shape
    // `Interp::line_array` and `array_of_texts` already have: the temp
    // `native_instance` took for this object was inside that frame, so
    // without this the frame comes back to its caller rooted by nothing.
    interp.roots.activity_mut().push_temp(object);
    object
}

/// The `StackFrame` of an `INTERPRET` fragment of the running activation,
/// executing `line`, whose traceback line is `trace_text`: an interpret-kind
/// frame with no name, target or arguments, and an invocation and a context of
/// its own. The context is one whose activation has ended, as the fragment's
/// has by the time anything reads it; the executable is the running
/// activation's.
pub(crate) fn build_interpret_frame(
    interp: &mut Interp,
    line: usize,
    trace_text: &[u8],
) -> Result<ObjRef, Failure> {
    let executable = executable_at(interp, 0).ok();
    let running = interp.running_activation().map(|activation| activation.id);
    let invocation = interp
        .activity
        .fragments
        .len()
        .checked_sub(1)
        .filter(|&row| Some(interp.activity.fragments[row].owner) == running)
        .map(|row| fragment_invocation(interp, row));
    build_ended_frame(
        interp,
        b"INTERPRET",
        b"",
        line,
        &[],
        trace_text,
        executable,
        invocation,
    )
}

/// A `StackFrame` of type `kind` for a level that has ended, built from its
/// parts: `invocation`, or one of its own where that is `None`, no target,
/// and a context whose activation has ended. `executable` is what
/// `~executable` answers, `None` where this crate does not know it.
#[allow(
    clippy::too_many_arguments,
    reason = "each is one entry of the frame it builds"
)]
pub(crate) fn build_ended_frame(
    interp: &mut Interp,
    kind: &[u8],
    name: &[u8],
    line: usize,
    arguments: &[Option<ObjRef>],
    trace_text: &[u8],
    executable: Option<ObjRef>,
    invocation: Option<u32>,
) -> Result<ObjRef, Failure> {
    let frame = interp.roots.activity_mut().push_frame();
    if let Some(executable) = executable {
        interp.roots.activity_mut().push_temp(executable);
    }
    // A `COMPILE` frame belongs to no activation, so it has neither an
    // invocation nor a context: both answer `.nil`.
    let compile = kind == b"COMPILE";
    let kind = interp.text(kind);
    interp.roots.activity_mut().push_temp(kind);
    let name = interp.text(name);
    interp.roots.activity_mut().push_temp(name);
    let line = interp.counted(line);
    let invocation = if compile {
        ObjRef::NIL
    } else {
        let invocation = invocation.unwrap_or_else(|| {
            interp.next_invocation += 1;
            interp.next_invocation
        });
        let invocation = interp.counted(usize::cast_from(invocation));
        interp.roots.activity_mut().push_temp(invocation);
        invocation
    };
    let context = if compile {
        ObjRef::NIL
    } else {
        interp.ended_context_object()
    };
    let trace_line = interp.text(trace_text);
    interp.roots.activity_mut().push_temp(trace_line);
    let arguments = array_of_slots(interp, arguments.to_vec());
    interp.roots.activity_mut().push_temp(arguments);
    let mut entries = vec![
        (key::TYPE, kind),
        (key::NAME, name),
        (key::LINE, line),
        (key::INVOCATION, invocation),
        (key::TARGET, ObjRef::NIL),
        (key::ARGUMENTS, arguments),
        (key::CONTEXT, context),
        (key::TRACE_LINE, trace_line),
    ];
    if let Some(executable) = executable {
        entries.push((key::EXECUTABLE, executable));
    }
    Ok(frame_object(interp, frame, &entries, trace_text))
}

/// The `StackFrame` of a native method or routine that `target` (`.nil` for a
/// routine) was sent with `arguments`, with no line or invocation and its
/// built-in method or routine line as its traceback. A routine's
/// context is the calling activation's and a method's is `.nil`: `SysSleep`,
/// `SysFileExists` and an `EXTERNAL` routine answer one, `SUBSTR` and an `EXTERNAL`
/// method none. `caller` is `None` for a method, and for a routine the depth of
/// the activation that called it.
pub(crate) fn build_native_level_frame(
    interp: &mut Interp,
    caller: Option<usize>,
    name: &[u8],
    target: ObjRef,
    arguments: &[Option<ObjRef>],
    trace_text: &[u8],
    executable: Option<ObjRef>,
) -> ObjRef {
    // A routine a `CallRoutine` call runs has no caller, and no context.
    let hidden = |depth| {
        interp
            .frame_at(depth)
            .is_some_and(|activation| interp.below_api_base(activation.id))
    };
    let context = match caller {
        Some(depth) if !hidden(depth) => interp.context_object_at(depth).unwrap_or(ObjRef::NIL),
        _ => ObjRef::NIL,
    };
    let frame = interp.roots.activity_mut().push_frame();
    let kind = interp.text(if caller.is_none() {
        b"METHOD"
    } else {
        b"ROUTINE"
    });
    interp.roots.activity_mut().push_temp(kind);
    let name = interp.text(name);
    interp.roots.activity_mut().push_temp(name);
    let trace_line = interp.text(trace_text);
    interp.roots.activity_mut().push_temp(trace_line);
    let arguments = array_of_slots(interp, arguments.to_vec());
    let mut entries = vec![
        (key::TYPE, kind),
        (key::NAME, name),
        (key::LINE, ObjRef::NIL),
        (key::INVOCATION, ObjRef::NIL),
        (key::TARGET, target),
        (key::ARGUMENTS, arguments),
        (key::CONTEXT, context),
        (key::TRACE_LINE, trace_line),
    ];
    entries.extend(executable.map(|executable| (key::EXECUTABLE, executable)));
    frame_object(interp, frame, &entries, trace_text)
}

/// The `Method` object a native method level runs: the dictionary entry `name`
/// resolves to for `target`, which is what `Class~method` answers. For example,
/// a `CHARIN` frame's executable is `.Stream~method('CHARIN')` and a `SORTWITH`
/// frame's `.Array~method('SORTWITH')`.
pub(crate) fn native_method_executable(
    interp: &mut Interp,
    target: ObjRef,
    name: &[u8],
) -> Option<ObjRef> {
    let resolution = interp.lookup(target, name, None)?;
    interp.method_executable(resolution.scope, name).ok()
}

/// The `StackFrame` of the native call in row `row` of
/// [`Activity::native_handles`]: no line and no invocation, the calling
/// activation's context, and the built-in routine or method line
/// as its traceback.
///
/// # Panics
/// If no native call is in that row.
///
/// [`Activity::native_handles`]: crate::activity::Activity::native_handles
pub(crate) fn build_native_frame_at(interp: &mut Interp, row: usize) -> Result<ObjRef, Failure> {
    let native = &interp.activity.native_handles[row];
    let (caller, callerless) = (native.caller, native.callerless);
    let (method, name, receiver, scope, arguments, code, ran) = (
        native.method,
        native.name.clone(),
        native.receiver,
        native.scope,
        native.arguments.clone(),
        native.code,
        native.executable,
    );
    let (kind, target, trace_text) = if method {
        let scope = interp.scope_id(scope);
        (
            &b"METHOD"[..],
            receiver,
            Raised::compiled_method_line(&name, &scope),
        )
    } else {
        (
            &b"ROUTINE"[..],
            ObjRef::NIL,
            Raised::compiled_routine_line(&name),
        )
    };
    // Only a routine with a calling activation has a context.
    let context = match method || callerless {
        true => None,
        false => {
            let depth = caller_depth(interp, caller)?;
            interp.context_object_at(depth)
        }
    };
    let frame = interp.roots.activity_mut().push_frame();
    let kind = interp.text(kind);
    interp.roots.activity_mut().push_temp(kind);
    let name = interp.text_built(name);
    interp.roots.activity_mut().push_temp(name);
    let trace_line = interp.text(&trace_text);
    interp.roots.activity_mut().push_temp(trace_line);
    let arguments = array_of_slots(interp, arguments);
    interp.roots.activity_mut().push_temp(arguments);
    let executable = if method {
        let name = interp.to_text(name).to_vec();
        interp.method_executable(scope, &name).ok()
    } else {
        interp.routine_executable(ran, code)
    };
    let mut entries = vec![
        (key::TYPE, kind),
        (key::NAME, name),
        (key::LINE, ObjRef::NIL),
        (key::INVOCATION, ObjRef::NIL),
        (key::TARGET, target),
        (key::ARGUMENTS, arguments),
        (key::CONTEXT, context.unwrap_or(ObjRef::NIL)),
        (key::TRACE_LINE, trace_line),
    ];
    entries.extend(executable.map(|executable| (key::EXECUTABLE, executable)));
    Ok(frame_object(interp, frame, &entries, trace_text))
}

/// The `StackFrame` of the internal package routine in row `row` of
/// [`Activity::internal_levels`], built as a failing one's is.
///
/// # Panics
/// If no internal level is in that row.
///
/// [`Activity::internal_levels`]: crate::activity::Activity::internal_levels
fn build_internal_frame_at(interp: &mut Interp, row: usize) -> Result<ObjRef, Failure> {
    let level = &interp.activity.internal_levels[row];
    let name = match level.name {
        crate::activity::LevelName::Upper => level.row.name.to_ascii_uppercase().into_bytes(),
        crate::activity::LevelName::Row => level.row.name.as_bytes().to_vec(),
        crate::activity::LevelName::Called => level.called.clone(),
    };
    let arguments = level.arguments[level.from..].to_vec();
    let (caller, row, given) = (level.caller, level.row, level.executable);
    let depth = caller_depth(interp, caller)?;
    let executable = match given {
        ObjRef::NIL => interp.internal_routine_object(crate::internal_routines::index_of(row)),
        given => given,
    };
    Ok(build_native_level_frame(
        interp,
        Some(depth),
        &name,
        ObjRef::NIL,
        &arguments,
        &Raised::compiled_routine_line(&name),
        Some(executable),
    ))
}

/// The depth of the running activation `caller` names. Refuses one that is
/// not running: [`live_levels`] lists a native or internal level only beside
/// its caller.
fn caller_depth(
    interp: &Interp,
    caller: Option<crate::activation::ActivationId>,
) -> Result<usize, Failure> {
    let depth = interp
        .frames()
        .position(|activation| Some(activation.id) == caller);
    debug_assert!(
        depth.is_some(),
        "a level's caller {caller:?} is not running"
    );
    depth.ok_or_else(|| {
        Loud::unknown_receiver("a stack frame whose calling activation is no longer live").into()
    })
}

/// The activation at `depth` read out in one pass, before anything allocates.
fn read_snapshot(interp: &Interp, depth: usize) -> Result<Snapshot, Failure> {
    let activation = interp
        .frame_at(depth)
        .ok_or_else(|| Failure::from(Raised::context_not_active()))?;
    // The cascade whose whole value set is the frame-kind constants. The
    // interpret kind is a fragment's, which `prepare_text` pushes no
    // activation for and `live_levels` lists beside them, and the compile kind
    // belongs to the parser.
    let (kind, target) = match activation.entry {
        Entry::TopLevel
            if matches!(
                activation.call_type,
                crate::activation::CallType::Subroutine
                    | crate::activation::CallType::Function
                    | crate::activation::CallType::Requires
            ) =>
        {
            (&b"ROUTINE"[..], None)
        }
        Entry::TopLevel => (&b"PROGRAM"[..], None),
        Entry::InternalCall => (&b"INTERNALCALL"[..], None),
        Entry::Routine => (&b"ROUTINE"[..], None),
        Entry::Method => (
            &b"METHOD"[..],
            activation
                .method_identity
                .as_ref()
                .map(|identity| identity.receiver),
        ),
    };
    let arguments = activation.invoked_with().to_vec();
    // A `::REQUIRES` prologue's frame is named for its package, measured.
    let name = match (activation.entry, activation.call_type) {
        (Entry::TopLevel, crate::activation::CallType::Requires) => {
            interp.program_display_name(activation.program_id).to_vec()
        }
        _ => activation.invoked_as().to_vec(),
    };
    Ok(Snapshot {
        kind,
        name,
        clause: interp.clause_of(depth),
        body: activation.body,
        program: activation.program_id,
        target,
        arguments,
    })
}

/// This frame's traceback line, and the string that carries it as the frame's
/// `TRACELINE`. A clause shown from its program's source is rendered once and
/// shared by every frame built for it at the same line and indent, as the
/// frames of the lines `TRACE I` writes for one clause are
/// ([`crate::activity::FrameLine`]).
fn rendered_trace_line(
    interp: &mut Interp,
    depth: usize,
    snapshot: &Snapshot,
) -> (Rc<[u8]>, ObjRef) {
    let key = crate::activity::FrameLineKey {
        program: snapshot.program,
        body: snapshot.body,
        index: snapshot.clause.index,
        line: snapshot.clause.line,
        indent: snapshot.clause.indent,
    };
    // A key names one rendering: a program's source does not change under
    // its id, which a freed program's successor does not reuse, and a key is
    // kept only for a line rendered from that source.
    if let Some(kept) = interp.activity.frame_line.as_ref()
        && kept.key == key
    {
        return (Rc::clone(&kept.text), kept.string);
    }
    let (text, from_source) = trace_line_text(interp, depth, snapshot);
    let text: Rc<[u8]> = text.into();
    let string = interp.text(&text);
    if from_source {
        interp.activity.frame_line = Some(crate::activity::FrameLine {
            key,
            text: Rc::clone(&text),
            string,
        });
    }
    (text, string)
}

/// This frame's own clause as `TRACE` prints it, over the instruction's source
/// location and the trace indent in force, and whether it was rendered from
/// the instruction's span in the program's source: the one case
/// [`rendered_trace_line`] keeps the line for, since its key decides nothing else.
fn trace_line_text(interp: &mut Interp, depth: usize, snapshot: &Snapshot) -> (Vec<u8>, bool) {
    let traceable = interp
        .programs
        .get(snapshot.program)
        .is_none_or(|program| program.source.is_traceable());
    // The interpreter's own library has no source to show, as
    // `Interp::sourceless_site` reports it.
    let library = interp.library_programs.contains(&snapshot.program);
    let mut from_source = false;
    let text = if library {
        interp.sourceless_line(depth, crate::LIBRARY_PACKAGE_NAME)
    } else if !traceable {
        let package = interp.program_display_name(snapshot.program).to_vec();
        interp.sourceless_line(depth, &package)
    } else {
        interp
            .programs
            .get(snapshot.program)
            .and_then(|program| {
                let span = crate::activation::body_of(program, snapshot.body)?
                    .instructions
                    .get(snapshot.clause.index)?
                    .clause_span
                    .clone();
                program.source.join_span(span)
            })
            .map(|text| {
                from_source = true;
                text.into_owned()
            })
            .or_else(|| directive_clause_text(interp, depth, snapshot))
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    crate::trace::push_clause_bytes(
        &mut out,
        snapshot.clause.line,
        snapshot.clause.indent,
        &text,
    );
    while out.last() == Some(&b'\n') {
        out.pop();
    }
    (out, from_source)
}

/// Whether this frame is stopped on a clause it can show. An empty body has
/// none, and its `TRACELINE` is `.nil`. A frame that shows no source, of the
/// interpreter's library or of a program without its source, still names one.
fn names_a_clause(interp: &Interp, depth: usize, snapshot: &Snapshot) -> bool {
    let Some(program) = interp.programs.get(snapshot.program) else {
        return true;
    };
    if interp.library_programs.contains(&snapshot.program) || !program.source.is_traceable() {
        return true;
    }
    crate::activation::body_of(program, snapshot.body)
        .is_none_or(|body| body.instructions.get(snapshot.clause.index).is_some())
        || interp
            .frame_at(depth)
            .and_then(|frame| frame.cold.as_deref())
            .is_some_and(|cold| cold.directive_clause.is_some())
}

/// The clause of the directive a level that runs no body is stopped on
/// ([`crate::activation::ActivationCold::directive_clause`]), whose clause
/// index names no instruction.
#[cold]
#[inline(never)]
fn directive_clause_text(interp: &Interp, depth: usize, snapshot: &Snapshot) -> Option<Vec<u8>> {
    let directive = interp.frame_at(depth)?.cold.as_deref()?.directive_clause?;
    let program = interp.programs.get(snapshot.program)?;
    let span = program.directives.get(directive)?.clause_span.clone();
    program
        .source
        .join_span(span)
        .map(std::borrow::Cow::into_owned)
}

/// A fresh `Array` over `slots`, an omitted position left empty.
fn array_of_slots(interp: &mut Interp, slots: Vec<Option<ObjRef>>) -> ObjRef {
    let array = interp.alloc_charged(
        BehaviourId::ARRAY,
        Body::Array {
            dimensions: None,
            slots: slots.into(),
        },
    );
    interp.roots.activity_mut().push_temp(array);
    array
}

/// The class a receiver has to be, for the `SYNTAX 98.907` a `StackFrame`
/// method raises on one of another class.
const NOT_A_FRAME: &str = "StackFrame";

/// The value one `StackFrame` snapshot entry holds.
fn frame_entry(interp: &Interp, receiver: ObjRef, name: &[u8]) -> Result<ObjRef, Failure> {
    match interp.heap.get(receiver).map(|held| &held.body) {
        Some(Body::Native(native)) => native
            .entry(name)
            .ok_or_else(|| crate::Raised::receiver_kind(NOT_A_FRAME).into()),
        _ => Err(crate::Raised::receiver_kind(NOT_A_FRAME).into()),
    }
}

/// `PROGRAM`, `INTERNALCALL`, `ROUTINE` or `METHOD` -- see [`read_snapshot`]
/// for the two of the six kinds this crate cannot reach.
fn frame_type(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::TYPE).map(Some)
}

/// What `frame`, a `StackFrame`, answers to `LINE` and to `TRACELINE`.
pub(crate) fn frame_place(interp: &Interp, frame: ObjRef) -> Result<(ObjRef, ObjRef), Failure> {
    Ok((
        frame_entry(interp, frame, key::LINE)?,
        frame_entry(interp, frame, key::TRACE_LINE)?,
    ))
}

/// The routine or method name this frame was invoked under, and the program's
/// own path for a `PROGRAM` frame.
fn frame_name(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::NAME).map(Some)
}

/// The line the frame was executing when the snapshot was taken.
fn frame_line(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::LINE).map(Some)
}

fn frame_invocation(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::INVOCATION).map(Some)
}

/// The receiver of the send, and `.nil` on any frame that is not a `METHOD`
/// one.
fn frame_target(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::TARGET).map(Some)
}

/// The arguments, where an absent list answers an empty array rather than
/// `.nil`.
fn frame_arguments(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::ARGUMENTS).map(Some)
}

/// The `Method` or `Routine` that `frame`, a `StackFrame`, was built with, if any.
pub(crate) fn executable_of(interp: &Interp, frame: ObjRef) -> Option<ObjRef> {
    frame_entry(interp, frame, key::EXECUTABLE).ok()
}

/// The `Method` or `Routine` the frame's level was running, `.nil` for a
/// `COMPILE` frame. A frame built without one refuses: a package hook's, one
/// built from a failure's site rather than from an activation, and one whose
/// [`executable_at`] failed.
fn frame_executable(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    match interp.heap.get(receiver).map(|held| &held.body) {
        Some(Body::Native(native)) => native
            .entry(key::EXECUTABLE)
            .map(Some)
            .ok_or_else(|| Loud::frame_without_executable().into()),
        _ => Err(crate::Raised::receiver_kind(NOT_A_FRAME).into()),
    }
}

/// The `RexxContext` of the activation this frame was taken from -- which may
/// since have ended, and then raises `98.981` on its own next send while this
/// frame goes on answering.
fn frame_context(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::CONTEXT).map(Some)
}

/// The trace line, which `String` and `MakeString` are bound to as well -- one
/// function under three names, so the three cannot disagree.
fn frame_trace_line(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    frame_entry(interp, receiver, key::TRACE_LINE).map(Some)
}
