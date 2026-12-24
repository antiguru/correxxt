//! The two-call protocol, run against the oracle's own compiled extension.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use correxxt_api::ffi::ThreadContext;
use correxxt_api::handles::Table;
use correxxt_api::invoke;
use correxxt_api::layout::POINTER;
use correxxt_api::load::{self, NativeMethodEntry, NativeRoutineEntry};
use correxxt_api::values::{
    Activation, CStringPool, Class, Constants, Conversion, Failure, Host, Numeric,
    OPTIONAL_ARGUMENT, Raised, code,
};
use correxxt_core::{BehaviourHandle, Body, Bytes, Heap, ObjRef, RootSet};

/// `Rexx_Error_Invalid_template`, which
/// `RegExp_Init` raises for an expression it cannot parse.
const INVALID_TEMPLATE: usize = 38000;

/// `Rexx_Error_Incorrect_method`, which
/// `RegExp_Parse` raises for a match type it does not know.
const INCORRECT_METHOD: usize = 93000;

/// The repository root, which is two directories above this crate.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root is two directories above this crate")
}

/// The checkout-local `rxregexp` extension, kept separate from the oracle
/// build: it is loaded, never rebuilt by this test.
fn rxregexp() -> load::Library {
    let path = repository_root().join("build/lib/librxregexp.so");
    load::open_path(&path, "rxregexp")
        .expect("the extension asks for 4.0.0, which is below this interpreter")
        .expect(
            "checkout-local extension missing or invalid: run python3 scripts/test_preflight.py",
        )
}

/// The checkout-local `rxmath` extension, whose routines are all
/// typed.
fn rxmath() -> load::Library {
    let path = repository_root().join("build/lib/librxmath.so");
    load::open_path(&path, "rxmath")
        .expect("the extension asks for 4.0.0, which is below this interpreter")
        .expect(
            "checkout-local extension missing or invalid: run python3 scripts/test_preflight.py",
        )
}

// ------------------------------------------- what the extension called back

thread_local! {
    /// The pointers handed to `NewPointer`, in order.
    static POINTERS: RefCell<Vec<POINTER>> = const { RefCell::new(Vec::new()) };
    /// The condition each call left pending, in order.
    static RAISED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// The numbers the host makes whole-number objects of, in order.
    static NUMBERS: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    static VARIABLES_SET: Cell<usize> = const { Cell::new(0) };
    static VARIABLES_DROPPED: Cell<usize> = const { Cell::new(0) };
}

fn forget_callbacks() {
    POINTERS.with(|seen| seen.borrow_mut().clear());
    RAISED.with(|seen| seen.borrow_mut().clear());
    NUMBERS.with(|seen| seen.borrow_mut().clear());
    VARIABLES_SET.set(0);
    VARIABLES_DROPPED.set(0);
}

// --------------------------------------------------- the interpreter's side

/// Stands in for the interpreter: text objects in a heap, and whatever
/// `CSELF` the receiver last stored.
struct Interpreter {
    heap: Heap,
    cself: Option<POINTER>,
    variables: Vec<(Vec<u8>, ObjRef)>,
    locals: Table,
    digits: usize,
    /// What `DoubleToObjectWithPrecision` was asked for, in order.
    doubles: Vec<(f64, usize)>,
    /// The one empty string every call's `RexxNullString` names.
    null_string: ObjRef,
    /// Whether `between_halves` collects, with the call's locals as the
    /// only roots.
    collecting: bool,
    collections: usize,
}

impl Interpreter {
    fn new() -> Interpreter {
        let mut heap = Heap::new();
        let null_string = heap.alloc(Body::Text {
            bytes: Bytes::from_slice(b""),
            num: None,
        });
        Interpreter {
            heap,
            cself: None,
            variables: Vec::new(),
            locals: Table::new(&correxxt_api::handles::HandleSpace::new()),
            digits: 9,
            doubles: Vec::new(),
            null_string,
            collecting: false,
            collections: 0,
        }
    }

    fn text(&mut self, bytes: &[u8]) -> ObjRef {
        self.heap.alloc(Body::Text {
            bytes: Bytes::from_slice(bytes),
            num: None,
        })
    }
}

