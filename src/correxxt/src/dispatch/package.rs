//! `Package`'s readers and its four writes.

use rustc_hash::FxHashMap;

use correxxt_core::ObjRef;
use correxxt_parse::ProgramSource;

use super::{Arity, Cleared, Failure, Interp, Loud, NativeMethod, required_string_named_argument};
use crate::ProgramId;
use crate::environment::PackageTable;
use crate::error::Raised;
use crate::options::{OptionName, PackageOptions};
use crate::package_state::PackageData;
use crate::plan::Package;
use crate::trace::TraceMode;

/// `Package`'s instance methods. Chained into `ObjectModel::build` beside
/// [`super::NATIVE_METHODS`].
pub(super) static NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Package", "ADDPACKAGE", Arity::Fixed(2), add_package),
    (
        "Package",
        "ADDPUBLICROUTINE",
        Arity::Fixed(2),
        add_public_routine,
    ),
    ("Package", "ADDROUTINE", Arity::Fixed(2), add_routine),
    ("Package", "CLASSES", Arity::Fixed(0), classes),
    (
        "Package",
        "DEFINEDMETHODS",
        Arity::Fixed(0),
        defined_methods,
    ),
    ("Package", "DIGITS", Arity::Fixed(0), digits),
    ("Package", "FINDCLASS", Arity::Fixed(1), find_class),
    ("Package", "FINDNAMESPACE", Arity::Fixed(1), find_namespace),
    ("Package", "FINDPROGRAM", Arity::Fixed(1), find_program),
    (
        "Package",
        "FINDPUBLICCLASS",
        Arity::Fixed(1),
        find_public_class,
    ),
    (
        "Package",
        "FINDPUBLICROUTINE",
        Arity::Fixed(1),
        find_public_routine,
    ),
    ("Package", "FINDROUTINE", Arity::Fixed(1), find_routine),
    ("Package", "FORM", Arity::Fixed(0), form),
    ("Package", "FUZZ", Arity::Fixed(0), fuzz),
    (
        "Package",
        "IMPORTEDCLASSES",
        Arity::Fixed(0),
        imported_classes,
    ),
    (
        "Package",
        "IMPORTEDPACKAGES",
        Arity::Fixed(0),
        imported_packages,
    ),
    (
        "Package",
        "IMPORTEDROUTINES",
        Arity::Fixed(0),
        imported_routines,
    ),
    ("Package", "LOADLIBRARY", Arity::Fixed(1), load_library),
    ("Package", "NAMESPACES", Arity::Fixed(0), namespaces),
    ("Package", "OPTIONS", Arity::Fixed(2), options),
    ("Package", "PROLOG", Arity::Fixed(0), prolog),
    ("Package", "PUBLICCLASSES", Arity::Fixed(0), public_classes),
    (
        "Package",
        "PUBLICROUTINES",
        Arity::Fixed(0),
        public_routines,
    ),
    ("Package", "RESOURCE", Arity::Fixed(1), resource),
    ("Package", "RESOURCES", Arity::Fixed(0), resources),
    ("Package", "ROUTINES", Arity::Fixed(0), routines),
    (
        "Package",
        "SETSECURITYMANAGER",
        Arity::Fixed(1),
        set_security_manager,
    ),
    ("Package", "SOURCE", Arity::Fixed(0), source),
    ("Package", "SOURCELINE", Arity::Fixed(1), source_line),
    ("Package", "SOURCESIZE", Arity::Fixed(0), source_size),
    ("Package", "TRACE", Arity::Fixed(0), trace),
];

/// `Package`'s class methods.
pub(super) static NATIVE_CLASS_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[(
    "Package",
    "DEFAULTOPTIONS",
    Arity::Fixed(2),
    default_options,
)];

/// `Package`'s methods entered by their begin halves.
pub(super) static RESUMABLE_METHODS: &[(&str, &str, Arity, super::NativeBegin)] =
    &[("Package", "LOADPACKAGE", Arity::Fixed(2), load_package)];

/// `Package`'s class methods entered by their begin halves.
pub(super) static RESUMABLE_CLASS_METHODS: &[(&str, &str, Arity, super::NativeBegin)] = &[
    // The class method `New`, which takes any number of arguments.
    ("Package", "NEW", Arity::Counted, package_new),
];

/// The program `receiver`'s package was compiled from, `None` for the REXX
/// package.
fn package_of(interp: &Interp, receiver: ObjRef) -> Result<Option<ProgramId>, Failure> {
    Ok(fields_of(interp, receiver)?.program)
}

/// `package_of` for the writes, which refuse the REXX package rather than
/// answering for it.
fn writable_package_of(interp: &Interp, receiver: ObjRef) -> Result<Option<ProgramId>, Failure> {
    let program = package_of(interp, receiver)?;
    if interp.is_the_rexx_package(receiver) {
        return Err(Raised::rexx_package_addition().into());
    }
    Ok(program)
}

/// The `::OPTIONS` settings a package carries, and the trace setting its
/// `~trace` reports.
fn settings_of(
    interp: &Interp,
    receiver: ObjRef,
) -> Result<(PackageOptions, Option<TraceMode>), Failure> {
    let data = fields_of(interp, receiver)?;
    Ok(shown(data.program.is_none(), data.options.clone()))
}

