//! The builtin functions: which names are builtins, how many arguments each
//! takes, and the one dispatch every implementation hangs off.

use rustc_hash::{FxHashMap, FxHashSet};

use correxxt_forks::OnceLock;

use correxxt_core::{Decoded, ObjRef};

use crate::error::{Failure, Raised};
use crate::value::Rendered;
use crate::{Interp, Loud};

/// The UTC calendar the C-shaped stamp routines read and build through.
pub(crate) mod civil;
/// Crate-visible because the eight base conversions are methods on `String`
/// as well as builtins -- `B2X` and the rest of the eight -- and the cores
/// here are what keep the two forms from coming to disagree about a grouping
/// rule or a sign.
pub(crate) mod convert;
/// Crate-visible because `String~dataType` is the same test `DATATYPE` is,
/// and the thirteen letters are what the two forms must not come to
/// disagree about. The refusal is not shared: only the letter test is.
pub(crate) mod datatype;
pub(crate) mod datetime;
/// Crate-visible because `String~sign` is the same computation `SIGN` is, and
/// [`numeric::sign_of`] is what keeps the builtin and the method from coming
/// to disagree.
pub(crate) mod numeric;
pub(crate) mod queues;
pub(crate) mod registrations;

/// The routines that run their work apart with this module are Unix's.
#[cfg(unix)]
pub(crate) mod apart;
/// The native of the shipped `checksum.cls`, run in Rust.
pub(crate) mod checksum;
/// The native of the shipped `json.cls`, run in Rust.
pub(crate) mod hostemu;
pub(crate) mod json;
#[cfg(any(unix, windows))]
mod native_args;
/// The `oosockets` library's natives, run in Rust.
#[cfg(any(unix, windows))]
pub(crate) mod oosockets;
#[cfg(windows)]
mod pipe_wait;
/// The builtins that read or move the interpreter's own platform state, and
/// the bodies of the `REXX` package's three internal routines, which are the
/// same kind of code reached through a different table.
pub(crate) mod platform;
pub(crate) mod rexxutil;
/// The `rxmath` extension library's routines, run in Rust.
pub(crate) mod rxmath;
/// The `rxsock` extension library's routines, run in Rust.
#[cfg(any(unix, windows))]
pub(crate) mod rxsock;
/// The `unsafe` `rxsock` is granted: descriptor borrows and raw socket
/// options.
#[cfg(any(unix, windows))]
pub(crate) mod rxsock_sys;
/// Where an `rxsock` wait runs while its activity is parked: the process's
/// socket reactor, behind a platform-neutral face.
#[cfg(any(unix, windows))]
pub(crate) mod rxsock_wait;
/// The `rxunixsys` extension library's routines, run in Rust.
#[cfg(unix)]
pub(crate) mod rxunixsys;
pub(crate) mod state;
pub(crate) mod stream;
pub(crate) mod string;
pub(crate) mod word;
/// The native of the shipped `yaml.cls`, run in Rust.
pub(crate) mod yaml;

/// What a builtin's code looks like: the interpreter, the row's own name and
/// the already-evaluated arguments.
type Run = fn(&mut Interp, &'static [u8], Args<'_>) -> Result<ObjRef, Failure>;

/// One builtin this crate runs: its name, its arity, and the code.
struct Builtin {
    /// The name as the language spells it, which is upper case.
    /// Compared against the call site's own bytes without upcasing either
    /// side -- see [`dispatch`](crate::dispatch) for the measurement that makes that the rule
    /// rather than a shortcut.
    name: &'static [u8],
    /// The fewest arguments the builtin accepts, which is also the number of
    /// leading positions that may not be omitted (40.3 and 40.5 below).
    min: usize,
    /// The most the builtin accepts, or `None` for a variadic builtin.
    max: Option<usize>,
    /// The code, taking this row's own [`name`](Self::name) as its second argument.
    run: Run,
}

