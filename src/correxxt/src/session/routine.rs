//! Adapters for Rust routines registered with a session. An adapter reads
//! the declared arguments in order and checks for excess arguments before
//! invoking the routine. An omitted position differs from a supplied nil.

use std::sync::Arc;

use correxxt_api::callbacks::Surface;
use correxxt_core::ObjRef;

use super::{Scalar, Session};
use crate::Interp;
use crate::error::{Failure, Raised};
use crate::exits::Registered;

pub use correxxt_api::routine::{
    Answer, Arguments, Form, FromRexx, IntoRexx, Number, RexxNumber, RoutineError, Settings,
};

pub(crate) fn read(
    interp: &mut Interp,
    value: Option<ObjRef>,
    position: usize,
) -> Result<Option<Scalar>, RoutineError> {
    match value {
        None => Ok(None),
        Some(ObjRef::NIL) => Ok(Some(Scalar::Nil)),
        Some(value) if Surface::is_string(interp, value) => {
            Ok(Some(Scalar::Bytes(interp.to_text(value).into_owned())))
        }
        Some(_) => Err(RoutineError::ExpectedString(position)),
    }
}

pub(crate) fn into_failure(error: RoutineError, name: &[u8]) -> Failure {
    match error {
        RoutineError::Missing(position) => Raised::missing_native_argument(position),
        RoutineError::ExpectedString(position) => {
            Raised::native_argument_needs_a_string_value(position)
        }
        RoutineError::ExpectedNumber(position, found) => {
            Raised::native_argument_not_a_number(&position.to_string(), &found)
        }
        RoutineError::ExpectedLogical(found) => Raised::native_argument_not_logical(&found),
        RoutineError::OutsideRange {
            position,
            min,
            max,
            found,
        } => Raised::native_argument_outside_range(position, min, max, &found),
        RoutineError::Arithmetic(error) => Raised::from(*error),
        RoutineError::TooMany(limit) => Raised::too_many_external_arguments(limit),
        RoutineError::Failed => Raised::routine_failed(name),
    }
    .into()
}

pub(crate) type Adapter = dyn Fn(Arguments<'_>) -> Answer + Send + Sync;

impl Session {
    /// Register a routine adapter at the same fallback as [`Session::register`].
    /// The most recent registration under the name wins.
    pub fn register_routine(
        &mut self,
        name: &[u8],
        adapter: impl Fn(Arguments<'_>) -> Answer + Send + Sync + 'static,
    ) {
        self.interp
            .register_host_function(name, Registered::Routine(Arc::new(adapter)));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::session::{Error, HostError, Value};

    #[test]
    fn argument_conditions_precede_the_call_and_preserve_the_session() {
        let mut rx = Session::new().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        rx.register_routine(b"pair", move |mut args| {
            let first = args.required()?;
            let _second = args.required()?;
            args.finish()?;
            seen.fetch_add(1, Ordering::Relaxed);
            Ok(Some(first))
        });
        for (source, expected) in [
            ("pair(,.array~new)", "88.901 1"),
            ("pair('a')", "88.901 2"),
            ("pair('a',.array~new,3)", "88.909 2"),
            ("pair('a','b',.array~new)", "88.922 2"),
        ] {
            let program = format!(
                "signal on syntax; return {source}; syntax: e=condition('o'); \
                 return e~code e~additional[1]"
            );
            let answer = rx.run(program.as_bytes(), &[]).unwrap();
            assert!(
                matches!(&answer, Some(Value::Bytes(s)) if s == expected.as_bytes()),
                "{source}: {answer:?}"
            );
        }
        rx.run(b"call pair; exit; pair: return", &[]).unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let value = rx.run(b"return pair('001',.nil)", &[]).unwrap();
        assert!(matches!(value, Some(Value::Bytes(s)) if s == b"001"));
        assert_eq!(calls.load(Ordering::Relaxed), 1);

        rx.register(b"PAIR", Box::new(|_| Err(HostError)));
        assert!(matches!(
            rx.run(b"call pair", &[]),
            Err(Error::Condition {
                major: 40,
                minor: 1,
                ..
            })
        ));
    }

    #[test]
    fn typed_adapter_distinguishes_nil_empty_omitted_and_binary() {
        fn choose(first: Vec<u8>, second: Option<Scalar>) -> Scalar {
            second.unwrap_or(Scalar::Bytes(first))
        }
        let mut rx = Session::new().unwrap();
        rx.register_routine(b"choose", |mut args| {
            let first = args.take()?;
            let second = args.take()?;
            args.finish()?;
            choose(first, second).into_rexx()
        });
        for (source, bytes) in [
            ("choose('001')", b"001".as_slice()),
            ("choose('00ff'x)", &[0, 255]),
            ("choose('abc','')", b""),
        ] {
            let value = rx.run(format!("return {source}").as_bytes(), &[]).unwrap();
            assert!(matches!(value, Some(Value::Bytes(s)) if s == bytes));
        }
        assert!(matches!(
            rx.run(b"return choose('x',.nil)", &[]),
            Ok(Some(Value::Nil))
        ));
        assert!(matches!(
            rx.run(b"return choose(.nil)", &[]),
            Err(Error::Condition {
                major: 88,
                minor: 909,
                ..
            })
        ));
    }

    #[test]
    fn typed_text_and_void_results() {
        let mut rx = Session::new().unwrap();
        rx.register_routine(b"notify", |mut args| {
            let text: Option<String> = args.take()?;
            args.finish()?;
            if text.is_some() {
                Ok(())
            } else {
                Err(RoutineError::Failed)
            }
            .into_rexx()
        });
        for (source, expected) in [
            ("notify()", (40, 1)),
            ("notify(.nil)", (88, 909)),
            ("notify('ff'x)", (88, 909)),
            ("notify('abc')", (44, 1)),
        ] {
            let error = rx
                .run(format!("return {source}").as_bytes(), &[])
                .unwrap_err();
            assert!(
                matches!(error, Error::Condition { major, minor, .. }
                if (major, minor) == expected),
                "{error:?}"
            );
        }
        let result = rx
            .run(
                b"result='set'; call notify 'ok'; return symbol('RESULT')",
                &[],
            )
            .unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"LIT"));
    }
}