/// [`settings_of`] as the package's first change found them.
fn initial_of(
    interp: &Interp,
    receiver: ObjRef,
) -> Result<(PackageOptions, Option<TraceMode>), Failure> {
    let data = fields_of(interp, receiver)?;
    match &data.initial_options {
        None => settings_of(interp, receiver),
        Some(options) => Ok(shown(data.program.is_none(), Some(options.clone()))),
    }
}

/// `receiver`'s package fields.
fn fields_of(interp: &Interp, receiver: ObjRef) -> Result<&PackageData, Failure> {
    interp
        .package_data(receiver)
        .ok_or_else(|| crate::Raised::receiver_kind("Package").into())
}

/// A package's settings with the trace setting its `~trace` reports, which
/// for a file's package is `NORMAL` where it names none.
fn shown(rexx: bool, options: Option<PackageOptions>) -> (PackageOptions, Option<TraceMode>) {
    let options = options.unwrap_or_default();
    let trace = match options.trace {
        None if !rexx => Some(TraceMode::NORMAL),
        trace => trace,
    };
    (options, trace)
}

/// The package's own `DIGITS`.
fn digits(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (options, _) = settings_of(interp, receiver)?;
    let text = options.numeric.digits().to_string();
    Ok(Some(interp.text(text.as_bytes())))
}

fn fuzz(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (options, _) = settings_of(interp, receiver)?;
    let text = options.numeric.fuzz().to_string();
    Ok(Some(interp.text(text.as_bytes())))
}

/// `Package~form`, whose two answers are `SCIENTIFIC` and `ENGINEERING`.
fn form(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (options, _) = settings_of(interp, receiver)?;
    let text = match options.numeric.form() {
        correxxt_num::Form::Scientific => b"SCIENTIFIC".as_slice(),
        correxxt_num::Form::Engineering => b"ENGINEERING".as_slice(),
    };
    Ok(Some(interp.text(text)))
}

/// The trace setting as text: the one letter the setting is known by,
/// after a `?` for an interactive setting, and the null string for a setting
/// that was never made.
fn trace(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (_, trace) = settings_of(interp, receiver)?;
    let text = trace
        .map(|mode| {
            let mut text = Vec::with_capacity(2);
            if mode.debug {
                text.push(b'?');
            }
            text.push(mode.letter);
            text
        })
        .unwrap_or_default();
    Ok(Some(interp.text_built(text)))
}

/// `Package~options(optionName, newValue)`: the whole `::OPTIONS` string, or
/// one option's value, or a write answering the value it replaced.
fn options(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (options, trace) = settings_of(interp, receiver)?;
    let value = args.get(1).copied().flatten();
    let Some(name) = args.first().copied().flatten() else {
        if value.is_some() {
            return Err(Raised::missing_method_argument(1).into());
        }
        return Ok(Some(interp.text_built(options.to_options_string(trace))));
    };
    let name = required_string_named_argument(interp, name, "optionName")?;
    let name = interp.to_text(name).to_vec();
    let which = OptionName::parse(&name);
    let Some(value) = value else {
        let answer = match which {
            None => return Err(unknown_option(&name, false)),
            Some(OptionName::All) => return Err(Raised::missing_method_argument(2).into()),
            Some(OptionName::SetOptions) => {
                return Err(Raised::not_enough_method_arguments(2).into());
            }
            Some(OptionName::Initial) => {
                let (initial, trace) = initial_of(interp, receiver)?;
                initial.value_of(OptionName::Initial, trace)
            }
            Some(OptionName::Reset) => {
                let (initial, _) = initial_of(interp, receiver)?;
                interp
                    .package_settings_mut(receiver)
                    .take_settings(&initial);
                interp.arm_option_latches(receiver);
                options.value_of(OptionName::Reset, trace)
            }
            Some(which) => options.value_of(which, trace),
        };
        return Ok(Some(interp.text_built(answer)));
    };
    let value = required_string_named_argument(interp, value, "newValue")?;
    let Some(which) = which else {
        return Err(unknown_option(&name, true));
    };
    let text = interp.to_text(value).to_vec();
    // The empty check stands ahead of the per-option switch, so it fires even
    // for an option that cannot be set at all: `p~options('X', '')` is 88.908
    // and `p~options('X', 'Y')` is 93.902.
    let Some(&letter) = text.first() else {
        return Err(Raised::argument_null(2).into());
    };
    let previous = options.value_of(which, trace);
    let mut changed = options;
    match which {
        OptionName::Initial | OptionName::Reset | OptionName::Explicit => {
            return Err(Raised::too_many_method_arguments(1).into());
        }
        OptionName::Digits => {
            let Some(digits) = whole_argument(interp, value) else {
                return Err(Raised::method_argument_not_whole(2, &text).into());
            };
            if digits < 1 {
                return Err(Raised::method_argument_not_positive(2, &text).into());
            }
            let digits = digits.unsigned_abs();
            let fuzz = changed.numeric.fuzz();
            if digits <= fuzz {
                return Err(crate::run::raised_from_settings(
                    correxxt_num::SettingsError::FuzzNotBelowDigits { digits, fuzz },
                )
                .into());
            }
            changed.numeric =
                correxxt_num::Settings::from_parts(digits, fuzz, changed.numeric.form());
        }
        OptionName::Fuzz => {
            let Some(fuzz) = whole_argument(interp, value).filter(|fuzz| *fuzz >= 0) else {
                return Err(Raised::argument_not_non_negative(2, &text).into());
            };
            let fuzz = fuzz.unsigned_abs();
            let digits = changed.numeric.digits();
            if fuzz >= digits {
                return Err(crate::run::raised_from_settings(
                    correxxt_num::SettingsError::FuzzNotBelowDigits { digits, fuzz },
                )
                .into());
            }
            changed.numeric =
                correxxt_num::Settings::from_parts(digits, fuzz, changed.numeric.form());
        }
        OptionName::Trace => {
            let mode = crate::trace::mode_from_setting(&text)
                .map_err(crate::trace::raised_invalid_trace_letter)?;
            changed.trace = Some(mode);
        }
        OptionName::SetOptions => {
            let settings = interp.settings_from_directive(&text)?;
            changed.take_settings(&settings);
        }
        OptionName::All
        | OptionName::Condition(_)
        | OptionName::Form
        | OptionName::NumericInherit
        | OptionName::Prolog => {
            if let Err(list) = changed.set_by_letter(which, letter) {
                return Err(Raised::method_argument_not_in_list(2, list, &text).into());
            }
        }
    }
    *interp.package_settings_mut(receiver) = changed;
    interp.arm_option_latches(receiver);
    Ok(Some(interp.text_built(previous)))
}

