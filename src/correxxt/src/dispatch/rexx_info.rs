//! `RexxInfo`'s readers.

use super::{Arity, Cleared, Failure, Interp, Loud, NativeMethod, ObjRef, Raised};
use crate::version;

/// `RexxInfo`'s instance methods. Chained into `ObjectModel::build` beside
/// [`super::NATIVE_METHODS`].
pub(super) static NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("RexxInfo", "ARCHITECTURE", Arity::Fixed(0), architecture),
    (
        "RexxInfo",
        "CASESENSITIVEFILES",
        Arity::Fixed(0),
        case_sensitive_files,
    ),
    ("RexxInfo", "COPY", Arity::Fixed(0), copy),
    ("RexxInfo", "DATE", Arity::Fixed(0), date),
    ("RexxInfo", "DEBUG", Arity::Fixed(0), debug),
    ("RexxInfo", "DIGITS", Arity::Fixed(0), digits),
    (
        "RexxInfo",
        "DIRECTORYSEPARATOR",
        Arity::Fixed(0),
        directory_separator,
    ),
    ("RexxInfo", "ENDOFLINE", Arity::Fixed(0), end_of_line),
    ("RexxInfo", "EXECUTABLE", Arity::Fixed(0), executable),
    ("RexxInfo", "FORM", Arity::Fixed(0), form),
    ("RexxInfo", "FUZZ", Arity::Fixed(0), fuzz),
    (
        "RexxInfo",
        "INTERNALDIGITS",
        Arity::Fixed(0),
        internal_digits,
    ),
    (
        "RexxInfo",
        "INTERNALMAXNUMBER",
        Arity::Fixed(0),
        internal_max_number,
    ),
    (
        "RexxInfo",
        "INTERNALMINNUMBER",
        Arity::Fixed(0),
        internal_min_number,
    ),
    ("RexxInfo", "LANGUAGELEVEL", Arity::Fixed(0), language_level),
    ("RexxInfo", "LIBRARYPATH", Arity::Fixed(0), library_path),
    ("RexxInfo", "MAJORVERSION", Arity::Fixed(0), major_version),
    ("RexxInfo", "MAXARRAYSIZE", Arity::Fixed(0), max_array_size),
    ("RexxInfo", "MAXEXPONENT", Arity::Fixed(0), max_exponent),
    (
        "RexxInfo",
        "MAXPATHLENGTH",
        Arity::Fixed(0),
        max_path_length,
    ),
    ("RexxInfo", "MINEXPONENT", Arity::Fixed(0), min_exponent),
    ("RexxInfo", "MODIFICATION", Arity::Fixed(0), modification),
    ("RexxInfo", "NAME", Arity::Fixed(0), name),
    ("RexxInfo", "PACKAGE", Arity::Fixed(0), package),
    ("RexxInfo", "PATHSEPARATOR", Arity::Fixed(0), path_separator),
    ("RexxInfo", "PLATFORM", Arity::Fixed(0), platform),
    ("RexxInfo", "RELEASE", Arity::Fixed(0), release),
    ("RexxInfo", "REVISION", Arity::Fixed(0), revision),
    ("RexxInfo", "VERSION", Arity::Fixed(0), version),
];

/// The longest path `maxPathLength` answers: the `PATH_MAX` of a Unix-like system, and on Windows
/// `MAX_PATH` without the null character that ends a path.
const PATH_MAX: usize = if cfg!(windows) {
    259
} else if cfg!(target_vendor = "apple") {
    1024
} else {
    4096
};

/// The source-control revision the interpreter was configured at.
const BUILD_LEVEL: i64 = 0;

/// The largest value a whole-number conversion can produce, and the ceiling on
/// `NUMERIC DIGITS` itself.
const MAX_WHOLENUMBER: i64 = {
    let mut power: i64 = 1;
    let mut digits = 0;
    while digits < correxxt_num::ARGUMENT_DIGITS {
        power *= 10;
        digits += 1;
    }
    power - 1
};

/// A whole number as a whole-number object, falling back to the
/// digits when it is wider than a tagged small integer.
fn whole(interp: &mut Interp, value: i64) -> ObjRef {
    ObjRef::small_int(value).unwrap_or_else(|| interp.text_built(value.to_string().into_bytes()))
}

/// `sizeof(void *) * 8`.
fn architecture(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.counted(size_of::<*const ()>() * 8)))
}

/// Whether the root directory's file system is case sensitive.
fn case_sensitive_files(
    _interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(crate::eval::logical(
        super::files::root_case_sensitive(),
    )))
}

/// `RexxInfo~copy`, which only raises 93.970.
fn copy(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let target = interp.error_name_text(receiver)?;
    Err(Raised::copy_not_supported(&target).into())
}

/// A `File` over the running executable's path with its links resolved, or
/// `.nil` where that cannot be determined.
fn executable(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = executable_path(interp).map(|path| path.into_os_string().into_encoded_bytes());
    file_object(interp, path)
}

/// A `File` over the directory the interpreter's code was loaded from, with a
/// trailing separator. This crate's runtime is linked into the executable, so
/// that is the executable's own directory.
fn library_path(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let directory = executable_path(interp).and_then(|path| {
        let mut bytes = path.parent()?.as_os_str().as_encoded_bytes().to_vec();
        bytes.extend_from_slice(std::path::MAIN_SEPARATOR_STR.as_bytes());
        Some(bytes)
    });
    file_object(interp, directory)
}

/// The interpreter's executable, the invocation's where it named one
/// ([`crate::Invocation::with_executable`]) and the running one otherwise: its
/// full path, resolved.
fn executable_path(interp: &Interp) -> Option<std::path::PathBuf> {
    match &interp.executable {
        Some(named) => crate::paths::physical(named).ok(),
        None => std::env::current_exe()
            .and_then(|running| crate::paths::physical(&running))
            .ok(),
    }
}

