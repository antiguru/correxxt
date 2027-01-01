//! A native package loaded through ::REQUIRES and external methods.
use correxxt_api::method::State;
use correxxt_api::routine::{RoutineError, Scalar};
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
fn counter_add(counter: &mut Counter, amount: String) -> Result<String, RoutineError> {
    let n = amount.parse().map_err(|_| RoutineError::Failed)?;
    counter.0 = counter.0.checked_add(n).ok_or(RoutineError::Failed)?;
    Ok(counter.0.to_string())
}

#[rexx::package(
    library,
    routines(rxchoose, rxvalidate),
    methods(counter_init, counter_add)
)]
pub struct CounterPackage;
