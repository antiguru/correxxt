//! `Method`'s and `Routine`'s own readers, and the rows both share.

use super::{
    Arity, Cleared, Failure, Interp, Loud, NativeBegin, NativeMethod, NativeStarted, ObjRef,
    Raised, Started, Then, array_of_texts,
};
use crate::{ExecutableSource, ProgramId};
use correxxt_parse::{Access, DirectiveKind, GuardOption, Program, Protection};

/// `Method`'s and `Routine`'s instance methods. Chained into
/// `ObjectModel::build` beside [`super::NATIVE_METHODS`].
pub(super) static NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Method", "ISABSTRACT", Arity::Fixed(0), is_abstract),
    ("Method", "ISATTRIBUTE", Arity::Fixed(0), is_attribute),
    ("Method", "ISCONSTANT", Arity::Fixed(0), is_constant),
    ("Method", "ISGUARDED", Arity::Fixed(0), is_guarded),
    ("Method", "ISPACKAGE", Arity::Fixed(0), is_package),
    ("Method", "ISPRIVATE", Arity::Fixed(0), is_private),
    ("Method", "ISPROTECTED", Arity::Fixed(0), is_protected),
    ("Method", "PACKAGE", Arity::Fixed(0), package),
    ("Method", "SETGUARDED", Arity::Fixed(0), set_guarded),
    ("Method", "SETPRIVATE", Arity::Fixed(0), set_private),
    ("Method", "SETPROTECTED", Arity::Fixed(0), set_protected),
    (
        "Method",
        "SETSECURITYMANAGER",
        Arity::Fixed(1),
        set_security_manager,
    ),
    ("Method", "SETUNGUARDED", Arity::Fixed(0), set_unguarded),
    ("Method", "SOURCE", Arity::Fixed(0), source),
    ("Routine", "PACKAGE", Arity::Fixed(0), package),
    (
        "Routine",
        "SETSECURITYMANAGER",
        Arity::Fixed(1),
        set_security_manager,
    ),
    ("Routine", "SOURCE", Arity::Fixed(0), source),
];

/// Which flag one of the `Method` readers answers.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Flag {
    Abstract,
    Attribute,
    Constant,
    Unguarded,
    Package,
    Private,
    Protected,
}

/// What the four setters have changed on one `Method` object, over what its
/// directive declared.
#[derive(Copy, Clone, Default)]
pub(crate) struct MethodFlagWrites {
    pub(crate) unguarded: Option<bool>,
    pub(crate) private: bool,
    pub(crate) protected: bool,
}

impl Interp {
    /// Whether a send of `method`, `declared` guarded by its directive,
    /// reserves its guard lock: `setGuarded` and `setUnguarded` on its
    /// `Method` object overrule the directive, as `isGuarded` reads them.
    #[inline]
    pub(crate) fn sends_guarded(&self, method: correxxt_classes::MethodId, declared: bool) -> bool {
        if self.method_flag_writes.is_empty() {
            return declared;
        }
        self.written_guard(method, declared)
    }

    #[cold]
    #[inline(never)]
    fn written_guard(&self, method: correxxt_classes::MethodId, declared: bool) -> bool {
        self.method_flag_writes
            .iter()
            .find(|(object, _)| {
                self.executable_sources
                    .get(object)
                    .is_some_and(|record| record.installed == Some(method))
            })
            .and_then(|(_, writes)| writes.unguarded)
            .map_or(declared, |unguarded| !unguarded)
    }
}

/// The `ExecutableSource` this receiver reports on.
fn source_of(interp: &mut Interp, receiver: ObjRef) -> Result<ExecutableSource, Failure> {
    match interp.executable_sources.get(&receiver) {
        Some(record) => Ok(record.source),
        None => Err(unrecorded(interp, receiver, "Method")),
    }
}

/// The failure for a receiver with no executable record. A `Method` or
/// `Routine` object always has one, so for one of those it is an internal
/// inconsistency. Any other receiver got here through a method borrowed by
/// `define`, `setMethod`, `enhanced` or `run`, which refuses it with 98.907
/// naming the class the method came from (r[class.object.borrowed-native]),
/// or `kind` where no borrowed method runs, as when a library's native code
/// calls a routine that is not one.
fn unrecorded(interp: &mut Interp, receiver: ObjRef, kind: &str) -> Failure {
    let executable = [interp.method_class(), interp.routine_class()];
    let is_executable = interp.class_of_value(receiver).is_some_and(|of| {
        executable
            .iter()
            .any(|class| interp.classes().is_a(of, *class))
    });
    if is_executable {
        Loud::unrecorded_executable().into()
    } else {
        Raised::receiver_kind(&interp.receiver_kind_name(kind)).into()
    }
}