/// The conversion of `value` as a whole number at the argument precision.
fn whole_argument(interp: &mut Interp, value: ObjRef) -> Option<i64> {
    interp
        .to_number(value)
        .ok()
        .and_then(|number| number.whole_value(correxxt_num::ARGUMENT_DIGITS))
}

/// The "incorrect method list" error for an option name `~options` does not
/// accept, in two spellings: the list a no-value send names and the list a
/// setting send names are not the same set.
fn unknown_option(name: &[u8], setting: bool) -> Failure {
    let list = if setting {
        "\"A[ll], D[igits], E[rror], FA[ilure], FO[rm], FU[zz], I[nitialOptions], \
         L[ostdigits], NU[meric], NOS[tring], NOT[ready], NOV[alue], P[rolog], \
         R[esetOptions], S[etOptions] or T[race]\""
    } else {
        "\"D[igits], E[rror], FA[ilure], FO[rm], FU[zz], I[nitialOptions], L[ostdigits], \
         NU[meric], NOS[tring], NOT[ready], NOV[alue], P[rolog], R[esetOptions], \
         S[etOptions], T[race] or X[explicitlyDefined]\""
    };
    Raised::method_argument_not_in_list(1, list, name).into()
}

/// The override settings a package compiled while the override count is not
/// zero takes for every option it does not name itself, and that count.
fn default_options(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("optionName").into());
    };
    let name = required_string_named_argument(interp, name, "optionName")?;
    let name = interp.to_text(name).to_vec();
    let value = args.get(1).copied().flatten();
    let which = name.first().map(u8::to_ascii_uppercase);
    if !matches!(which, Some(b'D' | b'C')) {
        return Err(Raised::method_argument_not_in_list(
            1,
            "\"D[efineDefaultOptions] or C[ountOverrides]\"",
            &name,
        )
        .into());
    }
    // The previous value is built last: the `D` write compiles, and a
    // string made before it would be unrooted across that.
    let count = interp.option_writes.count;
    let defaults = &interp.option_writes.defaults;
    let previous_defaults = (which == Some(b'D'))
        .then(|| defaults.to_options_string(Some(defaults.trace.unwrap_or(TraceMode::NORMAL))));
    let answer = |interp: &mut Interp| match previous_defaults {
        Some(text) => interp.text_built(text),
        None => ObjRef::small_int(count)
            .unwrap_or_else(|| interp.text_built(count.to_string().into_bytes())),
    };
    let Some(value) = value else {
        return Ok(Some(answer(interp)));
    };
    let value = required_string_named_argument(interp, value, "newValue")?;
    let text = interp.to_text(value).to_vec();
    if text.is_empty() {
        return Err(Raised::argument_null(2).into());
    }
    if which == Some(b'C') {
        // The number argument, whose failure is the usual number refusal:
        // `.Package~defaultOptions('C', 'x')` is 93.905.
        let Some(count) = whole_argument(interp, value) else {
            return Err(Raised::method_argument_not_whole(2, &text).into());
        };
        interp.option_writes.count = count;
    } else {
        interp.option_writes.defaults = interp.settings_from_directive(&text)?;
    }
    Ok(Some(answer(interp)))
}

/// The package's own line count, and zero for the REXX package, which holds no
/// source.
fn source_size(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let lines = retained_source(interp, package_of(interp, receiver)?)?
        .map_or(0, ProgramSource::line_count);
    Ok(Some(interp.counted(lines)))
}

/// The package's source as an `Array` of strings, in program order.
fn source(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let lines = source_lines(interp, package_of(interp, receiver)?)?;
    let mut items = Vec::with_capacity(lines.len());
    let frame = interp.roots.activity_mut().push_frame();
    for line in &lines {
        let text = interp.text(line);
        interp.roots.activity_mut().push_temp(text);
        items.push(text);
    }
    let array = interp.object_array(items);
    interp.roots.activity_mut().pop_frame(frame);
    interp.roots.activity_mut().push_temp(array);
    Ok(Some(array))
}