impl Host for Interpreter {
    fn is_method(&self) -> bool {
        true
    }

    fn string_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Raised> {
        Ok(Some(object))
    }

    fn string_bytes(&self, object: ObjRef) -> Option<Cow<'_, [u8]>> {
        match &self.heap.get(object)?.body {
            Body::Text { bytes, .. } => Some(Cow::Borrowed(bytes.as_slice())),
            _ => None,
        }
    }

    fn cself(&mut self) -> Result<Option<POINTER>, Raised> {
        Ok(self.cself)
    }

    fn constants(&mut self) -> Constants<ObjRef> {
        Constants {
            nil: ObjRef::NIL,
            true_object: ObjRef::inline_byte(b'1'),
            false_object: ObjRef::inline_byte(b'0'),
            null_string: self.null_string,
        }
    }

    fn set_object_variable(&mut self, name: &[u8], value: Option<ObjRef>) {
        VARIABLES_SET.set(VARIABLES_SET.get() + 1);
        let name = name.to_ascii_uppercase();
        self.variables.retain(|(bound, _)| *bound != name);
        if let Some(value) = value {
            self.variables.push((name, value));
        }
    }

    fn drop_object_variable(&mut self, name: &[u8]) {
        VARIABLES_DROPPED.set(VARIABLES_DROPPED.get() + 1);
        let name = name.to_ascii_uppercase();
        self.variables.retain(|(bound, _)| *bound != name);
    }

    fn whole_number(&mut self, value: i64) -> ObjRef {
        NUMBERS.with(|seen| seen.borrow_mut().push(value));
        match ObjRef::small_int(value) {
            Some(object) => object,
            None => self.text(value.to_string().as_bytes()),
        }
    }

    fn new_pointer(&mut self, value: POINTER) -> ObjRef {
        POINTERS.with(|seen| seen.borrow_mut().push(value));
        let body = Body::pointer(ObjRef::NIL, BehaviourHandle::new(0), value);
        self.heap.alloc(body)
    }

    fn numeric(&self) -> Numeric {
        Numeric {
            digits: self.digits,
            fuzz: 0,
            engineering: false,
        }
    }

    fn double_value(&mut self, object: ObjRef) -> Result<Option<f64>, Raised> {
        let text = self.string_bytes(object).map(Cow::into_owned);
        Ok(text.and_then(|bytes| String::from_utf8(bytes).ok()?.parse().ok()))
    }

    fn signed_integer(
        &mut self,
        object: ObjRef,
        min: i64,
        max: i64,
    ) -> Result<Option<i64>, Raised> {
        let text = self.string_bytes(object).map(Cow::into_owned);
        Ok(text
            .and_then(|bytes| String::from_utf8(bytes).ok()?.parse().ok())
            .filter(|number| (min..=max).contains(number)))
    }

    fn unsigned_integer(&mut self, _object: ObjRef, _max: u64) -> Result<Option<u64>, Raised> {
        unreachable!("the extensions these tests call declare no unsigned integer")
    }

    fn logical(&mut self, _object: ObjRef) -> Result<Result<bool, ObjRef>, Raised> {
        unreachable!("the extensions these tests call declare no logical_t")
    }

    fn array_value(&mut self, _object: ObjRef) -> Result<Option<ObjRef>, Raised> {
        unreachable!("the extensions these tests call declare no array")
    }

    fn is_stem(&self, _object: ObjRef) -> bool {
        unreachable!("the extensions these tests call declare no stem")
    }

    fn context_stem(&mut self, _object: ObjRef) -> Result<Option<ObjRef>, Raised> {
        unreachable!("the extensions these tests call declare no stem")
    }

    fn is_instance_of(&mut self, _object: ObjRef, _class: Class) -> bool {
        unreachable!("the extensions these tests call declare no class-checked argument")
    }

    fn pointer_value(&self, _object: ObjRef) -> Option<POINTER> {
        unreachable!("the extensions these tests call declare no POINTER argument")
    }

    fn string_value_text(&mut self, _object: ObjRef) -> Vec<u8> {
        unreachable!("the extensions these tests call declare no POINTERSTRING")
    }

    fn receiver(&mut self) -> ObjRef {
        unreachable!("the extensions these tests call declare no OSELF")
    }

    fn scope(&mut self) -> ObjRef {
        unreachable!("the extensions these tests call declare no SCOPE")
    }

    fn super_scope(&mut self) -> ObjRef {
        unreachable!("the extensions these tests call declare no SUPER")
    }

    fn arguments(&mut self) -> ObjRef {
        unreachable!("the extensions these tests call declare no ARGLIST")
    }

    fn message_name(&mut self) -> Vec<u8> {
        unreachable!("the extensions these tests call declare no NAME")
    }

    fn unsigned_number(&mut self, _value: u64) -> ObjRef {
        unreachable!("the extensions these tests call return no unsigned integer")
    }

    fn new_string(&mut self, _bytes: &[u8]) -> ObjRef {
        unreachable!("the extensions these tests call return no CSTRING")
    }

    fn double_object(&mut self, value: f64, precision: usize) -> ObjRef {
        self.doubles.push((value, precision));
        self.text(format!("{value}").as_bytes())
    }

    fn locals(&mut self) -> &mut Table {
        &mut self.locals
    }

    fn between_halves(&mut self) {
        if self.collecting {
            let mut roots = RootSet::new();
            roots.add_global("RexxNullString", self.null_string);
            roots.activity_mut().push_frame();
            for object in self.locals.roots() {
                roots.activity_mut().push_temp(object);
            }
            self.heap.collect(&roots);
            self.collections += 1;
        }
    }
}