/// Every builtin this crate runs, with the arity `check_arity` enforces
/// before the code is entered.
const IMPLEMENTED: &[Builtin] = &[
    Builtin {
        name: b"ABBREV",
        min: 2,
        max: Some(3),
        run: string::abbrev,
    },
    Builtin {
        name: b"ABS",
        min: 1,
        max: Some(1),
        run: numeric::abs,
    },
    Builtin {
        // Zero arguments, not one: a maximum of 0, so
        // measured, `say address(1)` is 40.4 naming a maximum of 0 rather
        // than ignoring the extra.
        name: b"ADDRESS",
        min: 0,
        max: Some(0),
        run: state::address,
    },
    Builtin {
        name: b"BEEP",
        min: 2,
        max: Some(2),
        run: platform::beep_builtin,
    },
    Builtin {
        name: b"DIRECTORY",
        min: 0,
        max: Some(1),
        run: platform::directory_builtin,
    },
    Builtin {
        name: b"FILESPEC",
        min: 2,
        max: Some(2),
        run: platform::filespec_builtin,
    },
    Builtin {
        // Measured: `endlocal()` with nothing outstanding answers 0, and
        // `endlocal(1)` is 40.4 naming a maximum of 0.
        name: b"ENDLOCAL",
        min: 0,
        max: Some(0),
        run: platform::endlocal,
    },
    Builtin {
        name: b"QUALIFY",
        min: 1,
        max: Some(1),
        run: platform::qualify,
    },
    Builtin {
        name: b"SETLOCAL",
        min: 0,
        max: Some(0),
        run: platform::setlocal,
    },
    Builtin {
        name: b"USERID",
        min: 0,
        max: Some(0),
        run: platform::userid,
    },
    // **`min: 0` for the six readers, measured.** An omitted name is the
    // default input or output rather than an error: `chars()` and `lines()`
    // answer 1, `charout( ,'x')` writes and answers 0. Only `STREAM` enforces
    // a minimum of its own.
    Builtin {
        name: b"CHARIN",
        min: 0,
        max: Some(3),
        run: stream::charin,
    },
    Builtin {
        name: b"CHAROUT",
        min: 0,
        max: Some(3),
        run: stream::charout,
    },
    Builtin {
        name: b"CHARS",
        min: 0,
        max: Some(1),
        run: stream::chars,
    },
    Builtin {
        name: b"LINEIN",
        min: 0,
        max: Some(3),
        run: stream::linein,
    },
    Builtin {
        name: b"LINEOUT",
        min: 0,
        max: Some(3),
        run: stream::lineout,
    },
    Builtin {
        name: b"LINES",
        min: 0,
        max: Some(2),
        run: stream::lines,
    },
    // The arity depends on the operation, so the row is the outer bound
    // and the body applies the rest: `S`/`D` refuse a third argument
    // and `C` requires one.
    Builtin {
        name: b"STREAM",
        min: 1,
        max: Some(3),
        run: stream::stream,
    },
    Builtin {
        name: b"ARG",
        min: 0,
        max: Some(2),
        run: state::arg,
    },
    Builtin {
        name: b"B2X",
        min: 1,
        max: Some(1),
        run: convert::b2x,
    },
    Builtin {
        // A minimum of 1, not 2: the second string is optional and the pad
        // does the work on its own, so measured, `c2x(bitand('ffff'x))` is
        // `FFFF`.
        name: b"BITAND",
        min: 1,
        max: Some(3),
        run: convert::bitand,
    },
    Builtin {
        name: b"BITOR",
        min: 1,
        max: Some(3),
        run: convert::bitor,
    },
    Builtin {
        name: b"BITXOR",
        min: 1,
        max: Some(3),
        run: convert::bitxor,
    },
    Builtin {
        name: b"C2D",
        min: 1,
        max: Some(2),
        run: convert::c2d,
    },
    Builtin {
        name: b"C2X",
        min: 1,
        max: Some(1),
        run: convert::c2x,
    },
    Builtin {
        // Two rows, one implementation: see `Builtin::run` for why the name
        // travels as an argument and what a program can see of the
        // difference.
        name: b"CENTER",
        min: 2,
        max: Some(3),
        run: string::center,
    },
    Builtin {
        name: b"CENTRE",
        min: 2,
        max: Some(3),
        run: string::center,
    },
    Builtin {
        name: b"CHANGESTR",
        min: 3,
        max: Some(4),
        run: string::changestr,
    },
    Builtin {
        name: b"COMPARE",
        min: 2,
        max: Some(3),
        run: string::compare,
    },
    Builtin {
        // A minimum of 0 and a maximum of 1: the bare form is
        // `CONDITION('I')`, measured -- `BUILTIN(CONDITION)` opens
        // `int style = 'I'`.
        name: b"CONDITION",
        min: 0,
        max: Some(1),
        run: state::condition,
    },
    Builtin {
        name: b"COPIES",
        min: 2,
        max: Some(2),
        run: string::copies,
    },
    Builtin {
        name: b"COUNTSTR",
        min: 2,
        max: Some(2),
        run: string::countstr,
    },
    Builtin {
        // A minimum of 1, not 2: the second argument is the type option,
        // and it is optional -- measured, `datatype('12.5')` succeeds with
        // no second argument at all, answering `NUM`/`CHAR` rather than
        // 40.3.
        name: b"DATATYPE",
        min: 1,
        max: Some(2),
        run: datatype::datatype,
    },
    Builtin {
        // A minimum of 0 and a maximum of 5: `date()` and `date('S')` both
        // succeed with no other arguments at all, and 5 is the top
        // -- `osep`/`isep`, positions 4 and 5, following the input/output
        // style pair. This module's own doc comment on the count check
        // names the conditional-required quirk `(min, max)` cannot express
        // for this exact builtin: supplying `option2` (position 3) without
        // `indate` (position 2) is 40.5, not legal, and `date::date` checks
        // that itself.
        name: b"DATE",
        min: 0,
        max: Some(5),
        run: datetime::date,
    },
    Builtin {
        // A minimum of 1, not 2: `DELSTR`'s start position is optional and
        // defaults to 1, so measured, `say delstr('abcdef')` deletes the
        // whole string rather than raising.
        name: b"DELSTR",
        min: 1,
        max: Some(3),
        run: string::delstr,
    },
    Builtin {
        name: b"D2C",
        min: 1,
        max: Some(2),
        run: convert::d2c,
    },
    Builtin {
        name: b"D2X",
        min: 1,
        max: Some(2),
        run: convert::d2x,
    },
    Builtin {
        name: b"DIGITS",
        min: 0,
        max: Some(0),
        run: state::digits,
    },
    Builtin {
        // A minimum of 2 where `DELSTR`'s is 1: `DELWORD`'s start word is
        // required, so measured, `say delword('a b')` is 40.3 naming a
        // minimum of 2 where `say delstr('abcdef')` succeeds.
        name: b"DELWORD",
        min: 2,
        max: Some(3),
        run: word::delword,
    },
    Builtin {
        name: b"ERRORTEXT",
        min: 1,
        max: Some(2),
        run: state::errortext,
    },
    Builtin {
        name: b"FORM",
        min: 0,
        max: Some(0),
        run: state::form,
    },
    Builtin {
        name: b"FORMAT",
        min: 1,
        max: Some(5),
        run: numeric::format,
    },
    Builtin {
        name: b"FUZZ",
        min: 0,
        max: Some(0),
        run: state::fuzz,
    },
    Builtin {
        // A maximum of 1 where its four neighbours here take none: the
        // argument is the `"force"` spelling, and `BUILTIN(GC)` rejects
        // anything whose first byte is not `f` or `F`.
        name: b"GC",
        min: 0,
        max: Some(1),
        run: state::gc,
    },
    Builtin {
        name: b"INSERT",
        min: 2,
        max: Some(5),
        run: string::insert,
    },
    Builtin {
        name: b"LASTPOS",
        min: 2,
        max: Some(4),
        run: string::lastpos,
    },
    Builtin {
        name: b"LEFT",
        min: 2,
        max: Some(3),
        run: string::left,
    },
    Builtin {
        // `say length()` is 40.3 with a minimum of 1 and `say
        // length('abc','x')` is 40.4 with a maximum of 1, both measured, rc
        // 216.
        name: b"LENGTH",
        min: 1,
        max: Some(1),
        run: string::length,
    },
    Builtin {
        name: b"LOWER",
        min: 1,
        max: Some(3),
        run: string::lower,
    },
    Builtin {
        // `max: None` for the same reason `XRANGE`'s row gives -- any
        // number of arguments will do -- and measured,
        // `max(1,2,3,4,5,6,7,8)` is 8 rather than 40.4.
        name: b"MAX",
        min: 1,
        max: None,
        run: numeric::max,
    },
    Builtin {
        name: b"MIN",
        min: 1,
        max: None,
        run: numeric::min,
    },
    Builtin {
        name: b"OVERLAY",
        min: 2,
        max: Some(5),
        run: string::overlay,
    },
    Builtin {
        name: b"POS",
        min: 2,
        max: Some(4),
        run: string::pos,
    },
    Builtin {
        name: b"QUEUED",
        min: 0,
        max: Some(0),
        run: state::queued,
    },
    Builtin {
        // A minimum of 0: `random()` is a call with no arguments at all and
        // answers a number in 0..999.
        name: b"RANDOM",
        min: 0,
        max: Some(3),
        run: numeric::random,
    },
    Builtin {
        name: b"REVERSE",
        min: 1,
        max: Some(1),
        run: string::reverse,
    },
    Builtin {
        name: b"RIGHT",
        min: 2,
        max: Some(3),
        run: string::right,
    },
    Builtin {
        name: b"RXFUNCADD",
        min: 2,
        max: Some(3),
        run: registrations::rxfuncadd,
    },
    Builtin {
        name: b"RXFUNCDROP",
        min: 1,
        max: Some(1),
        run: registrations::rxfuncdrop,
    },
    Builtin {
        name: b"RXFUNCQUERY",
        min: 1,
        max: Some(1),
        run: registrations::rxfuncquery,
    },
    Builtin {
        name: b"RXQUEUE",
        min: 1,
        max: Some(2),
        run: queues::rxqueue,
    },
    Builtin {
        name: b"SIGN",
        min: 1,
        max: Some(1),
        run: numeric::sign,
    },
    Builtin {
        name: b"SOURCELINE",
        min: 0,
        max: Some(1),
        run: state::sourceline,
    },
    Builtin {
        name: b"SPACE",
        min: 1,
        max: Some(3),
        run: string::space,
    },
    Builtin {
        name: b"STRIP",
        min: 1,
        max: Some(3),
        run: string::strip,
    },
    Builtin {
        name: b"SUBSTR",
        min: 2,
        max: Some(4),
        run: string::substr,
    },
    Builtin {
        name: b"SUBWORD",
        min: 2,
        max: Some(3),
        run: word::subword,
    },
    Builtin {
        name: b"SYMBOL",
        min: 1,
        max: Some(1),
        run: datatype::symbol,
    },
    Builtin {
        // A minimum of 0 and a maximum of 3.
        // `option2` (position 3)
        // requires `intime` (position 2) the same way `DATE`'s own
        // conditional pair does, measured, `time(,,'n')` is 40.5 naming
        // argument 2.
        name: b"TIME",
        min: 0,
        max: Some(3),
        run: datetime::time,
    },
    Builtin {
        // A maximum of 1, and the argument *sets* the mode while the answer
        // is the mode that was in force -- measured, `trace l` then `say
        // trace('O')` prints `L`.
        name: b"TRACE",
        min: 0,
        max: Some(1),
        run: state::trace,
    },
    Builtin {
        // Six, not four: `start` and `range` are ooRexx's own extension to
        // the classic four-argument `TRANSLATE`, and measured, a seventh
        // argument is 40.4 naming a maximum of 6.
        name: b"TRANSLATE",
        min: 1,
        max: Some(6),
        run: string::translate,
    },
    Builtin {
        name: b"TRUNC",
        min: 1,
        max: Some(2),
        run: numeric::trunc,
    },
    Builtin {
        name: b"UPPER",
        min: 1,
        max: Some(3),
        run: string::upper,
    },
    Builtin {
        // The new-value and selector positions are both optional, so
        // `value('name')` alone is legal.
        name: b"VALUE",
        min: 1,
        max: Some(3),
        run: datatype::value,
    },
    Builtin {
        name: b"VAR",
        min: 1,
        max: Some(1),
        run: datatype::var,
    },
    Builtin {
        name: b"VERIFY",
        min: 2,
        max: Some(5),
        run: string::verify,
    },
    Builtin {
        name: b"WORD",
        min: 2,
        max: Some(2),
        run: word::word,
    },
    Builtin {
        name: b"WORDINDEX",
        min: 2,
        max: Some(2),
        run: word::word_index,
    },
    Builtin {
        name: b"WORDLENGTH",
        min: 2,
        max: Some(2),
        run: word::word_length,
    },
    Builtin {
        // The search phrase is argument 1 and the string searched is argument
        // 2, which is the reverse of every other builtin here that takes both.
        // The message numbers them the same way round: `wordpos('a','a b','q')`
        // is `WORDPOS argument 3 must be a whole number`.
        name: b"WORDPOS",
        min: 2,
        max: Some(3),
        run: word::word_pos,
    },
    Builtin {
        name: b"WORDS",
        min: 1,
        max: Some(1),
        run: word::words,
    },
    Builtin {
        name: b"X2B",
        min: 1,
        max: Some(1),
        run: convert::x2b,
    },
    Builtin {
        name: b"X2C",
        min: 1,
        max: Some(1),
        run: convert::x2c,
    },
    Builtin {
        name: b"X2D",
        min: 1,
        max: Some(2),
        run: convert::x2d,
    },
    Builtin {
        // `max: None` because there is no maximum
        // number of arguments, so no call is ever too long -- measured,
        // `xrange('a','b','c','d','e','f','g','h')` is eight bytes rather
        // than 40.4. Its minimum is 0, so `xrange()` is a call with no
        // arguments at all and answers all 256 bytes.
        name: b"XRANGE",
        min: 0,
        max: None,
        run: convert::xrange,
    },
];

