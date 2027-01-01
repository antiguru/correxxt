use std::path::{Path, PathBuf};
use std::rc::Rc;

use correxxt_api::values::Failure as Refused;

use correxxt_num::Number;

use super::{
    double_literal, double_of, double_text, name_takes_guard, percent_g, pool_variable_name,
};
use crate::{Failure, Interp, LibraryLoad};

/// A callback posted through a host's attached context carries the
/// measured bounds of that host's stack, rather than the pool's reserve.
#[test]
fn an_attached_recall_carries_its_hosts_stack_bounds() {
    use crate::scheduler::{Posted, RecallStack, StackBounds};

    let interp = Interp::new();
    let context = interp.pending_attached_context().expect("an attachment");
    let requester = super::Requester::new(&interp.baton, interp.timer.inbox());
    correxxt_api::ffi::attach_current_thread(context);
    let measured = correxxt_api::ffi::attached_stack();
    let Posted::Recall(recall) = requester.recall(context) else {
        panic!("a callback request posts a recall");
    };
    correxxt_api::ffi::forget_attached(context);

    match (measured, recall.stack) {
        (Some((top, bytes)), RecallStack::Measured(bounds)) => {
            assert_eq!(bounds, StackBounds::host(top, bytes));
            assert_eq!(bounds.room(), bytes - bytes / 4);
        }
        (None, RecallStack::Unknown) => {}
        _ => panic!("the recall did not carry its host's measured bounds"),
    }
}

/// This worktree's own `build/lib`, not the oracle checkout's: a second
/// build of the extensions from the same sources, which the oracle never
/// runs.
/// Its libraries are loaded, never rebuilt.
fn worktree_library_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/lib")
        .canonicalize()
        .expect("checkout-local build/lib missing: run python3 scripts/test_preflight.py")
}

/// The checkout-local `librxregexp.so`, opened by path.
fn open_rxregexp() -> correxxt_api::load::Library {
    correxxt_api::load::open_path(
        &worktree_library_directory().join("librxregexp.so"),
        "rxregexp",
    )
    .expect("the extension asks for 4.0.0, which is below this interpreter")
    .expect("checkout-local extension missing or invalid: run python3 scripts/test_preflight.py")
}

/// An interpreter started with an `LD_LIBRARY_PATH` naming that
/// directory. The process variable is not touched: this is the
/// interpreter's copy, which is the one the search reads.
fn interp_that_can_see_the_build_libraries() -> Box<Interp> {
    let mut interp = Interp::new();
    interp.adopt_environment(vec![(
        b"LD_LIBRARY_PATH".to_vec(),
        worktree_library_directory()
            .into_os_string()
            .into_encoded_bytes(),
    )]);
    interp
}

/// `external_routines` is the instrument: `rxregexp` and `rxmath` no longer
/// open a shared object, since this crate runs them in Rust, and no other test
/// in this process opens it, so the process loader does not hold it already.
///
/// **One resolution path, and the assertion is on the side effect rather
/// than on the answer.** Two `Loaded` answers would look alike whether or
/// not the second one re-opened the library, and so would two answers
/// holding the same `Rc`, because a non-replacing hold hands the first one
/// back; the attempt count is what says the `dlopen` and the package read
/// happened once.
#[test]
fn a_library_named_twice_is_opened_once() {
    let mut interp = interp_that_can_see_the_build_libraries();
    let LibraryLoad::Loaded(first) = interp.resolve_library(b"external_routines") else {
        panic!("libexternal_routines.so did not load from the worktree's build directory");
    };
    let LibraryLoad::Loaded(second) = interp.resolve_library(b"external_routines") else {
        panic!("the second resolve did not load");
    };
    assert_eq!(
        interp.library_open_attempts, 1,
        "the same name was opened twice"
    );
    assert!(Rc::ptr_eq(&first, &second));

    // The control that says the count sees an attempt at all: a name
    // nothing is held for is looked for every time it is asked, whether or
    // not anything loads.
    assert!(matches!(
        interp.resolve_library(b"zorkolib"),
        LibraryLoad::Missing
    ));
    assert!(matches!(
        interp.resolve_library(b"zorkolib"),
        LibraryLoad::Missing
    ));
    assert_eq!(interp.library_open_attempts, 3);
}

/// The search directories come from the interpreter's own environment,
/// which is what makes the name reachable at all: without the variable the
/// same name answers nothing.
#[test]
fn the_search_path_is_what_makes_the_name_resolve() {
    if !crate::test_process::alone(
        "dispatch::library::tests::the_search_path_is_what_makes_the_name_resolve",
    ) {
        return;
    }
    let mut bare = Interp::new();
    bare.adopt_environment(Vec::new());
    assert!(
        matches!(
            bare.resolve_library(b"external_routines"),
            LibraryLoad::Missing
        ),
        "libexternal_routines.so is on the process loader's own path, so the test above \
         is not reading the directory it supplies"
    );
    let mut seeing = interp_that_can_see_the_build_libraries();
    assert!(matches!(
        seeing.resolve_library(b"external_routines"),
        LibraryLoad::Loaded(_)
    ));
}

/// The search is the one the interpreter started with: a directory written
/// into its `LD_LIBRARY_PATH` afterwards, as `VALUE(..., 'ENVIRONMENT')`
/// writes it, is not searched. The control is the same directory handed in
/// at the start.
#[test]
fn a_search_directory_written_after_the_start_is_not_searched() {
    if !crate::test_process::alone(
        "dispatch::library::tests::a_search_directory_written_after_the_start_is_not_searched",
    ) {
        return;
    }
    let directory = worktree_library_directory()
        .into_os_string()
        .into_encoded_bytes();
    let mut late = Interp::new();
    late.adopt_environment(Vec::new());
    late.env_set(b"LD_LIBRARY_PATH", Some(directory));
    assert!(matches!(
        late.resolve_library(b"external_routines"),
        LibraryLoad::Missing
    ));
    let mut early = interp_that_can_see_the_build_libraries();
    assert!(matches!(
        early.resolve_library(b"external_routines"),
        LibraryLoad::Loaded(_)
    ));
}

/// A name that resolved to nothing is not held, so the next ask opens again: a
/// failed library load is removed from the registry.
#[test]
fn a_name_that_resolves_to_nothing_is_not_held() {
    let mut interp = Interp::new();
    assert!(matches!(
        interp.settle_library(b"zorkolib", Ok(None)),
        LibraryLoad::Missing
    ));
    assert!(interp.libraries.get(b"zorkolib").is_none());
}

/// A library whose version check refused raises on the ask that opened it
/// and is held, so every later ask answers it loaded without opening
/// anything: measured on the oracle with a forged package entry asking
/// for 6.0.0, `loadLibrary` is 98.982 and then `1`, and a method of the
/// library binds and runs afterwards.
#[test]
fn a_version_refused_library_raises_once_and_is_held() {
    let mut interp = Interp::new();
    let refused = correxxt_api::load::Refused {
        failure: correxxt_api::load::Failure::LibraryVersion("forgever".to_owned()),
        library: Box::new(open_rxregexp()),
    };
    assert!(matches!(
        interp.settle_library(b"forgever", Err(refused)),
        LibraryLoad::Version
    ));
    // No `forgever` is on any search path, so an ask that opened again
    // would answer `Missing`.
    let LibraryLoad::Loaded(held) = interp.resolve_library(b"forgever") else {
        panic!("the refused library was not held");
    };
    assert!(held.method(b"RegExp_Parse").is_some());
    assert_eq!(
        interp.library_open_attempts, 0,
        "the held library was opened again"
    );
}

/// **The end-to-end witness answers the same under a collection at every
/// allocation as it does under none.** The stress harness also reads
/// `differential.txt` and compares plain and stressed outcomes. This focused test additionally pins the expected stdout.
///
/// **What it does not say**, measured: with `Activity::object_roots`
/// dropping `native_handles` entirely this still passes, because the
/// receiver is rooted by the send's own temps and `Host::new_pointer`
/// pushes what it mints as a temp before handing it back. Whether the
/// frame's own rooting is live is
/// `a_native_activations_local_references_are_roots_only_while_it_lives`,
/// which does fail under that edit.
#[test]
fn a_library_call_answers_the_same_under_a_collection_at_every_allocation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/lang/library_method_external_rust.rex");
    let text = std::fs::read(&path).expect("the corpus witness is readable");
    let invocation = || {
        crate::Invocation::none().with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            worktree_library_directory()
                .into_os_string()
                .into_encoded_bytes(),
        )])
    };
    let name = path.to_string_lossy().into_owned();

    let plain = crate::run_program(&name, text.clone(), invocation());
    // The value the comparison rests on, so that two identical failures
    // cannot pass for agreement.
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "parse 0\npos 3\nmatch 1\nlastpos 3\nreparse 0\nmatch 1\nminimal 0\nfind 3\nfindpos 5\n"
    );

    let swept = crate::run_program_collect_every_alloc(&name, text, invocation());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
}

