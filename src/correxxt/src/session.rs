//! A Rexx interpreter owned by the calling thread. Calls share the heap and
//! installed packages. Each entry has its own Rexx activation and arguments.
//!
//! ```
//! use correxxt::session::{Session, Value};
//! let mut rx = Session::new()?;
//! let twice = rx.new_routine(b"twice", b"use arg n; return n*2")?;
//! let answer = rx.call(&twice, &[Some(Value::from("21"))])?;
//! assert!(matches!(answer, Some(Value::Bytes(s)) if s == b"42"));
//! # Ok::<(), correxxt::session::Error>(())
//! ```

#[cfg(target_family = "wasm")]
pub mod asynchronous;
#[cfg(target_family = "wasm")]
mod copy;
pub mod routine;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use correxxt_api::callbacks::{BufferKind, Surface};
use correxxt_api::layout::RexxObjectPtr;
use correxxt_core::ObjRef;

use crate::{Failure, Interp, scheduler};

/// An unhandled Rexx condition or a request the host could not make.
#[derive(Debug)]
pub enum Error {
    Condition {
        name: String,
        major: u16,
        minor: u16,
        report: Vec<u8>,
    },
    ForeignObject,
    NotRoutine,
    Stack,
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Condition { report, .. } => f.write_str(&String::from_utf8_lossy(report)),
            Self::ForeignObject => f.write_str("object belongs to another interpreter"),
            Self::NotRoutine => f.write_str("expected a Rexx routine"),
            Self::Stack => f.write_str("insufficient or unknown host stack"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

/// Strings cross as bytes, including numeric strings. An omitted argument or
/// absent result is `None`, distinct from both `.nil` and the empty string.
#[derive(Clone, Debug)]
pub enum Value {
    Nil,
    Bytes(Vec<u8>),
    Object(Object),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Bytes(value.as_bytes().to_vec())
    }
}

/// A strong reference to a Rexx object. Clones share a hold. Dropping the
/// last copy releases it at the next entry, even on a 32-bit host where a
/// native handle alone does not identify an interpreter.
#[derive(Clone, Debug)]
pub struct Object(Rc<Hold>);

type Releases = RefCell<Vec<RexxObjectPtr>>;

#[derive(Debug)]
struct Hold {
    owner: Weak<Releases>,
    handle: RexxObjectPtr,
    object: ObjRef,
    routine: bool,
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.upgrade() {
            owner.borrow_mut().push(self.handle);
        }
    }
}

impl Object {
    pub fn is_routine(&self) -> bool {
        self.0.routine
    }
}

/// A session runs synchronously, with no pool threads. As in the browser,
/// other Rexx activities make progress while their interpreter is running.
pub struct Session {
    interp: Box<Interp>,
    releases: Rc<Releases>,
    finished: bool,
}

impl Session {
    pub fn new() -> Result<Self, Error> {
        let mut interp = Interp::new();
        interp.pool = scheduler::Pool::new(scheduler::POOL_STACK_BYTES, 0);
        measure_stack(&mut interp)?;
        interp.program_path = b"session".to_vec();
        interp.activity.call_context.name = Rc::from(&b"session"[..]);
        // The browser installs the session's input at the WASI standard descriptor.
        #[cfg(target_family = "wasm")]
        {
            interp.input = crate::Input::new(crate::ProgramInput::Stdin);
        }
        interp.set_heap_limit(None);
        interp
            .bootstrap_library()
            .map_err(|_| Error::Failed("library bootstrap failed".into()))?;
        interp.push_attached_frame();
        Ok(Self {
            interp,
            releases: Rc::default(),
            finished: false,
        })
    }

    /// Compile and call a fresh routine. To call the same code repeatedly,
    /// keep the result of [Self::new_routine] instead.
    pub fn run(&mut self, source: &[u8], args: &[Option<Value>]) -> Result<Option<Value>, Error> {
        let routine = self.new_routine(b"session.rex", source)?;
        self.call(&routine, args)
    }

    /// Run a program from the interpreter's file system.
    pub fn call_program(
        &mut self,
        path: &[u8],
        args: &[Option<Value>],
    ) -> Result<Option<Value>, Error> {
        self.enter(args, |rx, args| rx.call_program(path, args))
    }