/// One interpreter's conversion state, which each call runs through the
/// contexts a `Contexts` hands out.
struct Session {
    interpreter: Interpreter,
    strings: CStringPool,
    thread: ThreadContext,
}

impl Session {
    fn new() -> Session {
        forget_callbacks();
        Session {
            interpreter: Interpreter::new(),
            strings: CStringPool::new(),
            thread: ThreadContext::new(),
        }
    }

    fn text(&mut self, bytes: &[u8]) -> Option<ObjRef> {
        Some(self.interpreter.text(bytes))
    }

    /// Runs `entry`, recording the condition it left pending.
    fn call(
        &mut self,
        entry: &NativeMethodEntry,
        arguments: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, Failure> {
        let collecting = self.interpreter.collecting;
        let activation = Activation::new(Conversion {
            host: (&mut self.interpreter).into(),
            strings: &mut self.strings,
        });
        activation.set_between_halves(collecting);
        let outcome = self.thread.enter(&activation, |contexts| {
            invoke::method(entry, &contexts.method(), &activation, arguments)
        });
        if let Some(number) = activation.pending() {
            RAISED.with(|seen| seen.borrow_mut().push(number));
        }
        outcome
    }

    /// Runs the routine `entry` through a call context.
    fn call_routine(
        &mut self,
        entry: &NativeRoutineEntry,
        arguments: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, Failure> {
        let collecting = self.interpreter.collecting;
        let activation = Activation::new(Conversion {
            host: (&mut self.interpreter).into(),
            strings: &mut self.strings,
        });
        activation.set_between_halves(collecting);
        self.thread.enter(&activation, |contexts| {
            invoke::routine(entry, &contexts.call(), &activation, arguments)
        })
    }

    fn signature(&mut self, entry: &NativeMethodEntry) -> Result<Vec<u16>, Failure> {
        let activation = Activation::new(Conversion {
            host: (&mut self.interpreter).into(),
            strings: &mut self.strings,
        });
        self.thread.enter(&activation, |contexts| {
            invoke::signature(entry, &contexts.method())
        })
    }
}

/// The small integer an `int` result of `value` converts back to.
fn returned(value: i64) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(ObjRef::small_int(value).expect("a small integer")))
}

/// The pointer the extension asked us to wrap, which is the automaton it
/// allocated.
fn allocated() -> POINTER {
    POINTERS.with(|seen| {
        let seen = seen.borrow();
        assert_eq!(seen.len(), 1, "NewPointer was not called exactly once");
        seen[0]
    })
}

// ------------------------------------------------------------- the protocol