/// One flag's value for this receiver: what the directive declared, with any
/// write the setters have made over it.
fn flag(interp: &mut Interp, receiver: ObjRef, which: Flag) -> Result<bool, Failure> {
    let source = source_of(interp, receiver)?;
    let declared = declared_flag(interp, source, which)
        || (which == Flag::Protected && interp.installed_is_protected(receiver))
        || (which == Flag::Private && interp.installed_is_private(receiver))
        || (which == Flag::Unguarded && interp.installed_is_unguarded(receiver));
    let written = interp.method_flag_writes.get(&receiver).copied();
    Ok(match (which, written) {
        (Flag::Unguarded, Some(writes)) => writes.unguarded.unwrap_or(declared),
        (Flag::Private, Some(writes)) => declared || writes.private,
        (Flag::Protected, Some(writes)) => declared || writes.protected,
        _ => declared,
    })
}

/// One flag as the declaring directive set it.
fn declared_flag(interp: &Interp, source: ExecutableSource, which: Flag) -> bool {
    let (ExecutableSource::Directive { program, directive }
    | ExecutableSource::External { program, directive }) = source
    else {
        // A primitive declares nothing here: every flag is clear, which
        // `isGuarded` reads as guarded. `flag` adds what the class table marks
        // private, protected or unguarded. For example,
        // `.Object~method('objectName')` answers `0 0 0 1 0 0 0` for the seven
        // readers in the order they are declared here.
        return false;
    };
    let Some(directive) = interp
        .programs
        .get(program)
        .and_then(|program| program.directives.get(directive))
    else {
        return false;
    };
    match &directive.kind {
        DirectiveKind::Method(method) => match which {
            Flag::Abstract => method.abstract_,
            Flag::Attribute => method.attribute,
            Flag::Constant => false,
            Flag::Unguarded => method.guard == GuardOption::Unguarded,
            Flag::Package => method.access == Access::Package,
            Flag::Private => method.access == Access::Private,
            Flag::Protected => method.protection == Protection::Protected,
        },
        DirectiveKind::Attribute(attribute) => match which {
            Flag::Abstract => attribute.abstract_,
            // The attribute getter and the method an `::ATTRIBUTE ... GET` with
            // a body takes both mark the attribute state. For example,
            // `::attribute ATT` and `::attribute ATT get` with a body each
            // answer `isAttribute` `.true`.
            Flag::Attribute => true,
            Flag::Constant => false,
            Flag::Unguarded => attribute.guard == GuardOption::Unguarded,
            Flag::Package => attribute.access == Access::Package,
            Flag::Private => attribute.access == Access::Private,
            Flag::Protected => attribute.protection == Protection::Protected,
        },
        // A constant getter is marked constant and unguarded outright, taking
        // no access or protection option. For example, `::constant CON 5`
        // answers `0 0 1 0 0 0 0`, and it is the one directive whose
        // `isGuarded` is `.false` without an `UNGUARDED` keyword.
        DirectiveKind::Constant(_) => matches!(which, Flag::Constant | Flag::Unguarded),
        // A `::ROUTINE` is not a `Method` and answers none of these; the rows
        // are not bound at `Routine`.
        _ => false,
    }
}

/// `Routine`'s methods that run the routine, entered by their begin halves.
pub(super) static RESUMABLE_METHODS: &[(&str, &str, Arity, NativeBegin)] = &[
    ("Routine", "[]", Arity::Counted, call_index),
    ("Routine", "CALL", Arity::Counted, call),
    ("Routine", "CALLWITH", Arity::Fixed(1), call_with),
];

fn is_abstract(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Abstract, false)
}

fn is_attribute(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Attribute, false)
}

fn is_constant(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Constant, false)
}

/// Whether the method is guarded: the negation of its unguarded flag.
fn is_guarded(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Unguarded, true)
}

fn is_package(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Package, false)
}

fn is_private(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Private, false)
}

fn is_protected(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    answer_flag(interp, receiver, Flag::Protected, false)
}