    pub fn new_routine(&mut self, name: &[u8], source: &[u8]) -> Result<Object, Error> {
        let answer = self.enter(&[], |rx, _| {
            rx.compile_buffer(BufferKind::Routine, name, source, &[])
                .flatten()
        })?;
        match answer {
            Some(Value::Object(object)) if object.is_routine() => Ok(object),
            _ => Err(Error::NotRoutine),
        }
    }

    pub fn call(
        &mut self,
        routine: &Object,
        args: &[Option<Value>],
    ) -> Result<Option<Value>, Error> {
        let target = self.resolve(routine)?;
        if !routine.is_routine() {
            return Err(Error::NotRoutine);
        }
        self.enter(args, |rx, args| {
            let array = (!args.is_empty()).then(|| rx.new_array(args));
            if let Some(array) = array {
                rx.roots.activity_mut().push_temp(array);
            }
            rx.call_routine(target, array)
        })
    }

    pub fn send(
        &mut self,
        receiver: &Object,
        name: &[u8],
        args: &[Option<Value>],
    ) -> Result<Option<Value>, Error> {
        let target = self.resolve(receiver)?;
        let name = name.to_ascii_uppercase();
        self.enter(args, |rx, args| {
            rx.send(target, &name, None, args).ok().flatten()
        })
    }

    /// Wait for started activities, run finalizers, and return any output and
    /// diagnostics the host has not drained. Drop performs the same cleanup
    /// but discards the report.
    pub fn close(mut self) -> Result<crate::Outcome, Error> {
        measure_stack(&mut self.interp)?;
        Ok(self.finish())
    }

    fn finish(&mut self) -> crate::Outcome {
        self.finished = true;
        self.interp.pop_attached_frame();
        crate::conclude(&mut self.interp, Ok(None), b"session")
    }

    /// Drain standard output and diagnostics in that order.
    pub fn take_output(&mut self) -> (Vec<u8>, Vec<u8>) {
        (
            std::mem::take(&mut self.interp.out),
            std::mem::take(&mut self.interp.trace),
        )
    }

    fn resolve(&self, object: &Object) -> Result<ObjRef, Error> {
        if !Weak::ptr_eq(&object.0.owner, &Rc::downgrade(&self.releases)) {
            return Err(Error::ForeignObject);
        }
        Ok(object.0.object)
    }

    fn export(&mut self, object: ObjRef) -> Value {
        if object == ObjRef::NIL {
            return Value::Nil;
        }
        if self.interp.is_string(object) {
            return Value::Bytes(self.interp.to_text(object).into_owned());
        }
        Value::Object(Object(Rc::new(Hold {
            owner: Rc::downgrade(&self.releases),
            handle: self.interp.global_references.register(object),
            object,
            routine: self.interp.is_instance(object, "Routine"),
        })))
    }

    fn enter(
        &mut self,
        args: &[Option<Value>],
        invoke: impl FnOnce(&mut Interp, &[Option<ObjRef>]) -> Option<ObjRef>,
    ) -> Result<Option<Value>, Error> {
        measure_stack(&mut self.interp)?;
        for handle in self.releases.take() {
            self.interp.release_global_reference(handle);
        }
        let floor = self.interp.roots.activity().temps_len();
        // The caller is waiting on this Rust stack. As for a native API
        // callback, a wait must run the scheduler here and resume this
        // activity before returning to the host.
        let answer = pinned!(
            self.interp,
            crate::pinning::PinKind::NativeApiCallback,
            (|| {
                let mut values = Vec::with_capacity(args.len());
                for value in args {
                    let item = match value {
                        None => None,
                        Some(Value::Nil) => Some(ObjRef::NIL),
                        Some(Value::Object(object)) => Some(self.resolve(object)?),
                        Some(Value::Bytes(bytes)) => {
                            let text = self.interp.text(bytes);
                            self.interp.roots.activity_mut().push_temp(text);
                            Some(text)
                        }
                    };
                    values.push(item);
                }
                let result = invoke(&mut self.interp, &values);
                if self.interp.has_condition() {
                    return Err(self.error());
                }
                Ok(result.map(|object| self.export(object)))
            })()
        );
        self.interp.roots.activity_mut().truncate_temps(floor);
        answer
    }

