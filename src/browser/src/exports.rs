//! The only unsafe attributes give these exports their link names. This
//! reactor owns the correxxt_* namespace. Its host writes into a staging
//! buffer and reads the answer before the next call. No Rust code accepts
//! an address from the host or dereferences a raw pointer.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;

use correxxt::session::{Error, Object, Session, Value};

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    handles: HashMap<u32, Object>,
    next: u32,
    input: Vec<u8>,
    args: Vec<Option<Value>>,
    // Value (or error report), output, diagnostics, condition name.
    buffers: [Vec<u8>; 4],
    detail: u32,
}

/// The address stays valid until the host stages an argument or invokes an operation.
#[unsafe(no_mangle)]
pub extern "C" fn correxxt_input(length: usize) -> usize {
    STATE.with_borrow_mut(|state| {
        state.input.resize(length, 0);
        state.input.as_mut_ptr().expose_provenance()
    })
}

/// Append an omitted argument, .nil, the staged string, or a retained object.
#[unsafe(no_mangle)]
pub extern "C" fn correxxt_arg(kind: u32, handle: u32) -> bool {
    STATE.with_borrow_mut(|state| {
        let value = match kind {
            0 => None,
            1 => Some(Value::Nil),
            2 => Some(Value::Bytes(std::mem::take(&mut state.input))),
            3 => {
                let Some(object) = state.handles.get(&handle) else {
                    return false;
                };
                Some(Value::Object(object.clone()))
            }
            _ => return false,
        };
        state.args.push(value);
        true
    })
}

impl State {
    fn invoke(&mut self, op: u32, handle: u32) -> Result<Option<Value>, Error> {
        self.buffers = Default::default();
        let args = std::mem::take(&mut self.args);
        let input = std::mem::take(&mut self.input);
        let invalid = || Error::Failed("invalid session request".into());
        if op == 0 && self.session.is_none() {
            self.session = Some(Session::with_async_host(&crate::callback::Browser)?);
            return Ok(None);
        }
        let rx = self.session.as_mut().ok_or_else(invalid)?;
        match op {
            1 => rx.run(&input, &args),
            2 => {
                let [Some(Value::Bytes(source))] = args.as_slice() else {
                    return Err(invalid());
                };
                rx.new_routine(&input, source)
                    .map(|r| Some(Value::Object(r)))
            }
            3 => rx.call(self.handles.get(&handle).ok_or_else(invalid)?, &args),
            4 => rx.send(
                self.handles.get(&handle).ok_or_else(invalid)?,
                &input,
                &args,
            ),
            5 => rx.call_program(&input, &args),
            6 => {
                self.handles.remove(&handle);
                Ok(None)
            }
            7 => {
                self.handles.clear();
                let end = self.session.take().ok_or_else(invalid)?.close()?;
                self.buffers[1] = end.stdout;
                self.buffers[2] = end.stderr;
                if end.exit_code != 0 {
                    return Err(Error::Failed("session termination failed".into()));
                }
                Ok(None)
            }
            8 => {
                rx.register_async(&input, handle);
                Ok(None)
            }
            9 => rx.import_collection(&input).map(Some),
            10 => {
                let object = self.handles.get(&handle).ok_or_else(invalid)?;
                rx.export_collection(object)
                    .map(|bytes| Some(Value::Bytes(bytes)))
            }
            _ => Err(invalid()),
        }
    }

    fn answer(&mut self, result: Result<Option<Value>, Error>) -> u32 {
        self.detail = 0;
        if let Some(rx) = &mut self.session {
            (self.buffers[1], self.buffers[2]) = rx.take_output();
        }
        match result {
            Ok(None) => 0,
            Ok(Some(Value::Nil)) => 1,
            Ok(Some(Value::Bytes(bytes))) => {
                self.buffers[0] = bytes;
                2
            }
            Ok(Some(Value::Object(object))) => {
                // Never recycle an id. A late finalizer cannot release a newer object.
                let Some(id) = self.next.checked_add(1) else {
                    self.buffers[0] = b"session handle space exhausted".to_vec();
                    return 5;
                };
                let kind = if object.is_routine() { 4 } else { 3 };
                self.next = id;
                self.detail = id;
                self.handles.insert(id, object);
                kind
            }
            Err(Error::Condition {
                name,
                major,
                minor,
                report,
            }) => {
                self.detail = u32::from(major) << 16 | u32::from(minor);
                self.buffers[0] = report;
                self.buffers[3] = name.into_bytes();
                5
            }
            Err(error) => {
                self.buffers[0] = error.to_string().into_bytes();
                5
            }
        }
    }
}

/// Consume the arguments. Return the type of the answer (5 for an error).
#[unsafe(no_mangle)]
pub extern "C" fn correxxt_invoke(op: u32, handle: u32) -> u32 {
    STATE.with_borrow_mut(|state| {
        let result = state.invoke(op, handle);
        state.answer(result)
    })
}

/// The object id or the major and minor condition numbers.
#[unsafe(no_mangle)]
pub extern "C" fn correxxt_detail() -> u32 {
    STATE.with_borrow(|state| state.detail)
}

/// The address and length of an answer buffer, valid until the next invocation.
#[unsafe(no_mangle)]
pub extern "C" fn correxxt_buffer(index: usize) -> usize {
    STATE.with_borrow(|state| {
        state
            .buffers
            .get(index)
            .map_or(0, |v| v.as_ptr().expose_provenance())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn correxxt_length(index: usize) -> usize {
    STATE.with_borrow(|state| state.buffers.get(index).map_or(0, Vec::len))
}