/// One flag reader's answer. `negated` is `isGuarded`'s, the one reader whose
/// question is the stored bit's complement.
fn answer_flag(
    interp: &mut Interp,
    receiver: ObjRef,
    which: Flag,
    negated: bool,
) -> Result<Option<ObjRef>, Failure> {
    let set = flag(interp, receiver, which)?;
    Ok(Some(crate::eval::logical(set != negated)))
}

/// `Method~setUnguarded`, `setGuarded`, `setPrivate` and `setProtected`: each
/// writes one bit and answers nothing.
fn set_guarded(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    write_flag(interp, receiver, |writes| writes.unguarded = Some(false))
}

/// See [`set_guarded`].
fn set_unguarded(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    write_flag(interp, receiver, |writes| writes.unguarded = Some(true))
}

/// See [`set_guarded`]. **This one changes how a send resolves**, because the
/// object `Class~method` answers is the dictionary's own method: `o~mm` answers
/// `1`, then `.K~method('MM')~setPrivate`, and the same `o~mm` is 97 at rc 159.
/// [`Interp::make_method_private`] is the half that does it.
fn set_private(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    write_flag(interp, receiver, |writes| writes.private = true)?;
    interp.make_method_private(receiver);
    Ok(None)
}

/// See [`set_guarded`]. Like `setPrivate`, this changes the method the
/// object stands for, which the security-manager seam then asks about:
/// [`Interp::make_method_protected`].
fn set_protected(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    write_flag(interp, receiver, |writes| writes.protected = true)?;
    interp.make_method_protected(receiver);
    Ok(None)
}

/// Records one setter's write, after checking the receiver is an executable
/// this crate built.
fn write_flag(
    interp: &mut Interp,
    receiver: ObjRef,
    write: impl FnOnce(&mut MethodFlagWrites),
) -> Result<Option<ObjRef>, Failure> {
    source_of(interp, receiver)?;
    write(interp.method_flag_writes.entry(receiver).or_default());
    Ok(None)
}

/// `Method~setSecurityManager` and `Routine~setSecurityManager`, which set the
/// security manager on the executable's code.
fn set_security_manager(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let source = source_of(interp, receiver)?;
    let rexx_code = is_rexx_code(interp, source);
    // **The manager lands on the package, not on the executable.** Both
    // setters write the manager onto the package of a Rexx-source body, so a
    // manager set through one method of a package is in force for every
    // activation of that package's code.
    if rexx_code {
        let program = match source {
            ExecutableSource::Directive { program, .. }
            | ExecutableSource::ConstantExpression { program, .. }
            | ExecutableSource::Main { program } => program,
            ExecutableSource::Native
            | ExecutableSource::External { .. }
            | ExecutableSource::Loaded { .. } => unreachable!("native code is not Rexx code"),
        };
        let package = interp.package_object(crate::plan::Package::Program(program))?;
        interp.install_security_manager(package, args.first().copied().flatten());
    }
    Ok(Some(crate::eval::logical(rexx_code)))
}

/// Whether this executable's body is Rexx source -- the distinction
/// `setSecurityManager` answers and `~source` reads.
fn is_rexx_code(interp: &Interp, source: ExecutableSource) -> bool {
    let (program, directive) = match source {
        ExecutableSource::Main { .. } | ExecutableSource::ConstantExpression { .. } => return true,
        ExecutableSource::Native
        | ExecutableSource::External { .. }
        | ExecutableSource::Loaded { .. } => return false,
        ExecutableSource::Directive { program, directive } => (program, directive),
    };
    let Some(directive) = interp
        .programs
        .get(program)
        .and_then(|program| program.directives.get(directive))
    else {
        return false;
    };
    match &directive.kind {
        DirectiveKind::Method(method) => method.body.is_some() && method.external.is_none(),
        DirectiveKind::Attribute(attribute) => {
            attribute.body.is_some() && attribute.external.is_none()
        }
        DirectiveKind::Routine(routine) => routine.body.is_some() && routine.external.is_none(),
        _ => false,
    }
}

/// The package the declaring directive belongs to, `REXX` for a primitive, and
/// `.nil` for a loaded library procedure no directive has bound.
fn package(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let source = source_of(interp, receiver)?;
    Ok(Some(match interp.source_package(source) {
        // The interpreter's own library programs are the `REXX` package:
        // `.Stream~method('INIT')~package~name` is `REXX` and its `source` has
        // no lines.
        Some(crate::plan::Package::Program(program))
            if interp.library_programs.contains(&program) =>
        {
            interp.package_object(crate::plan::Package::Rexx)?
        }
        Some(package) => interp.package_object(package)?,
        None => ObjRef::NIL,
    }))
}

