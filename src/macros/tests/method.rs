//! Method adapters with caller-owned state and with Rexx receivers.
use correxxt_api::method::{Method, State};
use correxxt_api::routine::{Arguments, RoutineError, Scalar};
use correxxt_macros as rexx;

struct Counter(u32);

impl State for Counter {
    fn decode(bytes: Vec<u8>) -> Result<Self, RoutineError> {
        Ok(Self(u32::from_le_bytes(
            bytes.try_into().map_err(|_| RoutineError::Failed)?,
        )))
    }

    fn encode(self) -> Result<Vec<u8>, RoutineError> {
        Ok(self.0.to_le_bytes().to_vec())
    }
}

#[rexx::method(init)]
fn counter_init() -> Counter {
    Counter(0)
}

#[rexx::method]
fn counter_next(value: &mut Counter, fail: Option<String>) -> Result<String, RoutineError> {
    value.0 += 1;
    if fail.is_some() {
        return Err(RoutineError::Failed);
    }
    Ok(value.0.to_string())
}

#[test]
fn updates_commit_only_on_success_and_copies_are_independent() {
    let mut state = None;
    let mut read = |_, _| Ok(Some(Scalar::Bytes(b"fail".to_vec()).into()));
    assert_eq!(
        counter_next::Entry::call(&mut state, Arguments::new(0, &mut read)),
        Err(RoutineError::Failed)
    );
    assert_eq!(
        counter_init::Entry::call(&mut state, Arguments::new(0, &mut read)),
        Ok(None)
    );
    let mut copy = state.clone();
    assert_eq!(
        counter_next::Entry::call(&mut state, Arguments::new(1, &mut read)),
        Err(RoutineError::Failed)
    );
    for expected in ["1", "2"] {
        assert_eq!(
            counter_next::Entry::call(&mut state, Arguments::new(0, &mut read)),
            Ok(Some(Scalar::Bytes(expected.as_bytes().to_vec()).into()))
        );
    }
    assert_eq!(
        counter_next::Entry::call(&mut copy, Arguments::new(0, &mut read)),
        Ok(Some(Scalar::Bytes(b"1".to_vec()).into()))
    );
    state = Some(vec![0xff]);
    assert_eq!(
        counter_next::Entry::call(&mut state, Arguments::new(0, &mut read)),
        Err(RoutineError::Failed)
    );
}

#[rexx::routine(native)]
fn greet() -> String {
    "hello".to_owned()
}

#[rexx::package(routines(greet), methods(counter_init, counter_next))]
struct Demo;

#[test]
fn package_tables_keep_the_binding_between_name_and_adapter() {
    let [(name, greet)] = Demo::ROUTINES else {
        panic!("expected one routine")
    };
    assert_eq!(*name, c"greet");
    let mut empty = |_, _| panic!("expected no arguments");
    assert_eq!(
        greet(Arguments::new(0, &mut empty)),
        Ok(Some(Scalar::Bytes(b"hello".to_vec()).into()))
    );
    let [(init_name, init), (next_name, next)] = Demo::METHODS else {
        panic!("expected two methods")
    };
    assert_eq!((*init_name, *next_name), (c"counter_init", c"counter_next"));
    let mut state = None;
    assert_eq!(init(&mut state, Arguments::new(0, &mut empty)), Ok(None));
    assert_eq!(
        next(&mut state, Arguments::new(0, &mut empty)),
        Ok(Some(Scalar::Bytes(b"1".to_vec()).into()))
    );
}

#[test]
fn rexx_receivers_hold_independent_rust_state() {
    use correxxt::session::{Session, Value};

    let mut rx = Session::new().unwrap();
    for &(name, call) in Demo::ROUTINES {
        rx.register_routine(name.to_bytes(), call);
    }
    // Pack the state and answer in one string. The
    // first four bytes hold the new state and the rest hold the answer.
    for &(name, call) in Demo::METHODS {
        rx.register_routine(name.to_bytes(), move |mut args| {
            let mut state: Option<Vec<u8>> = args.take()?;
            let answer = call(&mut state, args)?;
            let mut bytes = state.ok_or(RoutineError::Failed)?;
            if let Some(correxxt_api::routine::Value::Scalar(Scalar::Bytes(text))) = answer {
                bytes.extend(text);
            }
            Ok(Some(Scalar::Bytes(bytes).into()))
        });
    }
    let source = br#"
        a = .Counter~new
        first = a~next
        b = a~copy
        return greet() first a~next a~next b~next
        ::class Counter
        ::method init
          expose state
          state = counter_init()
        ::method next
          expose state
          parse value counter_next(state) with 1 state +4 answer
          return answer
    "#;
    let result = rx.run(source, &[]).unwrap();
    assert!(
        matches!(&result, Some(Value::Bytes(s)) if s == b"hello 1 2 3 2"),
        "{result:?}"
    );
}