/// The independent builtin catalogue, as a set built once.
fn catalogue_names() -> &'static FxHashSet<&'static str> {
    static NAMES: OnceLock<FxHashSet<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        correxxt_inventory::builtins::NAMES
            .iter()
            .copied()
            .collect()
    })
}

/// Whether `name` is a builtin function name.
pub(crate) fn is_builtin(name: &[u8]) -> bool {
    std::str::from_utf8(name).is_ok_and(|name| catalogue_names().contains(name))
}

/// [`resolve`] composed with [`run`], for the unit tests in this module's
/// children.
#[cfg(test)]
pub(crate) fn dispatch(
    interp: &mut Interp,
    name: &[u8],
    args: &[Option<ObjRef>],
) -> Option<Result<ObjRef, Failure>> {
    let target = resolve(name)?;
    Some(run(interp, name, target, args))
}

/// Which builtin a resolved name runs, decided once where the name is
/// resolved rather than found again on every call.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum BuiltinTarget {
    /// The row of [`IMPLEMENTED`] that runs this name.
    Row(u16),
    /// A catalogued builtin name this crate runs nothing for.
    Gap,
}

/// **The builtins that change nothing but the heap**, which compiled code may
/// call without reading the interpreter's state again afterwards
/// (`crate::ir::drive::jit_host`). Given arguments that are each a plain
/// string or number (`Interp::plain_string`), each of these reads only its
/// arguments and the `NUMERIC` settings, allocates its answer, and answers it
/// or a failure: it sets no variable, setting, trace state, clock, stream,
/// queue or condition, runs no Rexx code, and so pushes no frame. A
/// `LOSTDIGITS` it raises is its failure, never a pending trap. Pinned by
/// `quiet_builtins_leave_the_interpreter_as_they_found_it`, and in debug
/// builds by compiled code checking the state after each such call.
const QUIET: &[&[u8]] = &[
    b"ABBREV",
    b"ABS",
    b"BITAND",
    b"BITOR",
    b"BITXOR",
    b"B2X",
    b"CENTER",
    b"CENTRE",
    b"CHANGESTR",
    b"COMPARE",
    b"COPIES",
    b"COUNTSTR",
    b"C2D",
    b"C2X",
    b"DELSTR",
    b"DELWORD",
    b"D2C",
    b"D2X",
    b"FORMAT",
    b"INSERT",
    b"LASTPOS",
    b"LEFT",
    b"LENGTH",
    b"LOWER",
    b"MAX",
    b"MIN",
    b"OVERLAY",
    b"POS",
    b"REVERSE",
    b"RIGHT",
    b"SIGN",
    b"SPACE",
    b"STRIP",
    b"SUBSTR",
    b"SUBWORD",
    b"TRANSLATE",
    b"TRUNC",
    b"UPPER",
    b"VERIFY",
    b"WORD",
    b"WORDINDEX",
    b"WORDLENGTH",
    b"WORDPOS",
    b"WORDS",
    b"XRANGE",
    b"X2B",
    b"X2C",
    b"X2D",
];

