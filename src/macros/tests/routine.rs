//! Exercise the generated adapter from outside both crates.
use std::sync::atomic::{AtomicUsize, Ordering};

use correxxt::session::routine::{Array, Directory, IntoRexx, RexxNumber, RoutineError, Stem};
use correxxt::session::{Error, Scalar, Session, Value};
use correxxt_macros as rexx;

#[rexx::routine]
fn choose(first: Vec<u8>, second: Option<Scalar>) -> Scalar {
    second.unwrap_or(Scalar::Bytes(first))
}

#[test]
fn generated_and_handwritten_calls_agree() {
    let mut rx = Session::new().unwrap();
    choose::register(&mut rx);
    rx.register_routine(b"byhand", |mut args| {
        let first = args.take()?;
        let second = args.take()?;
        args.finish()?;
        choose(first, second).into_rexx()
    });
    for name in ["choose", "byhand"] {
        for (args, expected) in [
            ("'001'", "303031"),
            ("'00ff'x", "00FF"),
            ("'a',''", ""),
            ("'a',.nil", "nil"),
            ("", "88.901 1"),
            (",.array~new", "88.901 1"),
            (".nil", "88.909 1"),
            ("1,.array~new", "88.909 2"),
            ("1,2,.array~new", "88.922 2"),
        ] {
            let program = format!(
                "signal on syntax; v={name}({args}); if v==.nil then return 'nil'; \
                 return c2x(v); syntax: e=condition('o'); return e~code e~additional[1]"
            );
            let answer = rx.run(program.as_bytes(), &[]).unwrap();
            assert!(
                matches!(&answer, Some(Value::Bytes(s)) if s == expected.as_bytes()),
                "{program}: {answer:?}"
            );
        }
    }
}

static CALLS: AtomicUsize = AtomicUsize::new(0);

#[rexx::routine]
fn record(text: String, suffix: Option<String>) -> Result<String, RoutineError> {
    CALLS.fetch_add(1, Ordering::Relaxed);
    if text.is_empty() {
        Err(RoutineError::Failed)
    } else {
        Ok(text + suffix.as_deref().unwrap_or("!"))
    }
}

#[test]
fn conversion_and_arity_are_checked_before_the_body() {
    let mut rx = Session::new().unwrap();
    record::register(&mut rx);
    for (args, expected) in [
        ("", (88, 901)),
        ("'ff'x", (88, 909)),
        ("'ok',.nil", (88, 909)),
        ("1,2,3", (88, 922)),
    ] {
        let result = rx.run(format!("return record({args})").as_bytes(), &[]);
        assert!(
            matches!(result, Err(Error::Condition { major, minor, .. })
            if (major, minor) == expected),
            "{result:?}"
        );
    }
    rx.run(b"call record; exit; record: return", &[]).unwrap();
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
    assert!(matches!(
        rx.run(b"return record('')", &[]),
        Err(Error::Condition {
            major: 40,
            minor: 1,
            ..
        })
    ));
    let answer = rx.run(b"return ReCoRd('Ada')", &[]).unwrap();
    assert!(matches!(answer, Some(Value::Bytes(s)) if s == b"Ada!"));
    assert_eq!(CALLS.load(Ordering::Relaxed), 2);
}

#[rexx::routine]
fn notify() {}

#[test]
fn zero_parameters_and_no_result() {
    let mut rx = Session::new().unwrap();
    notify::register(&mut rx);
    let answer = rx
        .run(b"result='set'; call notify; return symbol('RESULT')", &[])
        .unwrap();
    assert!(matches!(answer, Some(Value::Bytes(s)) if s == b"LIT"));
    assert!(matches!(
        rx.run(b"return notify()", &[]),
        Err(Error::Condition {
            major: 44,
            minor: 1,
            ..
        })
    ));
    assert!(matches!(
        rx.run(b"call notify 1", &[]),
        Err(Error::Condition {
            major: 88,
            minor: 922,
            ..
        })
    ));
}

#[rexx::routine(native)]
fn echo(value: Option<Vec<u8>>) -> Vec<u8> {
    value.unwrap_or_default()
}

#[test]
fn package_adapter_runs_without_a_session() {
    use correxxt_api::routine::{Arguments, Routine};

    assert_eq!(echo::Entry::NAME, c"echo");
    let mut read = |_, _| Ok(Some(Scalar::Bytes(vec![0, 255]).into()));
    assert_eq!(
        echo::Entry::call(Arguments::new(1, &mut read)),
        Ok(Some(Scalar::Bytes(vec![0, 255]).into()))
    );
    assert_eq!(
        echo::Entry::call(Arguments::new(2, &mut read)),
        Err(RoutineError::TooMany(1))
    );
    assert_eq!(
        echo::Entry::call(Arguments::new(0, &mut read)),
        Ok(Some(Scalar::Bytes(vec![]).into()))
    );
}