/// One line, by position.
fn source_line(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let program = package_of(interp, receiver)?;
    let position = super::required_position_argument(interp, args, 0)?;
    let line = retained_source(interp, program)?
        .and_then(|source| copy_source_line(source, position))
        .unwrap_or_default();
    Ok(Some(interp.text_built(line)))
}

/// The retained source `~source`, `~sourceLine` and `~sourceSize` read, none
/// for the REXX package or a compiled image. Refuses a freed program, which
/// only a holder the collector was not shown reaches.
fn retained_source(
    interp: &Interp,
    program: Option<ProgramId>,
) -> Result<Option<&ProgramSource>, Failure> {
    let Some(program) = program else {
        return Ok(None);
    };
    let source = interp.programs.get(program);
    debug_assert!(
        source.is_some(),
        "{program:?} was freed while its package was held"
    );
    let Some(source) = source else {
        return Err(Loud::unknown_receiver("a package whose program was freed").into());
    };
    Ok(source.source.is_traceable().then_some(&source.source))
}

/// The source array alone needs every line; the other queries index the
/// retained source directly.
fn source_lines(interp: &Interp, program: Option<ProgramId>) -> Result<Vec<Vec<u8>>, Failure> {
    let Some(source) = retained_source(interp, program)? else {
        return Ok(Vec::new());
    };
    Ok((1..=source.line_count())
        .filter_map(|number| copy_source_line(source, number))
        .collect())
}

/// Own the requested line so building its Rexx string can borrow the
/// interpreter mutably.
fn copy_source_line(source: &ProgramSource, number: usize) -> Option<Vec<u8>> {
    let line = source.line(number)?;
    #[cfg(test)]
    SOURCE_COPIES.with(|count| {
        let (lines, bytes) = count.get();
        count.set((lines + 1, bytes + line.len()));
    });
    Some(line.to_vec())
}

#[cfg(test)]
thread_local! {
    /// The source lines (including empty ones) and bytes copied by Package's
    /// source queries, on this thread.
    static SOURCE_COPIES: std::cell::Cell<(usize, usize)> =
        const { std::cell::Cell::new((0, 0)) };
}

/// The `Routine` a package's leading code section became, and `.nil` for the
/// REXX package, for a package whose translation raised, and for the package
/// of a `Method` or `Routine` built from source, whose leading section became
/// that executable and which keeps no init code.
fn prolog(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(program) = package_of(interp, receiver)? else {
        return Ok(Some(ObjRef::NIL));
    };
    if interp.untranslated.contains(&program) {
        return Ok(Some(ObjRef::NIL));
    }
    // That executable's body is the package's synthetic directive.
    let generated = interp.programs.get(program).is_some_and(|source| {
        source
            .directives
            .iter()
            .any(|directive| directive.clause_span.is_empty())
    });
    if generated {
        return Ok(Some(ObjRef::NIL));
    }
    Ok(Some(interp.program_routine_object(program)?))
}

fn set_security_manager(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    writable_package_of(interp, receiver)?;
    interp.install_security_manager(receiver, args.first().copied().flatten());
    Ok(Some(crate::eval::logical(true)))
}

/// A `dlopen` of a native library, answering whether it loaded.
///
/// For example, `.context~package~loadLibrary('rxregexp')` is `.true` and the same
/// call naming `zorkolib` is `.false`, so a library that is not there is an answer
/// here rather than the 98.903 a directive gets.
fn load_library(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // The name is validated before the receiver is: the string argument is
    // checked first and then that the package is not the REXX package, so
    // `.Class~package~loadLibrary` is 88.901 and not 98.984.
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    let name = interp.to_text(name).into_owned();
    writable_package_of(interp, receiver)?;
    if crate::internal_routines::Package::named(&name).is_some() {
        return Ok(Some(crate::eval::logical(true)));
    }
    // A version refusal raises here as it does at a directive: `loadLibrary` of
    // a package entry asking for a newer interpreter is 98.982 on the first ask
    // and answers `.true` on the next.
    let loaded = match interp.resolve_library(&name) {
        crate::LibraryLoad::Loaded(_) => true,
        crate::LibraryLoad::Missing => false,
        crate::LibraryLoad::Version => return Err(Raised::library_version(&name).into()),
        crate::LibraryLoad::Raised(failure) => return Err(failure),
    };
    Ok(Some(crate::eval::logical(loaded)))
}

/// The classes this package's own `::CLASS` directives and `~addClass`
/// installed.
fn classes(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    let entries = interp.package_class_table(receiver, false);
    interp.string_table_of(entries).map(Some)
}

fn public_classes(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    let entries = interp.package_class_table(receiver, true);
    interp.string_table_of(entries).map(Some)
}

/// The merged public classes, which is what this package's `::REQUIRES` and
/// `~addPackage` brought in and **not** its own public classes. For example, a
/// file declaring `::class K public` and requiring one declaring `::class LIBC
/// public` answers `LIBC` alone.
fn imported_classes(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = cloned(&fields_of(interp, receiver)?.merged_public_classes);
    interp.string_table_of(entries).map(Some)
}