    fn error(&mut self) -> Error {
        let rx = &mut self.interp;
        let error = match &rx.native_frame().raised {
            Some(Failure::Raised(raised)) => {
                let (name, major, minor) =
                    (raised.condition.to_string(), raised.number, raised.sub);
                let report = rx
                    .condition_object()
                    .map(|obj| rx.condition_report(obj))
                    .unwrap_or_else(|| format!("{name} {major}.{minor}").into_bytes());
                Error::Condition {
                    name,
                    major,
                    minor,
                    report,
                }
            }
            Some(Failure::Loud(loud)) => Error::Failed(loud.message.to_string()),
            _ => Error::Failed("Rexx call did not complete".into()),
        };
        rx.clear_condition();
        error
    }
}

fn measure_stack(rx: &mut Interp) -> Result<(), Error> {
    let probe = 0u8;
    let here = (&raw const probe).addr();
    #[cfg(target_family = "wasm")]
    rx.measure_stack(here, crate::INTERPRETER_STACK_BYTES);
    #[cfg(not(target_family = "wasm"))]
    {
        let (top, bytes) = correxxt_api::ffi::host_stack()
            .filter(|&(top, bytes)| scheduler::host_stack_holds_a_run(top, bytes, here))
            .ok_or(Error::Stack)?;
        rx.measure_host_stack(top, bytes);
    }
    Ok(())
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.finished && !std::thread::panicking() && measure_stack(&mut self.interp).is_ok() {
            self.finish();
        }
    }
}

/// A host function called at the scripting exit, after Rexx's own search.
/// Omissions, .nil, and bytes stay distinct. Other objects fail the call:
/// converting them to a string could run a method behind the host's back.
pub type HostFunction =
    dyn Fn(&[Option<Scalar>]) -> Result<Option<Scalar>, HostError> + Send + Sync;

pub use correxxt_api::routine::Scalar;

/// The handler failed. Rexx sees the same condition as for a failing
/// external routine.
#[derive(Debug)]
pub struct HostError;