/// The signature call answers what the extension's source declares, read out
/// of the oracle's own compiled binary.
#[test]
fn the_extension_publishes_the_signatures_its_source_declares() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let parse = library.method(b"RegExp_Parse").expect("RegExp_Parse");
    let mut session = Session::new();
    assert_eq!(
        session.signature(init),
        Ok(vec![
            code::INT,
            OPTIONAL_ARGUMENT | code::CSTRING,
            OPTIONAL_ARGUMENT | code::CSTRING,
        ])
    );
    assert_eq!(
        session.signature(parse),
        Ok(vec![
            code::INT,
            code::CSELF,
            code::CSTRING,
            OPTIONAL_ARGUMENT | code::CSTRING,
        ])
    );
}

#[test]
fn regexp_init_with_no_arguments_answers_zero_and_allocates_an_automaton() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();

    assert_eq!(session.call(init, &[]), returned(0));
    let automaton = allocated();
    assert!(!automaton.is_null(), "the extension allocated nothing");
    assert_eq!(VARIABLES_SET.get(), 1, "CSELF was not stored");
    assert!(RAISED.with(|seen| seen.borrow().is_empty()));

    // Hand the pointer back as `CSELF` so that the automaton is freed.
    session.interpreter.cself = Some(automaton);
    assert_eq!(session.call(uninit, &[]), returned(0));
    assert_eq!(VARIABLES_DROPPED.get(), 1);
}

#[test]
fn regexp_init_with_one_argument_parses_it() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();
    let expression = session.text(b"a*b");

    assert_eq!(session.call(init, &[expression]), returned(0));
    assert!(
        RAISED.with(|seen| seen.borrow().is_empty()),
        "`a*b` parses, so nothing is raised"
    );
    session.interpreter.cself = Some(allocated());
    assert_eq!(session.call(uninit, &[]), returned(0));
}

/// A native method that raises runs to completion: the work after the raise
/// still happens.
///
/// `RegExp_Init` answers zero on every path, so this says nothing about
/// element zero; `a_call_that_raised_still_returns_what_it_wrote` does.
#[test]
fn an_extension_that_raises_still_finishes() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();
    let expression = session.text(b"[");

    assert_eq!(session.call(init, &[expression]), returned(0));
    assert_eq!(
        RAISED.with(|seen| seen.borrow().clone()),
        vec![INVALID_TEMPLATE]
    );
    assert_eq!(VARIABLES_SET.get(), 1, "the work after the raise still ran");
    session.interpreter.cself = Some(allocated());
    assert_eq!(session.call(uninit, &[]), returned(0));
}

/// A call that raised still writes element zero, and the value is read back
/// whatever the raise did. `RegExp_Parse` raises for an unknown match type
/// and then returns what the parse
/// answered, which is not the zero the descriptor started at.
#[test]
fn a_call_that_raised_still_returns_what_it_wrote() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let parse = library.method(b"RegExp_Parse").expect("RegExp_Parse");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();
    let bad = session.text(b"[");
    let bogus = session.text(b"BOGUS");

    assert_eq!(session.call(init, &[]), returned(0));
    session.interpreter.cself = Some(allocated());

    assert_eq!(session.call(parse, &[bad, bogus]), returned(3));
    assert_eq!(
        RAISED.with(|seen| seen.borrow().clone()),
        vec![INCORRECT_METHOD]
    );

    assert_eq!(session.call(uninit, &[]), returned(0));
}

/// The whole chain: a `CSELF` the first call produced, a required `CSTRING`,
/// an optional one left out, and a non-zero result the extension wrote into
/// element zero.
#[test]
fn a_second_method_reads_the_cself_the_first_produced() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let parse = library.method(b"RegExp_Parse").expect("RegExp_Parse");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();
    let good = session.text(b"a*b");
    let bad = session.text(b"[");
    let minimal = session.text(b"MINIMAL");

    assert_eq!(session.call(init, &[]), returned(0));
    session.interpreter.cself = Some(allocated());

    assert_eq!(session.call(parse, &[good]), returned(0));
    assert_eq!(
        session.call(parse, &[bad, minimal]),
        returned(3),
        "the oracle answers 3 for this template"
    );
    assert_eq!(
        NUMBERS.with(|seen| seen.borrow().len()),
        2,
        "each parse stores !POS"
    );

    assert_eq!(session.call(uninit, &[]), returned(0));
}

