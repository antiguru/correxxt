//! A native package loaded through ::REQUIRES and external methods.
use correxxt_api::extension::Object;
use correxxt_api::method::State;
use correxxt_api::routine::{Array, Directory, RexxNumber, RoutineError, Scalar, Stem};
use correxxt_macros as rexx;

#[rexx::routine(native)]
fn rxchoose(first: Vec<u8>, second: Option<Scalar>) -> Scalar {
    second.unwrap_or(Scalar::Bytes(first))
}

#[rexx::routine(native)]
fn rxvalidate(text: String) -> Result<(), RoutineError> {
    if text.is_empty() {
        return Err(RoutineError::Failed);
    }
    Ok(())
}

#[rexx::routine(native)]
fn rxadd(left: RexxNumber, right: Option<RexxNumber>) -> Result<RexxNumber, RoutineError> {
    match right {
        Some(right) => left.checked_add(&right),
        None => Ok(left),
    }
}

#[rexx::routine(native)]
fn rxequal(left: RexxNumber, right: RexxNumber, invert: bool) -> Result<bool, RoutineError> {
    Ok(left.equal(&right)? ^ invert)
}

#[rexx::routine(native)]
fn rxarray(input: Option<Array>) -> Array {
    input.unwrap_or_else(|| Array(Vec::new()))
}

#[rexx::routine(native)]
fn rxdirectory(input: Directory) -> Directory {
    input
}

#[rexx::routine(native)]
fn rxstem(input: Stem) -> Stem {
    input
}

struct Counter(u64);

impl State for Counter {
    fn decode(bytes: Vec<u8>) -> Result<Self, RoutineError> {
        Ok(Self(u64::from_le_bytes(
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
fn counter_add(counter: &mut Counter, amount: u64) -> Result<u64, RoutineError> {
    counter.0 = counter.0.checked_add(amount).ok_or(RoutineError::Failed)?;
    Ok(counter.0)
}

#[rexx::routine(native)]
fn rxcall(#[rexx(object)] routine: Object<'_>, input: Scalar) -> Result<Scalar, RoutineError> {
    routine.call(vec![Some(input)])?.ok_or(RoutineError::Failed)
}

#[rexx::routine(native)]
fn rxnotify(#[rexx(object)] receiver: Object<'_>) -> Result<bool, RoutineError> {
    let answer = receiver.send::<Scalar>(c"NOTIFY", vec![None, Some(Scalar::Nil)])?;
    Ok(answer.is_none())
}

#[rexx::method]
fn counter_visit(
    counter: &mut Counter,
    #[rexx(object)] visitor: Object<'_>,
) -> Result<u64, RoutineError> {
    counter.0 = counter.0.checked_add(1).ok_or(RoutineError::Failed)?;
    let number = Scalar::Bytes(counter.0.to_string().into_bytes());
    visitor
        .send(c"VISIT", vec![Some(number)])?
        .ok_or(RoutineError::Failed)
}

#[rexx::package(
    library,
    routines(
        rxchoose,
        rxvalidate,
        rxadd,
        rxequal,
        rxarray,
        rxdirectory,
        rxstem,
        rxcall,
        rxnotify
    ),
    methods(counter_init, counter_add, counter_visit)
)]
pub struct CounterPackage;