/// **The routine half answers the same under a collection at every
/// allocation as under none**: a merged and a loaded routine, a double
/// the extension builds, an argument refused after its string conversion,
/// and a `loadExternalMethod` answer a class defines. The stdout is the
/// oracle's, measured.
#[test]
fn a_library_routine_answers_the_same_under_a_collection_at_every_allocation() {
    let text = b"say 'merged' RxCalcSqrt(2) RxCalcPower(10, 10) RxCalcSqrt('nan')\n\
        signal on syntax\n\
        say RxCalcSqrt(.object~new)\n\
        syntax:\n\
        say 'refused' condition('O')~code\n\
        r = .Routine~loadExternalRoutine('r', 'LIBRARY rxmath RxCalcPi')\n\
        say 'loaded' r~call(12) r~callWith(.array~of(3))\n\
        say 'found' .context~package~findRoutine('RXCALCSQRT')~call(81)\n\
        .K~define('DOES', .Method~loadExternalMethod('m', 'LIBRARY rxregexp RegExp_Match'))\n\
        .K~define('INIT', .Method~loadExternalMethod('i', 'LIBRARY rxregexp RegExp_Init'))\n\
        say 'defined' .K~new('a*b')~does('aab')\n\
        ::requires 'rxmath' LIBRARY\n\
        ::class K\n"
        .to_vec();
    let invocation = || {
        crate::Invocation::none().with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            worktree_library_directory()
                .into_os_string()
                .into_encoded_bytes(),
        )])
    };
    let name = "/tmp/routine_stress.rex";

    let plain = crate::run_program(name, text.clone(), invocation());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "merged 1.41421356 1.00000000E+10 nan\nrefused 88.921\nloaded 3.14159265359 3.14\n\
         found 9\ndefined 1\n"
    );

    let swept = crate::run_program_collect_every_alloc(name, text, invocation());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// **The conversion rows answer the same under a collection at every
/// allocation as under none**: integers at their ends, a float, a double,
/// a logical, a `CSTRING` both ways, the `size_t` result, an array made by
/// conversion, a class, pointers, stems by object and by name, the special
/// arguments, and a refusal. The stdout is the oracle's, measured. It reads
/// a refusal's `code` and not its `message`: `signal on syntax`, `y = 1/0`,
/// then `say condition('O')~message` in the syntax handler panics in this
/// mode with no native call, at the assertion `collect_stress`'s L0 test
/// fails at.
#[test]
fn the_conversion_rows_answer_the_same_under_a_collection_at_every_allocation() {
    let text = b"t = .T~new\n\
        say 'int' t~int8(-128) t~uint64('18446744073709551615') t~int64('-9223372036854775808') t~size('1E19')\n\
        say 'num' t~float(1.1) t~double(2/3) t~logical(1) t~cstring('abc') t~version\n\
        say 'obj' t~array('abc')~items t~array(.list~of(1, 2))~items t~classarg(.string) t~object(t)~class\n\
        say 'ptr' t~pointerarg(t~pointervalue) t~nullpointerstring t~pointerstringarg(t~pointerstringvalue)\n\
        y.7 = 'seven'\n\
        say 'stem' TestStemArg('y')[7] t~stem(y.)[7]\n\
        drop qq.\n\
        say 'unset' TestStemArg('qq')~class symbol('QQ.')\n\
        al = t~arglist(1, , 3)\n\
        say 'special' al~size al~items (t~oself == t) t~scope t~super t~name TestNameArg() TestArglistArg(1, 2)~items\n\
        say 'rxmath ['MathLoadFuncs()']'\n\
        signal on syntax\n\
        say t~int8(128)\n\
        exit\n\
        syntax:\n\
        say 'refused' condition('O')~code\n\
        ::requires 'orxfunction' LIBRARY\n\
        ::requires 'rxmath' LIBRARY\n\
        ::class Base\n\
        ::class T subclass Base\n\
        ::method int8 external \"LIBRARY orxmethod TestInt8Arg\"\n\
        ::method uint64 external \"LIBRARY orxmethod TestUint64Arg\"\n\
        ::method int64 external \"LIBRARY orxmethod TestInt64Arg\"\n\
        ::method size external \"LIBRARY orxmethod TestSizeArg\"\n\
        ::method float external \"LIBRARY orxmethod TestFloatArg\"\n\
        ::method double external \"LIBRARY orxmethod TestDoubleArg\"\n\
        ::method logical external \"LIBRARY orxmethod TestLogicalArg\"\n\
        ::method cstring external \"LIBRARY orxmethod TestCstringArg\"\n\
        ::method version external \"LIBRARY orxmethod TestInterpreterVersion\"\n\
        ::method array external \"LIBRARY orxmethod TestArrayArg\"\n\
        ::method classarg external \"LIBRARY orxmethod TestClassArg\"\n\
        ::method object external \"LIBRARY orxmethod TestObjectArg\"\n\
        ::method pointervalue external \"LIBRARY orxmethod TestPointerValue\"\n\
        ::method pointerarg external \"LIBRARY orxmethod TestPointerArg\"\n\
        ::method pointerstringvalue external \"LIBRARY orxmethod TestPointerStringValue\"\n\
        ::method pointerstringarg external \"LIBRARY orxmethod TestPointerStringArg\"\n\
        ::method nullpointerstring external \"LIBRARY orxmethod TestNullPointerStringValue\"\n\
        ::method stem external \"LIBRARY orxmethod TestStemArg\"\n\
        ::method arglist external \"LIBRARY orxmethod TestArglistArg\"\n\
        ::method oself external \"LIBRARY orxmethod TestOSelfArg\"\n\
        ::method scope external \"LIBRARY orxmethod TestScopeArg\"\n\
        ::method super external \"LIBRARY orxmethod TestSuperArg\"\n\
        ::method name external \"LIBRARY orxmethod TestNameArg\"\n\
        "
    .to_vec();
    let invocation = || {
        crate::Invocation::none().with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            worktree_library_directory()
                .into_os_string()
                .into_encoded_bytes(),
        )])
    };
    let name = "/tmp/conversion_stress.rex";

    let plain = crate::run_program(name, text.clone(), invocation());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "int -128 18446744073709551615 -9223372036854775808 10000000000000000000\n\
         num 1.10000002 0.666666667 1 abc 328448\n\
         obj 1 2 The String class The T class\n\
         ptr 1 0x0 1\n\
         stem seven seven\n\
         unset The Stem class VAR\n\
         special 3 2 1 The T class The BASE class NAME TESTNAMEARG 2\n\
         rxmath []\n\
         refused 88.907\n"
    );

    let swept = crate::run_program_collect_every_alloc(name, text, invocation());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// A native method checks the fallback text for numeric and stem arguments.
#[test]
fn native_arguments_check_the_fallback_from_an_unusable_string_answer() {
    let outcome = crate::run_program(
        "/tmp/string_answer_nil_native.rex",
        include_bytes!("tests/string_answer_nil_native.rex").to_vec(),
        crate::Invocation::none().with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            worktree_library_directory()
                .into_os_string()
                .into_encoded_bytes(),
        )]),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "int 88.907\ndouble 88.921\nsize 88.907\nstem 93.969\ntostring a SN\n"
    );
    assert!(outcome.stderr.is_empty());
}

/// A native call's frame is reused by the next call with nothing of the
/// last one left in it: a handle the last call registered resolves to
/// nothing, and its arguments, argument array, name and condition are
/// gone.
#[test]
fn a_reused_native_frame_holds_nothing_of_the_call_before() {
    let mut interp = Interp::new();
    let object = interp.text(b"held by the first call");
    interp.push_native_frame(
        correxxt_core::ObjRef::NIL,
        correxxt_core::ObjRef::NIL,
        Some(object),
        b"FIRST",
        &[Some(object), None],
        None,
    );
    let handle = interp.native_frame_mut().locals.register(object);
    interp.native_frame_mut().argument_list = Some(object);
    interp.native_frame_mut().raised = Some(crate::Loud::library_procedure_gone().into());
    let popped = interp.pop_native_frame();
    assert!(popped.raised.is_some() && popped.method);

    interp.push_native_frame(
        correxxt_core::ObjRef::NIL,
        correxxt_core::ObjRef::NIL,
        None,
        b"SECOND",
        &[],
        None,
    );
    assert_eq!(
        interp.activity.native_spares.len(),
        0,
        "the spare frame was not reused"
    );
    let frame = interp.native_frame_mut();
    assert_eq!(frame.locals.resolve(handle), None);
    assert_eq!(frame.name, b"SECOND");
    assert!(frame.arguments.is_empty());
    assert_eq!(frame.argument_list, None);
    assert!(frame.raised.is_none());
    assert!(!frame.method);
    assert_eq!(frame.receiver, correxxt_core::ObjRef::NIL);
}