/// What a resolved builtin permits when its arguments are plain strings or
/// numbers. With other objects even a string operation may call back into Rexx.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Affinity {
    /// Ordinary entry, including any new or unaudited builtin.
    Worker,
    /// Quiet enough for compiled code, but may allocate, read NUMERIC or fail.
    Plain,
    /// A one-argument form also has a bounded, interpreter-free answer.
    Unary(Unary),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unary {
    Length,
    Words,
    Reverse,
    Lower,
    Upper,
    Space,
    Strip,
    C2x,
    X2c,
    X2b,
    B2x,
}

/// An answer prepared before the activity switch. The plan and the idle
/// activity hold no Rexx heap reference, even for a long string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LocalResult {
    Immediate(ObjRef),
    Text(Vec<u8>),
}

impl LocalResult {
    /// Called on the selected activity, with its roots installed.
    pub(crate) fn finish(self, interp: &mut Interp) -> ObjRef {
        match self {
            Self::Immediate(value) => value,
            Self::Text(bytes) => interp.text_owned(bytes),
        }
    }
}

/// Bound uninterrupted work between request polls. One unit is a byte
/// of a simple transform. This is independent of the Rexx heap allowance.
pub(crate) const WORK_LIMIT: usize = 4096;

pub(crate) struct WorkBudget(usize);