/// The body's own source lines as an `Array`.
fn source(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let lines = match source_of(interp, receiver)? {
        // The REXX package's methods are restored from the image with no
        // source: every method of `.OrderedCollection`, `.DateTime` and
        // `.Stream` answers no lines.
        ExecutableSource::Directive { program, .. } | ExecutableSource::Main { program }
            if interp.library_programs.contains(&program) =>
        {
            Vec::new()
        }
        ExecutableSource::Directive { program, directive } => {
            block_source_lines(interp, program, Some(directive))?
        }
        ExecutableSource::Main { program } => block_source_lines(interp, program, None)?,
        ExecutableSource::ConstantExpression { program, directive } => {
            directive_clause_lines(interp, program, directive)
        }
        ExecutableSource::Native
        | ExecutableSource::External { .. }
        | ExecutableSource::Loaded { .. } => Vec::new(),
    };
    array_of_texts(interp, lines).map(Some)
}

/// The physical lines a `::CONSTANT` expression's method answers as its source:
/// its own directive clause's, and not the last `::CONSTANT` clause's for each.
fn directive_clause_lines(interp: &Interp, program: ProgramId, directive: usize) -> Vec<Vec<u8>> {
    let Some(source) = interp.programs.get(program) else {
        return Vec::new();
    };
    let text = &source.source;
    let Some(span) = source
        .directives
        .get(directive)
        .map(|d| d.clause_span.clone())
    else {
        return Vec::new();
    };
    if !text.is_traceable() || span.is_empty() {
        return Vec::new();
    }
    let (first, last) = (text.line_of(span.start), text.line_of(span.end - 1));
    (first..=last)
        .filter_map(|line| text.line(line).map(<[u8]>::to_vec))
        .collect()
}

/// The physical lines one code block's source covers: `Some(i)` is directive
/// `i`'s own body and `None` is the program's main section. Refuses a
/// `program` that was freed, which only a holder the collector was not shown
/// reaches.
fn block_source_lines(
    interp: &Interp,
    program: ProgramId,
    directive: Option<usize>,
) -> Result<Vec<Vec<u8>>, Failure> {
    let source = interp.programs.get(program);
    debug_assert!(
        source.is_some(),
        "{program:?} was freed while its executable was held"
    );
    let Some(source) = source else {
        return Err(Loud::unknown_receiver("an executable whose program was freed").into());
    };
    let text = &source.source;
    if !text.is_traceable() {
        return Ok(Vec::new());
    }
    let (first, from) = match directive {
        None => (text.main_section_first_line(), 0),
        Some(directive) => match block_start(source, directive) {
            Some(start) => block_first_line(text, start),
            None => return Ok(Vec::new()),
        },
    };
    let next = directive.map_or(0, |directive| directive + 1);
    let (last, upto) = match source.directives.get(next) {
        // A synthetic directive covers no source: it is the one
        // `Interp::record_compiled_body` files over a text that had none, and
        // a written directive's clause always spans at least `::method x`.
        Some(next) if !next.clause_span.is_empty() => block_last_line(text, next.clause_span.start),
        _ => {
            let last = text.line_count();
            (last, text.line_span(last).map_or(0, |span| span.end))
        }
    };
    // The source ends a line earlier where its end sits at the start of
    // a line: the block's end offset is that line's length, so an **empty**
    // last line drops out. For example, counting the items of a body followed
    // by `n` blank lines: one blank answers the body alone and two answer the
    // body and one blank, at the end of the file and before a following
    // directive alike; and a `::method` with nothing after it but one blank
    // line answers `Array(0)`.
    let (last, upto, stepped_back) = match text.line_span(last) {
        Some(span) if span.is_empty() => {
            let stepped = last.saturating_sub(1);
            (
                stepped,
                text.line_span(stepped).map_or(0, |span| span.end),
                true,
            )
        }
        _ => (last, upto, false),
    };
    // A body that starts after a `;` and ends on the same line, with nothing
    // between them, holds no line (`r[class.method.source]`): `::method f ;`
    // at the end of the text, or before the next directive, is a source of no
    // lines. A blank line after it that stepped back leaves its one empty
    // line.
    if directive.is_some()
        && !stepped_back
        && last == first
        && from > 0
        && text
            .line_span(first)
            .is_some_and(|span| span.start.max(from) >= upto.min(span.end))
    {
        return Ok(Vec::new());
    }
    Ok((first..=last)
        .map_while(|line| {
            let span = text.line_span(line)?;
            let cut = span.start.max(from)..span.end.min(upto);
            text.span_bytes(cut.clone())
                .map(<[u8]>::to_vec)
                .or_else(|| Some(Vec::new()))
        })
        .collect())
}