/// A name that has loaded keeps the library it loaded, which is what stops
/// a second write dropping the interpreter's own reference to it.
#[test]
fn a_held_library_is_not_replaced_by_a_later_answer() {
    let mut libraries = crate::Libraries::new();
    let (first, _) = libraries
        .hold(b"rxregexp", Box::new(open_rxregexp()))
        .unwrap_or_else(|_| panic!("nothing else loads it"));
    assert!(Rc::ptr_eq(
        &libraries
            .hold(b"rxregexp", Box::new(open_rxregexp()))
            .unwrap_or_else(|_| panic!("nothing else loads it"))
            .0,
        &first
    ));
    assert!(Rc::ptr_eq(
        libraries.get(b"rxregexp").expect("a library was held"),
        &first
    ));
    // The control that says the second library was refused rather than
    // never built: under a name nothing is held for it is taken.
    let (other, _) = libraries
        .hold(b"zorkolib", Box::new(open_rxregexp()))
        .unwrap_or_else(|_| panic!("nothing else loads it"));
    assert!(!Rc::ptr_eq(&other, &first));
    assert!(Rc::ptr_eq(
        libraries.get(b"zorkolib").expect("a library was held"),
        &other
    ));
}

/// A loaded library survives a collection and the finalizer sweep, which
/// is what an object still holding a `CSELF` at termination needs: its
/// `UNINIT` is an address inside the mapping.
#[test]
fn a_loaded_library_outlives_the_finaliser_sweep() {
    let mut interp = interp_that_can_see_the_build_libraries();
    let LibraryLoad::Loaded(library) = interp.resolve_library(b"rxregexp") else {
        panic!("librxregexp.so did not load from the worktree's build directory");
    };
    let watch = std::rc::Rc::downgrade(&library);
    drop(library);
    interp.collect_now();
    assert!(interp.run_termination_uninits().is_empty());
    assert!(
        watch.upgrade().is_some(),
        "the interpreter gave up its library across a collection and the sweep"
    );

    // The control, and what says the assertion above is about the
    // interpreter's hold rather than some other one: the interpreter is
    // the only holder, so the watch reports a release as soon as it goes.
    drop(interp);
    assert!(
        watch.upgrade().is_none(),
        "something outside the interpreter holds the library, so the watch \
         above cannot see a release"
    );
}

/// **A finalizer allocates**, and nothing about the sweep it runs in
/// forbids that: a collection only readies an object, and the sweep is
/// reached afterwards from `GC('force')` and from termination. The
/// allocating part of this witness is the Rexx subclass finalizer around
/// the native one, which sends and says; `RegExp_Uninit` itself allocates
/// nothing. The witness answers the same with a collection at every
/// allocation as with none.
#[test]
fn the_native_finaliser_answers_the_same_under_a_collection_at_every_allocation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/lang/library_uninit_collected_rust.rex");
    let text = std::fs::read(&path).expect("the corpus witness is readable");
    let invocation = || {
        crate::Invocation::none().with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            worktree_library_directory()
                .into_os_string()
                .into_encoded_bytes(),
        )])
    };
    let name = path.to_string_lossy().into_owned();

    let plain = crate::run_program(&name, text.clone(), invocation());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    // The oracle's own bytes, so that two identical failures cannot pass
    // for agreement: `sub after String` is `DropObjectVariable` reaching
    // the pool, which only the extension's own code writes.
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "live Pointer\nsub before Pointer\nsub after String\ndone\n"
    );

    let swept = crate::run_program_collect_every_alloc(&name, text, invocation());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// Which refusals are reported against the declaring package with no
/// line. Measured, oracle rc 163 and 168: 93.968 for a parameter code and
/// 88.909 for an argument with no string value name the package; 93.968
/// for a return word carrying `OPTIONAL` names the sending clause's line.
#[test]
fn a_refusal_before_the_call_is_lineless_and_one_after_it_is_not() {
    let mut interp = Interp::new();
    let mut lineless =
        |refused: Refused, packaged: bool| match interp.refusal(refused, packaged, true) {
            Failure::Raised(raised) => raised.delivery.lineless,
            _ => panic!("every condition-shaped refusal is a raise"),
        };
    assert!(lineless(Refused::MissingArgument { position: 1 }, true));
    assert!(lineless(Refused::NoStringValue { position: 1 }, true));
    assert!(lineless(Refused::TooManyArguments { expected: 0 }, true));
    assert!(lineless(Refused::Signature, true));
    assert!(!lineless(Refused::ResultSignature, true));
    // Measured, oracle rc 168: `RxCalcSqrt()` through a routine no
    // directive has bound is `Error 88 running <the caller> line 2`.
    assert!(!lineless(Refused::MissingArgument { position: 1 }, false));
    assert!(!lineless(Refused::TooManyArguments { expected: 2 }, false));
}

/// A signature refusal is 93.968 in a method and 40.918 in a routine.
/// Measured through a forged routine library, oracle rc 216: a routine
/// declaring `CSELF` is error 40.918 with no line where a directive bound it, and a result
/// word carrying the optional bit the same with the sending clause's line.
#[test]
fn a_signature_refusal_is_numbered_for_a_method_or_a_routine() {
    let mut interp = Interp::new();
    let mut numbered = |refused: Refused, method: bool| match interp.settle_native_call(
        Err(refused),
        super::Popped {
            raised: None,
            method,
            guard: crate::guards::CallGuard::Free,
            additional: None,
            result: None,
            rc: None,
            entries: None,
            object: None,
        },
        true,
        None,
    ) {
        Err(Failure::Raised(raised)) => (raised.number, raised.sub, raised.delivery.lineless),
        _ => panic!("a signature refusal is a raise"),
    };
    assert_eq!(numbered(Refused::Signature, true), (93, 968, true));
    assert_eq!(numbered(Refused::Signature, false), (40, 918, true));
    assert_eq!(numbered(Refused::ResultSignature, true), (93, 968, false));
    assert_eq!(numbered(Refused::ResultSignature, false), (40, 918, false));
}

/// A number past either end of a double's range converts to what
/// `strtod` answers without being written out digit by digit: measured,
/// oracle, `RxCalcSqrt('1E+999999999')` is `+infinity` and
/// `RxCalcSqrt('1E-999999999')` is `0` under a 1 GiB address-space cap.
#[test]
fn a_double_argument_is_read_from_its_digits_and_exponent() {
    let read = |text: &str| double_of(&Number::parse(text).expect("a Rexx number"));
    assert_eq!(read("1E+999999999"), f64::INFINITY);
    assert_eq!(read("-9.99E+999999999"), f64::NEG_INFINITY);
    assert_eq!(read("1E-999999999"), 0.0);
    assert_eq!(read("4.9E-324"), 4.9e-324);
    assert_eq!(read("1.7976931348623157E+308"), f64::MAX);
    assert_eq!(
        read("123456789012345678901234567890E-10"),
        1.2345678901234567e19
    );
    assert_eq!(read("0.000000000000000000000000000000000000001"), 1e-39);
    assert_eq!(read("2.25"), 2.25);
    assert_eq!(read("-16"), -16.0);
    let written = double_literal(&Number::parse("1E+999999999").expect("a Rexx number"));
    assert_eq!(written, "1E+999999999");
}

/// `%g`'s two styles and its trailing zeros, against what glibc prints.
#[test]
fn percent_g_prints_what_c_prints() {
    assert_eq!(percent_g(4.0, 11), "4");
    assert_eq!(percent_g(2f64.sqrt(), 11), "1.4142135624");
    assert_eq!(percent_g(1e10, 11), "10000000000");
    assert_eq!(percent_g(1e10, 5), "1e10");
    assert_eq!(percent_g(1e-5, 11), "1e-5");
    assert_eq!(percent_g(1e-4, 11), "0.0001");
    assert_eq!(percent_g(-2.5, 3), "-2.5");
    assert_eq!(percent_g(9.99, 2), "10");
    assert_eq!(percent_g(0.0, 11), "0");
}