impl Default for WorkBudget {
    fn default() -> Self {
        Self(WORK_LIMIT)
    }
}

impl WorkBudget {
    /// Charge before scanning or reserving a buffer. The factors cover at
    /// least the maximum output per input byte, with extra weight for
    /// validation and repeated scans. LENGTH just reads the slice length.
    fn charge(&mut self, op: Unary, len: usize) -> Option<()> {
        let weight = match op {
            Unary::Length => 0,
            Unary::Reverse | Unary::Lower | Unary::Upper => 1,
            Unary::Strip | Unary::Words | Unary::C2x => 2,
            Unary::X2b => 4,
            Unary::Space | Unary::B2x | Unary::X2c => 8,
        };
        self.0 = self.0.checked_sub(len.checked_mul(weight)?)?;
        Some(())
    }
}

impl Unary {
    pub(crate) fn answer(self, bytes: &[u8]) -> Option<LocalResult> {
        self.answer_in(bytes, &mut WorkBudget::default())
    }

    pub(crate) fn answer_in(self, bytes: &[u8], budget: &mut WorkBudget) -> Option<LocalResult> {
        use correxxt_core::INLINE_TEXT;
        budget.charge(self, bytes.len())?;
        let out = match self {
            Self::Length | Self::Words => {
                let n = if self == Self::Length {
                    bytes.len()
                } else {
                    word::word_count(bytes)
                };
                return ObjRef::small_int(i64::try_from(n).ok()?).map(LocalResult::Immediate);
            }
            Self::Reverse | Self::Lower | Self::Upper => {
                let mut inline = [0; INLINE_TEXT];
                if let Some(short) = inline.get_mut(..bytes.len()) {
                    short.copy_from_slice(bytes);
                    self.transform(short);
                    return ObjRef::inline_text(short).map(LocalResult::Immediate);
                }
                let mut owned = fresh_buffer(bytes.len()).ok()?;
                owned.extend_from_slice(bytes);
                self.transform(&mut owned);
                return Some(LocalResult::Text(owned));
            }
            Self::Space => {
                let mut out = Vec::new();
                string::space_bytes(None, &mut out, bytes, 1, b' ').ok()?;
                out
            }
            Self::Strip => {
                let kept = string::strip_bytes(bytes, b'B', None);
                if let Some(value) = ObjRef::inline_text(kept) {
                    return Some(LocalResult::Immediate(value));
                }
                let mut out = fresh_buffer(kept.len()).ok()?;
                out.extend_from_slice(kept);
                return Some(LocalResult::Text(out));
            }
            // A conversion failure goes back through ordinary dispatch
            // for the full condition.
            Self::C2x => convert::c2x_with(bytes, fresh_buffer).ok()?,
            Self::X2c => convert::x2c_bytes(bytes).ok()?,
            Self::X2b => convert::x2b_with(bytes, fresh_buffer).ok()?,
            Self::B2x => convert::b2x_with(bytes, fresh_buffer).ok()?,
        };
        Some(match ObjRef::inline_text(&out) {
            Some(value) => LocalResult::Immediate(value),
            None => LocalResult::Text(out),
        })
    }

    fn transform(self, out: &mut [u8]) {
        if self == Self::Reverse {
            out.reverse();
        } else {
            let shift = if self == Self::Lower {
                u8::to_ascii_lowercase
            } else {
                u8::to_ascii_uppercase
            };
            string::case_shift_bytes(out, 0, None, shift);
        }
    }
}

pub(crate) fn affinity(target: BuiltinTarget) -> Affinity {
    static BY_ROW: OnceLock<Vec<Affinity>> = OnceLock::new();
    let BuiltinTarget::Row(row) = target else {
        return Affinity::Worker;
    };
    BY_ROW.get_or_init(|| {
        IMPLEMENTED
            .iter()
            .map(|builtin| match builtin.name {
                name if !QUIET.contains(&name) => Affinity::Worker,
                b"LENGTH" => Affinity::Unary(Unary::Length),
                b"WORDS" => Affinity::Unary(Unary::Words),
                b"SPACE" => Affinity::Unary(Unary::Space),
                b"STRIP" => Affinity::Unary(Unary::Strip),
                b"C2X" => Affinity::Unary(Unary::C2x),
                b"X2C" => Affinity::Unary(Unary::X2c),
                b"X2B" => Affinity::Unary(Unary::X2b),
                b"B2X" => Affinity::Unary(Unary::B2x),
                b"REVERSE" => Affinity::Unary(Unary::Reverse),
                b"LOWER" => Affinity::Unary(Unary::Lower),
                b"UPPER" | b"TRANSLATE" => Affinity::Unary(Unary::Upper),
                _ => Affinity::Plain,
            })
            .collect()
    })[usize::from(row)]
}

