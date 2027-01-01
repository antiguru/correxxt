//! Exercise the generated adapter from outside both crates.
use std::sync::atomic::{AtomicUsize, Ordering};

use correxxt::session::routine::{IntoRexx, RoutineError};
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
    let mut read = |_| Ok(Some(Scalar::Bytes(vec![0, 255])));
    assert_eq!(
        echo::Entry::call(Arguments::new(1, &mut read)),
        Ok(Some(Scalar::Bytes(vec![0, 255])))
    );
    assert_eq!(
        echo::Entry::call(Arguments::new(2, &mut read)),
        Err(RoutineError::TooMany(1))
    );
    assert_eq!(
        echo::Entry::call(Arguments::new(0, &mut read)),
        Ok(Some(Scalar::Bytes(vec![])))
    );
}