/// The line a block begins on, and the byte within the text it begins at.
fn block_first_line(text: &correxxt_parse::ProgramSource, start: usize) -> (usize, usize) {
    // The `;` may be inside the clause's own span or just past it, which is a
    // difference between a directive clause and a body clause and not one the
    // answer turns on.
    let after = match text.span_bytes(start..start + 1) {
        Some(b";") => start + 1,
        _ => start,
    };
    match text.span_bytes(after.saturating_sub(1)..after) {
        Some(b";") => (text.line_of(after.saturating_sub(1)), after),
        _ => (text.line_of(start) + 1, 0),
    }
}

/// The line a block ends on, and the byte it ends at, for a block terminated
/// by the directive clause beginning at `next`.
fn block_last_line(text: &correxxt_parse::ProgramSource, next: usize) -> (usize, usize) {
    let line = text.line_of(next);
    match text.line_span(line) {
        Some(span) if span.start < next => (line, next),
        _ => {
            let previous = line.saturating_sub(1);
            (
                previous,
                text.line_span(previous).map_or(0, |span| span.end),
            )
        }
    }
}

/// The byte the block whose source is being extracted begins after, or `None`
/// for a directive that owns no Rexx source at all.
fn block_start(program: &Program, directive: usize) -> Option<usize> {
    let clause_end = program.directives.get(directive)?.clause_span.end;
    match &program.directives[directive].kind {
        DirectiveKind::Method(method) => method.body.as_ref().map(|_| clause_end),
        DirectiveKind::Routine(routine) => routine.body.as_ref().map(|_| clause_end),
        DirectiveKind::Attribute(attribute) => attribute
            .body
            .as_ref()
            .and_then(|body| body.instructions.first())
            .map(|first| first.clause_span.end),
        _ => None,
    }
}

/// `Routine~call` and the `[]` bound to the same body: run the routine over
/// the arguments given, and answer what it returned.
fn call(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    begin_routine(interp, receiver, args.to_vec(), None, (b"CALL", args))
}

/// [`call`] sent as `[]`.
fn call_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    begin_routine(interp, receiver, args.to_vec(), None, (b"[]", args))
}

/// The same call over an argument array.
fn call_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<NativeStarted, Failure> {
    let Some(Some(array)) = args.first().copied() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let values = super::array_argument(interp, array, super::ArrayArgument::Positional)?;
    begin_routine(interp, receiver, values, None, (b"CALLWITH", args))
}

/// the routine run directly, under the null string for a name, over the
/// items of `arguments` or over none.
/// # Errors
/// 98.913 for `arguments` that is not an array, and what the routine raised.
pub(crate) fn call_routine_directly(
    interp: &mut Interp,
    routine: ObjRef,
    arguments: Option<ObjRef>,
) -> Result<Option<ObjRef>, Failure> {
    let values = match arguments {
        Some(array) => super::array_argument(interp, array, super::ArrayArgument::Positional)?,
        None => Vec::new(),
    };
    let started = begin_routine(interp, routine, values, Some(b""), (b"", &[]))?;
    interp.complete_native(started)
}