/// Every routine this package's own `::ROUTINE` directives and `~addRoutine`
/// installed, public or not.
fn routines(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // A written `.ROUTINES` table is the package's routines from then on, as
    // `findRoutine` reads them: `p~routines['C']` is what `.routines['C'] = u`
    // stored.
    if fields_of(interp, receiver)?.routines_written {
        let entries = package_table_entries(interp, receiver, PackageTable::Routines)?;
        return interp.string_table_of(entries).map(Some);
    }
    let entries = routine_entries(interp, receiver, |data| &data.routines)?;
    interp.string_table_of(entries).map(Some)
}

fn public_routines(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = routine_entries(interp, receiver, |data| &data.public_routines)?;
    interp.string_table_of(entries).map(Some)
}

/// The merged public routines.
fn imported_routines(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = routine_entries(interp, receiver, |data| &data.merged_public_routines)?;
    interp.string_table_of(entries).map(Some)
}

/// The (name, `Routine` object) pairs the table `which` answers holds for
/// `receiver`.
fn routine_entries(
    interp: &mut Interp,
    receiver: ObjRef,
    which: fn(&PackageData) -> &FxHashMap<Box<[u8]>, crate::MergedRoutine>,
) -> Result<Vec<(Box<[u8]>, ObjRef)>, Failure> {
    let named: Vec<(Box<[u8]>, crate::MergedRoutine)> = which(fields_of(interp, receiver)?)
        .iter()
        .map(|(name, merged)| (name.clone(), *merged))
        .collect();
    rooted_routine_objects(interp, named)
}

/// The `Routine` object for each of `named`, skipping one that has none.
fn rooted_routine_objects(
    interp: &mut Interp,
    named: Vec<(Box<[u8]>, crate::MergedRoutine)>,
) -> Result<Vec<(Box<[u8]>, ObjRef)>, Failure> {
    // **Each object is rooted as it is built**, because building the next one
    // allocates: `Interp::routine_object` materialises the declaring
    // program's `.ROUTINES` table on a miss, and a `Routine` produced by an
    // earlier turn of this loop is reachable from nothing but this `Vec`,
    // which the collector does not walk. Measured under
    // `run_program_collect_every_alloc`: without the temp,
    // `corpus/lang/package_tables.rex` panics at `Interp::not_in_arena`.
    let mut entries = Vec::with_capacity(named.len());
    for (name, merged) in named {
        let Some(object) = interp.merged_routine_object(merged)? else {
            continue;
        };
        interp.roots.activity_mut().push_temp(object);
        entries.push((name, object));
    }
    Ok(entries)
}

/// The package's unattached `::METHOD`s, which is the same table `.METHODS`
/// answers.
fn defined_methods(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = package_table_entries(interp, receiver, PackageTable::UnattachedMethods)?;
    interp.string_table_of(entries).map(Some)
}

/// The package's `::RESOURCE` bodies, the same table `.RESOURCES` answers.
fn resources(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = package_table_entries(interp, receiver, PackageTable::Resources)?;
    interp.string_table_of(entries).map(Some)
}

/// One `::RESOURCE`'s `Array`, or `.nil`.
fn resource(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = package_table_entries(interp, receiver, PackageTable::Resources)?;
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    let name = interp.to_text(name).to_ascii_uppercase();
    Ok(Some(
        entries
            .into_iter()
            .find(|(held, _)| **held == *name)
            .map_or(ObjRef::NIL, |(_, value)| value),
    ))
}

/// One of the package tables `.METHODS`/`.ROUTINES`/`.RESOURCES` also
/// answers, as (name, value) pairs.
fn package_table_entries(
    interp: &mut Interp,
    receiver: ObjRef,
    kind: PackageTable,
) -> Result<Vec<(Box<[u8]>, ObjRef)>, Failure> {
    let Some(table) = interp.package_string_table(receiver, kind)? else {
        return Ok(Vec::new());
    };
    let mut pairs = Vec::new();
    for index in super::hash::store_indexes(interp, table) {
        let Some(value) = super::hash::store_item(interp, table, index) else {
            continue;
        };
        let key = interp.to_text(index).into_owned().into_boxed_slice();
        pairs.push((key, value));
    }
    Ok(pairs)
}

/// The qualifiers this package's `::REQUIRES ... NAMESPACE` directives and
/// `~addPackage` registered, each answering the package it names.
fn namespaces(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let entries = cloned(&fields_of(interp, receiver)?.namespaces);
    interp.string_table_of(entries).map(Some)
}

/// The packages this one has imported, in the order they were added, as an
/// `Array`.
fn imported_packages(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let items = fields_of(interp, receiver)?.imports.clone();
    Ok(Some(interp.object_array(items)))
}

/// The whole environment-symbol search order, starting at this package.
fn find_class(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    let name = upper_name_argument(interp, args)?;
    Ok(Some(interp.package_find_class(receiver, &name)?))
}

/// This package's own public classes, then its imports, then the REXX
/// package's.
fn find_public_class(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    let name = upper_name_argument(interp, args)?;
    Ok(Some(interp.package_find_public_class(receiver, &name)?))
}

/// The package's own routines, then the public ones its `::REQUIRES` brought
/// in.
fn find_routine(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    let name = upper_name_argument(interp, args)?;
    Ok(Some(interp.package_find_routine(receiver, &name)?))
}

