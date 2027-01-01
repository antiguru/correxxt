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

/// Argument positions start at one. The limit for an excess argument is
/// the number of parameters declared by the routine.
#[derive(Debug, PartialEq, Eq)]
pub enum RoutineError {
    Missing(usize),
    ExpectedString(usize),
    TooMany(usize),
    Failed,
}

impl RoutineError {
    pub(crate) fn into_failure(self, name: &[u8]) -> Failure {
        match self {
            Self::Missing(position) => Raised::missing_native_argument(position),
            Self::ExpectedString(position) => {
                Raised::native_argument_needs_a_string_value(position)
            }
            Self::TooMany(limit) => Raised::too_many_external_arguments(limit),
            Self::Failed => Raised::routine_failed(name),
        }
        .into()
    }
}

/// An absent result drops RESULT for CALL and raises 44.1 in an expression.
pub type Answer = Result<Option<Scalar>, RoutineError>;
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

/// The parameters of one call. Conversion is lazy so a later object cannot
/// hide an earlier missing or invalid argument. Only scalars cross the exit.
/// Asking an arbitrary object for its string value could itself run Rexx.
pub struct Arguments<'a> {
    interp: &'a mut Interp,
    values: &'a [Option<ObjRef>],
    consumed: usize,
}

impl<'a> Arguments<'a> {
    pub(crate) fn new(interp: &'a mut Interp, values: &'a [Option<ObjRef>]) -> Self {
        Self {
            interp,
            values,
            consumed: 0,
        }
    }

    /// Read one position, including an omission at the end of the list.
    pub fn optional(&mut self) -> Result<Option<Scalar>, RoutineError> {
        let arg = self.values.get(self.consumed).copied().flatten();
        self.consumed += 1;
        match arg {
            None => Ok(None),
            Some(ObjRef::NIL) => Ok(Some(Scalar::Nil)),
            Some(value) if Surface::is_string(self.interp, value) => {
                Ok(Some(Scalar::Bytes(self.interp.to_text(value).into_owned())))
            }
            Some(_) => Err(RoutineError::ExpectedString(self.consumed)),
        }
    }

    /// Read one required position. A supplied nil counts as present.
    pub fn required(&mut self) -> Result<Scalar, RoutineError> {
        self.optional()?.ok_or(RoutineError::Missing(self.consumed))
    }

    /// Check the arity after converting all declared parameters.
    pub fn finish(self) -> Result<(), RoutineError> {
        if self.consumed < self.values.len() {
            return Err(RoutineError::TooMany(self.consumed));
        }
        Ok(())
    }

    pub(crate) fn all(mut self) -> Result<Vec<Option<Scalar>>, RoutineError> {
        (0..self.values.len()).map(|_| self.optional()).collect()
    }
}

/// Convert one supplied scalar. The default for an omitted position is
/// 88.901. `Option<T>` changes only that case, so `Some(Scalar::Nil)`
/// stays distinct from an omitted argument.
pub trait FromRexx: Sized {
    fn from_rexx(value: Scalar, position: usize) -> Result<Self, RoutineError>;

    fn omitted(position: usize) -> Result<Self, RoutineError> {
        Err(RoutineError::Missing(position))
    }
}

impl FromRexx for Scalar {
    fn from_rexx(value: Scalar, _: usize) -> Result<Self, RoutineError> {
        Ok(value)
    }
}

impl FromRexx for Vec<u8> {
    fn from_rexx(value: Scalar, position: usize) -> Result<Self, RoutineError> {
        match value {
            Scalar::Bytes(bytes) => Ok(bytes),
            Scalar::Nil => Err(RoutineError::ExpectedString(position)),
        }
    }
}

/// Rust text requires UTF-8. Use `Vec<u8>` for arbitrary Rexx strings.
impl FromRexx for String {
    fn from_rexx(value: Scalar, position: usize) -> Result<Self, RoutineError> {
        String::from_utf8(Vec::from_rexx(value, position)?)
            .map_err(|_| RoutineError::ExpectedString(position))
    }
}

impl<T: FromRexx> FromRexx for Option<T> {
    fn from_rexx(value: Scalar, position: usize) -> Result<Self, RoutineError> {
        T::from_rexx(value, position).map(Some)
    }

    fn omitted(_: usize) -> Result<Self, RoutineError> {
        Ok(None)
    }
}

impl Arguments<'_> {
    /// Convert the next parameter, numbering it from one for errors.
    pub fn take<T: FromRexx>(&mut self) -> Result<T, RoutineError> {
        match self.optional()? {
            Some(value) => T::from_rexx(value, self.consumed),
            None => T::omitted(self.consumed),
        }
    }
}

/// Convert a routine's result. Return `()` for no result and
/// `Scalar::Nil` for a result of `.nil`.
pub trait IntoRexx {
    fn into_rexx(self) -> Answer;
}

impl IntoRexx for () {
    fn into_rexx(self) -> Answer {
        Ok(None)
    }
}

impl IntoRexx for Scalar {
    fn into_rexx(self) -> Answer {
        Ok(Some(self))
    }
}

impl IntoRexx for Vec<u8> {
    fn into_rexx(self) -> Answer {
        Scalar::Bytes(self).into_rexx()
    }
}

impl IntoRexx for String {
    fn into_rexx(self) -> Answer {
        self.into_bytes().into_rexx()
    }
}

impl<T: IntoRexx> IntoRexx for Result<T, RoutineError> {
    fn into_rexx(self) -> Answer {
        self?.into_rexx()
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