/// A required argument nobody supplied is refused before the extension is
/// called a second time.
#[test]
fn a_missing_required_argument_stops_the_call() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let parse = library.method(b"RegExp_Parse").expect("RegExp_Parse");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();

    assert_eq!(session.call(init, &[]), returned(0));
    session.interpreter.cself = Some(allocated());

    let outcome = session.call(parse, &[]);
    assert_eq!(outcome, Err(Failure::MissingArgument { position: 1 }));
    assert_eq!(
        outcome.unwrap_err().error_number(true),
        Some(88901),
        "measured against the oracle for `~parse()`"
    );
    assert_eq!(
        NUMBERS.with(|seen| seen.borrow().len()),
        0,
        "`RegExp_Parse` stores !POS, so nothing of it ran"
    );

    assert_eq!(session.call(uninit, &[]), returned(0));
}

/// An argument the signature does not consume is 88.922, measured against the
/// oracle as `.RegularExpression~new('a*','MAXIMAL','extra')`.
#[test]
fn an_argument_the_signature_does_not_consume_is_refused() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let mut session = Session::new();
    let expression = session.text(b"a*");
    let matchtype = session.text(b"MAXIMAL");
    let extra = session.text(b"extra");

    let outcome = session.call(init, &[expression, matchtype, extra]);
    assert_eq!(outcome, Err(Failure::TooManyArguments { expected: 2 }));
    assert_eq!(outcome.unwrap_err().error_number(true), Some(88922));
    assert_eq!(
        VARIABLES_SET.get(),
        0,
        "the extension must not have run at all"
    );
}

// ------------------------------------------------------------ the routines

/// `RxCalcSqrt` over the routine protocol: no precision argument, so the
/// extension asks the call context for the digits
/// and formats the root at them.
#[test]
fn rxcalcsqrt_formats_at_the_callers_digits_when_no_precision_is_given() {
    let library = rxmath();
    let sqrt = library.routine(b"RxCalcSqrt").expect("RxCalcSqrt");
    let mut session = Session::new();
    session.interpreter.digits = 12;
    let sixteen = session.text(b"16");

    session
        .call_routine(sqrt, &[sixteen])
        .expect("the routine answers");
    assert_eq!(session.interpreter.doubles, vec![(4.0, 12)]);
}

/// A precision argument that exists wins over the digits, which is
/// `argumentExists(2)` read through the array the context publishes, and the
/// extension caps it at 16.
#[test]
fn rxcalcsqrt_reads_a_precision_argument_that_exists() {
    let library = rxmath();
    let sqrt = library.routine(b"RxCalcSqrt").expect("RxCalcSqrt");
    let mut session = Session::new();
    let two = session.text(b"2");
    let three = session.text(b"3");
    let twenty = session.text(b"20");

    session
        .call_routine(sqrt, &[two, three])
        .expect("a precision of three");
    session
        .call_routine(sqrt, &[two, twenty])
        .expect("a precision of twenty");
    assert_eq!(
        session.interpreter.doubles,
        vec![(2f64.sqrt(), 3), (2f64.sqrt(), 16)]
    );
}

/// The argument errors are refused before the extension runs, measured
/// against the oracle as 88.901 and 88.922.
#[test]
fn rxcalcsqrt_refuses_a_missing_and_an_extra_argument_before_running() {
    let library = rxmath();
    let sqrt = library.routine(b"RxCalcSqrt").expect("RxCalcSqrt");
    let mut session = Session::new();
    let one = session.text(b"1");

    assert_eq!(
        session.call_routine(sqrt, &[]),
        Err(Failure::MissingArgument { position: 1 })
    );
    assert_eq!(
        session.call_routine(sqrt, &[one, one, one]),
        Err(Failure::TooManyArguments { expected: 2 })
    );
    assert_eq!(session.interpreter.doubles, Vec::new());
}

/// Every row of `rxmath`'s routine table is typed, so none is refused as
/// classic.
#[test]
fn every_rxmath_routine_is_typed() {
    let library = rxmath();
    assert!(!library.routines().is_empty());
    for row in library.routines() {
        assert_eq!(
            row.style,
            load::ROUTINE_TYPED_STYLE,
            "{}",
            String::from_utf8_lossy(&row.name)
        );
    }
}