/// Measured on the oracle through `rxmath`, which hands its precision
/// straight to `DoubleToObjectWithPrecision`.
#[test]
fn a_double_renders_as_the_oracle_renders_it() {
    let rendered = |value: f64, precision: usize| {
        String::from_utf8(double_text(value, precision)).expect("ASCII")
    };
    assert_eq!(rendered(4.0, 9), "4");
    assert_eq!(rendered(2f64.sqrt(), 9), "1.41421356");
    assert_eq!(rendered(2f64.sqrt(), 3), "1.41");
    assert_eq!(rendered(2f64.sqrt(), 16), "1.414213562373095");
    assert_eq!(rendered(1e10, 9), "1.00000000E+10");
    assert_eq!(rendered(1e10, 3), "1E+10");
    assert_eq!(rendered(1e9, 9), "1.00000000E+9");
    assert_eq!(rendered(1e8, 9), "100000000");
    assert_eq!(rendered(1e-5, 9), "0.00001");
    assert_eq!(rendered(9.99, 2), "10");
    assert_eq!(rendered(123_456_789.0, 5), "1.2346E+8");
    assert_eq!(rendered(f64::NAN, 9), "nan");
    assert_eq!(rendered(f64::INFINITY, 9), "+infinity");
    assert_eq!(rendered(0.0, 9), "0");
}

/// The spellings that name no variable, beside
/// `CSELF` and `!POS`, which `rxregexp` really writes.
#[test]
fn a_pool_name_is_upcased_and_a_compound_one_is_refused() {
    assert_eq!(pool_variable_name(b"CSELF").as_deref(), Some(&b"CSELF"[..]));
    assert_eq!(pool_variable_name(b"!POS").as_deref(), Some(&b"!POS"[..]));
    assert_eq!(pool_variable_name(b"cself").as_deref(), Some(&b"CSELF"[..]));
    assert_eq!(pool_variable_name(b""), None);
    assert_eq!(pool_variable_name(b"a.b"), None);
    assert_eq!(pool_variable_name(b"st."), Some(b"ST.".to_vec()));
    assert_eq!(pool_variable_name(b"."), None);
    assert_eq!(pool_variable_name(b"st.q"), None);
    assert_eq!(pool_variable_name(b"1x"), None);
}

/// The names whose use takes the guard lock, as the oracle answers for each:
/// those a variable can have, and environment symbols.
// spec: native.calls.guard.names
#[test]
fn only_a_symbol_takes_the_guard_lock() {
    let longest = [b'V'; 250];
    let too_long = [b'V'; 251];
    let taken = [
        "V", "v", "V1", "!V", "_", "?", "E", "V.", "v.", ".V", ".v", ".nil", "..", "...", ".V.",
        ".V.W", "..1", ".1.", ".1.2", ".1V", ".1E.", ".1E5V", ".EV", ".EE",
    ];
    let free = [
        "", "1", "1X", "1E5", "1E+5", "1E5V", "V.W", "V..", "V.1", ".", ".1", ".12", ".E", ".e",
        ".E1", ".1E", ".1E5", ".1E+5", ".1e5", " V", "V ", "V W", "a-b", "V+1", "+1", "V$", "$V",
        "V. ", ". ", ".-", ".$", "\u{fc}", "V\u{fc}", ".\u{fc}", "V\t",
    ];
    for name in taken.map(str::as_bytes).into_iter().chain([&longest[..]]) {
        assert!(name_takes_guard(name), "{}", name.escape_ascii());
    }
    for name in free.map(str::as_bytes).into_iter().chain([&too_long[..]]) {
        assert!(!name_takes_guard(name), "{}", name.escape_ascii());
        assert_eq!(pool_variable_name(name), None, "{}", name.escape_ascii());
    }
}

/// The cases [`unloaders_run_in_the_order_of_the_oracle`] reads.
const UNLOAD_ORDER_CASES: &str = "tests/unload_order_cases";

/// The order an interpreter holds its libraries in for termination after the
/// loads in `input`, one name per line. Every name is the same shared object.
fn unload_order(input: &str) -> String {
    let mut interp = Interp::new();
    for line in input.lines() {
        assert!(matches!(
            interp.settle_library(line.as_bytes(), Ok(Some(open_rxregexp()))),
            LibraryLoad::Loaded(_)
        ));
    }
    let order: Vec<String> = interp
        .libraries
        .end()
        .expect("the only live instance ends last")
        .next()
        .into_iter()
        .map(|(name, _)| String::from_utf8(name).expect("a case's names are ASCII"))
        .collect();
    format!("{}\n", order.join(" "))
}

#[test]
fn unloaders_run_in_the_order_of_the_oracle() {
    let _round = crate::libraries::round_gate::exclusive();
    let mut cases = 0;
    datadriven::walk(UNLOAD_ORDER_CASES, |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "loads",
                "unknown directive {:?}",
                case.directive
            );
            unload_order(&case.input)
        });
    });
    assert!(cases > 0, "{UNLOAD_ORDER_CASES} ran no case");
}