fn find_public_routine(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    find_routine(interp, cleared, receiver, args)
}

/// One of this package's registered qualifiers, or the REXX package for the
/// name `REXX`.
fn find_namespace(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    let name = upper_name_argument(interp, args)?;
    if name == b"REXX" {
        return Ok(Some(interp.rexx_package_object()));
    }
    let found = fields_of(interp, receiver)?
        .namespaces
        .get(name.as_slice())
        .copied();
    Ok(Some(found.unwrap_or(ObjRef::NIL)))
}

/// The file `name` resolves to from this package's own directory, as a
/// **String**, or `.nil`.
fn find_program(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let program = package_of(interp, receiver)?;
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    let name = interp.to_text(name).to_vec();
    Ok(Some(
        match interp.resolve_program_name(program, &name, false) {
            Some(path) => interp.text(&path),
            None => ObjRef::NIL,
        },
    ))
}

/// The `name` argument every `find*` reader takes, upcased the way each of
/// their tables is keyed.
fn upper_name_argument(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<Vec<u8>, Failure> {
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    Ok(interp.to_text(name).to_ascii_uppercase())
}

/// Files a `Routine` under `name` in this package's own routine table.
fn add_routine(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    install_routine(interp, receiver, args, false)
}

/// `Package~addPublicRoutine`, which files into **both** tables: it writes
/// `routines` and then `publicRoutines`. For example, after
/// `p~addPublicRoutine('PUBR', r)` the name is in `~routines` as well as in
/// `~publicRoutines`.
fn add_public_routine(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    install_routine(interp, receiver, args, true)
}

/// The body both `~addRoutine` rows share, since a second implementation is
/// where the two could come to disagree.
fn install_routine(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    public: bool,
) -> Result<Option<ObjRef>, Failure> {
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    let name: Box<[u8]> = interp.to_text(name).to_ascii_uppercase().into();
    let Some(routine) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_named_argument("routine").into());
    };
    // The class argument check admits a subclass instance as well.
    let routine_class = interp.routine_class();
    let admitted = interp
        .class_of_value(routine)
        .is_some_and(|class| interp.classes().is_a(class, routine_class));
    let Some(merged) = admitted.then(|| interp.added_routine(routine)).flatten() else {
        return Err(Raised::argument_not_an_instance("routine", "Routine").into());
    };
    writable_package_of(interp, receiver)?;
    interp.routines_changed();
    if let crate::MergedRoutine::Installed(installed, _) = merged {
        interp.routine_objects.insert(installed, routine);
    }
    if let Some(data) = interp.package_data_mut(receiver) {
        data.routines.insert(name.clone(), merged);
        if public {
            data.public_routines.insert(name.clone(), merged);
        }
    }
    // `.ROUTINES` answers this same table, so the write has to reach it:
    // `.routines~allIndexes` carries a name added by `~addRoutine`.
    if let Some(table) = interp.package_string_table_for_write(receiver, PackageTable::Routines)? {
        super::hash::directory_put(interp, table, &name, routine)?;
    }
    Ok(Some(receiver))
}

/// Imports another package into this one, optionally under a namespace
/// qualifier.
fn add_package(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(added) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("package").into());
    };
    if interp.package_data(added).is_none() {
        return Err(Raised::argument_not_an_instance("package", "Package").into());
    }
    let namespace = match args.get(1).copied().flatten() {
        None => None,
        Some(namespace) => {
            let namespace = required_string_named_argument(interp, namespace, "namespace")?;
            Some(interp.to_text(namespace).to_ascii_uppercase())
        }
    };
    writable_package_of(interp, receiver)?;
    if interp.add_imported_package(receiver, added) {
        interp.merge_package(receiver, added);
    }
    if let Some(namespace) = namespace
        && let Some(data) = interp.package_data_mut(receiver)
    {
        data.namespaces.insert(namespace.into(), added);
    }
    Ok(Some(receiver))
}

/// Loads a file the way a `::REQUIRES` would, imports it, and answers the
/// loaded package.
fn load_package(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    // The message numbers the argument where every other
    // reader here names it: measured at rc 163, `p~loadPackage` is 93.903
    // (argument 1) and `p~loadPackage(.nil)` is 88.909 (argument 1).
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let name = super::required_string_argument(interp, name, 1)?;
    let name = interp.to_text(name).to_vec();
    // The REXX-package check stands between the name and the source array, so
    // the REXX package refuses even the form this crate declines: measured at
    // rc 158, `.Class~package~loadPackage('X', 'Y')` is 98.984.
    let program = writable_package_of(interp, receiver)?;
    // **The source form loads a package that is not a file**, under a name
    // that names nothing on disk. It runs the prologue and merges exactly as
    // the file form does -- measured, `loadPackage('nm', .array~of(...))` with
    // a `::routine lpf public` prints the prologue's line, answers `nm` for
    // `~name`, and leaves `lpf` callable in the caller.
    let reloaded = interp.package_loaded_as(&name);
    let loaded = match (args.get(1).copied().flatten(), reloaded) {
        // A name that is already loaded answers its package, and the new
        // source is not read, translated or run (`r[class.package.loadpackage]`).
        (Some(_), Some(loaded)) => loaded,
        (Some(source), None) => {
            let lines =
                super::method_source_lines(interp, source, "source", super::SourceTaker::Package)?;
            interp.package_from_source(&name, &lines, None, true)?
        }
        (None, _) => interp.load_package(program, &name)?,
    };
    let required = loaded;
    let loaded = interp.package_object(Package::Program(required))?;
    if interp.prologue_runner_elsewhere(required).is_some() {
        let held = held_parts(interp, &[Some(receiver), Some(loaded)]);
        if let Some(started) = interp.await_prologue(required, load_package_woken, held)? {
            return Ok(started);
        }
    }
    Ok(super::NativeStarted::Ran(import_loaded(
        interp, receiver, loaded,
    )))
}