/// The half [`call`] and [`call_with`] share, once the arguments are values,
/// `name` being what a Rexx routine's frame is called, or `None` for the
/// routine's own name: a directive's name, the name a compiled image gives it,
/// or the name its package was created under. Up to the point a Rexx routine's
/// body would run. `sent` is the message that runs it and that message's own
/// arguments, which a routine run to its end here lists as a frame of its own;
/// an empty name for none.
fn begin_routine(
    interp: &mut Interp,
    receiver: ObjRef,
    mut values: Vec<Option<ObjRef>>,
    name: Option<&[u8]>,
    sent: (&'static [u8], &[Option<ObjRef>]),
) -> Result<NativeStarted, Failure> {
    let Some(record) = interp.executable_sources.get(&receiver).copied() else {
        return Err(unrecorded(interp, receiver, "Routine"));
    };
    // A library routine runs under its own table spelling, which is the name
    // `Routine~call` passes: measured, `r~call(1, 2, 3)` over `RxCalcSqrt` is
    // reported under a built-in routine line for RxCalcSqrt whether a directive or
    // an external-routine load answered `r`.
    let code = match (record.source, record.routine) {
        (crate::ExecutableSource::Loaded { code }, _) => Some(code),
        (_, Some((program, directive))) => {
            interp.library_routine_code(crate::InstalledRoutine { program, directive })
        }
        _ => None,
    };
    if let Some(code) = code {
        let name = interp.library_code_key(code).procedure.clone();
        let executable = match sent {
            (b"", _) => crate::RoutineObject::Given(receiver),
            (message, arguments) => crate::RoutineObject::Sent {
                routine: receiver,
                message,
                array: (message == b"CALLWITH")
                    .then(|| arguments.first().copied().flatten())
                    .flatten(),
            },
        };
        return interp
            .run_library_routine(code, &name, &values, executable)
            .map(|started| match started {
                crate::run::Started::Ran(value) => NativeStarted::Ran(value),
                crate::run::Started::Entered => NativeStarted::Entered(super::Then::Pass),
            });
    }
    let row = match record.routine {
        Some((program, directive)) => {
            interp.rexx_routine_row(crate::InstalledRoutine { program, directive })
        }
        None => interp.rexx_routine_object(receiver),
    };
    if let Some(row) = row {
        return interp
            .run_internal_given(row, crate::run::InternalName::Row, &mut values, 0, receiver)
            .map(|started| match started {
                Started::Ran(value) => NativeStarted::Ran(Some(value)),
                Started::Entered => NativeStarted::Entered(Then::Pass),
            });
    }
    // A `Method` object, which a `call`, `[]` or `callWith` given to it by
    // `setMethod` reaches, runs its body as a routine
    // (r[class.routine.call.method]). A `Routine` installs no method.
    let method_body = record
        .installed
        .and_then(|method| interp.method_bodies.get(&method).copied());
    if let (None, Some(body)) = (record.routine, method_body) {
        let name = match name {
            Some(name) => name.to_vec(),
            None => interp.program_display_name(body.program).to_vec(),
        };
        let started =
            interp.begin_installed_routine(body.program, body.directive, &mut values, &name)?;
        if let NativeStarted::Entered(_) = started {
            interp.activation_mut().cold_mut().executable = Some(receiver);
        }
        return Ok(started);
    }
    let Some((program, directive)) = record.routine else {
        let crate::ExecutableSource::Main { program } = record.source else {
            return Err(Loud::unrecorded_executable().into());
        };
        let name = match name {
            Some(name) => name.to_vec(),
            None => match interp
                .programs
                .get(program)
                .and_then(|program| program.source.image_name())
            {
                Some(name) => name.to_vec(),
                None => interp.program_display_name(program).to_vec(),
            },
        };
        let (message, arguments) = sent;
        let level = (!message.is_empty())
            .then(|| interp.lookup(receiver, message, None))
            .flatten();
        if let Some(resolution) = level {
            // A level held aside goes on below this one
            // ([`Interp::deferred_level`]).
            if interp.activity.deferred_level.is_some() {
                interp.raise_deferred_level();
            }
            let caller = interp.running_activation().map(|activation| activation.id);
            interp
                .activity
                .method_levels
                .push(crate::activity::MethodLevel {
                    caller,
                    name: message.into(),
                    resolution: Some(resolution),
                    receiver,
                    arguments: arguments.into(),
                });
        }
        let ran = interp.call_program_main(program, values, &name);
        if level.is_some() {
            interp.activity.method_levels.pop();
        }
        return ran.map(NativeStarted::Ran);
    };
    let name = match name {
        Some(name) => name.to_vec(),
        None => interp.routine_directive_name(program, directive),
    };
    let started = interp.begin_installed_routine(program, directive, &mut values, &name)?;
    // `.context~executable` inside answers the object the call came through:
    // `r~call == r` and `r~copy~call == r~copy`.
    if let NativeStarted::Entered(_) = started {
        interp.activation_mut().cold_mut().executable = Some(receiver);
    }
    Ok(started)
}
