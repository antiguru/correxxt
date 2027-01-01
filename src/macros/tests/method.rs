//! Per-receiver state round trips independently of the interpreter.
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
    let mut read = |_| Ok(Some(Scalar::Bytes(b"fail".to_vec())));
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
            Ok(Some(Scalar::Bytes(expected.as_bytes().to_vec())))
        );
    }
    assert_eq!(
        counter_next::Entry::call(&mut copy, Arguments::new(0, &mut read)),
        Ok(Some(Scalar::Bytes(b"1".to_vec())))
    );
    state = Some(vec![0xff]);
    assert_eq!(
        counter_next::Entry::call(&mut state, Arguments::new(0, &mut read)),
        Err(RoutineError::Failed)
    );
}