/// The descriptor array is what bounds a signature, and this is the length
/// the oracle passes.
#[test]
fn the_array_is_as_long_as_the_oracles() {
    assert_eq!(invoke::MAX_NATIVE_ARGUMENTS, 16);
    let header = std::fs::read_to_string(
        repository_root().join("third_party/ooRexx/interpreter/execution/NativeActivation.hpp"),
    )
    .expect("the oracle's header is readable");
    let declared = header
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("static const size_t MaxNativeArguments = ")?
                .strip_suffix(';')?
                .parse::<usize>()
                .ok()
        })
        .expect("MaxNativeArguments is declared in that header");
    assert_eq!(invoke::MAX_NATIVE_ARGUMENTS, declared);
}

// ------------------------------------------------------- the split halves

/// **What a native call is handed and what it answers are rooted by its
/// locals alone between the halves.** `RxCalcSqrt` builds its answer through
/// `DoubleToObjectWithPrecision` during the call, so only the handle in the
/// locals keeps it, and the host collects after `prepare` and again before
/// `finish`.
#[test]
fn a_handle_built_during_the_call_resolves_after_collections_between_the_halves() {
    let library = rxmath();
    let sqrt = library.routine(b"RxCalcSqrt").expect("RxCalcSqrt");
    let mut session = Session::new();
    session.interpreter.collecting = true;
    let sixteen = session.text(b"16");

    let answered = session
        .call_routine(sqrt, &[sixteen])
        .expect("the routine answers")
        .expect("the routine answers an object");
    assert_eq!(session.interpreter.collections, 2);
    assert_eq!(
        session.interpreter.string_bytes(answered).as_deref(),
        Some(&b"4"[..]),
        "the object the call built was collected before `finish` resolved it"
    );
}

/// **A condition raised during the call is still pending after `finish`**,
/// with collections between the halves, and the result the stub wrote is
/// still read: `RegExp_Init('[')` raises 38 and answers zero.
#[test]
fn a_native_call_that_raises_keeps_its_condition_across_the_halves() {
    let library = rxregexp();
    let init = library.method(b"RegExp_Init").expect("RegExp_Init");
    let uninit = library.method(b"RegExp_Uninit").expect("RegExp_Uninit");
    let mut session = Session::new();
    session.interpreter.collecting = true;
    let expression = session.text(b"[");

    assert_eq!(session.call(init, &[expression]), returned(0));
    assert_eq!(session.interpreter.collections, 2);
    assert_eq!(
        RAISED.with(|seen| seen.borrow().clone()),
        vec![INVALID_TEMPLATE]
    );
    session.interpreter.collecting = false;
    session.interpreter.cself = Some(allocated());
    assert_eq!(session.call(uninit, &[]), returned(0));
}

/// The halves run one at a time, the `NativeCall` and the `Completion` each
/// carried to another OS thread and back between them, answer what
/// [`invoke::routine`] answers.
#[test]
fn the_records_between_the_halves_cross_threads() {
    let library = rxmath();
    let sqrt = library.routine(b"RxCalcSqrt").expect("RxCalcSqrt");
    let mut session = Session::new();
    let two = session.text(b"2");
    let three = session.text(b"3");

    let answered = {
        let activation = Activation::new(Conversion {
            host: (&mut session.interpreter).into(),
            strings: &mut session.strings,
        });
        session.thread.enter(&activation, |contexts| {
            let context = contexts.call();
            let signature = invoke::routine_signature(sqrt, &context)?;
            let mut native = invoke::NativeCall::empty();
            invoke::prepare(&mut native, &signature, &activation, &[two, three])?;
            let mut native = std::thread::spawn(move || native)
                .join()
                .expect("the thread returns what it was given");
            let completion = invoke::call_routine(&mut native, sqrt, &context);
            let completion = std::thread::spawn(move || completion)
                .join()
                .expect("the thread returns what it was given");
            invoke::finish(&activation, completion)
        })
    };
    assert!(matches!(answered, Ok(Some(_))), "{answered:?}");
    assert_eq!(session.interpreter.doubles, vec![(2f64.sqrt(), 3)]);
}