impl Session {
    /// Register a fallback for an unresolved routine. A later registration
    /// under the same name replaces it.
    pub fn register(&mut self, name: &[u8], function: Box<HostFunction>) {
        self.register_routine(name, move |args| {
            let values = args.all().map_err(|_| routine::RoutineError::Failed)?;
            function(&values)
                .map(|value| value.map(Into::into))
                .map_err(|_| routine::RoutineError::Failed)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripting_exit_calls_the_host_only_after_rexx_lookup() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut rx = Session::new().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        rx.register(
            b"localHost",
            Box::new(move |args| {
                seen.fetch_add(1, Ordering::Relaxed);
                assert_eq!(
                    args,
                    &[None, Some(Scalar::Nil), Some(Scalar::Bytes(vec![0, 255]))]
                );
                Ok(args[2].clone())
            }),
        );
        rx.run(b"call localhost; exit; localhost: return", &[])
            .unwrap();
        assert_eq!(count.load(Ordering::Relaxed), 0);
        let returned = rx.run(b"return localhost(,.nil,'00ff'x)", &[]).unwrap();
        assert!(matches!(returned, Some(Value::Bytes(bytes)) if bytes == [0,255]));
        assert_eq!(count.load(Ordering::Relaxed), 1);
        rx.register(b"LOCALHOST", Box::new(|_| Err(HostError)));
        assert!(matches!(
            rx.run(b"call localhost", &[]),
            Err(Error::Condition { .. })
        ));
    }

    #[test]
    fn scripting_exit_checks_scalars_case_and_function_results() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut rx = Session::new().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        rx.register(
            b"MiXeD",
            Box::new(move |args| {
                seen.fetch_add(1, Ordering::Relaxed);
                Ok(args.first().cloned().flatten())
            }),
        );
        let result = rx.run(b"return 'mixed'('001')", &[]).unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"001"));
        assert_eq!(count.load(Ordering::Relaxed), 1);
        let error = rx.run(b"return mixed(.array~new)", &[]).unwrap_err();
        assert!(
            matches!(
                error,
                Error::Condition {
                    major: 40,
                    minor: 1,
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(count.load(Ordering::Relaxed), 1);
        for name in [b"a.b", b"a!b", b"a?b"] {
            rx.register(
                name,
                Box::new(|_| Ok(Some(Scalar::Bytes(b"punctuation".to_vec())))),
            );
            let mut source = b"return ".to_vec();
            source.extend_from_slice(name);
            source.extend_from_slice(b"()");
            let result = rx.run(&source, &[]).unwrap();
            assert!(matches!(result, Some(Value::Bytes(s)) if s == b"punctuation"));
        }
        rx.register(b"HOSTVOID", Box::new(|_| Ok(None)));
        let result = rx.run(b"call hostvoid; return 'called'", &[]).unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"called"));
        let error = rx.run(b"return hostvoid()", &[]).unwrap_err();
        assert!(
            matches!(
                error,
                Error::Condition {
                    major: 44,
                    minor: 1,
                    ..
                }
            ),
            "{error:?}"
        );
        let result = rx.run(b"return 'next'", &[]).unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"next"));
    }

    #[test]
    fn retain_across_calls() {
        let mut rx = Session::new().unwrap();
        let Some(Value::Object(array)) = rx.run(b"return .array~of('001')", &[]).unwrap() else {
            panic!("expected an array")
        };
        let held = array.0.object;
        rx.interp.collect_now();
        rx.send(&array, b"append", &[Some(Value::from("two"))])
            .unwrap();
        let get = rx
            .new_routine(b"get", b"use arg a,i; say a[1]; return a[i]")
            .unwrap();
        let args = [Some(Value::Object(array.clone())), Some(Value::from("2"))];
        drop(array);
        for _ in 0..2 {
            let result = rx.call(&get, &args).unwrap();
            assert!(matches!(result, Some(Value::Bytes(s)) if s == b"two"));
        }
        assert_eq!(
            String::from_utf8(rx.take_output().0)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["001", "001"]
        );
        drop(args);
        rx.run(b"nop", &[]).unwrap();
        assert!(!rx.interp.global_references.holds(held));
    }

    #[test]
    fn conditions_and_argument_kinds() {
        let mut rx = Session::new().unwrap();
        let err = rx.run(b"return 1/0", &[]).unwrap_err();
        assert!(
            matches!(&err, Error::Condition { major: 42, .. }),
            "{err:?}"
        );
        let args = [None, Some(Value::Nil), Some(Value::Bytes(Vec::new()))];
        let result = rx
            .run(b"return arg(1,'O') arg(2)~isNil arg(3,'E')", &args)
            .unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"1 1 1"));
        let mut other = Session::new().unwrap();
        let target = other.new_routine(b"foreign", b"return 0").unwrap();
        assert!(matches!(rx.call(&target, &[]), Err(Error::ForeignObject)));
    }

    #[test]
    fn a_session_resumes_after_sleep() {
        let mut rx = Session::new().unwrap();
        let slept = rx.run(b"call SysSleep 0.001; return 'slept'", &[]).unwrap();
        assert!(matches!(slept, Some(Value::Bytes(s)) if s == b"slept"));
    }

    #[test]
    fn wait_for_a_started_method_then_call_again() {
        let mut rx = Session::new().unwrap();
        let result = rx
            .run(
                b"return .w~new~start('go')~result\n::class w\n::method go\nreturn 'done'",
                &[],
            )
            .unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"done"));
        rx.run(b"say 'again'", &[]).unwrap();
        assert_eq!(
            String::from_utf8(rx.take_output().0).unwrap().trim(),
            "again"
        );
    }

    #[test]
    fn a_reply_leaves_the_session_callable() {
        let mut rx = Session::new().unwrap();
        let result = rx
            .run(
                b"return .w~new~go\n::class w\n::method go\nreply 'replied'\nsay 'continued'",
                &[],
            )
            .unwrap();
        assert!(matches!(result, Some(Value::Bytes(s)) if s == b"replied"));
        let next = rx.run(b"return 'again'", &[]).unwrap();
        assert!(matches!(next, Some(Value::Bytes(s)) if s == b"again"));
        let end = rx.close().unwrap();
        assert_eq!(String::from_utf8(end.stdout).unwrap().trim(), "continued");
    }
}