/// `loadPackage`'s import of `loaded` into `receiver`, and its answer.
fn import_loaded(interp: &mut Interp, receiver: ObjRef, loaded: ObjRef) -> Option<ObjRef> {
    if interp.add_imported_package(receiver, loaded) {
        interp.merge_package(receiver, loaded);
    }
    Some(loaded)
}

/// `loadPackage` once the prologue it waited for has ended: `held` is
/// [`held_parts`]' array of its receiver and the package it loaded.
fn load_package_woken(interp: &mut Interp, held: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let parts = interp.array_slots_of(held).unwrap_or_default();
    let (Some(Some(receiver)), Some(Some(loaded))) = (parts.first(), parts.get(1)) else {
        return Err(Loud::scheduler_inconsistency("a package load woken without its parts").into());
    };
    Ok(import_loaded(interp, *receiver, *loaded))
}

/// The objects a load that waits for a prologue goes on with once woken, as
/// an `Array` that its park keeps alive.
fn held_parts(interp: &mut Interp, parts: &[Option<ObjRef>]) -> ObjRef {
    interp.alloc_with(
        correxxt_core::BehaviourId::ARRAY,
        correxxt_core::Body::array(parts.to_vec()),
    )
}

/// A package built from a file, or from an `Array` of source lines.
fn package_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = super::class_receiver(interp, receiver)?;
    let Some(name) = args.first().copied().flatten() else {
        return Err(Raised::missing_named_argument("name").into());
    };
    let name = required_string_named_argument(interp, name, "name")?;
    let name = interp.to_text(name).to_vec();
    // **Only the source form takes a context, and the file form does not
    // merely ignore one -- it never consumes the argument at all.** Measured
    // at rc 163 and independent of call order, `.Package~new('ok.rex', ,
    // anything)` reports `93.902 ... 0 expected.` once the load itself
    // raises nothing, whether that third argument is a Package object, a
    // string or `.NIL`: it is left for `INIT`, which is also why the file
    // form never answers 93.953.
    let source = args.get(1).copied().flatten();
    let consumed = if source.is_some() { 3 } else { 2 };
    let context = match (source, args.get(2).copied().flatten()) {
        // Validated ahead of both the compile and the argument count:
        // measured, a source whose prologue would print reports the 93.953
        // with nothing printed, and `.Package~new('c3', a, .NIL, 'X')` is the
        // 93.953 rather than the 93.902 a fourth argument earns alone.
        (Some(_), Some(context)) => Some(package_context(interp, context)?),
        _ => None,
    };
    // Loaded and installed under the method's own level.
    let program = interp.primitive_level(receiver, b"NEW", args, |interp| match source {
        // **The global context, not the caller's directory.** Measured: with
        // the current directory elsewhere, `.Package~new('pk.rex')` is 43.901
        // even though `pk.rex` sits beside the program that asks -- where a
        // `::REQUIRES` of the same name finds it.
        None => interp.load_package_global(&name),
        Some(source) => {
            let lines = super::method_source_lines(
                interp,
                source,
                "source",
                super::SourceTaker::Executable,
            )?;
            interp.package_from_source(&name, &lines, context, false)
        }
    })?;
    let object = interp.package_object(Package::Program(program))?;
    let extra: Vec<Option<ObjRef>> = args.iter().skip(consumed).copied().collect();
    // **A load waits for a prologue another activity runs before the package
    // becomes an instance of the receiver or is sent `INIT`**
    // (`r[env.search.required]`): the package is that activity's too.
    if interp.prologue_runner_elsewhere(program).is_some() {
        let parts: Vec<Option<ObjRef>> = [Some(object), Some(class)]
            .into_iter()
            .chain(extra.iter().copied())
            .collect();
        let held = held_parts(interp, &parts);
        if let Some(started) = interp.await_prologue(program, package_new_woken, held)? {
            return Ok(started);
        }
    }
    as_instance_of(interp, object, class)?;
    // **`INIT` is sent after the package is built, and an argument too many
    // is what it refuses.** Measured, `.Package~new('c3', a, ctx, 'X')` prints
    // the prologue's own line before reporting `93.902 ... 0 expected.` at
    // rc 163, under a built-in method frame for INIT with scope Object:
    // `Object~init` raises it, so neither the count nor the frame is this
    // function's to produce.
    super::begin_init(interp, object, &extra)
}

/// `object`, a package `Package~new` built, made an instance of `class`
/// where that is a subclass of `Package`.
fn as_instance_of(interp: &mut Interp, object: ObjRef, class: ObjRef) -> Result<(), Failure> {
    let package_class = interp.package_class();
    if class != package_class {
        super::construct::native_as_instance(interp, object, class, package_class)?;
    }
    Ok(())
}