/// Whether `target` is one of [`QUIET`].
#[cfg(feature = "jit")]
pub(crate) fn quiet(target: BuiltinTarget) -> bool {
    affinity(target) != Affinity::Worker
}

/// Every implemented builtin's row, keyed by the bytes a call site spells.
fn rows() -> &'static FxHashMap<&'static [u8], u16> {
    static ROWS: OnceLock<FxHashMap<&'static [u8], u16>> = OnceLock::new();
    ROWS.get_or_init(|| {
        IMPLEMENTED
            .iter()
            .enumerate()
            .map(|(at, builtin)| {
                let at = u16::try_from(at).expect("the builtin table is far under u16");
                (builtin.name, at)
            })
            .collect()
    })
}

/// Resolves `name` to what will run it, or `None` when it is not a builtin at
/// all and resolution should carry on to a `::ROUTINE`.
pub(crate) fn resolve(name: &[u8]) -> Option<BuiltinTarget> {
    // **The row map is asked first, and that ordering is the second half of
    // the saving.** Every row's name is in the catalogue -- asserted by
    // `every_implemented_row_names_a_catalogued_builtin`, which is what makes a hit
    // here conclusive without asking the set as well. So a call to a builtin this
    // crate runs, which is every call any benchmark here makes, hashes the
    // name once rather than twice.
    if let Some(row) = rows().get(name) {
        return Some(BuiltinTarget::Row(*row));
    }
    // A miss is not yet an answer: the name may still be in the catalogue with no row
    // here, and that difference is `Gap`. This is the cold half.
    is_builtin(name).then_some(BuiltinTarget::Gap)
}

/// Runs the builtin `target` names over already-evaluated arguments.
pub(crate) fn run(
    interp: &mut Interp,
    name: &[u8],
    target: BuiltinTarget,
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let BuiltinTarget::Row(row) = target else {
        // A builtin name this crate has no code for. It reads as the same
        // declared gap an unresolved name gets, and deliberately so: a
        // builtin *is* a routine as far as the message is concerned, and
        // `tests/keyword_assertions.rs` reads the construct out of exactly
        // this shape.
        return Err(Loud::unresolved_call(name).into());
    };
    let builtin = &IMPLEMENTED[usize::from(row)];
    interp.activity.builtin_answered_nothing = false;
    check_arity(builtin, args)?;
    // **The required-string protocol runs here, once, over the argument
    // list** -- after the 40.x count checks and before the builtin body,
    // which is where the measurements in
    // `Interp::required_string_arguments` put it. The row's own name goes
    // with it, because which positions are exempt is a fact about the
    // builtin.
    let answer = match interp.required_string_arguments(builtin.name, args)? {
        Some(converted) => (builtin.run)(
            interp,
            builtin.name,
            Args {
                values: &converted,
                objects: args,
            },
        ),
        None => (builtin.run)(
            interp,
            builtin.name,
            Args {
                values: args,
                objects: args,
            },
        ),
    };
    interp.serve_posted_halt();
    answer
}

/// What a `CALL` makes of [`run`]'s answer: a stream builtin whose message
/// answered nothing is an answer of none, which leaves `RESULT` dropped,
/// where the function form keeps the 44.1.
pub(crate) fn answered_nothing(
    interp: &mut Interp,
    answer: Result<ObjRef, Failure>,
) -> Result<Option<ObjRef>, Failure> {
    match answer {
        Err(_) if std::mem::take(&mut interp.activity.builtin_answered_nothing) => Ok(None),
        other => other.map(Some),
    }
}