#[rexx::routine]
fn rxsum(a: RexxNumber, b: Option<RexxNumber>) -> Result<RexxNumber, RoutineError> {
    match b {
        Some(b) => a.checked_add(&b),
        None => Ok(a),
    }
}

#[rexx::routine]
fn same(a: RexxNumber, b: RexxNumber) -> Result<bool, RoutineError> {
    a.equal(&b)
}

#[test]
fn each_call_uses_its_own_numeric_settings() {
    let mut rx = Session::new().unwrap();
    rxsum::register(&mut rx);
    same::register(&mut rx);
    let answer = rx
        .run(
            br"
        numeric digits 4
        numeric form engineering
        before = same('1.232', '1.233')
        numeric fuzz 1
        return before same('1.232', '1.233') rxsum('123455') rxsum('0.1', '0.2')
    ",
            &[],
        )
        .unwrap();
    assert!(
        matches!(&answer, Some(Value::Bytes(s)) if s == b"0 1 123.5E+3 0.3"),
        "{answer:?}"
    );
    let answer = rx.run(b"return rxsum('123455')", &[]).unwrap();
    assert!(matches!(answer, Some(Value::Bytes(s)) if s == b"123455"));
}

#[rexx::routine]
fn bounded(x: i32) -> i32 {
    x
}

#[test]
fn numeric_errors_report_the_bad_position_and_value() {
    let mut rx = Session::new().unwrap();
    bounded::register(&mut rx);
    rxsum::register(&mut rx);
    let answer = rx
        .run(
            br"
        signal on syntax
        call rxsum 1,'bad',.array~new
        exit
        syntax:
          e = condition('O')
          first = e~code e~additional[1] e~additional[2]
          signal on syntax name range
          call bounded '2147483648'
          exit
        range:
          e = condition('O')
          return first e~code e~additional[3] e~additional[4]
    ",
            &[],
        )
        .unwrap();
    assert!(
        matches!(&answer, Some(Value::Bytes(s))
        if s == b"88.902 2 bad 88.907 2147483647 2147483648"),
        "{answer:?}"
    );
}
#[rexx::routine]
fn rxarray(input: Option<Array>) -> Array {
    input.unwrap_or_else(|| Array(Vec::new()))
}

#[rexx::routine]
fn rxdirectory(input: Directory) -> Directory {
    input
}

#[rexx::routine]
fn rxstem(input: Stem) -> Stem {
    input
}

#[test]
fn collection_copies_keep_holes_binary_keys_and_defaults() {
    let mut rx = Session::new().unwrap();
    rxarray::register(&mut rx);
    rxdirectory::register(&mut rx);
    rxstem::register(&mut rx);
    let answer = rx
        .run(
            br"
        x = .array~new(4)
        x[2] = .nil
        x[3] = '00ff'x
        y = rxarray(x)
        x[3] = 0
        d = .directory~new
        d['a'] = '001'
        d['A'] = .nil
        d['610062'x] = '00ff'x
        e = rxdirectory(d)
        d['a'] = 2
        s. = 'fallback'
        s.1 = .nil
        s.2 = '00ff'x
        t = rxstem(s.)
        return rxarray()~size y~size y~items y~hasindex(1) (y[2] == .nil) c2x(y[3]),
            e~items e['a'] (e['A'] == .nil) c2x(e['610062'x]) t[] (t[1] == .nil) c2x(t[2])
    ",
            &[],
        )
        .unwrap();
    assert!(
        matches!(&answer, Some(Value::Bytes(s))
        if s == b"0 4 2 0 1 00FF 3 001 1 00FF fallback 1 00FF"),
        "{answer:?}"
    );
    for (expr, code) in [
        ("rxarray(.array~new(2,2))", 914),
        ("rxarray(.array~of(.array~new))", 909),
        ("rxstem('s.')", 914),
        ("rxdirectory(.nil)", 914),
    ] {
        let error = rx
            .run(format!("return {expr}").as_bytes(), &[])
            .unwrap_err();
        assert!(
            matches!(error, Error::Condition { major: 88, minor, .. } if minor == code),
            "{expr}: {error:?}"
        );
    }
}