/// `Package~new` once the prologue it waited for has ended: [`held_parts`]'
/// array holds the package, the receiver class and the arguments for
/// `INIT`.
fn package_new_woken(interp: &mut Interp, held: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let parts = interp.array_slots_of(held).unwrap_or_default();
    let (Some(Some(object)), Some(Some(class))) = (parts.first().copied(), parts.get(1).copied())
    else {
        return Err(Loud::scheduler_inconsistency("a package load woken without its parts").into());
    };
    as_instance_of(interp, object, class)?;
    // Sent on this Rust stack, as a primitive method sends one: a park
    // resumes outside any driver level the `INIT` could enter.
    let caller = interp.caller();
    pinned!(
        interp,
        crate::pinning::PinKind::native(b"NEW"),
        interp.send_message(object, b"INIT", None, &parts[2..], caller)
    )?;
    Ok(Some(object))
}

/// The context argument of `Package~new`, resolved to the package the compiled
/// source resolves names through. A value that is none of the three accepted
/// classes is 93.953 before anything is compiled -- measured at rc 163,
/// `.Package~new('X', 'Y', 'Z')`, and `"PROGRAMSCOPE"`, which `newFile` takes,
/// is refused here alike.
fn package_context(interp: &mut Interp, context: ObjRef) -> Result<ObjRef, Failure> {
    let class = interp.class_of_value(context);
    let resolved = if class == Some(interp.package_class()) {
        interp.package_data(context).map(|_| context)
    } else if class == Some(interp.routine_class()) || class == Some(interp.method_class()) {
        interp.executable_context_package(context)?
    } else {
        None
    };
    resolved.ok_or_else(|| {
        Failure::from(Raised::argument_not_convertible(
            3,
            "Method, Routine, or Package object",
        ))
    })
}

/// Every (key, value) of one of a package's tables, owned.
fn cloned<K: Clone, V: Copy, S>(held: &std::collections::HashMap<K, V, S>) -> Vec<(K, V)> {
    held.iter()
        .map(|(key, value)| (key.clone(), *value))
        .collect()
}

/// `Package~local`: the package's own environment directory, which is
/// `rexxpg`'s step 5 of the environment-symbol search order and the one route
/// a program has to it.
pub(super) fn native_package_local(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    fields_of(interp, receiver)?;
    Ok(Some(interp.package_local(receiver)))
}

/// `Package~name`: the package's own name.
pub(super) fn native_package_name(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // `Interp::package_name`'s `None` is a receiver that is not a package.
    let Some(name) = interp.package_name(receiver) else {
        return Err(crate::Raised::receiver_kind("Package").into());
    };
    Ok(Some(interp.text_built(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measure work through normal Rexx sends, not wall time. In particular,
    /// the old all-lines copy on EACH sourceSize/sourceLine send would grow
    /// quadratically as the source and walk length grow together.
    #[test]
    fn package_source_queries_copy_only_the_requested_lines() {
        for n in [32, 128] {
            let program = format!(
                "a = .array~new\n\
                 do j = 1 to {n}; a~append('nop /*'right(j,3,'0')'*/'); end\n\
                 p = .package~new('n', a)\n\
                 do i = 1 to {n}\n\
                   if p~sourceSize \\= {n} then exit 1\n\
                   if p~sourceLine(i) \\== a[i] then exit 2\n\
                   if p~sourceLine({n}+1) \\== '' then exit 3\n\
                 end\n\
                 if .object~package~sourceSize \\= 0 then exit 4\n\
                 if .object~package~sourceLine(1) \\== '' then exit 5\n\
                 say 'ok'\n"
            );
            let (outcome, copied) = std::thread::Builder::new()
                .stack_size(crate::INTERPRETER_STACK_BYTES)
                .spawn(move || {
                    SOURCE_COPIES.with(|count| count.set((0, 0)));
                    let outcome = crate::execute_on(
                        b"/t.rex",
                        program.into_bytes(),
                        false,
                        crate::Invocation::none(),
                        Some(crate::INTERPRETER_STACK_BYTES),
                    );
                    (outcome, SOURCE_COPIES.with(std::cell::Cell::get))
                })
                .expect("the interpreter thread")
                .join()
                .expect("the run did not panic");
            assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
            assert_eq!(outcome.stdout, b"ok\n");
            assert_eq!(copied, (n, n * b"nop /*000*/".len()));
        }
    }

    #[test]
    fn unavailable_package_sources_have_no_lines() {
        let mut interp = Interp::new();
        assert!(retained_source(&interp, None).unwrap().is_none());
        let program = correxxt_parse::program_from(ProgramSource::compiled(
            b"nop\n".to_vec(),
            b"p".to_vec().into_boxed_slice(),
        ))
        .expect("the compiled source parses");
        assert_eq!(program.source.line_count(), 1);
        let id = interp
            .programs
            .insert(std::rc::Rc::new(crate::loaded::LoadedProgram::from(
                program,
            )));
        assert!(retained_source(&interp, Some(id)).unwrap().is_none());
        assert!(source_lines(&interp, Some(id)).unwrap().is_empty());
    }
}