/// `.File~new(path)`, or `.nil` for no path.
fn file_object(interp: &mut Interp, path: Option<Vec<u8>>) -> Result<Option<ObjRef>, Failure> {
    let Some(path) = path else {
        return Ok(Some(ObjRef::NIL));
    };
    let Some(class) = interp.rexx_package_class(b"FILE") else {
        return Err(Loud::environment_symbol(b".FILE").into());
    };
    let argument = interp.text_built(path);
    interp.roots.activity_mut().push_temp(argument);
    let caller = interp.caller();
    interp
        .send_message(class, b"NEW", None, &[Some(argument)], caller)?
        .ok_or_else(|| Failure::from(Raised::no_result(b"NEW")))
        .map(Some)
}

/// The build date, which is [`version::VERSION`]'s tail.
fn date(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::BUILD_DATE)))
}

/// Whether this is a debug build.
fn debug(
    _interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(crate::eval::logical(false)))
}

/// The default digits, read here off the settings a program starts with rather
/// than off the activation's own.
fn digits(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let digits = correxxt_num::Settings::default().digits();
    Ok(Some(interp.counted(
        usize::try_from(digits).expect("the default nine"),
    )))
}

fn directory_separator(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(super::files::DIRECTORY_SEPARATOR)))
}

fn end_of_line(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(crate::version::LINE_END)))
}

/// Always `SCIENTIFIC`.
/// Not the default setting's form,
/// which would agree on this interpreter and stop matching on one where they
/// parted.
fn form(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(b"SCIENTIFIC")))
}

/// The default fuzz, read off the settings a program starts with.
fn fuzz(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let fuzz = correxxt_num::Settings::default().fuzz();
    Ok(Some(
        interp.counted(usize::try_from(fuzz).expect("the default zero")),
    ))
}

/// [`correxxt_num::ARGUMENT_DIGITS`], the precision an argument is converted
/// to a machine integer under.
fn internal_digits(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.counted(correxxt_num::ARGUMENT_DIGITS)))
}

/// [`MAX_WHOLENUMBER`].
fn internal_max_number(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(whole(interp, MAX_WHOLENUMBER)))
}

/// The minimum whole number, which is [`MAX_WHOLENUMBER`] negated.
fn internal_min_number(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(whole(interp, -MAX_WHOLENUMBER)))
}

/// The language level, which is also the word `PARSE
/// VERSION` carries.
fn language_level(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::LANGUAGE_LEVEL)))
}

/// The first field of the version number.
fn major_version(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::MAJOR_VERSION)))
}

/// The fixed-array maximum, the same constant [`super::MAX_FIXED_ARRAY_SIZE`]
/// bounds `.Array~new` by. Under a trap, `.Array~new(that + 1)` is error
/// 93.959, which names the limit.
fn max_array_size(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let max = i64::try_from(super::MAX_FIXED_ARRAY_SIZE).expect("the maximum is an i64");
    Ok(Some(whole(interp, max)))
}

/// The maximum exponent, the bound this crate's arithmetic reports error 42
/// past.
fn max_exponent(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(whole(interp, i64::from(correxxt_num::MAX_EXPONENT))))
}

/// The maximum path length, [`PATH_MAX`].
fn max_path_length(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.counted(PATH_MAX)))
}

fn min_exponent(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(whole(interp, i64::from(correxxt_num::MIN_EXPONENT))))
}

/// The third field of the version number.
fn modification(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::MODIFICATION)))
}

/// The interpreter's version, the same string `PARSE VERSION` answers
/// and the same constant.
fn name(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::VERSION)))
}

/// The REXX package, the package the primitive classes belong to and the one
/// `.Array~package` already answers.
fn package(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.rexx_package_object()))
}

fn path_separator(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(super::files::PATH_SEPARATOR)))
}

/// The platform's name -- the same
/// constant `PARSE SOURCE`'s first word reads.
fn platform(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::PLATFORM)))
}

/// The second field of the version number.
fn release(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::RELEASE)))
}

/// The build number: see [`BUILD_LEVEL`].
fn revision(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(whole(interp, BUILD_LEVEL)))
}

/// Version, release and modification, with dots between.
fn version(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(version::VERSION_NUMBER)))
}

#[cfg(test)]
mod tests {
    /// **An invocation that names an executable has `.RexxInfo~executable`
    /// name it, and `libraryPath` its directory**, so that a harness running
    /// the interpreter inside a test binary names the `rexx` a program should
    /// start. Without one, they name the running executable.
    #[test]
    fn an_invocation_names_the_executable_rexxinfo_answers() {
        let dir = std::env::temp_dir().join(format!("correxxt-executable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let named = dir.join("rexx");
        std::fs::write(&named, b"").expect("a stand-in executable");
        let named = std::fs::canonicalize(&named).expect("the stand-in's path");
        let source = b"say .rexxinfo~executable\nsay .rexxinfo~libraryPath\n".to_vec();
        let outcome = crate::run_program(
            "/t.rex",
            source.clone(),
            crate::Invocation::none().with_executable(named.clone()),
        );
        let directory = named.parent().expect("a directory").display();
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            format!("{}\n{directory}\n", named.display())
        );
        let outcome = crate::run_program("/t.rex", source, crate::Invocation::none());
        let running = std::fs::canonicalize(std::env::current_exe().expect("the test binary"))
            .expect("its path");
        assert!(
            String::from_utf8_lossy(&outcome.stdout)
                .starts_with(&format!("{}\n", running.display())),
            "{:?}",
            String::from_utf8_lossy(&outcome.stdout)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