thread_local! {
    /// Which recording hook ran, in order, and whether it was handed a
    /// thread context.
    static HOOKS_RAN: std::cell::RefCell<Vec<(&'static str, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

extern "C-unwind" fn recording_loader(thread: *mut correxxt_api::layout::RexxThreadContext_) {
    HOOKS_RAN.with(|ran| ran.borrow_mut().push(("loader", !thread.is_null())));
}

extern "C-unwind" fn recording_unloader(thread: *mut correxxt_api::layout::RexxThreadContext_) {
    HOOKS_RAN.with(|ran| ran.borrow_mut().push(("unloader", !thread.is_null())));
}

/// **The interpreter runs a library's loader when the library loads and its
/// unloader when it terminates**, each handed a thread context, through the
/// same paths an opened shared object takes. No library this tree may load
/// declares a hook that does anything observable, so the entry is in memory.
#[test]
fn a_loaded_librarys_loader_and_unloader_run() {
    let _round = crate::libraries::round_gate::exclusive();
    HOOKS_RAN.with(|ran| ran.borrow_mut().clear());
    let mut interp = Interp::new();
    let library = correxxt_api::load::hooks_only(Some(recording_loader), Some(recording_unloader));
    assert!(matches!(
        interp.settle_library(b"hooked", Ok(Some(library))),
        LibraryLoad::Loaded(_)
    ));
    assert_eq!(
        HOOKS_RAN.with(|ran| ran.borrow().clone()),
        vec![("loader", true)],
        "loading ran no loader"
    );
    assert!(interp.terminate().is_empty());
    assert_eq!(
        HOOKS_RAN.with(|ran| ran.borrow().clone()),
        vec![("loader", true), ("unloader", true)],
        "terminating ran no unloader"
    );
    let LibraryLoad::Loaded(held) = interp.resolve_library(b"hooked") else {
        panic!("the library is held");
    };
    assert!(!held.is_open(), "terminating left the library open");
}

/// Which of [`program_loader`] and [`program_unloader`] ran, in order, on
/// whichever thread ran them.
#[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
static PROGRAM_HOOKS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

extern "C-unwind" fn program_loader(_thread: *mut correxxt_api::layout::RexxThreadContext_) {
    PROGRAM_HOOKS.lock().expect("unpoisoned").push("loader");
}

extern "C-unwind" fn program_unloader(_thread: *mut correxxt_api::layout::RexxThreadContext_) {
    PROGRAM_HOOKS.lock().expect("unpoisoned").push("unloader");
}

/// How many times [`a_programs_end_runs_its_librarys_unloader`]'s run
/// vacated the baton, counted on its interpreter thread.
static PROGRAM_VACATES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// **A program's end runs the unloader of a library it required**, through
/// the whole run, not only through [`Interp::terminate`]. Each hook runs with
/// the baton vacated, as an external call does, and the program makes no
/// other native call, so the run vacates it twice.
#[test]
fn a_programs_end_runs_its_librarys_unloader() {
    let _round = crate::libraries::round_gate::exclusive();
    PROGRAM_HOOKS.lock().expect("unpoisoned").clear();
    let outcome = crate::on_interpreter_thread(|| {
        crate::install::offer_library(b"hooked", || {
            correxxt_api::load::hooks_only(Some(program_loader), Some(program_unloader))
        });
        let outcome = crate::execute(
            "hooked.rex",
            b"say 'main'\n::requires 'hooked' LIBRARY\n".to_vec(),
            false,
            crate::Invocation::none(),
        );
        PROGRAM_VACATES.store(
            crate::scheduler::vacates(),
            std::sync::atomic::Ordering::SeqCst,
        );
        (outcome, None)
    });
    assert_eq!(
        (
            outcome.exit_code,
            String::from_utf8_lossy(&outcome.stdout).into_owned()
        ),
        (0, "main\n".to_owned()),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        *PROGRAM_HOOKS.lock().expect("unpoisoned"),
        vec!["loader", "unloader"]
    );
    assert_eq!(PROGRAM_VACATES.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// A library termination left open is closed when the interpreter's
/// libraries go, whoever else still holds it.
#[test]
fn dropping_the_libraries_closes_what_termination_left_open() {
    let _round = crate::libraries::round_gate::exclusive();
    let mut libraries = crate::Libraries::new();
    let (held, _) = libraries
        .hold(
            b"hooked",
            Box::new(correxxt_api::load::hooks_only(None, None)),
        )
        .unwrap_or_else(|_| panic!("nothing else loads it"));
    assert!(held.is_open());
    drop(libraries);
    assert!(!held.is_open(), "dropping the libraries left one open");
}

/// **A kept `CSTRING` lasts as long as its object**: a collection keeps the
/// copy of a string a global reference holds, at the same address and bytes,
/// and drops the copy of one nothing holds.
#[test]
fn a_kept_c_string_lives_and_dies_with_its_string() {
    use correxxt_api::values::Host;
    let mut interp = Interp::new();
    let held = interp.text(b"a string held by a global reference");
    interp.global_references.register(held);
    let loose = interp.text(b"a string nothing holds any longer");
    let kept = interp.kept_c_string(held, b"a string held by a global reference");
    interp.kept_c_string(loose, b"a string nothing holds any longer");
    assert_eq!(interp.kept_strings.len(), 2);
    interp.collect_now();
    assert_eq!(interp.kept_strings.len(), 1);
    assert_eq!(
        interp.kept_c_string(held, b"not read again"),
        kept,
        "the held string's copy moved or was made again"
    );
    let bytes = interp.kept_strings.get(&held).expect("kept");
    assert_eq!(&bytes[..], b"a string held by a global reference\0");
}

/// **A handle-carried value's kept `CSTRING` outlives the calls that asked
/// for it until the next collection**, which drops it unless a call in
/// flight or a global reference still holds the value.
#[test]
fn a_handle_carried_values_copy_lasts_until_a_collection() {
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let loose = ObjRef::small_int(41).expect("a small integer");
    let held = ObjRef::small_int(42).expect("a small integer");
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    interp.kept_c_string(loose, b"41");
    interp.kept_c_string(held, b"42");
    interp.global_references.register(held);
    interp.collect_now();
    assert!(
        interp.kept_strings.contains_key(&loose),
        "a collection during the call dropped the copy it still uses"
    );
    interp.pop_native_frame();
    assert!(
        interp.kept_strings.contains_key(&loose),
        "the call's end dropped the copy"
    );
    interp.collect_now();
    assert!(!interp.kept_strings.contains_key(&loose));
    assert!(interp.kept_strings.contains_key(&held));
}

/// **A released local reference stops rooting its object while the call
/// runs**, the others staying rooted, and resolves only until a collection
/// takes the object.
#[test]
fn a_released_local_reference_is_collectable_inside_its_call() {
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let fresh = |interp: &mut Interp| {
        interp.heap.alloc(correxxt_core::Body::Array {
            slots: Vec::new().into(),
            dimensions: None,
        })
    };
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    let (released, held) = (fresh(&mut interp), fresh(&mut interp));
    let (released_handle, held_handle) =
        (interp.register_local(released), interp.register_local(held));
    interp.release_local(released_handle);
    assert_eq!(Host::resolve(&mut *interp, released_handle), Some(released));
    interp.collect_now();
    assert!(
        interp.heap.peek(released).is_none(),
        "the released object lived"
    );
    assert!(
        interp.heap.peek(held).is_some(),
        "the held object was collected"
    );
    assert_eq!(Host::resolve(&mut *interp, released_handle), None);
    assert_eq!(Host::resolve(&mut *interp, held_handle), Some(held));
    interp.pop_native_frame();
}

/// **A released global reference stops holding its object**, the others
/// staying held, and resolves only until a collection takes the object.
#[test]
fn a_released_global_reference_is_collectable() {
    use correxxt_api::callbacks::Surface;
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let fresh = |interp: &mut Interp| {
        interp.heap.alloc(correxxt_core::Body::Array {
            slots: Vec::new().into(),
            dimensions: None,
        })
    };
    let (released, held) = (fresh(&mut interp), fresh(&mut interp));
    let released_handle = interp.global_references.register(released);
    let held_handle = interp.global_references.register(held);
    Surface::release_global_reference(&mut *interp, released_handle);
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    assert_eq!(Host::resolve(&mut *interp, released_handle), Some(released));
    interp.collect_now();
    assert!(
        interp.heap.peek(released).is_none(),
        "the released object lived"
    );
    assert!(
        interp.heap.peek(held).is_some(),
        "the held object was collected"
    );
    assert_eq!(Host::resolve(&mut *interp, released_handle), None);
    assert_eq!(Host::resolve(&mut *interp, held_handle), Some(held));
    interp.pop_native_frame();
}

/// **A global reference requested twice stays held until it is released
/// twice**: each `RequestGlobalReference` adds a hold and each
/// `ReleaseGlobalReference` drops one, so one release leaves the object
/// held through a collection and the second lets a collection take it.
#[test]
fn a_global_reference_requested_twice_is_held_until_released_twice() {
    use correxxt_api::callbacks::Surface;
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let object = interp.heap.alloc(correxxt_core::Body::Array {
        slots: Vec::new().into(),
        dimensions: None,
    });
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    let handle = interp.register_local(object);
    Surface::global_reference(&mut *interp, object);
    Surface::global_reference(&mut *interp, object);
    interp.pop_native_frame();
    Surface::release_global_reference(&mut *interp, handle);
    interp.collect_now();
    assert!(
        interp.heap.peek(object).is_some(),
        "one release dropped both requests' holds"
    );
    Surface::release_global_reference(&mut *interp, handle);
    interp.collect_now();
    assert!(
        interp.heap.peek(object).is_none(),
        "the object outlived its last release"
    );
}

/// **Registering an object the call pushed as a temporary pops it**, so the
/// call's `locals` alone root it, and leaves one pushed before the call.
#[test]
fn registering_a_local_pops_only_the_calls_own_temporary() {
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let fresh = |interp: &mut Interp| {
        interp.heap.alloc(correxxt_core::Body::Array {
            slots: Vec::new().into(),
            dimensions: None,
        })
    };
    let before = fresh(&mut interp);
    interp.roots.activity_mut().push_temp(before);
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    let floor = interp.roots.activity().temps_len();
    let during = fresh(&mut interp);
    interp.roots.activity_mut().push_temp(during);
    interp.register_local(during);
    assert_eq!(interp.roots.activity().temps_len(), floor);
    interp.register_local(before);
    assert_eq!(interp.roots.activity().temps_len(), floor);
    interp.pop_native_frame();
    interp.collect_now();
    assert!(
        interp.heap.peek(during).is_none(),
        "a temporary kept the call's object"
    );
    assert!(
        interp.heap.peek(before).is_some(),
        "the caller's temporary was popped"
    );
}

/// **A buffer's storage moved out from under a call lives until that call
/// ends**, and a second call holding it keeps it past the first's end.
#[test]
fn a_lent_buffers_old_storage_lives_until_its_last_call_ends() {
    use correxxt_api::callbacks::Surface;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let buffer = interp.new_mutable_buffer(16).expect("a buffer");
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    interp.mutable_buffer(buffer).expect("a buffer");
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    interp.mutable_buffer(buffer).expect("a buffer");
    interp.mutable_buffer(buffer).expect("a buffer");
    let retired = |interp: &mut Interp| interp.buffer(buffer).expect("a buffer").bytes.retired();
    interp
        .buffer_mut(buffer)
        .expect("a buffer")
        .bytes
        .extend_from_slice(&[0; 4096]);
    assert_eq!(retired(&mut interp), 1);
    interp.pop_native_frame();
    assert_eq!(
        retired(&mut interp),
        1,
        "the inner call's end freed the outer's"
    );
    interp.pop_native_frame();
    assert_eq!(retired(&mut interp), 0);
}

/// **An abandoned call keeps what its frame holds until its completion is
/// drained**: the buffer it lent stays rooted and its moved-out storage
/// stays, as does its kept string's holder.
#[test]
fn an_abandoned_calls_frame_holds_until_its_completion() {
    use correxxt_api::callbacks::Surface;
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let buffer = interp.new_mutable_buffer(16).expect("a buffer");
    let carried = ObjRef::small_int(7).expect("a small integer");
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    interp.mutable_buffer(buffer).expect("a buffer");
    interp.kept_c_string(carried, b"7").expect("a copy");
    let token = interp.native_token();
    interp.activity.native_call = Some(Box::new(super::NativeInFlight {
        method: None,
        call: None,
        frame: token,
        pending: None,
        stage: super::Stage::Left,
        park: None,
    }));
    interp
        .buffer_mut(buffer)
        .expect("a buffer")
        .bytes
        .extend_from_slice(&[0; 4096]);
    let retired = |interp: &mut Interp| interp.buffer(buffer).expect("a buffer").bytes.retired();
    let rooted = |interp: &Interp| {
        let mut roots = Vec::new();
        interp.object_roots(&mut roots);
        roots.contains(&buffer)
    };
    interp.abandon_native_call();
    assert!(interp.activity.native_handles.is_empty());
    assert_eq!(
        retired(&mut interp),
        1,
        "the abandon freed the lent storage"
    );
    assert!(rooted(&interp), "the abandon unrooted the lent buffer");
    assert_eq!(interp.kept_holders.get(&carried), Some(&1));
    interp.end_abandoned_call(token);
    assert_eq!(retired(&mut interp), 0);
    assert!(!rooted(&interp));
    assert_eq!(interp.kept_holders.get(&carried), None);
}

/// **An abandoned call that waits for its method's lock gives up its place in
/// the lock's queue**, or the lock, where it has been granted since.
#[test]
fn an_abandoned_call_gives_up_its_guard_lock() {
    use crate::guards::{CallGuard, GuardKey};
    use correxxt_api::values::GuardReserve;
    use correxxt_core::ObjRef;
    for granted in [false, true] {
        let mut interp = Interp::new();
        let key = GuardKey {
            object: interp.text(b"the receiver of the method"),
            scope: ObjRef::NIL,
        };
        let owner = crate::scheduler::NOBODY;
        interp.guards_go_live(None);
        interp.activities.guards.try_reserve(key, owner, None);
        interp.push_native_frame(key.object, key.scope, Some(key.object), b"M", &[], None);
        interp.native_frame_mut().guard = CallGuard::OnUse;
        let GuardReserve::Wait(waits) = interp.reserve_call_guard(Some(b"X"), true) else {
            panic!("the call did not wait");
        };
        assert_eq!(interp.activities.guards.queued(key).count(), 1);
        if granted {
            interp.release_guard(key);
            assert_eq!(
                interp.activities.guards.owner(key),
                Some(interp.running_activity())
            );
        }
        interp.activity.native_call = Some(Box::new(super::NativeInFlight {
            method: None,
            call: None,
            frame: interp.native_token(),
            pending: None,
            stage: super::Stage::Left,
            park: None,
        }));
        interp.abandon_native_call();
        assert_eq!(interp.activities.guards.queued(key).count(), 0);
        assert_eq!(
            interp.activities.guards.owner(key),
            (!granted).then_some(owner)
        );
        assert!(waits.ended(), "the call's thread still waits");
    }
}

/// **An abandoned call's thrown condition leaves its objects to no other
/// condition**: the `RC` object `Throw` gave it and the `DESCRIPTION` and
/// `RC` objects of a condition thrown through a message it sent are dropped
/// with the condition, not left pending for the next condition object built
/// (`r[native.calls.throw.names]`).
#[test]
fn an_abandoned_calls_thrown_objects_reach_no_other_condition() {
    use correxxt_core::ObjRef;
    for levels in [false, true] {
        let mut interp = Interp::new();
        let rc = interp.text(b"the RC");
        let description = interp.text(b"the description");
        interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        let mut raised = crate::Raised::condition("ERROR".into());
        raised.delivery.marks.set_thrown(true);
        let held = match levels {
            false => None,
            true => {
                let mut held = interp.take_failure_levels();
                held.hold_thrown_objects([Some(description), Some(rc), None]);
                Some(held)
            }
        };
        let frame = interp.native_frame_mut();
        frame.raised = Some(raised.into());
        frame.rc = (!levels).then_some(rc);
        frame.levels = held;
        let token = interp.native_token();
        interp.activity.native_call = Some(Box::new(super::NativeInFlight {
            method: None,
            call: None,
            frame: token,
            pending: None,
            stage: super::Stage::Left,
            park: None,
        }));
        interp.abandon_native_call();
        assert_eq!(
            (
                interp.activity.pending_rc,
                interp.activity.pending_description
            ),
            (None, None),
            "levels {levels}: the abandon left the thrown objects pending"
        );
        interp.end_abandoned_call(token);
    }
}

/// **A popped call's `RC` object is pending only once a thrown condition is
/// raised**: popping the frame leaves nothing pending, which a caller that
/// raises something else in its place relies on, and raising a thrown
/// condition hands the object on (`r[native.calls.throw.names]`). A raised
/// condition that is not thrown keeps it on the popped frame, for the trap
/// that takes it, so that an untrapped one leaves it to no other condition
/// (`r[native.calls.condition-object]`).
#[test]
fn a_popped_rc_object_is_pending_only_once_raised() {
    use correxxt_core::ObjRef;
    for thrown in [true, false] {
        let mut interp = Interp::new();
        let rc = interp.text(b"the RC");
        interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        let mut raised = crate::Raised::condition("ERROR".into());
        raised.delivery.marks.set_thrown(thrown);
        let frame = interp.native_frame_mut();
        frame.raised = Some(raised.into());
        frame.rc = Some(rc);
        let mut popped = interp.pop_native_frame();
        assert_eq!(
            interp.activity.pending_rc, None,
            "thrown {thrown}: the pop left the RC pending"
        );
        assert!(popped.raise(&mut interp).is_some());
        let (pending, kept) = match thrown {
            true => (Some(rc), None),
            false => (None, Some(rc)),
        };
        assert_eq!(
            (interp.activity.pending_rc, popped.rc),
            (pending, kept),
            "thrown {thrown}"
        );
    }
}

/// **Copies of handle-carried values stay bounded without a collection**:
/// calls that each ask for a new one, and allocate nothing, leave at most
/// the prune's bound behind.
#[test]
fn handle_carried_copies_are_pruned_without_a_collection() {
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let collections = interp.heap.collections_performed();
    for value in 0..20_000 {
        let object = ObjRef::small_int(value).expect("a small integer");
        interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        interp.kept_c_string(object, value.to_string().as_bytes());
        interp.pop_native_frame();
    }
    assert_eq!(interp.heap.collections_performed(), collections);
    assert!(
        interp.kept_strings.len() <= 4097,
        "{}",
        interp.kept_strings.len()
    );
}

/// **A handler a library registers answers commands to its environment until
/// the first library closes**, which empties the table: nothing ties a
/// handler's code to the library that registered it.
#[test]
fn a_registered_handler_answers_until_a_library_closes() {
    let _round = crate::libraries::round_gate::exclusive();
    let mut interp = Interp::new();
    assert!(matches!(
        interp.settle_library(
            b"registering",
            Ok(Some(correxxt_api::load::registering_library()))
        ),
        LibraryLoad::Loaded(_)
    ));
    let Ok(crate::command::Commanded::Done(outcome)) =
        interp.run_command(b"Tested", b"a command", None)
    else {
        panic!("the handler answers");
    };
    let answered = outcome.supplied.map(|supplied| supplied.text);
    assert_eq!(answered.as_deref(), Some(b"a command".as_slice()));
    assert!(interp.terminate().is_empty());
    assert!(
        interp.command_handlers.is_empty(),
        "closing a library left a handler registered"
    );
}

#[test]
fn unstarted_native_failure_releases_kept_objects_and_lent_storage() {
    use correxxt_api::callbacks::Surface;
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    for failed in [false, true] {
        let mut interp = Interp::new();
        let buffer = interp.new_mutable_buffer(16).expect("a buffer");
        let carried = ObjRef::small_int(7).expect("small integer");
        interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        interp.mutable_buffer(buffer).expect("buffer");
        interp.kept_c_string(carried, b"7").expect("copy");
        let token = interp.native_token();
        interp.activity.native_call = Some(Box::new(super::NativeInFlight {
            method: None,
            call: None,
            frame: token,
            pending: None,
            stage: if failed {
                super::Stage::SpawnFailed(
                    crate::Raised::syntax(48, 1, vec![b"ERROR CREATING THREAD".to_vec()]).into(),
                )
            } else {
                super::Stage::Prepared
            },
            park: None,
        }));
        interp
            .buffer_mut(buffer)
            .expect("buffer")
            .bytes
            .extend_from_slice(&[0; 4096]);
        assert_eq!(interp.buffer(buffer).expect("buffer").bytes.retired(), 1);
        interp.abandon_native_call();
        assert!(interp.activity.native_handles.is_empty());
        assert_eq!(interp.buffer(buffer).expect("buffer").bytes.retired(), 0);
        assert_eq!(interp.kept_holders.get(&carried), None);
        let mut roots = Vec::new();
        interp.object_roots(&mut roots);
        assert!(!roots.contains(&buffer));
        interp.collect_now();
    }
}

/// **A native `Buffer`'s bytes are charged to the collector's trigger** and
/// reported as held by the buffer's body.
#[test]
fn a_native_buffers_bytes_are_charged_and_held() {
    use correxxt_api::callbacks::Surface;
    use correxxt_core::HeldBytes;
    const N: usize = 1 << 20;
    let mut interp = Interp::new();
    let before = interp.heap.bytes_since();
    let buffer = interp.new_buffer(N).expect("a buffer");
    assert!(
        interp.heap.bytes_since() >= before + N,
        "the trigger's count rose by at least the buffer's size"
    );
    let held = interp.heap.get(buffer).expect("a buffer").body.held_bytes();
    assert!(
        held >= N,
        "held_bytes reports the buffer's {N} bytes, got {held}"
    );
}

/// A callback from a thread running no native call, through `context`, on a
/// thread of its own, which has posted its recall once this returns.
fn pending_callback(
    interp: &Interp,
    context: usize,
) -> std::thread::JoinHandle<correxxt_api::values::TakeFor> {
    use correxxt_api::values::Baton as _;
    let requester = super::Requester::new(&interp.baton, interp.timer.inbox());
    let inbox = interp.timer.inbox();
    let waiting = std::thread::spawn(move || requester.take_for(context));
    while !inbox.requests().pending(crate::timer::INBOX) {
        std::thread::yield_now();
    }
    waiting
}

/// **A callback whose recall is posted and waiting for the baton when the
/// interpreter ends is woken and refused** (`r[native.threads.end]`), in both
/// ways the end can find it: the interpreter terminates and is dropped with
/// the recall unserved, or it serves the recall after it terminated.
#[test]
fn a_pending_callback_at_end_is_refused() {
    use correxxt_api::values::TakeFor;
    let mut interp = Interp::new();
    let unserved = pending_callback(&interp, 1);
    assert!(interp.terminate().is_empty());
    drop(interp);
    assert_eq!(unserved.join().expect("no panic"), TakeFor::Refused);

    let mut interp = Interp::new();
    // A context `AttachThread` built, so that serving the recall as a live
    // interpreter's would file an attached activity for it.
    let context = interp
        .pending_attached_context()
        .expect("a live interpreter with a requester builds one");
    let served = pending_callback(&interp, context);
    assert!(interp.terminate().is_empty());
    interp.drain_completions(crate::scheduler::DrainAt::Stopped);
    assert_eq!(served.join().expect("no panic"), TakeFor::Refused);
    // The refused recall filed no attached activity: serving it as one of a
    // live interpreter would have.
    assert_eq!(interp.attached_count(), 0);
    // One posted after the end is refused without a wait.
    let late = pending_callback_unposted(&interp, 1);
    assert_eq!(late, TakeFor::Refused);
}

/// [`pending_callback`]'s callback made on this thread after the
/// interpreter has terminated, when nothing is posted.
fn pending_callback_unposted(interp: &Interp, context: usize) -> correxxt_api::values::TakeFor {
    use correxxt_api::values::Baton as _;
    let requester = super::Requester::new(&interp.baton, interp.timer.inbox());
    std::thread::scope(|scope| {
        scope
            .spawn(|| requester.take_for(context))
            .join()
            .expect("no panic")
    })
}

/// **A callback that arrives while another runs is held, and the held ones
/// are served first come, first served, once it has stopped running**
/// (`r[conc.locks.deviation.14]`). Three threads attached to
/// contexts of their own post their recalls one after another while the
/// running activity is marked as a callback that runs: draining serves none.
/// Once it no longer runs, one drain serves all three in the order they
/// arrived.
#[test]
fn callbacks_held_while_one_runs_are_served_in_arrival_order() {
    use correxxt_api::values::{Baton as _, TakeFor};
    let mut interp = Interp::new();
    interp.pretend_callback_runs(true);
    let served = std::sync::Arc::new(std::sync::Mutex::from(Vec::new()));
    let inbox = interp.timer.inbox();
    let mut threads = Vec::new();
    for arrival in 0..3 {
        let context = interp
            .pending_attached_context()
            .expect("a live interpreter with a requester builds one");
        let requester = super::Requester::new(&interp.baton, interp.timer.inbox());
        let served = std::sync::Arc::clone(&served);
        threads.push(std::thread::spawn(move || {
            let taken = requester.take_for(context);
            if taken == TakeFor::Taken {
                served.lock().expect("no panic").push(arrival);
                requester.release();
            }
            taken
        }));
        while !inbox.requests().pending(crate::timer::INBOX) {
            std::thread::yield_now();
        }
        interp.drain_completions(crate::scheduler::DrainAt::Stopped);
        assert_eq!(interp.activities.held.len(), arrival + 1);
    }
    assert!(served.lock().expect("no panic").is_empty());
    interp.pretend_callback_runs(false);
    interp.drain_completions(crate::scheduler::DrainAt::Stopped);
    for thread in threads {
        assert_eq!(thread.join().expect("no panic"), TakeFor::Taken);
    }
    assert_eq!(*served.lock().expect("no panic"), [0, 1, 2]);
    assert!(interp.activities.held.is_empty());
}

#[test]
fn interpreter_owned_directory_handles_resolve_after_their_first_callback() {
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;

    let mut interp = Interp::new();
    let local = interp.dot_variable(b".LOCAL").expect("the local directory");
    let environment = interp
        .dot_variable(b".ENVIRONMENT")
        .expect("the global directory");

    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    let local_handle = Host::register_local(&mut *interp, local);
    let environment_handle = Host::register_local(&mut *interp, environment);
    interp.pop_native_frame();

    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    assert_eq!(Host::resolve(&mut *interp, local_handle), Some(local));
    assert_eq!(
        Host::resolve(&mut *interp, environment_handle),
        Some(environment)
    );
    interp.pop_native_frame();
}

#[test]
fn a_native_receiver_handle_resolves_only_while_its_object_lives() {
    use correxxt_api::values::Host;
    use correxxt_core::{Body, ObjRef};

    let mut interp = Interp::new();
    let receiver = interp.heap.alloc(Body::Array {
        dimensions: None,
        slots: Vec::new().into(),
    });
    interp.roots.add_global("native receiver", receiver);
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, Some(receiver), b"", &[], None);
    let handle = Host::register_local(&mut *interp, receiver);
    interp.pop_native_frame();

    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    interp.collect_now();
    assert_eq!(Host::resolve(&mut *interp, handle), Some(receiver));
    interp.roots.remove_global("native receiver");
    interp.collect_now();
    assert_eq!(Host::resolve(&mut *interp, handle), None);
    interp.pop_native_frame();
}

/// **A heap object's handle names it from a later call only once it has been
/// lent.** The handle is minted with this interpreter's key, as a call would
/// mint it, for a live object no call has been handed: it resolves to
/// nothing until a call registers the object, and from then on resolves in
/// later calls too.
#[test]
fn a_handle_names_its_object_after_a_call_only_once_the_object_was_lent() {
    use correxxt_api::values::Host;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let object = interp.text(b"a string long enough to live on the heap");
    // Reserve the address a call would mint, without lending the object to
    // native code. On 32-bit targets every heap object needs a number.
    #[cfg(not(target_pointer_width = "64"))]
    assert_eq!(interp.handle_space.peek(object), None);
    let handle = std::ptr::without_provenance_mut(interp.handle_space.hold(object));
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    assert_eq!(
        Host::resolve(&mut *interp, handle),
        None,
        "a never-lent object resolved"
    );
    assert_eq!(Host::register_local(&mut *interp, object), handle);
    // Only the interpreter's real holds remain after this test reservation.
    interp.handle_space.unhold(object);
    interp.pop_native_frame();
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    assert_eq!(Host::resolve(&mut *interp, handle), Some(object));
    interp.pop_native_frame();
}

/// **A `Buffer` whose bytes can't be allocated fails the call** (`NewBuffer`
/// answers `NULLOBJECT`) and leaves the program running: one past what the
/// system can hold, and one past the heap limit.
#[test]
fn a_buffer_that_cant_be_allocated_fails_the_call() {
    use correxxt_api::callbacks::Surface;
    let mut interp = Interp::new();
    assert_eq!(interp.new_buffer(usize::MAX), None);
    interp.heap_limit = Some(1 << 20);
    assert_eq!(interp.new_buffer(2 << 20), None);
    assert!(
        interp.new_buffer(16).is_some(),
        "a small buffer still is made"
    );
}

/// **A `MutableBuffer` whose room can't be reserved fails the call**:
/// `NewMutableBuffer` answers `NULLOBJECT`, and `SetMutableBufferCapacity`
/// answers `NULL` and leaves the buffer's room, length and bytes as they were.
#[test]
fn mutable_buffer_room_that_cant_be_reserved_fails_the_call() {
    use correxxt_api::callbacks::Surface;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    assert_eq!(interp.new_mutable_buffer(usize::MAX), None);
    let buffer = interp.new_mutable_buffer(10).expect("a buffer");
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    interp
        .buffer_mut(buffer)
        .expect("a buffer")
        .bytes
        .extend_from_slice(b"hello");
    assert_eq!(interp.set_mutable_buffer_capacity(buffer, usize::MAX), None);
    let (_, length, capacity) = interp.mutable_buffer(buffer).expect("a buffer");
    assert_eq!((length, capacity), (5, 10));
    assert_eq!(
        &interp.buffer(buffer).expect("a buffer").bytes[..],
        b"hello"
    );
    interp.heap_limit = Some(1 << 20);
    assert_eq!(interp.new_mutable_buffer(2 << 20), None);
    assert_eq!(interp.set_mutable_buffer_capacity(buffer, 2 << 20), None);
    assert!(interp.set_mutable_buffer_capacity(buffer, 64).is_some());
    interp.pop_native_frame();
}

/// **Room the storage can't be grown to when the buffer is lent fails
/// `SetMutableBufferCapacity`** even where the capacity asked for is no more
/// than the buffer claims, as a copy's does before its storage is grown: the
/// call answers `NULL` rather than an address with less room behind it.
#[test]
fn a_claimed_capacity_the_storage_cant_reach_fails_the_call() {
    use correxxt_api::callbacks::Surface;
    use correxxt_core::ObjRef;
    let mut interp = Interp::new();
    let buffer = interp.new_mutable_buffer(16).expect("a buffer");
    // A capacity no storage can be grown to, held as the heap holds it.
    let state = interp.buffer_mut(buffer).expect("a buffer");
    let before = state.capacity;
    state.capacity = usize::MAX;
    interp.heap.rehold_body_bytes(before, usize::MAX);
    interp.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
    assert_eq!(interp.set_mutable_buffer_capacity(buffer, 32), None);
    let (_, _, capacity) = interp.mutable_buffer(buffer).expect("a buffer");
    assert!(capacity < 32, "the capacity fell to what the storage holds");
    interp.pop_native_frame();
}

/// Native-created executables share the retained immutable program, not the
/// interpreter's program or executable identity. Calling the surface is
/// essential: a direct call to `loaded::read` would pass even if NewRoutine
/// still parsed its buffer on every call.
#[test]
fn native_buffer_compilation_reuses_the_retained_program() {
    if !crate::test_process::alone(
        "dispatch::library::tests::native_buffer_compilation_reuses_the_retained_program",
    ) {
        return;
    }
    use crate::ExecutableSource;
    use correxxt_api::callbacks::{BufferKind, Surface};
    let image = crate::compiled::write_image(
        b"return 'from native cache image'",
        b"native-cache-image-name",
        false,
    );
    for (kind, tag, code) in [
        (
            BufferKind::Routine,
            b"native_cache_plain_routine".as_slice(),
            b"return 'native cache routine'".as_slice(),
        ),
        (
            BufferKind::Routine,
            b"native_cache_plain_routine_second_name".as_slice(),
            b"return 'native cache routine'".as_slice(),
        ),
        (
            BufferKind::Method,
            b"native_cache_plain_method".as_slice(),
            b"return 'native cache method'".as_slice(),
        ),
        (
            BufferKind::Routine,
            b"native_cache_image".as_slice(),
            image.as_slice(),
        ),
        (
            BufferKind::Routine,
            b"native_cache_directives".as_slice(),
            b"return 'native cache directive'\n::routine helper\nreturn 1".as_slice(),
        ),
    ] {
        let mut left = Interp::new();
        left.bootstrap_library().expect("bootstrap");
        let mut right = Interp::new();
        right.bootstrap_library().expect("bootstrap");
        let lines: Vec<_> = code
            .split(|&byte| byte == b'\n')
            .map(<[u8]>::to_vec)
            .collect();
        let compile = |interp: &mut Interp| {
            let object = Surface::compile_buffer(interp, kind, tag, code, &lines)
                .flatten()
                .expect("buffer compiles");
            let record = interp.executable_sources[&object];
            let program = match record.source {
                ExecutableSource::Main { program }
                | ExecutableSource::Directive { program, .. } => program,
                other => panic!("unexpected executable source {other:?}"),
            };
            (
                program,
                Rc::clone(interp.programs.get(program).expect("loaded program")),
            )
        };
        let (first_id, first) = compile(&mut left);
        let (second_id, second) = compile(&mut left);
        let (_, third) = compile(&mut right);
        let directive = &third.directives.last().expect("synthetic directive").kind;
        match directive {
            correxxt_parse::DirectiveKind::Routine(routine) => {
                let expected = if tag == b"native_cache_image" {
                    assert!(!third.source.is_traceable());
                    b"native-cache-image-name".as_slice()
                } else {
                    tag
                };
                assert_eq!(&*routine.name, expected);
            }
            correxxt_parse::DirectiveKind::Method(method) => assert_eq!(&*method.name, tag),
            other => panic!("unexpected executable directive {other:?}"),
        }

        assert_ne!(first_id, second_id, "fresh instance package identity");
        assert!(!std::ptr::eq(&**first, &**second));
        assert!(
            std::ptr::eq(&**second, &**third),
            "retained immutable parse not reused"
        );
        assert!(!Rc::ptr_eq(&second, &third));
    }
}

/// Reloading a required package in the same interpreter would exercise
/// only its local requires entry. Load the same package in three fresh
/// interpreters instead, and check the process cache's retained identity.
fn a_package_reuses_its_retained_parse(restored: bool) {
    use correxxt_api::callbacks::{BufferKind, Surface};
    let image = crate::compiled::write_image(
        b"nop\n::routine native_cache_image_package public\nreturn 17",
        b"native-cache-package-image-name",
        false,
    );
    let lines = b"nop\n::routine native_cache_line_package public\nreturn 19"
        .split(|&byte| byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    let name = if restored {
        b"native_cache_image_package".as_slice()
    } else {
        b"native_cache_line_package".as_slice()
    };
    let load = || {
        let mut interp = Interp::new();
        interp.bootstrap_library().expect("bootstrap");
        let package = if restored {
            Surface::compile_buffer(&mut *interp, BufferKind::Package, name, &image, &[])
                .flatten()
                .expect("package image compiles")
        } else {
            Surface::load_package_source(&mut *interp, name, &lines)
                .expect("package source compiles")
        };
        let program = interp.package_loaded_as(name).expect("requires entry");
        assert_eq!(interp.program_package(program), Some(package));
        Rc::clone(interp.programs.get(program).expect("loaded program"))
    };
    let first = load();
    let second = load();
    let third = load();
    assert!(!std::ptr::eq(&**first, &**second));
    assert!(
        std::ptr::eq(&**second, &**third),
        "retained package parse not reused (restored={restored})"
    );
    assert!(!Rc::ptr_eq(&second, &third), "interpreter-local wrapper");
}

/// A restored LoadPackageFromData image takes the native buffer cache path.
#[test]
fn native_package_image_reuses_the_retained_parse() {
    if crate::test_process::alone(
        "dispatch::library::tests::native_package_image_reuses_the_retained_parse",
    ) {
        a_package_reuses_its_retained_parse(true);
    }
}

/// Plain LoadPackageFromData text takes the same package-from-source path
/// as Package~new from source lines.
#[test]
fn native_package_source_reuses_the_retained_parse() {
    if crate::test_process::alone(
        "dispatch::library::tests::native_package_source_reuses_the_retained_parse",
    ) {
        a_package_reuses_its_retained_parse(false);
    }
}