/// The 1-based argument positions `name` fetches **raw**, which the
/// required-string protocol must leave alone, or an empty slice.
pub(crate) fn raw_argument_positions(name: &'static [u8]) -> &'static [usize] {
    match RAW_ARGUMENT_POSITIONS.iter().find(|(row, _)| *row == name) {
        Some((_, positions)) => positions,
        None => &[],
    }
}

/// The whole of what [`raw_argument_positions`] answers, as a table, so a
/// second builtin joining it is one row rather than a second branch.
static RAW_ARGUMENT_POSITIONS: &[(&[u8], &[usize])] = &[(b"ERRORTEXT", &[2]), (b"VALUE", &[2])];

/// Whether `name` reads its argument at 1-based `position` as a whole number,
/// where a stem is read through its default and offers no NOSTRING of its own
/// (r[cond.nostring.stem.number]). Measured position by position.
pub(crate) fn reads_a_whole_number(name: &[u8], position: usize) -> bool {
    match WHOLE_NUMBER_POSITIONS.iter().find(|(row, _)| *row == name) {
        // `MAX` and `MIN` read every number after the first one this way.
        Some((b"MAX" | b"MIN", _)) => position >= 2,
        Some((_, positions)) => positions.contains(&position),
        None => false,
    }
}

/// The rows [`reads_a_whole_number`] answers from.
static WHOLE_NUMBER_POSITIONS: &[(&[u8], &[usize])] = &[
    (b"ABBREV", &[3]),
    (b"ARG", &[1]),
    (b"BEEP", &[1, 2]),
    (b"C2D", &[2]),
    (b"CENTER", &[2]),
    (b"CENTRE", &[2]),
    (b"CHANGESTR", &[4]),
    (b"CHARIN", &[2, 3]),
    (b"CHAROUT", &[3]),
    (b"COPIES", &[2]),
    (b"D2C", &[2]),
    (b"D2X", &[2]),
    (b"DELSTR", &[2, 3]),
    (b"DELWORD", &[2, 3]),
    (b"ERRORTEXT", &[1]),
    (b"FORMAT", &[2, 3, 4, 5]),
    (b"INSERT", &[3, 4]),
    (b"LASTPOS", &[3, 4]),
    (b"LEFT", &[2]),
    (b"LINEIN", &[2, 3]),
    (b"LINEOUT", &[3]),
    (b"LOWER", &[2, 3]),
    (b"MAX", &[]),
    (b"MIN", &[]),
    (b"OVERLAY", &[3, 4]),
    (b"POS", &[3, 4]),
    (b"RANDOM", &[1, 2, 3]),
    (b"RIGHT", &[2]),
    (b"SOURCELINE", &[1]),
    (b"SPACE", &[2]),
    (b"SUBSTR", &[2, 3]),
    (b"SUBWORD", &[2, 3]),
    (b"TRANSLATE", &[5, 6]),
    (b"TRUNC", &[2]),
    (b"UPPER", &[2, 3]),
    (b"VERIFY", &[4, 5]),
    (b"WORD", &[2]),
    (b"WORDINDEX", &[2]),
    (b"WORDLENGTH", &[2]),
    (b"WORDPOS", &[3]),
    (b"X2D", &[2]),
];

/// One builtin call's arguments, in each of the readings a builtin needs of
/// them.
#[derive(Copy, Clone)]
pub(crate) struct Args<'a> {
    /// Each supplied argument through the protocol, converted in position
    /// order before the body ran.
    values: &'a [Option<ObjRef>],
    /// The objects the argument expressions produced.
    objects: &'a [Option<ObjRef>],
}

impl<'a> Args<'a> {
    /// How many argument positions the call wrote, omissions included.
    fn len(self) -> usize {
        self.objects.len()
    }

    /// The object at 1-based `position`, unconverted, which is what a 40.x
    /// message names.
    fn object(self, position: usize) -> Option<ObjRef> {
        self.objects.get(position - 1).copied().flatten()
    }

    /// Every position from 1-based `from` onwards, converted -- what a
    /// variadic builtin walks.
    fn values_from(self, from: usize) -> &'a [Option<ObjRef>] {
        &self.values[from - 1..]
    }
}

/// The 40.x incorrect-call checks every builtin shares, in the order they are
/// applied.
/// ```text
/// say substr('abc')             40.3  names SUBSTR and the minimum, 2.
/// say length('abc','x')         40.4  names LENGTH and the maximum, 1.
/// say substr('abc',,2)          40.5  names SUBSTR and the missing position, 2.
/// ```
fn check_arity(builtin: &Builtin, args: &[Option<ObjRef>]) -> Result<(), Failure> {
    if let Some(max) = builtin.max
        && args.len() > max
    {
        return Err(Raised::too_many_arguments(builtin.name, max).into());
    }
    if args.len() < builtin.min {
        return Err(Raised::not_enough_arguments(builtin.name, builtin.min).into());
    }
    match args[..builtin.min].iter().position(Option::is_none) {
        Some(index) => Err(Raised::missing_argument(builtin.name, index + 1).into()),
        None => Ok(()),
    }
}

// ---- reading arguments ----

/// The precision a builtin's numeric arguments are converted under.
const ARGUMENT_DIGITS: usize = 18;

/// The argument at 1-based `position`, or `None` if the call did not supply
/// one there.
fn arg(args: Args<'_>, position: usize) -> Option<ObjRef> {
    args.values.get(position - 1).copied().flatten()
}

/// The rendered bytes of the argument at 1-based `position`, which the
/// caller knows is present.
fn required_string(interp: &mut Interp, args: Args<'_>, position: usize) -> Vec<u8> {
    let value = arg(args, position).expect("check_arity admitted this required argument");
    interp.to_text(value).into_owned()
}

/// The argument at 1-based `position` prepared for a shared borrow, for a
/// builtin that reads more than one string or reads one across a further call
/// on the interpreter.
fn required_render(interp: &mut Interp, args: Args<'_>, position: usize) -> Rendered {
    let value = arg(args, position).expect("check_arity admitted this required argument");
    interp.render(value)
}

/// The rendered bytes of an optional argument.
fn optional_string(interp: &mut Interp, args: Args<'_>, position: usize) -> Option<Vec<u8>> {
    let value = arg(args, position)?;
    Some(interp.to_text(value).into_owned())
}

/// An argument the builtin declared as an integer, converted as an optional or
/// required integer argument is.
///
/// **Inlined into each builtin for its two common answers**, an omitted
/// argument and a tagged integer, which are a few instructions against a call
/// whose prologue and epilogue alone were more than that.
#[inline(always)]
fn whole_number(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    position: usize,
) -> Result<Option<i64>, Failure> {
    let Some(value) = arg(args, position) else {
        return Ok(None);
    };
    // **A tagged integer already is the answer**, when it is small enough
    // that `whole_value` would round nothing -- which is what `whole_i64`
    // decides. Going the long way builds a `Number` out of the tag and takes
    // the `i64` straight back out of it. A `None` here means only that the
    // rounding rule has to run, so the general path below still does.
    if let Decoded::SmallInt(small) = value.decode()
        && let Some(whole) = correxxt_num::whole_i64(small, ARGUMENT_DIGITS)
    {
        return Ok(Some(whole));
    }
    whole_number_converted(interp, name, args, position, value)
}

/// [`whole_number`] of a present argument that is not a tagged integer in
/// range.
#[inline(never)]
fn whole_number_converted(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    position: usize,
    value: ObjRef,
) -> Result<Option<i64>, Failure> {
    // `to_number` hands back an owned `Number`, so the borrow of `interp` is
    // over before `to_text` below needs its own.
    if let Ok(number) = interp.to_number(value)
        && let Some(whole) = number.whole_value(ARGUMENT_DIGITS)
    {
        return Ok(Some(whole));
    }
    // **The string value of the *object*, not of the value the conversion
    // above read**, which is the rule for every object substitution in an
    // error message: the report is handed the object and the catalogue
    // renders it. Measured, three descriptors: `substr('abcdef',(1,2))` is
    // 40.12 `found "an Array"` where `substr('abcdef',(2,))` answers `bcdef`,
    // so the same argument converts through one rendering and is quoted
    // through the other -- and, with the required-string protocol in front,
    // `substr(.A, .B)` where `.B`'s class-side `makeString` answers `'x'` is
    // 40.12 `found "The B class"` and not `found "x"`.
    let named = args.object(position).unwrap_or(value);
    let found = interp.error_name_text(named)?;
    Err(Raised::argument_not_whole(name, position, &found).into())
}

/// An argument the builtin declared as a pad, which must be exactly one
/// byte.
fn pad_byte(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    position: usize,
) -> Result<Option<u8>, Failure> {
    let Some(value) = arg(args, position) else {
        return Ok(None);
    };
    // **The string value, and quoted as the string value too** -- the opposite of
    // [`whole_number`] above, because the padding argument is converted to a string
    // and the message then quotes the *converted string* rather than the object:
    // `translate('abc','x','y',(1,2))` is 40.23 `found "1` and `2"` on two lines,
    // where `substr('abcdef',(1,2))` quotes `"an Array"`.
    let found = interp.to_text(value).into_owned();
    match found.as_slice() {
        [byte] => Ok(Some(*byte)),
        _ => Err(Raised::argument_not_a_pad(name, position, &found).into()),
    }
}

// ---- range-checking converted arguments ----

/// A converted argument used as a length: zero or positive. A negative value
/// is the builtin's own 40.13 (`r[conv.length.check]`), naming the builtin
/// and the argument's position in the call.
#[inline]
fn length_of(name: &[u8], position: usize, value: i64) -> Result<usize, Failure> {
    if value < 0 {
        return Err(Raised::argument_not_non_negative_call(
            name,
            position,
            value.to_string().as_bytes(),
        )
        .into());
    }
    Ok(extent(value))
}

/// The number `errno` holds for `error`.
#[cfg(unix)]
pub(crate) fn errno_number(error: nix::errno::Errno) -> i32 {
    std::io::Error::from(error)
        .raw_os_error()
        .expect("made from an errno")
}

/// Longer than any string, whose length is at most `isize::MAX`, and so is the
/// 0-based offset of this position.
const PAST_EVERY_STRING: usize = isize::MAX.unsigned_abs() + 2;

/// A whole number at least zero as a length, position or count, held at
/// [`PAST_EVERY_STRING`]. What only reads a string finds nothing there, as at
/// the number itself, and there is no room for a result that long. The sum of
/// two of them can overflow a `usize`.
#[inline]
pub(crate) fn extent(value: i64) -> usize {
    debug_assert!(value >= 0, "an extent is at least zero");
    usize::try_from(value).map_or(PAST_EVERY_STRING, |value| value.min(PAST_EVERY_STRING))
}

/// A converted argument used as a position: strictly positive, or the
/// builtin's own 40.14 (`r[conv.position.check]`).
#[inline]
fn position_of(name: &[u8], position: usize, value: i64) -> Result<usize, Failure> {
    match (value > 0).then(|| extent(value)) {
        Some(at) => Ok(at),
        _ => {
            Err(Raised::argument_not_positive(name, position, value.to_string().as_bytes()).into())
        }
    }
}

/// A converted argument used as a repetition or replacement count: zero or
/// positive, or the builtin's own 40.13 (`r[conv.length.check]`).
#[inline]
fn count_of(name: &[u8], position: usize, value: i64) -> Result<usize, Failure> {
    length_of(name, position, value)
}

// ---- building results ----

/// A result buffer of exactly `len` bytes' capacity, or the condition raised
/// when the allocator refuses.
fn fresh_buffer(len: usize) -> Result<Vec<u8>, Failure> {
    let mut out = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    Ok(out)
}

/// **`try_reserve`, not `try_reserve_exact`, and the difference is the whole
/// point of lending the buffer.** An exact reservation resizes the shared
/// buffer to precisely one call's need, so two callers wanting different
/// lengths reallocate on every alternation and the lending buys nothing:
/// measured on `bench/programs/strings.rex`, whose loop asks `changestr` for
/// 43 bytes and then joins 46, the buffer was reallocated twice per iteration
/// and that was the whole of what the program still allocated. Growing
/// amortised lets the capacity settle at the longest result a program asks
/// for and stay there.
fn buffer(interp: &Interp, len: usize) -> Result<Vec<u8>, Failure> {
    interp.admit_bytes(len)?;
    let mut out = interp.take_result_buffer();
    out.try_reserve(len)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    Ok(out)
}

#[cfg(test)]
mod tests;
