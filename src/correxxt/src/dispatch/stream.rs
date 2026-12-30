//! The `Stream` entry points that answer without opening anything:
//! initialisation, the state and description words, the name queries, and
//! close, flush and uninit. The reading and writing halves are separate work;
//! everything here answers from the name, the file system's metadata, or the
//! state block itself.

mod query;
pub(super) use query::{
    query_exists, query_handle, query_position, query_size, query_streamtype, query_time,
    supplier_mid_line,
};

mod long_io;
mod read;

mod opening;
pub(crate) use opening::OpenedStreams;
mod options;
mod seeking;

use correxxt_cast::CastFrom;
use opening::{Opened, host_number, mode_for, open_as_asked, open_unasked, shares_offset};
use options::{Access, OpenOptions, Records, SeekOptions, Unit};
use read::{read_at, read_line_from, transient_has_data};
use seeking::{Seekable, seek_standard_output, start_of_line};

use correxxt_core::{
    Body, Decoded, HeldBytes, LineOuts, NativeState, ObjRef, StandardStream, StreamState,
    StreamStatus,
};
use correxxt_num::{DIGITS64, Number};

use super::{Cleared, new_instance};
use crate::error::Raised;
use crate::lines::{
    CHUNK, as_position, line_of, lines_after, memory_count, offset_of, pass_line, read_from,
    seek_forward_lines, size_of,
};
use crate::output_lines::TakenOutput;
use crate::{Failure, Interp};

/// The stream's state. One that `init` never set up raises 98.901 (`class.stream.deviation.135`),
/// and one that `uninit` has taken down 48.1.
fn require(interp: &Interp, receiver: ObjRef) -> Result<&StreamState, Failure> {
    match interp.stream(receiver) {
        Some(state) => Ok(state),
        None => Err(no_state(interp, receiver)),
    }
}

/// [`require`] for a caller that changes the state.
fn require_mut(interp: &mut Interp, receiver: ObjRef) -> Result<&mut StreamState, Failure> {
    if interp.stream(receiver).is_none() {
        return Err(no_state(interp, receiver));
    }
    Ok(interp
        .stream_mut(receiver)
        .expect("the state was just found"))
}

/// The refusal of a receiver with no stream state: 98.901 when `init` never
/// ran, which is when the name it keeps was never set, and otherwise 48.1,
/// `uninit` having dropped the state.
fn no_state(interp: &Interp, receiver: ObjRef) -> Failure {
    let set_up = interp
        .pools_of(receiver)
        .is_some_and(|pools| pools.find(b"STREAM_NAME").is_some());
    if set_up {
        Raised::syntax(48, 1, vec![b"Stream not initialized".to_vec()]).into()
    } else {
        Raised::not_initialized(b"a Stream").into()
    }
}

/// The characters of an argument that must have a string value: those of its `makeString` answer, or
/// its own. An object without one is refused in the clause that sent the message.
fn write_text(interp: &mut Interp, value: ObjRef) -> Result<Vec<u8>, Failure> {
    let Some(text) = interp.blamed_string_conversion(value)? else {
        let mut raised = Raised::argument_needs_a_string_value(1);
        marshalling(&mut raised);
        return Err(raised.into());
    };
    Ok(interp.to_text(text).into_owned())
}

/// The qualified path, for the file-system calls below. A standard stream
/// opened once keeps its bare name as the qualified name, which is resolved
/// against the interpreter's directory.
fn qualified_path(interp: &Interp, receiver: ObjRef) -> Result<std::path::PathBuf, Failure> {
    let state = require(interp, receiver)?;
    let path = match state.qualified.first() {
        Some(b'/') => state.qualified.to_vec(),
        _ => crate::builtin::platform::qualify_name(interp, &state.qualified),
    };
    Ok(crate::paths::os_path(&path).to_path_buf())
}

/// One of the three standard streams for `.local`. It is another object than the one that
/// `.stream~new('STDOUT')` makes, open from the start, and its qualified name is its name. `INIT`
/// isn't sent, so the variable that holds the name is set here.
pub(crate) fn standard_stream(
    interp: &mut Interp,
    class: ObjRef,
    which: StandardStream,
) -> Result<ObjRef, Failure> {
    let name: &[u8] = match which {
        StandardStream::In => b"STDIN",
        StandardStream::Out => b"STDOUT",
        StandardStream::Err => b"STDERR",
    };
    let object = new_instance(interp, class)?;
    // Takes no part in finalization: it lives in `.local` for the run and
    // wraps a descriptor this crate did not open, and the sweep would
    // otherwise drop its state before a program's own finalizer writes
    // through it.
    interp.heap.clear_uninit_all(&[object]);
    let named = interp.text(name);
    interp.set_pool_variable(object, class, b"STREAM_NAME", named);
    let mut state = StreamState::new(name.to_vec(), name.into());
    state.standard = Some(which);
    state.status = StreamStatus::Ready;
    state.local = true;
    let Some(held) = interp.heap.get_mut(object) else {
        unreachable!("new_instance just allocated and rooted it")
    };
    let Body::Instance { native, .. } = &mut held.body else {
        unreachable!("new_instance allocates Body::Instance")
    };
    *native = Some(Box::new(NativeState::Stream(Box::new(state))));
    let held = held.body.held_bytes();
    interp.charge_growth(held);
    Ok(object)
}

/// `correxxt_standard_stream(name)`: a new standard stream as
/// [`standard_stream`] builds it for `.local`, where argument 1 is `STDIN`,
/// `STDOUT` or `STDERR`. The class library's `LocalServer` stores what it
/// answers in `.local` when it is created. A library without a `Stream`
/// class answers `.nil`.
pub(super) fn local_standard_stream(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let name = interp.to_text(value).into_owned();
    let which = match name.as_slice() {
        b"STDIN" => StandardStream::In,
        b"STDOUT" => StandardStream::Out,
        b"STDERR" => StandardStream::Err,
        _ => {
            return Err(
                Raised::method_argument_not_in_list(1, "STDIN, STDOUT, STDERR", &name).into(),
            );
        }
    };
    let Some(class) = interp.rexx_package_class(b"STREAM") else {
        return Ok(Some(ObjRef::NIL));
    };
    standard_stream(interp, class, which).map(Some)
}

/// `stream_init`: records the name as written and the path it resolves to.
/// The resolution happens **here**, so a later `DIRECTORY()` cannot move a
/// stream that has already been named.
pub(super) fn init(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let name = match args.first().copied().flatten() {
        Some(value) => interp.to_text(value).into_owned(),
        None => Vec::new(),
    };
    let qualified = crate::builtin::platform::qualify_name(interp, &name);
    let state = StreamState::new(name, qualified.into_boxed_slice());
    let Some(object) = interp.heap.get_mut(receiver) else {
        unreachable!("a live receiver")
    };
    // The receiver may hold a state of another class's, a buffer's among
    // them, where this method was run against it.
    let before = object.body.held_bytes();
    let Body::Instance { native, .. } = &mut object.body else {
        unreachable!("Stream is allocated as Body::Instance")
    };
    *native = Some(Box::new(NativeState::Stream(Box::new(state))));
    let after = object.body.held_bytes();
    interp.heap.release_body_bytes(before);
    // The state counts toward the next collection, as a string's bytes do.
    interp.charge_growth(after);
    Ok(None)
}

/// `std_set`: marks a stream named `STDIN`, `STDOUT` or `STDERR`, with or
/// without a trailing colon. The class library decides which name qualifies and
/// only then sends this, so the marker is taken from the name it recorded.
pub(super) fn std_set(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let state = require_mut(interp, receiver)?;
    let mut upper = state.name.to_ascii_uppercase();
    if upper.last() == Some(&b':') {
        upper.pop();
    }
    state.standard = match upper.as_slice() {
        b"STDIN" => Some(StandardStream::In),
        b"STDOUT" => Some(StandardStream::Out),
        b"STDERR" => Some(StandardStream::Err),
        _ => None,
    };
    Ok(None)
}

/// `handle_set`: marks a `HANDLE:n` stream, `n` an `int`. `HANDLE:0`,
/// `HANDLE:1` and `HANDLE:2` read and write through the standard stream of
/// that number, and any other `n` through a duplicate of descriptor `n`
/// that an open makes (`r[bif.stream.handle]`).
pub(super) fn handle_set(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(Some(value)) = args.first().copied() else {
        return Err(Raised::missing_native_argument(1).into());
    };
    let number = match value.decode() {
        Decoded::SmallInt(number) => Some(number),
        _ => {
            let text = interp.to_text(value);
            Number::parse_bytes(&text).and_then(|number| number.int64_value(DIGITS64))
        }
    };
    let (min, max) = (i64::from(i32::MIN), i64::from(i32::MAX));
    let Some(descriptor) = number.filter(|number| (min..=max).contains(number)) else {
        // A marshalling raise, reported at the sending clause.
        let found = interp.error_name_text(value)?;
        let mut raised =
            Raised::native_argument_outside_range(1, i128::from(min), i128::from(max), &found);
        raised.delivery.lineless = true;
        raised.delivery.internal_package = true;
        return Err(raised.into());
    };
    let which = match descriptor {
        0 => StandardStream::In,
        1 => StandardStream::Out,
        2 => StandardStream::Err,
        _ => {
            require_mut(interp, receiver)?.descriptor = true;
            return Ok(None);
        }
    };
    let state = require_mut(interp, receiver)?;
    state.handle = Some(which);
    state.standard = Some(which);
    Ok(None)
}

/// Whether `receiver` is a stream on standard input, opened, and standard input is a regular
/// file, which it then reads as a persistent stream.
fn standard_input_file(interp: &mut Interp, receiver: ObjRef) -> Result<bool, Failure> {
    let state = require(interp, receiver)?;
    if state.standard != Some(StandardStream::In) || state.status == StreamStatus::Unknown {
        return Ok(false);
    }
    Ok(interp.input_file().is_some())
}

/// Whether `receiver` is a standard or `HANDLE:n` stream nothing has opened,
/// or one closed since, which the queries answer as an unopened stream.
fn unopened_standard(interp: &Interp, receiver: ObjRef) -> Result<bool, Failure> {
    let state = require(interp, receiver)?;
    Ok(state.standard.is_some() && state.status == StreamStatus::Unknown)
}

/// `stream_state`: `UNKNOWN`, `READY`, `NOTREADY` or `ERROR`.
pub(super) fn state(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let word = require(interp, receiver)?.state_word().to_vec();
    Ok(Some(interp.text_built(word)))
}

/// `stream_description`: the state word, a colon, and what more the state
/// knows -- the errno and its text for an error, `EOF` for a stream that read
/// past the end, nothing for the other two.
pub(super) fn description(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let state = require(interp, receiver)?;
    let mut out = state.state_word().to_vec();
    out.push(b':');
    match state.status {
        StreamStatus::NotReady => out.extend_from_slice(b"EOF"),
        StreamStatus::Error(errno) => append_stream_errno(&mut out, errno),
        StreamStatus::Unknown | StreamStatus::Ready => {}
    }
    Ok(Some(interp.text_built(out)))
}

fn append_stream_errno(out: &mut Vec<u8>, errno: i32) {
    out.extend_from_slice(errno.to_string().as_bytes());
    if errno == 0 {
        return;
    }
    // The C library's text for its number, which is the system's on a Unix-like system.
    #[cfg(windows)]
    let text = crate::host::c_error_text(errno);
    #[cfg(not(windows))]
    let text = crate::builtin::rexxutil::messages::strerror(errno);
    if !text.is_empty() {
        out.push(b' ');
        out.extend_from_slice(&text);
    }
}

/// The number that a stream reports for `error`, as the C library numbers errors, and `missing` for
/// an error that has no number of the system's. On Windows the system's own number is put in the C
/// library's terms.
pub(super) fn stream_errno(error: &std::io::Error, missing: i32) -> i32 {
    match error.raw_os_error() {
        #[cfg(windows)]
        Some(number) => crate::host::c_errno(number),
        #[cfg(not(windows))]
        Some(number) => number,
        None => missing,
    }
}

/// `qualify`: the resolved name, whether or not anything is there.
pub(super) fn qualify(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let qualified = require(interp, receiver)?.qualified.to_vec();
    Ok(Some(interp.text_built(qualified)))
}

/// Leaves the stream in `status`, raises NOTREADY for it in the code that uses it
/// (`bif.index.stream.notready`, `class.stream.notready`), and answers `answer`, which is also the
/// condition's result, for when the code goes on.
#[cold]
#[inline(never)]
fn notready(
    interp: &mut Interp,
    receiver: ObjRef,
    status: StreamStatus,
    answer: Vec<u8>,
) -> Result<Option<ObjRef>, Failure> {
    let state = require_mut(interp, receiver)?;
    state.status = status;
    let name = state.name.clone();
    let result = interp.text_built(answer);
    interp.roots.activity_mut().push_temp(result);
    let raised = interp.raise_notready(&name, receiver, result);
    // A SIGNAL ON NOTREADY leaves the clause before it ends: the trapping code's next clause
    // takes a halt asked for meanwhile, such as one that ended the wait or the write.
    if raised.is_err() {
        interp.keep_stream_halt();
    }
    raised?;
    Ok(Some(result))
}

/// `open([options])` and the command OPEN (`bif.stream.open.*`, `class.stream.open`): `READY:`, or
/// `ERROR:` with the host's number. A FIFO opened for reading alone waits for a writer off the
/// baton, so that the other activities run meanwhile ([`open_fifo_for_reading`]).
pub(super) fn open(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let ran = |answer: Option<ObjRef>| Ok(super::NativeStarted::Ran(answer));
    let text = match args.first().copied().flatten() {
        Some(value) => write_text(interp, value)?,
        None => Vec::new(),
    };
    declared_only(args, 1)?;
    let lost = close_before_open(interp, receiver)?;
    let state = require_mut(interp, receiver)?;
    state.status = StreamStatus::Unknown;
    state.mode = correxxt_core::OpenMode::default();
    state.set_append_extent(0);
    let (standard, handle) = (state.standard.is_some(), state.handle.is_some());
    if let Some(number) = lost {
        return ran(refused(interp, receiver, number)?);
    }
    if standard {
        if handle {
            OpenOptions::parse_for_handle(&text)?;
        }
        open_standard(interp, receiver)?;
        return ran(Some(interp.text(b"READY:")));
    }

    let descriptor = stream_descriptor(interp, receiver)?;
    let (options, file) = match descriptor {
        Some(number) => (
            OpenOptions::parse_for_handle(&text)?,
            descriptor_file(number),
        ),
        None => {
            let options = OpenOptions::parse(&text)?;
            let path = qualified_path(interp, receiver)?;
            #[cfg(unix)]
            if options.access == Access::Read && is_fifo(&path) {
                return open_fifo_for_reading(interp, receiver, path, options);
            }
            (
                options,
                open_as_asked(&path, options.access, options.existing),
            )
        }
    };
    ran(finish_open(interp, receiver, descriptor, options, file)?)
}

/// The rest of an OPEN once the host has answered for `file`.
fn finish_open(
    interp: &mut Interp,
    receiver: ObjRef,
    descriptor: Option<i32>,
    options: OpenOptions,
    file: std::io::Result<std::fs::File>,
) -> Result<Option<ObjRef>, Failure> {
    let opened = match file {
        Ok(file) => Opened::new(file),
        Err(error) => return open_failed(interp, receiver, &error),
    };
    let record_length = match options.records {
        None => 0,
        Some(Records::Of(length)) => length,
        Some(Records::AsTheFile) if opened.transient => 1,
        Some(Records::AsTheFile) if opened.size == 0 => {
            return Err(Raised::syntax(93, 0, Vec::new()).into());
        }
        Some(Records::AsTheFile) => opened.size,
    };
    let append = options.existing == Some(options::Existing::Append);
    let write_position = match options.access {
        // A file for reading only has no write position. On a descriptor and a transient stream it
        // is 1.
        Access::Read if descriptor.is_none() && !opened.transient => 0,
        Access::Read => 1,
        Access::Write | Access::Both => opened.end(),
    };
    let state = require_mut(interp, receiver)?;
    if descriptor.is_some() {
        state.qualified = state.name.as_slice().into();
    }
    state.mode = correxxt_core::OpenMode {
        append,
        record_based: options.records.is_some(),
        record_length,
        ..mode_for(options.access)
    };
    state.set_append_extent(if append { opened.size } else { 0 });
    let shared = shares_offset(descriptor.is_some(), &state.qualified);
    state.open = Some(opened.at(write_position, options.nobuffer, shared));
    state.status = StreamStatus::Ready;
    note_open(interp, receiver, shared);
    Ok(Some(interp.text(b"READY:")))
}

/// Whether `path` names a FIFO, following symlinks.
#[cfg(unix)]
fn is_fifo(path: &std::path::Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_fifo())
}

/// What the thread that opens a FIFO for reading and the waiting activity share
/// ([`open_fifo_for_reading`]).
#[cfg(unix)]
#[derive(Default)]
struct FifoShared {
    /// The host's answer, once the thread has it and the activity still wants it.
    answer: Option<std::io::Result<std::fs::File>>,
    /// The activity was halted: an open the system breaks off with `EINTR` is not tried again.
    halting: bool,
    /// The thread has stopped trying: it has stored its answer, or given up after a halt.
    done: bool,
    /// The thread, to break off the open it waits in.
    interrupter: Option<crate::signal::Interrupter>,
}

/// What an OPEN of a FIFO for reading holds while it waits.
#[cfg(unix)]
struct FifoOpening {
    options: OpenOptions,
    mark: std::sync::Arc<crate::builtin::rxsock::EndMark>,
    shared: std::sync::Arc<std::sync::Mutex<FifoShared>>,
    /// The stream's guard lock, held for the wait as for any other OPEN, so that another
    /// activity's CLOSE or OPEN of the stream waits for this one: the bits of its object and its
    /// scope, since a handle is not sent to the helper's side of the wait. Both stay live, the
    /// object as the receiver and the scope as its class.
    guard: Option<(u64, u64)>,
    /// How often a halt has broken the helper's open off without its stopping yet; 0 where no halt
    /// is being served.
    halt_tries: u32,
}

/// An open given up before its helper stopped, as a pinned wait is when a halt ends it: the helper
/// is told to stop and signalled until it has, from a thread of its own, so that no reader of the
/// FIFO stays behind.
#[cfg(unix)]
impl Drop for FifoOpening {
    fn drop(&mut self) {
        {
            let mut state = fifo_shared(&self.shared);
            if state.done {
                return;
            }
            state.halting = true;
        }
        let shared = std::sync::Arc::clone(&self.shared);
        let _ = correxxt_forks::thread::Builder::new()
            .name("correxxt fifo stop".into())
            .spawn(move || signal_until_stopped(&shared));
    }
}

/// Signals a FIFO open's helper, told to stop, until it has, for at most [`FIFO_HALT_TRIES`]
/// pauses; one the signal cannot reach drops what it opens once a writer comes.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "a pause of a host thread between signals to the helper, not a wait of the program"
)]
fn signal_until_stopped(shared: &std::sync::Mutex<FifoShared>) {
    for _ in 0..FIFO_HALT_TRIES {
        {
            let state = fifo_shared(shared);
            if state.done {
                return;
            }
            if let Some(interrupter) = state.interrupter.as_ref() {
                interrupter.interrupt();
            }
        }
        std::thread::sleep(FIFO_HALT_PAUSE);
    }
}

/// How often a halted FIFO open signals its helper before it gives up on the signal reaching the
/// open, a process that ignores or blocks the signal, or restarts the open after it, and waits for
/// a writer, as ooRexx does: with [`FIFO_HALT_PAUSE`], about half a second.
#[cfg(unix)]
pub(super) const FIFO_HALT_TRIES: u32 = 250;

/// The pause between two signals to a halted FIFO open's helper, which the activity spends off the
/// baton.
#[cfg(unix)]
pub(super) const FIFO_HALT_PAUSE: std::time::Duration = std::time::Duration::from_millis(2);

/// The shared state of a FIFO's open, whoever poisoned its lock.
#[cfg(unix)]
fn fifo_shared(shared: &std::sync::Mutex<FifoShared>) -> std::sync::MutexGuard<'_, FifoShared> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// An OPEN for reading of a FIFO, which the host answers only once a writer has opened it. The open
/// runs on a thread of its own, and the activity waits off the baton until it has answered or a
/// halt comes (`bif.stream.open.fifo`, `bif.stream.deviation.280`).
#[cfg(unix)]
fn open_fifo_for_reading(
    interp: &mut Interp,
    receiver: ObjRef,
    path: std::path::PathBuf,
    options: OpenOptions,
) -> Result<super::NativeStarted, Failure> {
    let mark = crate::builtin::rxsock::EndMark::unregistered();
    let shared = std::sync::Arc::new(std::sync::Mutex::from(FifoShared::default()));
    let opening = FifoOpening {
        options,
        mark: std::sync::Arc::clone(&mark),
        shared: std::sync::Arc::clone(&shared),
        guard: None,
        halt_tries: 0,
    };
    let helper_mark = std::sync::Arc::clone(&mark);
    let spawned = correxxt_forks::thread::Builder::new()
        .name("correxxt fifo open".into())
        .spawn(move || open_fifo_on_helper(&path, &shared, &helper_mark));
    if let Err(error) = spawned {
        return Ok(super::NativeStarted::Ran(open_failed(
            interp, receiver, &error,
        )?));
    }
    // The stream's guard lock goes with a wait off the stack, and is released once the OPEN has
    // answered. A pinned wait runs inside this call, whose end releases it as for any OPEN.
    let mut opening = opening;
    if interp.activity.pin_depth == 0 {
        opening.guard =
            (interp.activity.scoped_guard.take()).map(|key| (key.object.bits(), key.scope.bits()));
    }
    crate::builtin::rxsock::park_external_native(
        interp,
        mark,
        Box::new(opening),
        receiver,
        fifo_opened,
    )
}

/// The helper thread of [`open_fifo_for_reading`]: opens `path` for reading, which waits for a
/// writer, and stores the answer. A halt breaks the open off with a signal; the thread then stops
/// without opening anything, so that no reader stays behind for a writer to find.
#[cfg(unix)]
fn open_fifo_on_helper(
    path: &std::path::Path,
    shared: &std::sync::Mutex<FifoShared>,
    mark: &crate::builtin::rxsock::EndMark,
) {
    use rustix::fs::{Mode, OFlags};
    fifo_shared(shared).interrupter = Some(crate::signal::Interrupter::here());
    let answer = loop {
        match rustix::fs::open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()) {
            Err(rustix::io::Errno::INTR) => {
                let mut state = fifo_shared(shared);
                if state.halting {
                    state.done = true;
                    state.interrupter = None;
                    drop(state);
                    mark.end();
                    return;
                }
            }
            opened => {
                break opened
                    .map(std::fs::File::from)
                    .map_err(std::io::Error::from);
            }
        }
    };
    {
        let mut state = fifo_shared(shared);
        state.answer = Some(answer);
        state.done = true;
        state.interrupter = None;
    }
    mark.end();
}

/// The handle whose bits are `bits`, as [`ObjRef::bits`] gave them.
#[cfg(any(unix, windows))]
fn handle_from_bits(bits: u64) -> Option<ObjRef> {
    ObjRef::heap_bits(bits).or_else(|| ObjRef::carried(bits))
}

/// [`open_fifo_for_reading`]'s continuation: the open's answer once the helper has it, after which
/// the stream's guard lock is released. A halt that comes first breaks the helper's open off with a
/// signal, sent again after each short pause off the baton until the helper has stopped. An open
/// that had already succeeded wins, and the stream is opened; otherwise the OPEN fails as an
/// interrupted call does (`bif.stream.deviation.280`). Where the signal does not end the open
/// within [`FIFO_HALT_TRIES`] pauses, the OPEN waits for a writer, as ooRexx's does, and the halt
/// is raised once it has answered.
#[cfg(unix)]
fn fifo_opened(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let Some((mut ended, held)) = crate::builtin::rxsock::take_external(interp) else {
        return Err(
            crate::Loud::scheduler_inconsistency("a FIFO's open resumed with no wait").into(),
        );
    };
    let Ok(mut opening) = held.downcast::<FifoOpening>() else {
        return Err(crate::Loud::scheduler_inconsistency(
            "a FIFO's open resumed with another wait's state",
        )
        .into());
    };
    // A continuation the root driver resumed records its next park; one a pinned wait resumed
    // waits here, in a loop, so that no wait nests in another.
    let pinned = !interp.activity.resuming;
    loop {
        if ended.halted {
            opening.halt_tries = opening.halt_tries.max(1);
        }
        let pause = {
            let mut state = fifo_shared(&opening.shared);
            if state.done || opening.halt_tries == 0 {
                None
            } else if opening.halt_tries <= FIFO_HALT_TRIES {
                state.halting = true;
                if let Some(interrupter) = state.interrupter.as_ref() {
                    interrupter.interrupt();
                }
                opening.halt_tries += 1;
                Some(interp.now() + FIFO_HALT_PAUSE)
            } else {
                // The signal does not reach the open: the helper goes on waiting for a writer.
                state.halting = false;
                opening.halt_tries = 0;
                None
            }
        };
        if fifo_shared(&opening.shared).done {
            break;
        }
        // Woken before the helper stopped: the wait goes on, until the next signal where a halt
        // is served.
        let mark = std::sync::Arc::clone(&opening.mark);
        if !pinned {
            return crate::builtin::rxsock::park_external(
                interp,
                Vec::new(),
                pause,
                mark,
                opening,
                receiver,
                fifo_opened,
            );
        }
        let (again, held) = crate::builtin::rxsock::wait_external_pinned(
            interp,
            Vec::new(),
            pause,
            mark,
            opening,
            receiver,
        )?;
        let Ok(held) = held.downcast::<FifoOpening>() else {
            return Err(crate::Loud::scheduler_inconsistency(
                "a FIFO's open resumed with another wait's state",
            )
            .into());
        };
        (ended, opening) = (again, held);
    }
    let answer = fifo_shared(&opening.shared).answer.take();
    let guard = opening.guard;
    let answered = match answer {
        Some(file) => finish_open(interp, receiver, None, opening.options, file),
        None => {
            let interrupted = std::io::Error::from_raw_os_error(libc::EINTR);
            open_failed(interp, receiver, &interrupted)
        }
    };
    if let Some((object, scope)) = guard
        && let (Some(object), Some(scope)) = (handle_from_bits(object), handle_from_bits(scope))
    {
        interp.release_guard(crate::guards::GuardKey { object, scope });
    }
    answered
}

/// Opens a standard stream, which reads or writes what it did before (`bif.stream.std`). It holds
/// no writes, whatever the options say (`class.stream.standard.unbuffered`).
fn open_standard(interp: &mut Interp, receiver: ObjRef) -> Result<(), Failure> {
    let state = require_mut(interp, receiver)?;
    state.status = StreamStatus::Ready;
    if *state.qualified != *state.name {
        state.qualified = state.name.as_slice().into();
    }
    Ok(())
}

/// The answer of an operation that the host refused with `error`: `ERROR:` and the number, with
/// NOTREADY raised and the stream in that error (`bif.stream.open.result`).
fn open_failed(
    interp: &mut Interp,
    receiver: ObjRef,
    error: &std::io::Error,
) -> Result<Option<ObjRef>, Failure> {
    refused(interp, receiver, host_number(error))
}

/// [`open_failed`] for the error `number`, in the C library's terms.
fn refused(interp: &mut Interp, receiver: ObjRef, number: i32) -> Result<Option<ObjRef>, Failure> {
    notready(
        interp,
        receiver,
        StreamStatus::Error(number),
        format!("ERROR:{number}").into_bytes(),
    )
}

/// Whether an open file is a transient stream: a character device, a FIFO or a socket.
#[cfg(unix)]
fn is_transient(file: &std::fs::File) -> bool {
    use std::os::unix::fs::FileTypeExt;
    file.metadata().is_ok_and(|meta| {
        let kind = meta.file_type();
        kind.is_char_device() || kind.is_fifo() || kind.is_socket()
    })
}

/// Whether an open file is a character or block device.
#[cfg(unix)]
fn is_device(file: &std::fs::File) -> bool {
    use std::os::unix::fs::FileTypeExt;
    file.metadata()
        .is_ok_and(|meta| meta.file_type().is_char_device() || meta.file_type().is_block_device())
}

/// Whether the stream has its file open, after opening it where nothing has, as the first use of a
/// stream does (`bif.index.stream.open`). `for_write` says that the use is a write, which creates a
/// file that is missing. Where the open fails, NOTREADY is raised with `answer` as the result.
fn ensure_open(
    interp: &mut Interp,
    receiver: ObjRef,
    for_write: bool,
    answer: &[u8],
) -> Result<bool, Failure> {
    if require(interp, receiver)?.open.is_some() {
        return Ok(true);
    }
    let descriptor = stream_descriptor(interp, receiver)?;
    let file = match descriptor {
        Some(number) => descriptor_file(number).map(|file| {
            let mode = descriptor_mode(&file);
            (file, mode)
        }),
        None => open_unasked(&qualified_path(interp, receiver)?, for_write),
    };
    let (file, mode) = match file {
        Ok(opened) => opened,
        Err(error) => {
            let status = StreamStatus::Error(host_number(&error));
            notready(interp, receiver, status, answer.to_vec())?;
            return Ok(false);
        }
    };
    let opened = Opened::new(file);
    let write_position = if mode.read_only { 1 } else { opened.end() };
    let state = require_mut(interp, receiver)?;
    if descriptor.is_some() {
        state.qualified = state.name.as_slice().into();
    }
    state.mode = mode;
    state.set_append_extent(0);
    let shared = shares_offset(descriptor.is_some(), &state.qualified);
    state.open = Some(opened.at(write_position, false, shared));
    state.status = StreamStatus::Ready;
    note_open(interp, receiver, shared);
    Ok(true)
}

/// Notes that `receiver` has opened a file, which `shared` says is on a descriptor that someone else
/// can use ([`shares_offset`]). Then the descriptor of every open stream is put where it belongs and
/// kept there, as this one may be a duplicate of any of them: a program can name a number that it was
/// told for a stream closed since, or that it was never told. So no stream has to know who may have
/// its number.
fn note_open(interp: &mut Interp, receiver: ObjRef, shared: bool) {
    if shared {
        interp.opened_streams.share(&mut interp.heap);
    } else {
        interp.opened_streams.add(&mut interp.heap, receiver);
    }
}

/// The descriptor a `HANDLE:n` stream for some `n` other than 0, 1 and 2
/// reads and writes, from its name, and `None` for any other stream. A number
/// no descriptor can have is answered as -1, which an open refuses as
/// `EBADF`.
fn stream_descriptor(interp: &Interp, receiver: ObjRef) -> Result<Option<i32>, Failure> {
    let state = require(interp, receiver)?;
    if !state.descriptor {
        return Ok(None);
    }
    let digits = state.name.get(b"HANDLE:".len()..).unwrap_or_default();
    let number = Number::parse_bytes(digits).and_then(|number| number.int64_value(DIGITS64));
    Ok(Some(
        number.and_then(|n| i32::try_from(n).ok()).unwrap_or(-1),
    ))
}

/// The file a `HANDLE:n` stream opens: a duplicate of descriptor `n`
/// (`r[bif.stream.handle]`).
#[cfg(unix)]
fn descriptor_file(descriptor: i32) -> std::io::Result<std::fs::File> {
    crate::builtin::rxsock_sys::duplicate(descriptor)
        .map(std::fs::File::from)
        .map_err(std::io::Error::from_raw_os_error)
}

/// The mode an implicit open of a `HANDLE:n` stream takes: the access mode the
/// descriptor itself was opened with.
#[cfg(unix)]
fn descriptor_mode(file: &std::fs::File) -> correxxt_core::OpenMode {
    use rustix::fs::OFlags;
    // `O_RDONLY` is no bit at all, on Linux and macOS alike: the access mode is
    // whichever of `O_WRONLY` and `O_RDWR` is set, or neither.
    let access = rustix::fs::fcntl_getfl(file).map_or(OFlags::RDWR, |flags| {
        flags & (OFlags::WRONLY | OFlags::RDWR)
    });
    correxxt_core::OpenMode {
        read_only: access.is_empty(),
        write_only: access == OFlags::WRONLY,
        read_write: access == OFlags::RDWR,
        ..correxxt_core::OpenMode::default()
    }
}

/// Gets the stream ready for a read: open, as [`ensure_open`] does it, and `READY` until the read
/// says otherwise. `false` where it can't be opened.
fn begin_read(interp: &mut Interp, receiver: ObjRef, answer: &[u8]) -> Result<bool, Failure> {
    let ready = ensure_open(interp, receiver, false, answer)?;
    if ready {
        require_mut(interp, receiver)?.status = StreamStatus::Ready;
    }
    Ok(ready)
}

/// Writes what the stream holds before it is read or positioned, and answers the state that a
/// write that fails leaves the stream in. Then nothing is read or moved
/// (`bif.stream.write.failed.read`).
fn settle(open: &mut correxxt_core::OpenFile) -> Result<(), StreamStatus> {
    let transient = open.transient;
    open.flush().map_err(|error| match transient {
        true => StreamStatus::Error(error.raw_os_error().unwrap_or(0)),
        false => StreamStatus::NotReady,
    })
}

/// Gets the stream ready for a write, as [`begin_read`] does for a read. A stream open for reading
/// only refuses it with [`EACCES`] (`bif.stream.open.mode`): `false`, with NOTREADY raised.
fn begin_write(interp: &mut Interp, receiver: ObjRef, answer: &[u8]) -> Result<bool, Failure> {
    if !ensure_open(interp, receiver, true, answer)? {
        return Ok(false);
    }
    let state = require_mut(interp, receiver)?;
    if state.mode.read_only {
        let status = StreamStatus::Error(EACCES);
        notready(interp, receiver, status, answer.to_vec())?;
        return Ok(false);
    }
    state.status = StreamStatus::Ready;
    Ok(true)
}

/// Which standard stream `receiver` is, when it is one. A method asks this
/// before it opens anything: [`ensure_open`] would open a *file* of the name `STDOUT`.
fn standard_of(interp: &Interp, receiver: ObjRef) -> Result<Option<StandardStream>, Failure> {
    Ok(require(interp, receiver)?.standard)
}

/// Which standard stream `receiver` is, if it is one. One that is closed is open afterwards, as the
/// first use of a stream opens it (`bif.index.stream.lifetime`, `bif.stream.handle`).
fn standard_opened(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<Option<StandardStream>, Failure> {
    let state = require(interp, receiver)?;
    let standard = state.standard;
    if standard.is_some() && state.status == StreamStatus::Unknown {
        open_standard(interp, receiver)?;
    }
    Ok(standard)
}

/// Whether this receiver owns persistent stdout independently of the local sink.
fn owned_stdout_alias(interp: &Interp, receiver: ObjRef) -> Result<bool, Failure> {
    let state = require(interp, receiver)?;
    Ok(!state.local && state.handle.is_none() && query::owned_standard_output(interp, receiver)?)
}

/// Standard output as a file that shares the descriptor's offset.
fn output_file() -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    return Ok(rustix::io::dup(std::io::stdout())?.into());
    #[cfg(not(unix))]
    return crate::host::standard_file(1);
}

/// [`output_file`] for `which`, standard output or error.
fn written_descriptor(which: StandardStream) -> std::io::Result<std::fs::File> {
    match which {
        StandardStream::Err => descriptor_file(2),
        _ => output_file(),
    }
}

/// Hands over what the program has written to `which`, standard output or error.
fn hand_over_written(interp: &mut Interp, which: StandardStream) {
    match which {
        StandardStream::Err => interp.hand_over_stderr(),
        _ => interp.hand_over_stdout(),
    }
}

/// Installs the owned stdout duplicate if absent, returning an OS error to the
/// entry point that determines the NOTREADY result.
fn ensure_owned_stdout_file(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<Option<std::io::Error>, Failure> {
    let state = require(interp, receiver)?;
    if state.open.is_some() {
        return Ok(None);
    }
    let file = match output_file() {
        Ok(file) => file,
        Err(error) => return Ok(Some(error)),
    };
    require_mut(interp, receiver)?.open = Some(correxxt_core::OpenFile::standard_output(file));
    Ok(None)
}

/// Closes what an open stream holds before it is opened again, and answers the error of a write
/// that it held and that failed (`bif.stream.write.failed.close`). A program's own stream on standard
/// output keeps its file, with its positions.
fn close_before_open(interp: &mut Interp, receiver: ObjRef) -> Result<Option<i32>, Failure> {
    let owned = owned_stdout_alias(interp, receiver)?;
    release_held(interp, receiver)?;
    let state = require_mut(interp, receiver)?;
    if owned {
        let flushed = state.open.as_mut().map(correxxt_core::OpenFile::flush);
        return Ok(flushed
            .and_then(Result::err)
            .map(|error| host_number(&error)));
    }
    Ok(close_file(state))
}

/// A write of `bytes` to a standard stream: 0, or `residual` with NOTREADY raised. `.STDIN` refuses
/// every write.
fn standard_write(
    interp: &mut Interp,
    receiver: ObjRef,
    which: StandardStream,
    bytes: &[u8],
    residual: &[u8],
) -> Result<Option<ObjRef>, Failure> {
    if which == StandardStream::In {
        return notready(
            interp,
            receiver,
            StreamStatus::Error(EACCES),
            residual.to_vec(),
        );
    }
    if owned_stdout_alias(interp, receiver)? {
        // Preserve writes issued to the local sink before this alias touches
        // the shared descriptor.
        interp.hand_over_stdout();
        let error = match ensure_owned_stdout_file(interp, receiver)? {
            Some(error) => Some(error),
            None => require_mut(interp, receiver)?
                .open
                .as_mut()
                .unwrap()
                .write_standard_output(bytes)
                .err(),
        };
        if let Some(error) = error {
            return notready(
                interp,
                receiver,
                StreamStatus::Error(stream_errno(&error, 0)),
                residual.to_vec(),
            );
        }
        require_mut(interp, receiver)?.status = StreamStatus::Ready;
        return Ok(Some(interp.text(b"0")));
    }
    let state = require_mut(interp, receiver)?;
    state.status = StreamStatus::Ready;
    let (by_handle, local) = (state.handle.is_some(), state.local);
    // No STDOUT or STDERR instance holds a write
    // (r[class.stream.standard.unbuffered]): a program's own hands it over at
    // once, after what SAY and trace output left before it, so that a refusal
    // fails this write; `.local`'s write through the interpreter's buffers, and
    // so do `HANDLE:n` streams. A descriptor the sinks could not write is the
    // stream's error from then on, and so is one this hand-over finds.
    let sink = usize::from(which == StandardStream::Err);
    // A write that a halt broke off failed that write alone: the next one tries the descriptor
    // again, as ooRexx's does.
    #[cfg(unix)]
    if interp.sink_errors[sink] == Some(libc::EINTR) {
        interp.sink_errors[sink] = None;
    }
    let before = crate::standard_streams::halts();
    if interp.sink_errors[sink].is_none() {
        if by_handle && which == StandardStream::Out {
            interp.write_out_by_handle(bytes);
        } else {
            emit(interp, which, bytes);
        }
        if !local && !by_handle {
            hand_over_standard(interp, receiver)?;
        }
    }
    if let Some(errno) = interp.sink_errors[sink] {
        let raised = notready(
            interp,
            receiver,
            StreamStatus::Error(errno),
            residual.to_vec(),
        );
        // The halt that broke the write off is queued now, before the call that wrote returns
        // (`r[bif.charout.std.halt]`): measured against ooRexx, through CHAROUT, LINEOUT and the
        // methods of `.OUTPUT` the writing clause then takes it ahead of its NOTREADY handler,
        // and a write to a `STDOUT` stream object takes it as any other halt request.
        #[cfg(unix)]
        if errno == libc::EINTR && raised.is_ok() {
            interp.serve_signal_now();
        }
        return raised;
    }
    // A halting signal that came while the write went on, which then completed, is the writing
    // clause's HALT too, as in ooRexx (`r[bif.charout.std.halt]`).
    #[cfg(unix)]
    if crate::standard_streams::halts() != before {
        interp.raise_write_halt()?;
    }
    #[cfg(not(unix))]
    let _ = before;
    Ok(Some(interp.text(b"0")))
}

/// Writes `bytes` to the descriptor standard stream `which` stands for.
fn emit(interp: &mut Interp, which: StandardStream, bytes: &[u8]) {
    match which {
        StandardStream::Out => interp.write_out(bytes),
        StandardStream::Err => interp.write_err(bytes),
        StandardStream::In => {}
    }
}

/// Hands the interpreter's standard output buffer to its descriptor before an
/// owned stdout alias flushes, closes or reopens, so that what the alias
/// writes follows it, as a flush, a close, a reopen and an `UNINIT` do.
fn release_held(interp: &mut Interp, receiver: ObjRef) -> Result<(), Failure> {
    if owned_stdout_alias(interp, receiver)? {
        interp.hand_over_stdout();
    }
    Ok(())
}

/// Whether the descriptor behind a standard stream is transient, as the
/// `Invocation` reported it. **Not read from this process**: the interpreter
/// writes to a buffer rather than a descriptor, so the host's own fds say
/// nothing about the embedding's, and reading them made one program answer
/// differently under a binary, a test harness and a library.
fn standard_is_transient(interp: &Interp, which: StandardStream) -> bool {
    interp.standard_transient[match which {
        StandardStream::In => 0,
        StandardStream::Out => 1,
        StandardStream::Err => 2,
    }]
}

/// Positioning a transient stream is 93.958, and a standard stream reaches that
/// check by what the `Invocation` says rather than by an `OpenFile` it does not
/// have. **Only when the descriptor is transient**: the same `CHAROUT( ,
/// 'xxxxx', 15)` answers `0` and writes when fd 1 is a regular file and raises
/// when it is a pipe.
fn refuse_transient_position(
    interp: &Interp,
    which: StandardStream,
    positioned: bool,
) -> Result<(), Failure> {
    if positioned && standard_is_transient(interp, which) {
        return Err(Raised::transient_positioning().into());
    }
    Ok(())
}

/// `stream_charin`: `length` characters from `start`, or from the read
/// position. A short read raises `NOTREADY` and answers what it got, and
/// leaves `NOTREADY:EOF` whether it got some or nothing. A `start` past the
/// end is `NOTREADY:EOF` before anything is read.
pub(super) fn charin(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    read_off_baton(interp, receiver, args, Reading::CharIn)
}

/// The read of [`charin`] itself.
fn charin_now(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let start = optional_position(interp, args.first().copied().flatten(), 1)?;
    let length = match args.get(1).copied().flatten() {
        Some(value) => whole_number(interp, value, 2)?,
        None => 1,
    };
    declared_only(args, 2)?;
    if let Some(which) = standard_opened(interp, receiver)? {
        refuse_transient_position(interp, which, start.is_some())?;
        let start = start.map(positive).transpose()?;
        let StandardStream::In = which else {
            // Nothing is read from an output stream: a zero-length ask
            // answers the null string and any other raises NOTREADY.
            if length == 0 {
                return Ok(Some(interp.text(b"")));
            }
            return unreadable(interp, receiver);
        };
        if let Some(start) = start {
            match interp.input_seek_char(start) {
                None => return Err(Raised::transient_positioning().into()),
                Some(false) => {
                    return notready(interp, receiver, StreamStatus::NotReady, Vec::new());
                }
                Some(true) => {}
            }
        }
        let wanted = usize::try_from(length).unwrap_or(usize::MAX);
        // A zero-length ask reads nothing and leaves the state alone, as it
        // does on the file path: `.stdin~charin( , 0)` answers the
        // null string and `~description` stays `READY:`, where treating it as
        // a read of nothing would leave `NOTREADY:EOF`.
        if wanted == 0 {
            return Ok(Some(interp.text(b"")));
        }
        let read = if read::parks() {
            match interp.input_bytes_unless_waiting(wanted)? {
                Some(read) => Some(read),
                // The chunk is on its way: the activity parks, and the read runs again.
                None => {
                    read::park_for_stdin();
                    return Ok(None);
                }
            }
        } else {
            interp.input_bytes(wanted)?
        };
        let Some(read) = read else {
            // A HALT that a signal asks for ended the wait as a read that
            // fails (`r[bif.charin.transient]`).
            return notready(
                interp,
                receiver,
                StreamStatus::Error(libc::EINTR),
                Vec::new(),
            );
        };
        // Asking for 50 of six bytes answers all six and leaves
        // `NOTREADY:EOF`, asking for exactly six stays `READY:`, and a further
        // ask reads past the end, which is `NOTREADY:EOF` too
        // (rexxref streamclasses.xml:1638-1652).
        let status = match read.len() {
            0 => StreamStatus::NotReady,
            got if got < wanted => StreamStatus::NotReady,
            _ => StreamStatus::Ready,
        };
        if status != StreamStatus::Ready {
            return notready(interp, receiver, status, read);
        }
        require_mut(interp, receiver)?.status = status;
        return Ok(Some(interp.text_built(read)));
    }
    if !begin_read(interp, receiver, b"")? {
        return Ok(Some(interp.text(b"")));
    }
    let state = require_mut(interp, receiver)?;
    let write_only = state.mode.write_only;
    let Some(open) = state.open.as_mut() else {
        return Ok(Some(interp.text(b"")));
    };
    let start = match start {
        Some(_) if open.transient => return Err(Raised::transient_positioning().into()),
        Some(start) => Some(as_position(positive(start)?)),
        None => None,
    };
    if (length > 0 || !open.transient)
        && let Err(status) = settle(open)
    {
        return notready(interp, receiver, status, Vec::new());
    }
    if let Some(start) = start {
        if start > as_position(size_of(open.written())) {
            return notready(interp, receiver, StreamStatus::NotReady, Vec::new());
        }
        open.read_position = start;
    }
    let at = open.read_position;
    let wanted = usize::try_from(length).unwrap_or(usize::MAX);
    if wanted == 0 {
        return Ok(Some(interp.text(b"")));
    }
    if write_only {
        return unreadable(interp, receiver);
    }
    // A read that fails reports its errno: `EBADF` on a stream
    // opened write-only is `ERROR:9`.
    let transient = open.transient;
    let read = match read_at(open, offset_of(at), wanted) {
        Ok(read) => read,
        // The data has yet to come: the activity waits off the baton, and the read runs again.
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
        Err(error) => {
            // A HALT that a signal asks for ends the wait of a transient
            // stream as a failed read, and is taken at the end of this
            // clause (`r[bif.charin.transient]`).
            if transient && error.kind() == std::io::ErrorKind::Interrupted {
                interp.serve_signal_now();
            }
            let errno = stream_errno(&error, 0);
            return notready(interp, receiver, StreamStatus::Error(errno), Vec::new());
        }
    };
    if read.is_empty() {
        // A read past the end is `NOTREADY:EOF`, as LINEIN's is
        // (rexxref streamclasses.xml:1638-1652).
        return notready(interp, receiver, StreamStatus::NotReady, Vec::new());
    }
    open.read_position = position_after(at, read.len());
    if read.len() < wanted {
        return notready(interp, receiver, StreamStatus::NotReady, read);
    }
    Ok(Some(interp.text_built(read)))
}

/// The reads that wait off the baton for a pipe or FIFO's data ([`read_off_baton`]).
#[derive(Clone, Copy)]
enum Reading {
    CharIn,
    LineIn,
    ArrayIn,
    Chars,
    Lines,
}

impl Reading {
    /// The read itself, as the entry point of its name runs it.
    #[inline(always)]
    fn run(
        self,
        interp: &mut Interp,
        receiver: ObjRef,
        args: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, Failure> {
        match self {
            Reading::CharIn => charin_now(interp, receiver, args),
            Reading::LineIn => linein_now(interp, receiver, args),
            Reading::ArrayIn => arrayin_now(interp, receiver, args),
            Reading::Chars => chars_now(interp, receiver, args),
            Reading::Lines => lines_now(interp, receiver, args),
        }
    }

    /// What the read answers when a halt has ended its wait: the answer of a read that fails.
    #[cfg(any(unix, windows))]
    fn halted(self, interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
        let interrupted = StreamStatus::Error(libc::EINTR);
        match self {
            // What the read had taken stays for the next read (`r[bif.charin.transient]`,
            // `r[bif.linein.transient]`).
            Reading::CharIn | Reading::LineIn => {
                notready(interp, receiver, interrupted, Vec::new())
            }
            Reading::ArrayIn => {
                notready(interp, receiver, interrupted, Vec::new())?;
                Ok(None)
            }
            // CHARS and LINES answer 0 without waiting until the next read, as after a signal
            // that ended their read (`r[bif.chars.transient]`).
            Reading::Chars | Reading::Lines => {
                if let Some(open) = require_mut(interp, receiver)?.open.as_mut() {
                    open.lookahead = correxxt_core::Lookahead::Interrupted;
                }
                Ok(Some(interp.text(b"0")))
            }
        }
    }
}

/// Runs `reading` with a read of a pipe or FIFO that would wait for data parking the activity
/// instead, until the data or the end of input comes or a halt ends the wait, and then running
/// the read again; the other activities run meanwhile (`bif.linein.transient`), also for a
/// stream of records.
#[inline(always)]
fn read_off_baton(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    reading: Reading,
) -> Result<super::NativeStarted, Failure> {
    let (answer, wait) = run_off_baton(interp, receiver, args, reading)?;
    match wait {
        None => Ok(super::NativeStarted::Ran(answer)),
        Some(read::Wait::Descriptor(waiting)) => {
            park_read(interp, receiver, args, reading, waiting)
        }
        Some(read::Wait::Stdin) => park_stdin_read(interp, receiver, args, reading),
    }
}

/// [`read_off_baton`]'s park, once its read would have waited on `descriptor`.
#[cold]
#[inline(never)]
#[cfg_attr(
    target_family = "wasm",
    expect(
        clippy::needless_pass_by_ref_mut,
        reason = "no read parks on this host"
    )
)]
fn park_read(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    reading: Reading,
    waiting: read::Waiting,
) -> Result<super::NativeStarted, Failure> {
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (&interp, receiver, args, reading, waiting);
        Err(crate::Loud::scheduler_inconsistency("a read parked off Unix").into())
    }
    #[cfg(any(unix, windows))]
    let kept = read_kept(interp, receiver, args);
    // The stream's guard lock goes with a wait off the stack, and is released once the read has
    // answered. A pinned wait runs inside this call, whose end releases it as for any read.
    #[cfg(any(unix, windows))]
    let guard = if interp.activity.pin_depth == 0 {
        (interp.activity.scoped_guard.take()).map(|key| (key.object.bits(), key.scope.bits()))
    } else {
        None
    };
    #[cfg(any(unix, windows))]
    crate::builtin::rxsock::park_descriptor_native(
        interp,
        watched(&waiting),
        Box::new(ReadWait {
            reading,
            guard,
            #[cfg(unix)]
            watch: waiting.watch,
        }),
        kept,
        read_resumed,
    )
}

/// [`read_off_baton`]'s park, once its read of standard input would have waited for the chunk
/// a pool thread reads: the activity parks until that chunk is posted or a halt ends the wait,
/// and the other activities run meanwhile (`conc.activities.read`). The stream's guard lock is
/// given up for the wait, as a queue's `lineIn` gives it up, so that another activity's read of
/// standard input parks behind this one ([`Interp::input_held_by_other`]).
#[cold]
#[inline(never)]
fn park_stdin_read(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    reading: Reading,
) -> Result<super::NativeStarted, Failure> {
    let kept = stdin_read_kept(interp, receiver, args, reading);
    if let Some(key) = interp.activity.scoped_guard.take() {
        interp.release_guard(key);
    }
    interp.park_native(
        crate::scheduler::ParkReason::Input,
        stdin_read_resumed,
        kept,
    )
}

/// The receiver, the arguments and the kind of a read of standard input that parks, in one
/// array that the wait keeps: the kind last, as its number.
fn stdin_read_kept(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    reading: Reading,
) -> ObjRef {
    let mut slots = Vec::with_capacity(args.len() + 2);
    slots.push(Some(receiver));
    slots.extend_from_slice(args);
    // The digit that `stdin_read_resumed` reads back.
    let digit = match reading {
        Reading::CharIn => b'0',
        Reading::LineIn => b'1',
        Reading::ArrayIn => b'2',
        Reading::Chars => b'3',
        Reading::Lines => b'4',
    };
    let kind = interp.text(&[digit]);
    slots.push(Some(kind));
    let kept = interp.alloc_charged(correxxt_core::BehaviourId::ARRAY, Body::array(slots));
    interp.roots.activity_mut().push_temp(kept);
    kept
}

/// [`park_stdin_read`]'s continuation: the read again, which parks once more where the line or
/// the count has still not come, or the answer of a read a halt ended
/// (`r[bif.linein.stdin.halt]`, `r[bif.charin.transient]`).
fn stdin_read_resumed(interp: &mut Interp, kept: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let slots = interp.array_slots_of(kept).unwrap_or_default();
    let (Some(Some(receiver)), Some(Some(kind))) = (slots.first().copied(), slots.last().copied())
    else {
        return Err(
            crate::Loud::scheduler_inconsistency("a standard input read lost its stream").into(),
        );
    };
    let reading = match interp.to_text(kind).first() {
        Some(b'0') => Reading::CharIn,
        Some(b'1') => Reading::LineIn,
        Some(b'2') => Reading::ArrayIn,
        Some(b'3') => Reading::Chars,
        Some(b'4') => Reading::Lines,
        _ => {
            return Err(crate::Loud::scheduler_inconsistency(
                "a standard input read lost its kind",
            )
            .into());
        }
    };
    let args = &slots[1..slots.len() - 1];
    // Run by the pinned wait of `park_native`, not by the root driver, a read that has to wait
    // again waits here, as the first wait did; a park recorded now would answer `kept`.
    let pinned = !interp.activity.resuming;
    loop {
        if std::mem::take(&mut interp.activity.woken_by_halt) {
            interp.input_interrupted();
            return stdin_read_halted(interp, receiver, reading);
        }
        let (answer, wait) = run_off_baton(interp, receiver, args, reading)?;
        match wait {
            None => return Ok(answer),
            #[cfg(any(unix, windows))]
            Some(read::Wait::Stdin) if !pinned => {
                return interp.park_rust_answer(
                    crate::scheduler::ParkReason::Input,
                    stdin_read_resumed,
                    kept,
                );
            }
            // WebAssembly has no pool thread to read the chunk, so the read is made here and
            // never waits for it to be posted.
            #[cfg(not(any(unix, windows)))]
            Some(read::Wait::Stdin) if !pinned => {
                return Err(crate::Loud::scheduler_inconsistency(
                    "a standard input read parked without a pool thread",
                )
                .into());
            }
            Some(read::Wait::Stdin) => {
                if let Some(failure) =
                    interp.pinned_wait_retested(crate::scheduler::ParkReason::Input)
                {
                    return Err(failure);
                }
            }
            Some(read::Wait::Descriptor(_)) => {
                return Err(crate::Loud::scheduler_inconsistency(
                    "a standard input read parked for a pipe",
                )
                .into());
            }
        }
    }
}

/// What a read of standard input answers when a halt has ended its wait: LINEIN the null string
/// with NOTREADY, CHARIN the null string with the state of a read the halt interrupted
/// (`r[bif.linein.stdin.halt]`, `r[bif.charin.transient]`), as when a halt ends the wait of one
/// that holds the baton.
fn stdin_read_halted(
    interp: &mut Interp,
    receiver: ObjRef,
    reading: Reading,
) -> Result<Option<ObjRef>, Failure> {
    match reading {
        Reading::LineIn => {
            notready(interp, receiver, StreamStatus::NotReady, Vec::new())?;
            Ok(Some(interp.text(b"")))
        }
        Reading::ArrayIn => {
            notready(interp, receiver, StreamStatus::NotReady, Vec::new())?;
            Ok(None)
        }
        Reading::CharIn => notready(
            interp,
            receiver,
            StreamStatus::Error(libc::EINTR),
            Vec::new(),
        ),
        Reading::Chars | Reading::Lines => Ok(Some(interp.text(b"0"))),
    }
}

/// What a read that waits for a pipe or FIFO's data holds while it waits.
#[cfg(any(unix, windows))]
struct ReadWait {
    reading: Reading,
    /// The stream's guard lock, held for the wait, so that another activity's CLOSE of the stream
    /// waits for the read: the bits of its object and its scope, as [`FifoOpening`]'s.
    guard: Option<(u64, u64)>,
    /// The descriptor the wait polls in the FIFO's place, where the read made one
    /// ([`read::Waiting`]), kept open for as long as the wait polls it.
    #[cfg(unix)]
    watch: Option<std::os::fd::OwnedFd>,
}

/// The descriptor a read waits on; none on Windows, where the wait tries the read again.
#[cfg(any(unix, windows))]
fn watched(waiting: &read::Waiting) -> Option<crate::builtin::rxsock_sys::SocketId> {
    #[cfg(unix)]
    return Some(waiting.descriptor);
    #[cfg(windows)]
    {
        let read::Waiting {} = waiting;
        None
    }
}

/// `reading` run once, with a wait for data parking it where the stream is not one of records:
/// its answer, and the descriptor a read that would have waited waits on instead.
#[inline(always)]
fn run_off_baton(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    reading: Reading,
) -> Result<(Option<ObjRef>, Option<read::Wait>), Failure> {
    let state = require(interp, receiver)?;
    // A stream open on a file that is not transient never waits, so its read skips the
    // bookkeeping of one that might: an ordinary file reads as fast as before.
    let may_wait = state.open.as_ref().is_none_or(|open| open.transient);
    if !may_wait {
        return Ok((reading.run(interp, receiver, args)?, None));
    }
    let off = read::OffBaton::enter();
    let answer = reading.run(interp, receiver, args);
    drop(off);
    // Taken also where the read failed, so that no later read finds it.
    let wait = read::take_wait();
    Ok((answer?, wait))
}

/// The receiver and the arguments of a read that waits, in one array that the wait keeps.
#[cfg(any(unix, windows))]
fn read_kept(interp: &mut Interp, receiver: ObjRef, args: &[Option<ObjRef>]) -> ObjRef {
    let mut slots = Vec::with_capacity(args.len() + 1);
    slots.push(Some(receiver));
    slots.extend_from_slice(args);
    let kept = interp.alloc_charged(correxxt_core::BehaviourId::ARRAY, Body::array(slots));
    interp.roots.activity_mut().push_temp(kept);
    kept
}

/// [`read_off_baton`]'s continuation: the read again, or the answer of a read that fails where
/// a halt ended the wait; then the stream's guard lock is released. A continuation that a pinned
/// wait resumed waits for more data in a loop of pinned waits of its own, as [`fifo_opened`] does.
#[cfg(any(unix, windows))]
fn read_resumed(interp: &mut Interp, kept: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let Some((mut ended, held)) = crate::builtin::rxsock::take_external(interp) else {
        return Err(
            crate::Loud::scheduler_inconsistency("a stream read resumed with no wait").into(),
        );
    };
    let mut wait = read_wait(held)?;
    let slots = interp.array_slots_of(kept).unwrap_or_default();
    let Some(Some(receiver)) = slots.first().copied() else {
        return Err(crate::Loud::scheduler_inconsistency("a stream read lost its stream").into());
    };
    let pinned = !interp.activity.resuming;
    let answered = loop {
        if ended.halted {
            break wait.reading.halted(interp, receiver);
        }
        let (answer, descriptor) = match run_off_baton(interp, receiver, &slots[1..], wait.reading)
        {
            Ok(ran) => ran,
            Err(failure) => break Err(failure),
        };
        let waiting = match descriptor {
            None => break Ok(answer),
            Some(read::Wait::Descriptor(waiting)) => waiting,
            // A pipe's read reads no standard input.
            Some(read::Wait::Stdin) => {
                break Err(crate::Loud::scheduler_inconsistency(
                    "a pipe's read parked for standard input",
                )
                .into());
            }
        };
        let descriptor = watched(&waiting);
        #[cfg(unix)]
        {
            wait.watch = waiting.watch;
        }
        if !pinned {
            return crate::builtin::rxsock::park_descriptor(
                interp,
                descriptor,
                wait,
                kept,
                read_resumed,
            );
        }
        let (again, held) =
            crate::builtin::rxsock::wait_descriptor_pinned(interp, descriptor, wait, kept)?;
        (ended, wait) = (again, read_wait(held)?);
    };
    if let Some((object, scope)) = wait.guard
        && let (Some(object), Some(scope)) = (handle_from_bits(object), handle_from_bits(scope))
    {
        interp.release_guard(crate::guards::GuardKey { object, scope });
    }
    answered
}

/// The state a read's wait held, back from the wait.
#[cfg(any(unix, windows))]
fn read_wait(held: Box<dyn std::any::Any + Send>) -> Result<Box<ReadWait>, Failure> {
    held.downcast::<ReadWait>().map_err(|_| {
        crate::Loud::scheduler_inconsistency("a stream read resumed with another wait's state")
            .into()
    })
}

/// A read on a stream opened WRITE, which is write-only (rexxref
/// funct.xml:4302): nothing is read, and the stream raises `NOTREADY` in the
/// `ERROR` state with the errno a read of a write-only descriptor gets.
#[cold]
#[inline(never)]
fn unreadable(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    notready(interp, receiver, StreamStatus::Error(EBADF), Vec::new())
}

/// The errno of a read on a descriptor open only for writing.
const EBADF: i32 = libc::EBADF;

/// `stream_linein`: one line from `line`, or from the read position. At the
/// end of the file the answer is the null string and the state is
/// `NOTREADY:EOF`.
pub(super) fn linein(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    read_off_baton(interp, receiver, args, Reading::LineIn)
}

/// The read of [`linein`] itself.
fn linein_now(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let line = optional_position(interp, args.first().copied().flatten(), 1)?;
    let count = match args.get(1).copied().flatten() {
        Some(value) => whole_number(interp, value, 2)?,
        None => 1,
    };
    declared_only(args, 2)?;
    if !matches!(count, 0 | 1) {
        return Err(Raised::syntax(93, 0, Vec::new()).into());
    }
    if let Some(which) = standard_opened(interp, receiver)? {
        refuse_transient_position(interp, which, line.is_some())?;
        let line = line.map(positive).transpose()?;
        let StandardStream::In = which else {
            if count == 0 {
                return Ok(Some(interp.text(b"")));
            }
            return unreadable(interp, receiver);
        };
        if let Some(line) = line
            && !interp.input_seek_line(line)
        {
            return Err(Raised::transient_positioning().into());
        }
    } else {
        if !begin_read(interp, receiver, b"")? {
            return Ok(Some(interp.text(b"")));
        }
        if let Some(open) = require_mut(interp, receiver)?.open.as_mut()
            && (!open.transient || line.is_none() && count > 0)
            && let Err(status) = settle(open)
        {
            return notready(interp, receiver, status, Vec::new());
        }
        if let Some(line) = line
            && !write_only(interp, receiver)?
            && let Err(status) = seek_to_line(interp, receiver, line)?
        {
            return notready(interp, receiver, status, Vec::new());
        }
    }
    if count == 0 {
        return Ok(Some(interp.text(b"")));
    }
    if write_only(interp, receiver)? {
        return unreadable(interp, receiver);
    }
    if let Some(record_length) = record_length(interp, receiver)? {
        // The rest of the current record: a short one, or nothing at all, is
        // `NOTREADY:EOF` answering what it got.
        let read = read_record(interp, receiver, record_length)?;
        let wanted = record_remainder(read.from, record_length);
        // A record of a pipe whose data has yet to come waits off the baton, keeping what came.
        if read.bytes.is_empty() && read::waits() {
            return Ok(None);
        }
        if read.bytes.is_empty() {
            return notready(interp, receiver, past_the_end(read.errno), Vec::new());
        }
        if read.bytes.len() < wanted {
            return notready(interp, receiver, StreamStatus::NotReady, read.bytes);
        }
        return Ok(Some(interp.text_built(read.bytes)));
    }
    Ok(match next_line(interp, receiver)? {
        Some(text) => Some(interp.text_built(text)),
        None if read::waits() => None,
        None => Some(interp.text(b"")),
    })
}

/// Whether the stream is open WRITE, and so reads nothing.
fn write_only(interp: &Interp, receiver: ObjRef) -> Result<bool, Failure> {
    let state = require(interp, receiver)?;
    Ok(state.open.is_some() && state.mode.write_only)
}

/// The state a read that got nothing leaves: `NOTREADY` past the end
/// (rexxref streamclasses.xml:1638-1652), `ERROR` for a read that failed.
fn past_the_end(errno: i32) -> StreamStatus {
    if errno == 0 {
        StreamStatus::NotReady
    } else {
        StreamStatus::Error(errno)
    }
}

/// The record length of an open `BINARY` stream, `None` for a line stream.
fn record_length(interp: &Interp, receiver: ObjRef) -> Result<Option<u64>, Failure> {
    let state = require(interp, receiver)?;
    let record_based = state.open.is_some() && state.mode.record_based;
    Ok((record_based && state.mode.record_length > 0).then_some(state.mode.record_length))
}

/// What is left of the record holding `position`: a whole record unless a
/// character operation stopped inside one.
fn rest_of_record(position: i64, record_length: u64) -> u64 {
    let length = as_position(record_length);
    offset_of(length - (position - 1).rem_euclid(length))
}

/// [`rest_of_record`] as the length of a read, which gets no more than memory holds.
fn record_remainder(position: i64, record_length: u64) -> usize {
    usize::try_from(rest_of_record(position, record_length)).unwrap_or(usize::MAX)
}

/// Writes `data` at `at` and blanks behind it, `room` characters in all, and moves the write position
/// behind each part that is written. So where the system refuses the blanks, the position is behind
/// the part of the record that was taken (`bif.stream.write.failed`). A record can be longer than
/// memory (`bif.stream.open.binary`), so no more than a part of the blanks is built at a time.
fn write_with_blanks(
    open: &mut correxxt_core::OpenFile,
    at: i64,
    data: &[u8],
    room: u64,
) -> std::io::Result<()> {
    const BLANKS: [u8; 256] = [b' '; 256];
    let mut at = at;
    let mut put = |bytes: &[u8]| {
        write_open(open, at, bytes)?;
        at = position_after(at, bytes.len());
        open.write_position = at;
        std::io::Result::Ok(())
    };
    if !data.is_empty() {
        put(data)?;
    }
    let mut left = room - u64::cast_from(data.len());
    while left > 0 {
        let part = usize::try_from(left).map_or(BLANKS.len(), |left| left.min(BLANKS.len()));
        put(&BLANKS[..part])?;
        left -= u64::cast_from(part);
    }
    Ok(())
}

/// One record read from the read position.
struct RecordRead {
    /// The read position the record started at.
    from: i64,
    bytes: Vec<u8>,
    /// The errno of a read that failed, and 0 otherwise.
    errno: i32,
}

/// Reads the rest of the current record and moves the read position past
/// what it got. A failed read reads nothing and carries its errno.
fn read_record(
    interp: &mut Interp,
    receiver: ObjRef,
    record_length: u64,
) -> Result<RecordRead, Failure> {
    let state = require_mut(interp, receiver)?;
    let Some(open) = state.open.as_mut() else {
        return Ok(RecordRead {
            from: 1,
            bytes: Vec::new(),
            errno: 0,
        });
    };
    let from = open.read_position;
    let wanted = record_remainder(from, record_length);
    let (bytes, errno) = match read_at(open, offset_of(from), wanted) {
        Ok(bytes) => (bytes, 0),
        Err(error) => (Vec::new(), stream_errno(&error, 0)),
    };
    open.read_position = position_after(from, bytes.len());
    Ok(RecordRead { from, bytes, errno })
}

/// One line from the read position, or `None` when there is none: the reading
/// half of `stream_linein`, shared with `stream_arrayin` so the two cannot
/// grow separate answers at the end of input.
///
/// **The end of input raises here.** Whether the caller sees that as an error
/// is [`Interp::raise_notready`]'s decision, and a `SIGNAL ON NOTREADY` makes
/// it one -- which is how the orx `arrayIn` ends its fill and answers the
/// array it passed in.
fn next_line(interp: &mut Interp, receiver: ObjRef) -> Result<Option<Vec<u8>>, Failure> {
    if let Some(which) = standard_opened(interp, receiver)? {
        let StandardStream::In = which else {
            return Ok(None);
        };
        let line = if read::parks() {
            match interp.input_line_unless_waiting()? {
                Some(line) => line,
                // The chunk is on its way: the activity parks, and the read runs again.
                None => {
                    read::park_for_stdin();
                    return Ok(None);
                }
            }
        } else {
            interp.input_line()?
        };
        return match line {
            Some(text) => {
                // A read that succeeds clears whatever a refused write left:
                // `.stdin~lineout` leaves `ERROR:13` and the next
                // `.stdin~linein` reads its line and answers `READY:` again.
                require_mut(interp, receiver)?.status = StreamStatus::Ready;
                Ok(Some(text))
            }
            None => {
                notready(interp, receiver, StreamStatus::NotReady, Vec::new())?;
                Ok(None)
            }
        };
    }
    if !ensure_open(interp, receiver, false, b"")? {
        return Ok(None);
    }
    let state = require_mut(interp, receiver)?;
    let Some(open) = state.open.as_mut() else {
        return Ok(None);
    };
    let at = open.read_position;
    let transient = open.transient;
    match read_line_from(open, offset_of(at)) {
        Ok(Some(line)) => {
            open.read_position = line.next;
            pass_line(open, at, line.next, line.ended);
            Ok(Some(line.text))
        }
        // The rest of the line has yet to come: the activity waits off the baton, and the read
        // runs again with what it read kept.
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
        // A HALT that a signal asks for ends the wait of a transient stream as
        // a read that fails, taken at the end of this clause; the part of the
        // line read so far waits for the next read (`r[bif.linein.transient]`).
        Err(error) if transient && error.kind() == std::io::ErrorKind::Interrupted => {
            interp.serve_signal_now();
            let errno = stream_errno(&error, 0);
            notready(interp, receiver, StreamStatus::Error(errno), Vec::new())?;
            Ok(None)
        }
        Ok(None) | Err(_) => {
            notready(interp, receiver, StreamStatus::NotReady, Vec::new())?;
            Ok(None)
        }
    }
}

/// `stream_arrayin`: fills the caller's array with the lines that are left.
///
/// **The array is the orx `arrayIn`'s own**, built as `.array~new(self~lines)`
/// and filled in place, and this answers nothing: the end of input raises, and
/// that method's `SIGNAL ON NOTREADY` is what returns the array. Appending is
/// right despite the array arriving pre-sized,
/// `.array~new(3)` holds no items and the first append lands on slot 1.
pub(super) fn arrayin(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    read_off_baton(interp, receiver, args, Reading::ArrayIn)
}

/// The read of [`arrayin`] itself.
fn arrayin_now(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(array) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    if standard_opened(interp, receiver)?.is_none() {
        if !begin_read(interp, receiver, b"")? {
            return Ok(None);
        }
        if let Some(open) = require_mut(interp, receiver)?.open.as_mut()
            && let Err(status) = settle(open)
        {
            notready(interp, receiver, status, Vec::new())?;
            return Ok(None);
        }
    }
    if write_only(interp, receiver)? {
        unreadable(interp, receiver)?;
        return Ok(None);
    }
    // A record stream appends a record at a time, a short last one included,
    // and ends on the read that gets nothing.
    if let Some(record_length) = record_length(interp, receiver)? {
        loop {
            let read = read_record(interp, receiver, record_length)?;
            if read.bytes.is_empty() && read::waits() {
                return Ok(None);
            }
            if read.bytes.is_empty() {
                notready(interp, receiver, past_the_end(read.errno), Vec::new())?;
                return Ok(None);
            }
            let item = interp.text_built(read.bytes);
            interp.roots.activity_mut().push_temp(item);
            super::collection::append_slot(interp, array, item)?;
        }
    }
    while let Some(text) = next_line(interp, receiver)? {
        let item = interp.text_built(text);
        // Rooted before the append, which allocates when the array grows.
        interp.roots.activity_mut().push_temp(item);
        super::collection::append_slot(interp, array, item)?;
    }
    Ok(None)
}

/// Moves the read position to the start of `line`, or answers the state to
/// leave where that is no place.
fn seek_to_line(
    interp: &mut Interp,
    receiver: ObjRef,
    line: i64,
) -> Result<Result<(), StreamStatus>, Failure> {
    let state = require_mut(interp, receiver)?;
    let record_length = if state.mode.record_based {
        state.mode.record_length
    } else {
        0
    };
    let Some(open) = state.open.as_mut() else {
        return Ok(Ok(()));
    };
    // The same rule `SEEK` follows, reached by naming a line instead:
    // `.Stream~new('/dev/null')~supplier` raises this, because
    // `StreamSupplier~init` reads line 1 of a stream it has decided is not
    // transient before opening it.
    if open.transient {
        return Err(Raised::transient_positioning().into());
    }
    let target = as_position(positive(line)?);
    let start = start_of_line(open, target, record_length);
    Ok(start.map(|at| open.read_position = at))
}

/// `stream_charout`: writes `data` at `start` or the write position and
/// answers the count it could not write, which is `0` for every write that
/// completes. With neither argument it closes the stream.
pub(super) fn charout(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let mut apart = None;
    let answer = charout_now(interp, receiver, args, &mut apart)?;
    write_apart(interp, receiver, answer, apart)
}

/// A write that runs on a pool thread ([`long_io`]): where, what and the answer should it fail.
struct WriteApart {
    at: i64,
    bytes: Vec<u8>,
    failed: Vec<u8>,
}

/// The answer of a CHAROUT or LINEOUT that answered `answer`, or that left `apart` to run on a
/// pool thread.
#[inline(always)]
fn write_apart(
    interp: &mut Interp,
    receiver: ObjRef,
    answer: Option<ObjRef>,
    apart: Option<WriteApart>,
) -> Result<super::NativeStarted, Failure> {
    match apart {
        None => Ok(super::NativeStarted::Ran(answer)),
        Some(apart) => start_apart(interp, receiver, apart),
    }
}

/// [`write_apart`] for a write that runs on a pool thread.
#[cold]
#[inline(never)]
fn start_apart(
    interp: &mut Interp,
    receiver: ObjRef,
    apart: WriteApart,
) -> Result<super::NativeStarted, Failure> {
    let WriteApart { at, bytes, failed } = apart;
    let Some(open) = require_mut(interp, receiver)?.open.take() else {
        return Err(crate::Loud::scheduler_inconsistency("a write lost its open file").into());
    };
    long_io::write(interp, receiver, open, at, bytes, failed)
}

/// The work of [`charout`], which leaves a write that runs on a pool thread in `apart`.
#[inline(always)]
fn charout_now(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    apart: &mut Option<WriteApart>,
) -> Result<Option<ObjRef>, Failure> {
    let data = match args.first().copied().flatten() {
        Some(value) => Some(write_text(interp, value)?),
        None => None,
    };
    let start = optional_position(interp, args.get(1).copied().flatten(), 2)?;
    declared_only(args, 2)?;
    if data.is_none() && start.is_none() {
        return close_for_write(interp, receiver, b"0");
    }
    if let Some(which) = standard_opened(interp, receiver)? {
        return standard_charout(interp, receiver, which, &data.unwrap_or_default(), start);
    }
    let residual = data.as_ref().map_or(0, Vec::len).to_string().into_bytes();
    if !begin_write(interp, receiver, &residual)? {
        return Ok(Some(interp.text_built(residual)));
    }
    let state = require_mut(interp, receiver)?;
    let append = state.mode.append;
    let extent = state.append_extent();
    let Some(open) = state.open.as_mut() else {
        return Ok(Some(interp.text(b"0")));
    };
    if let Some(start) = start {
        if open.transient {
            return Err(Raised::transient_positioning().into());
        }
        let start = as_position(positive(start)?);
        if let Err(status) = settle(open) {
            return notready(interp, receiver, status, residual);
        }
        if within_append_extent(extent, start) {
            return notready(interp, receiver, StreamStatus::NotReady, residual);
        }
        // A start the system refuses writes nothing, as a failed write does,
        // where holding the bytes would lose them at the flush (Deviation 255).
        if let Some(errno) = refused_position(open, start) {
            return notready(interp, receiver, StreamStatus::Error(errno), residual);
        }
        open.write_position = start;
    }
    // A null string writes nothing, so it moves nothing either.
    let Some(data) = data.filter(|data| !data.is_empty()) else {
        return Ok(Some(interp.text(b"0")));
    };
    let at = landing(open, append, open.write_position);
    if long_io::runs_apart(open, data.len()) {
        *apart = Some(WriteApart {
            at,
            bytes: data,
            failed: residual,
        });
        return Ok(None);
    }
    match write_open(open, at, &data) {
        Ok(()) => {
            open.wrote_to(position_after(at, data.len()));
            Ok(Some(interp.text(b"0")))
        }
        Err(error) => {
            let errno = stream_errno(&error, 0);
            notready(interp, receiver, StreamStatus::Error(errno), residual)
        }
    }
}

/// [`charout`] to a standard stream.
fn standard_charout(
    interp: &mut Interp,
    receiver: ObjRef,
    which: StandardStream,
    data: &[u8],
    start: Option<i64>,
) -> Result<Option<ObjRef>, Failure> {
    let residual = data.len().to_string().into_bytes();
    // The standard input refuses every write, so a start is never looked
    // at: it fails with NOTREADY, not with a positioning error.
    if which != StandardStream::In {
        refuse_transient_position(interp, which, start.is_some())?;
        start.map(positive).transpose()?;
        // Output that is no file of the process has no write position to set.
        if let Some(start) = start
            && query::written_file(interp, receiver)?.is_some()
        {
            return moving_output(interp, receiver, None, |interp| {
                let options = SeekOptions::to_write(Unit::Char);
                match seek_output(interp, receiver, options, start)? {
                    Ok(_) => write_characters(interp, receiver, which, data, &residual),
                    Err(status) => notready(interp, receiver, status, residual),
                }
            });
        }
    }
    write_characters(interp, receiver, which, data, &residual)
}

/// Writes `data` to a standard stream for a CHAROUT.
fn write_characters(
    interp: &mut Interp,
    receiver: ObjRef,
    which: StandardStream,
    data: &[u8],
    residual: &[u8],
) -> Result<Option<ObjRef>, Failure> {
    if which == StandardStream::Out && require(interp, receiver)?.local && !data.is_empty() {
        interp.output_lines.wrote_characters();
    }
    standard_write(interp, receiver, which, data, residual)
}

/// `stream_lineout`: writes `data` and a newline, answering `0` on success and
/// `1` on failure. With neither argument it closes the stream.
pub(super) fn lineout(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let mut apart = None;
    let answer = lineout_now(interp, receiver, args, &mut apart)?;
    write_apart(interp, receiver, answer, apart)
}

/// The work of [`lineout`], which leaves a write that runs on a pool thread in `apart`.
#[inline(always)]
fn lineout_now(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    apart: &mut Option<WriteApart>,
) -> Result<Option<ObjRef>, Failure> {
    let data = match args.first().copied().flatten() {
        Some(value) => Some(write_text(interp, value)?),
        None => None,
    };
    let line = optional_position(interp, args.get(1).copied().flatten(), 2)?;
    declared_only(args, 2)?;
    if data.is_none() && line.is_none() {
        // A record the close could not complete is reported, and the stream
        // is closed all the same, so a later LINEOUT does not meet it again.
        if complete_record(interp, receiver)?.is_some() {
            close_stream(interp, receiver)?;
            return notready(interp, receiver, StreamStatus::Unknown, b"1".to_vec());
        }
        return close_for_write(interp, receiver, b"1");
    }
    if let Some(which) = standard_opened(interp, receiver)? {
        return standard_lineout(interp, receiver, which, data, line);
    }
    if !begin_write(interp, receiver, b"1")? {
        return Ok(Some(interp.text(b"1")));
    }
    // Line positioning on a text stream open only for writing is an error
    // (rexxref funct.xml:4454-4455): nothing is written or moved. A record
    // stream's lines are character positions, which a binary stream may name
    // past its end (funct.xml:3203-3205).
    if line.is_some() && write_only(interp, receiver)? && record_length(interp, receiver)?.is_none()
    {
        return notready(interp, receiver, StreamStatus::NotReady, b"1".to_vec());
    }
    // Positioning by line with no string first completes the record the
    // write position is inside of, and only then is a line that is not a
    // positive whole number refused; one with a
    // string pads only its own record (`r[bif.lineout.record]`). A transient
    // stream has no record to complete.
    if line.is_some()
        && data.is_none()
        && let Some(errno) = complete_record(interp, receiver)?
    {
        return notready(interp, receiver, StreamStatus::Error(errno), b"1".to_vec());
    }
    let record = record_length(interp, receiver)?;
    let mode = require(interp, receiver)?.mode;
    let state = require_mut(interp, receiver)?;
    let extent = state.append_extent();
    let Some(open) = state.open.as_mut() else {
        return Ok(Some(interp.text(b"1")));
    };
    // The line write position: a line number names a line, not a character, so
    // it goes through the same walk `SEEK ... LINE` uses. Writing at the
    // number itself overwrites whatever happens to sit at that offset.
    if let Some(line) = line {
        let record_length = if mode.record_based {
            mode.record_length
        } else {
            0
        };
        if open.transient {
            return Err(Raised::transient_positioning().into());
        }
        let line = as_position(positive(line)?);
        if let Err(status) = settle(open) {
            return notready(interp, receiver, status, b"1".to_vec());
        }
        let at = match start_of_line(open, line, record_length) {
            Ok(at) if !within_append_extent(extent, at) => at,
            _ => return notready(interp, receiver, StreamStatus::NotReady, b"1".to_vec()),
        };
        // A line of text starts within the data. A record may start where the
        // system refuses it, and is refused at once, as a start of CHAROUT is.
        if record_length > 0
            && let Some(errno) = refused_position(open, at)
        {
            return notready(interp, receiver, StreamStatus::Error(errno), b"1".to_vec());
        }
        open.write_position = at;
    }
    let Some(data) = data else {
        return Ok(Some(interp.text(b"0")));
    };
    if let Some(record_length) = record {
        return write_record(interp, receiver, record_length, data);
    }
    // A ctrl-Z is data like any other byte: Unix-like systems use no
    // end-of-file character in text files (rexxref intro.xml:3322-3330).
    let at = landing(open, mode.append, open.write_position);
    let mut bytes = data;
    bytes.extend_from_slice(crate::version::LINE_END);
    if long_io::runs_apart(open, bytes.len()) {
        *apart = Some(WriteApart {
            at,
            bytes,
            failed: b"1".to_vec(),
        });
        return Ok(None);
    }
    match write_open(open, at, &bytes) {
        Ok(()) => {
            open.wrote_to(position_after(at, bytes.len()));
            Ok(Some(interp.text(b"0")))
        }
        Err(error) => {
            let errno = stream_errno(&error, 0);
            notready(interp, receiver, StreamStatus::Error(errno), b"1".to_vec())
        }
    }
}

/// [`lineout`] to a standard stream.
fn standard_lineout(
    interp: &mut Interp,
    receiver: ObjRef,
    which: StandardStream,
    data: Option<Vec<u8>>,
    line: Option<i64>,
) -> Result<Option<ObjRef>, Failure> {
    refuse_transient_position(interp, which, line.is_some())?;
    line.map(positive).transpose()?;
    if let Some(line) = line
        && query::written_file(interp, receiver)?.is_some()
    {
        return moving_output(interp, receiver, Some(line), |interp| {
            let place = place_after_a_seek(interp, receiver, line)?;
            let mut moved = match place {
                Some(at) => seek_output(interp, receiver, SeekOptions::to_write(Unit::Char), at)?,
                None => seek_output(interp, receiver, SeekOptions::to_write(Unit::Line), line)?,
            };
            if moved == Err(StreamStatus::Error(NOT_FOR_READING)) {
                moved = seek_unread_line(interp, receiver, line)?;
            } else if place.is_none() && is_own_output(interp, receiver)? {
                interp.output_lines.found_from_the_start();
            }
            match (moved, data) {
                (Err(status), _) => notready(interp, receiver, status, b"1".to_vec()),
                (Ok(_), None) => Ok(Some(interp.text(b"0"))),
                (Ok(_), Some(data)) => write_output_line(interp, receiver, which, data),
            }
        });
    }
    write_output_line(interp, receiver, which, data.unwrap_or_default())
}

/// The write position of `line` on the program's own standard output, once a SEEK that names neither
/// position has had its lines counted anew: that many lines on from the last one written, or right
/// behind it where the file can't be read. `None` where the line is found from the start of the file.
fn place_after_a_seek(
    interp: &mut Interp,
    receiver: ObjRef,
    line: i64,
) -> Result<Option<i64>, Failure> {
    if !is_own_output(interp, receiver)? {
        return Ok(None);
    }
    interp.hand_over_stdout();
    let Some((end, further)) = interp.output_lines.from_last_line(line) else {
        return Ok(None);
    };
    let at = as_position(end).saturating_add(1);
    let found = output_file().and_then(|mut file| {
        use std::io::{Seek, SeekFrom};
        let before = file.stream_position()?;
        let found = seek_forward_lines(&mut file, at, further);
        file.seek(SeekFrom::Start(before))?;
        found
    });
    Ok(Some(found.map_or(at, |(_, place)| place)))
}

/// Writes `line` and a line end to a standard stream, and counts it where that is the output on a
/// file.
fn write_output_line(
    interp: &mut Interp,
    receiver: ObjRef,
    which: StandardStream,
    mut line: Vec<u8>,
) -> Result<Option<ObjRef>, Failure> {
    line.extend_from_slice(crate::version::LINE_END);
    let to_file = query::written_file(interp, receiver)?.is_some();
    let local = is_own_output(interp, receiver)?;
    if to_file && local && interp.sink_errors[0].is_none() {
        let end = interp.out.len() + line.len();
        interp.output_lines.wrote(end);
    }
    let answer = standard_write(interp, receiver, which, &line, b"1")?;
    if to_file && !local {
        count_line_out(require_mut(interp, receiver)?);
    }
    Ok(answer)
}

/// Whether `receiver` is `.STDOUT`, the program's own standard output, which has the lines of every
/// SAY and LINEOUT to it. Any other stream has those of its own LINEOUTs, `.STDERR` too, as nothing
/// else writes lines there.
fn is_own_output(interp: &Interp, receiver: ObjRef) -> Result<bool, Failure> {
    let state = require(interp, receiver)?;
    Ok(state.local && state.standard == Some(StandardStream::Out))
}

/// Runs `act`, which moves the write position of standard output or error on a file, for `receiver`,
/// and may write there: to `line`, or to a character for `None`.
///
/// What `HANDLE:1` streams have written and not handed over yet would be written over, as the other
/// streams don't count it. So it goes behind what `act` writes, with what came after it. A
/// `HANDLE:1` stream itself writes over its own output, but not where another stream has written
/// since.
fn moving_output<T>(
    interp: &mut Interp,
    receiver: ObjRef,
    line: Option<i64>,
    act: impl FnOnce(&mut Interp) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let state = require(interp, receiver)?;
    if state.standard == Some(StandardStream::Err) {
        return act(interp);
    }
    let local = state.local;
    let mut taken = TakenOutput::default();
    if state.handle.is_none() {
        let follows = local && line.is_some_and(|line| interp.output_lines.follows(line));
        taken = interp.take_from_handles(follows);
    } else if interp.handles_are_followed()
        && line.is_none_or(|line| !follows_line_outs(state, line))
    {
        taken = interp.take_from_handles(false);
    }
    let answer = act(interp);
    // A LINEOUT of the program's own output with a line has counted a line of its own by now.
    interp.put_back(&taken, !local || line.is_none());
    answer
}

/// Whether `line` is one after those that a stream other than `.STDOUT` has
/// written there with LINEOUT, or after the one that a query has told the program.
fn follows_line_outs(state: &StreamState, line: i64) -> bool {
    let written = state.line_outs();
    line > 1 && line > written.count && (written.count > 0 || written.told)
}

/// Counts the line that a LINEOUT of a stream other than `.STDOUT` has just
/// written there, unless the write failed.
fn count_line_out(state: &mut StreamState) {
    if state.status == StreamStatus::Ready {
        let count = state.line_outs().count.saturating_add(1);
        let end = state.open.as_ref().map_or(0, |open| open.write_position);
        state.set_line_outs(LineOuts {
            count,
            end,
            told: false,
        });
    }
}

/// Sets the write position of standard output or error to `line` where the file is open for writing only, so
/// that no line can be found in it. A line after those that have been written is where the last of
/// them ended, and any other one the start of the file, from where they are counted anew
/// (`bif.index.stream.transient`). The program's own standard output has the lines of every SAY and
/// LINEOUT to it, and any other stream only those of its own LINEOUTs.
fn seek_unread_line(
    interp: &mut Interp,
    receiver: ObjRef,
    line: i64,
) -> Result<Result<i64, StreamStatus>, Failure> {
    let state = require(interp, receiver)?;
    let written = state.line_outs();
    let start = if is_own_output(interp, receiver)? {
        interp.hand_over_stdout();
        as_position(interp.output_lines.place(line)).saturating_add(1)
    } else if follows_line_outs(state, line) {
        if written.end == 0 {
            // The place that the output has reached, which is all the position that a stream with
            // no file of its own has.
            return Ok(Ok(line));
        }
        // Where the last LINEOUT ended, or the write position that a query told: the stream's
        // own output is in the file already (`r[class.stream.standard.unbuffered]`), so a later
        // line goes on from there, over what other output came after it.
        written.end
    } else {
        require_mut(interp, receiver)?.set_line_outs(LineOuts::default());
        1
    };
    seek_output(interp, receiver, SeekOptions::to_write(Unit::Char), start)
}

/// `LINEOUT` on a record stream that closes it or positions it by line: blanks
/// from the write position to the end of the record it is inside of, over
/// whatever the record held there, and nothing when it is at the start of a
/// record (`r[bif.lineout.record]`). Answers the error of a write that fails.
fn complete_record(interp: &mut Interp, receiver: ObjRef) -> Result<Option<i32>, Failure> {
    if interp.stream(receiver).is_none() {
        return Ok(None);
    }
    let Some(record_length) = record_length(interp, receiver)? else {
        return Ok(None);
    };
    let state = require_mut(interp, receiver)?;
    let append = state.mode.append;
    if state.mode.read_only {
        return Ok(None);
    }
    let Some(open) = state.open.as_mut() else {
        return Ok(None);
    };
    // A transient stream has no records to complete: it is written as it
    // comes.
    if open.transient {
        return Ok(None);
    }
    let at = landing(open, append, open.write_position);
    let room = rest_of_record(at, record_length);
    if room >= record_length {
        return Ok(None);
    }
    match write_with_blanks(open, at, &[], room) {
        Ok(()) => Ok(None),
        Err(error) => Ok(Some(stream_errno(&error, 0))),
    }
}

fn close_for_write(
    interp: &mut Interp,
    receiver: ObjRef,
    answer: &[u8],
) -> Result<Option<ObjRef>, Failure> {
    if standard_of(interp, receiver)?.is_none() {
        let state = require_mut(interp, receiver)?;
        if state.open.is_some() && state.mode.read_only {
            state.open = None;
        }
        if !begin_write(interp, receiver, answer)? {
            return Ok(Some(interp.text_built(answer.to_vec())));
        }
    }
    if let (_, Some(errno)) = close_stream(interp, receiver)? {
        return notready(
            interp,
            receiver,
            StreamStatus::Error(errno),
            answer.to_vec(),
        );
    }
    Ok(Some(interp.text(b"0")))
}

fn write_record(
    interp: &mut Interp,
    receiver: ObjRef,
    record_length: u64,
    data: Vec<u8>,
) -> Result<Option<ObjRef>, Failure> {
    let state = require_mut(interp, receiver)?;
    let append = state.mode.append;
    let Some(open) = state.open.as_mut() else {
        return Ok(Some(interp.text(b"1")));
    };
    let at = landing(open, append, open.write_position);
    let room = rest_of_record(at, record_length);
    if u64::cast_from(data.len()) > room {
        return Err(Raised::syntax(93, 0, Vec::new()).into());
    }
    match write_with_blanks(open, at, &data, room) {
        Ok(()) => Ok(Some(interp.text(b"0"))),
        Err(error) => {
            let errno = stream_errno(&error, 0);
            notready(interp, receiver, StreamStatus::Error(errno), b"1".to_vec())
        }
    }
}

/// Whether the write position `at` is a byte of the file as an APPEND open
/// found it, where it cannot move (rexxref funct.xml:4309-4312).
fn within_append_extent(extent: u64, at: i64) -> bool {
    u64::try_from(at).ok().is_none_or(|at| at <= extent)
}

/// Where a write from `position` lands: at the end of the file on an APPEND
/// stream, whose write position cannot move into the file as it was opened
/// (rexxref funct.xml:4309-4312), and at `position` otherwise.
fn landing(open: &correxxt_core::OpenFile, append: bool, position: i64) -> i64 {
    if append && !open.transient {
        as_position(open.size()) + 1
    } else {
        open.lands(position)
    }
}

/// The position behind `len` characters read or written at `at`, or the last
/// one that 63 bits hold.
fn position_after(at: i64, len: usize) -> i64 {
    at.saturating_add(memory_count(len))
}

/// Writes `bytes` at `at` (1-based) of an open stream, dropping the line
/// count with its line mark, and any other line or walk mark the write lands at
/// or before. The marks rest on rexxref's condition for its positioning
/// optimizations, that nothing else writes the file meanwhile
/// (iostrms.xml:495-500).
fn write_open(open: &mut correxxt_core::OpenFile, at: i64, bytes: &[u8]) -> std::io::Result<()> {
    open.drop_line_total();
    if open.line_mark().is_some_and(|(mark, _)| at <= mark) {
        open.set_line_mark(None);
        open.line_mark_digest = None;
    }
    if open.walk_mark().is_some_and(|(mark, _)| at <= mark) {
        open.set_walk_mark(None);
    }
    open.write(offset_of(at).saturating_sub(1), bytes)
}

/// `stream_chars`: the characters left from the read position, which is the
/// size less what has been read, floored at zero. A stream that cannot read
/// answers 0. A transient stream answers 1 when data waits and 0 when none
/// does (rexxref iostrms.xml:189-193).
pub(super) fn chars(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    read_off_baton(interp, receiver, args, Reading::Chars)
}

/// The read of [`chars`] itself.
fn chars_now(
    interp: &mut Interp,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if let Some(which) = standard_opened(interp, receiver)? {
        let StandardStream::In = which else {
            return Ok(Some(interp.text(b"0")));
        };
        // Another activity's read that waits for standard input holds it.
        if read::parks() && interp.input_held_by_other() {
            read::park_for_stdin();
            return Ok(None);
        }
        // An unmeasurable source answers `1` while it is live: a pipe on
        // standard input answers `1` where a redirected regular file answers
        // the true byte count.
        let left = interp.input_remaining().unwrap_or(1);
        return Ok(Some(interp.text_built(left.to_string().into_bytes())));
    }
    if !ensure_open(interp, receiver, false, b"0")? {
        return Ok(Some(interp.text(b"0")));
    }
    let state = require_mut(interp, receiver)?;
    let readable = state.mode.read_only || state.mode.read_write;
    let Some(open) = state.open.as_mut() else {
        return Ok(Some(interp.text(b"0")));
    };
    if !readable {
        return Ok(Some(interp.text(b"0")));
    }
    if open.transient {
        let waiting = transient_has_data(open);
        if read::waits() {
            return Ok(None);
        }
        // The halt of a signal that ended the wait belongs to this clause.
        if open.lookahead == correxxt_core::Lookahead::Interrupted {
            interp.serve_signal_now();
        }
        return Ok(Some(interp.text(if waiting { b"1" } else { b"0" })));
    }
    let left = (as_position(size_of(open.written())) - (open.read_position - 1)).max(0);
    Ok(Some(interp.text_built(left.to_string().into_bytes())))
}

/// `stream_lines`: `Count` -- the method's default -- answers the lines left
/// after the read position, `Normal` answers 1 or 0.
pub(super) fn lines(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    read_off_baton(interp, receiver, args, Reading::Lines)
}

/// The read of [`lines`] itself.
fn lines_now(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // `stream_lines`: the first letter only, and anything but `N` or `C` is
    // 93.915.
    let option = match args.first().copied().flatten() {
        Some(value) => Some(write_text(interp, value)?),
        None => None,
    };
    declared_only(args, 1)?;
    let quick = match option {
        Some(text) => match text.first().map(u8::to_ascii_uppercase) {
            Some(b'N') => true,
            Some(b'C') => false,
            _ => return Err(Raised::method_option_not_recognised("CN", &text).into()),
        },
        None => false,
    };
    if let Some(which) = standard_opened(interp, receiver)? {
        let StandardStream::In = which else {
            return Ok(Some(interp.text(b"0")));
        };
        // Another activity's read that waits for standard input holds it.
        if read::parks() && interp.input_held_by_other() {
            read::park_for_stdin();
            return Ok(None);
        }
        let left = interp.input_remaining_lines(!quick).unwrap_or(1);
        let answer = if quick { u64::from(left > 0) } else { left };
        return Ok(Some(interp.text_built(answer.to_string().into_bytes())));
    }
    if !ensure_open(interp, receiver, false, b"0")? {
        return Ok(Some(interp.text(b"0")));
    }
    let record_length = record_length(interp, receiver)?;
    let state = require_mut(interp, receiver)?;
    let readable = state.mode.read_only || state.mode.read_write;
    let Some(open) = state.open.as_mut() else {
        return Ok(Some(interp.text(b"0")));
    };
    if !readable {
        return Ok(Some(interp.text(b"0")));
    }
    if open.transient {
        let waiting = transient_has_data(open);
        if read::waits() {
            return Ok(None);
        }
        // The halt of a signal that ended the wait belongs to this clause.
        if open.lookahead == correxxt_core::Lookahead::Interrupted {
            interp.serve_signal_now();
        }
        return Ok(Some(interp.text(if waiting { b"1" } else { b"0" })));
    }
    // Measured once, after the held writes: the counts below take this size too.
    let settled = settle(open);
    let bytes = size_of(open.written());
    let size = as_position(bytes);
    if open.read_position > size {
        return Ok(Some(interp.text(b"0")));
    }
    // A record stream counts the records left, a partial last one included,
    // and answers that count for `Normal` too.
    if let Some(record_length) = record_length {
        let length = as_position(record_length);
        let records = size / length + i64::from(size % length != 0);
        let answer = records - (open.read_position - 1) / length;
        return Ok(Some(interp.text_built(answer.to_string().into_bytes())));
    }
    if quick {
        return Ok(Some(interp.text(b"1")));
    }
    if let Err(status) = settled {
        return notready(interp, receiver, status, b"0".to_vec());
    }
    let answer = lines_after(open, open.read_position, bytes).unwrap_or(0);
    state.status = StreamStatus::Ready;
    Ok(Some(interp.text_built(answer.to_string().into_bytes())))
}

/// The text a method reads a start, a line or a count from, which is the
/// string value of `value` as the conversion rule reads an argument of a
/// builtin: the `makeString` answer, else the answer of `string`
/// (`r[conv.string.object]`, `r[conv.string.answer]`).
fn number_text(interp: &mut Interp, value: ObjRef) -> Result<Vec<u8>, Failure> {
    let text = interp.required_string_value(value)?;
    Ok(interp.to_text(text).into_owned())
}

/// An optional position argument, marshalled as the native boundary's
/// `int64_t`: anything that is not a whole number in its range is 88.907
/// naming argument `which`.
fn optional_position(
    interp: &mut Interp,
    value: Option<ObjRef>,
    which: usize,
) -> Result<Option<i64>, Failure> {
    let Some(value) = value else {
        return Ok(None);
    };
    let number = match value.decode() {
        Decoded::SmallInt(number) => Some(number),
        _ => {
            let text = number_text(interp, value)?;
            Number::parse_bytes(&text).and_then(|number| number.int64_value(DIGITS64))
        }
    };
    match number {
        Some(number) => Ok(Some(number)),
        None => {
            let found = interp.error_name_text(value)?;
            let mut raised = Raised::native_argument_out_of_range(
                &format!("{which}"),
                i64::MIN,
                i64::MAX,
                &found,
            );
            marshalling(&mut raised);
            Err(raised.into())
        }
    }
}

/// 88.922 for more arguments than the entry declares, raised after the
/// declared ones convert: each declared argument converts before the rest are
/// counted, so `lineout('a', 'b', 'c')` is 88.907 on `'b'`.
fn declared_only(args: &[Option<ObjRef>], arity: usize) -> Result<(), Failure> {
    if args.len() > arity {
        return Err(Raised::too_many_external_arguments(arity).into());
    }
    Ok(())
}

/// A marshalling raise is reported at the sending clause.
fn marshalling(raised: &mut Raised) {
    raised.delivery.lineless = true;
    raised.delivery.internal_package = true;
}

fn positive(position: i64) -> Result<u64, Failure> {
    u64::try_from(position)
        .ok()
        .filter(|position| *position != 0)
        .ok_or_else(|| {
            Raised::method_argument_not_positive(1, position.to_string().as_bytes()).into()
        })
}

/// A whole-number argument that may be zero, marshalled as the native
/// boundary's `size_t`.
fn whole_number(interp: &mut Interp, value: ObjRef, which: usize) -> Result<u64, Failure> {
    let number = match value.decode() {
        Decoded::SmallInt(number) => u64::try_from(number).ok(),
        _ => {
            let text = number_text(interp, value)?;
            Number::parse_bytes(&text).and_then(|number| number.unsigned_int64_value(DIGITS64))
        }
    };
    match number {
        Some(number) => Ok(number),
        None => {
            let found = interp.error_name_text(value)?;
            let mut raised = Raised::native_argument_out_of_range_unsigned(
                &format!("{which}"),
                0,
                u64::MAX,
                &found,
            );
            marshalling(&mut raised);
            Err(raised.into())
        }
    }
}

/// The errno a write to a read-only stream reports, which the stream layer
/// chooses rather than the system call reporting it.
const EACCES: i32 = libc::EACCES;

/// The host's number for a read of a file that is open for writing only.
#[cfg(not(windows))]
const NOT_FOR_READING: i32 = libc::EBADF;
/// `ERROR_ACCESS_DENIED`, in the C library's terms.
#[cfg(windows)]
const NOT_FOR_READING: i32 = libc::EACCES;

/// `seek(options)`, `position(options)` and their commands (`bif.stream.seek`,
/// `bif.stream.seek.line`, `class.stream.seek`): moves a position and answers the new one.
pub(super) fn position(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Err(Raised::missing_internal_argument("1").into());
    };
    let text = write_text(interp, value)?;
    declared_only(args, 1)?;
    let options = SeekOptions::parse(&text)?;
    let state = require(interp, receiver)?;
    let transient = match state.standard {
        Some(which) => {
            state.status != StreamStatus::Unknown && standard_is_transient(interp, which)
        }
        None => state.open.as_ref().is_some_and(|open| open.transient),
    };
    if transient {
        return Err(Raised::transient_positioning().into());
    }
    let Some(offset) = options.offset else {
        return Err(Raised::missing_argument_named("SEEK").into());
    };

    let moved = if let Some(which) = standard_opened(interp, receiver)? {
        refuse_transient_position(interp, which, true)?;
        if which != StandardStream::In && options.unit == Unit::Line {
            // A SEEK by line of standard output or error finds no line: it answers 0, and
            // nothing moves (`r[bif.index.stream.counted.line-seek]`).
            return Ok(Some(interp.text(b"0")));
        }
        if which == StandardStream::In {
            let Some(open) = interp.input_file() else {
                return Err(Raised::transient_positioning().into());
            };
            let mut input = Seekable {
                open,
                mode: mode_for(Access::Read),
                append_extent: 0,
                found: mode_for(Access::Read),
            };
            input.seek(options, offset)
        } else if owned_stdout_alias(interp, receiver)? {
            moving_output(interp, receiver, None, |interp| {
                seek_output(interp, receiver, options, offset)
            })?
        } else if query::written_file(interp, receiver)?.is_some() {
            let moved = moving_output(interp, receiver, None, |interp| {
                seek_output(interp, receiver, options, offset)
            })?;
            if moved.is_ok() && options.side.is_none() && is_own_output(interp, receiver)? {
                interp.output_lines.count_anew();
            }
            moved
        } else {
            // Output that is no file of the process has no position to set.
            Err(StreamStatus::Error(libc::ESPIPE))
        }
    } else {
        let found = require(interp, receiver)?.mode;
        if !ensure_open(interp, receiver, false, b"0")? {
            return Ok(Some(interp.text(b"0")));
        }
        let state = require_mut(interp, receiver)?;
        let (mode, append_extent) = (state.mode, state.append_extent());
        let Some(open) = state.open.as_mut().filter(|open| !open.transient) else {
            return Err(Raised::transient_positioning().into());
        };
        let mut stream = Seekable {
            open,
            mode,
            append_extent,
            found,
        };
        stream.seek(options, offset)
    };
    match moved {
        Ok(at) => {
            require_mut(interp, receiver)?.status = StreamStatus::Ready;
            Ok(Some(interp.text_built(at.to_string().into_bytes())))
        }
        Err(status) => notready(interp, receiver, status, b"0".to_vec()),
    }
}

/// [`seek_standard_output`] for `receiver`, a stream on standard output or error that is a file, once
/// what the program has written there by other ways is in the file.
fn seek_output(
    interp: &mut Interp,
    receiver: ObjRef,
    options: SeekOptions,
    offset: i64,
) -> Result<Result<i64, StreamStatus>, Failure> {
    let which = standard_of(interp, receiver)?.unwrap_or(StandardStream::Out);
    hand_over_written(interp, which);
    if !owned_stdout_alias(interp, receiver)? {
        // The offset is all the position that such a stream has.
        return Ok(match written_descriptor(which) {
            Ok(file) => {
                let mut open = correxxt_core::OpenFile::standard_output(file);
                // Nothing is read there, so a command that names no position is for this one.
                open.write_position = as_position(open.offset()).saturating_add(1);
                seek_standard_output(&mut open, mode_for(Access::Write), options, offset)
            }
            Err(error) => Err(StreamStatus::Error(host_number(&error))),
        });
    }
    let refused = ensure_owned_stdout_file(interp, receiver)?;
    let open = require_mut(interp, receiver)?.open.as_mut();
    Ok(match (refused, open) {
        (None, Some(open)) => seek_standard_output(open, mode_for(Access::Both), options, offset),
        (refused, _) => Err(StreamStatus::Error(
            refused.as_ref().map_or(libc::EBADF, host_number),
        )),
    })
}

/// The errno with which the system refuses character `at` (1-based) as a
/// position of `open`'s file, if it does: a file system refuses one past the
/// largest file it can hold, as ext4 does a little under 16 TiB. A position
/// within the data is always taken, so only one past the end is asked about.
fn refused_position(open: &mut correxxt_core::OpenFile, at: i64) -> Option<i32> {
    use std::io::{Seek, SeekFrom};
    let offset = offset_of(at).saturating_sub(1);
    if open.transient || offset <= open.size() {
        return None;
    }
    let file = open.flushed();
    let back = file.stream_position().ok()?;
    match file.seek(SeekFrom::Start(offset)) {
        Ok(_) => {
            let _ = file.seek(SeekFrom::Start(back));
            None
        }
        Err(error) => Some(stream_errno(&error, 0)),
    }
}

/// `close` and the command CLOSE (`bif.stream.close`, `class.stream.close`): `READY:` for a stream
/// that was open, and the null string for any other. The state is `UNKNOWN` afterwards. A standard
/// stream is closed when its state is anything but `UNKNOWN`.
pub(super) fn close(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // A stream `uninit` has dropped the state of closes as nothing and
    // answers no value, as a second `uninit` does (`r[class.stream.uninit]`);
    // one `init` never set up is refused as the other methods refuse it.
    if interp.stream(receiver).is_none() {
        return match no_state(interp, receiver) {
            Failure::Raised(raised) if (raised.number, raised.sub) == (48, 1) => Ok(None),
            refused => Err(refused),
        };
    }
    let (was_open, failed) = close_stream(interp, receiver)?;
    if let Some(errno) = failed {
        let answer = format!("ERROR:{errno}").into_bytes();
        return notready(interp, receiver, StreamStatus::Error(errno), answer);
    }
    let answer: &[u8] = if was_open { b"READY:" } else { b"" };
    Ok(Some(interp.text(answer)))
}

/// Closes a stream that has its state, and leaves the state `UNKNOWN`: whether
/// it was open, and the error of a write it held that failed, which closes it
/// all the same. The caller that reports the error leaves the state `ERROR`.
fn close_stream(interp: &mut Interp, receiver: ObjRef) -> Result<(bool, Option<i32>), Failure> {
    release_held(interp, receiver)?;
    let state = require_mut(interp, receiver)?;
    let (was_open, failed) = if state.standard.is_some() {
        let flushed = state.open.as_mut().map(correxxt_core::OpenFile::finish);
        (
            state.status != StreamStatus::Unknown,
            flushed.and_then(errno_of),
        )
    } else {
        (state.open.is_some(), close_file(state))
    };
    state.status = StreamStatus::Unknown;
    Ok((was_open, failed))
}

/// Hands the interpreter's buffer for a standard output or error stream's
/// descriptor over, and answers the error the descriptor has refused it with.
fn hand_over_standard(interp: &mut Interp, receiver: ObjRef) -> Result<Option<i32>, Failure> {
    let sink = match require(interp, receiver)?.standard {
        Some(StandardStream::Out) => {
            interp.hand_over_stdout();
            0
        }
        Some(StandardStream::Err) => {
            interp.hand_over_stderr();
            1
        }
        Some(StandardStream::In) | None => return Ok(None),
    };
    Ok(interp.sink_errors[sink])
}

/// Writes what a stream that is about to be closed for nobody holds. A write
/// that fails is lost: the close that follows finds nothing to report.
pub(crate) fn release_unreported(interp: &mut Interp, stream: ObjRef) {
    if let Ok(state) = require_mut(interp, stream)
        && let Some(open) = state.open.as_mut()
    {
        let _ = open.finish();
    }
}

/// Closes the file `state` has open, and answers the error of a write it held
/// that failed.
fn close_file(state: &mut correxxt_core::StreamState) -> Option<i32> {
    errno_of(state.open.take()?.finish())
}

fn errno_of(written: std::io::Result<()>) -> Option<i32> {
    Some(stream_errno(&written.err()?, 0))
}

/// A standard output or error stream hands the interpreter's buffer for its
/// descriptor over; a write it refuses is the write's error, not the flush's.
pub(super) fn flush(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    release_held(interp, receiver)?;
    hand_over_standard(interp, receiver)?;
    let state = require_mut(interp, receiver)?;
    if let Some(Err(error)) = state.open.as_mut().map(correxxt_core::OpenFile::flush) {
        let errno = stream_errno(&error, 0);
        let answer = format!("ERROR:{errno}").into_bytes();
        return notready(interp, receiver, StreamStatus::Error(errno), answer);
    }
    Ok(Some(interp.text(b"READY:")))
}

/// `stream_uninit`: drops the state block, after which every entry point here
/// raises 48.1. **Answers nothing**, so a value context is 91.999: which
/// returns no result either.
pub(super) fn uninit(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if require(interp, receiver).is_ok() {
        release_held(interp, receiver)?;
    }
    if let Some(object) = interp.heap.get_mut(receiver) {
        let before = object.body.held_bytes();
        if let Body::Instance { native, .. } = &mut object.body {
            *native = None;
        }
        let after = object.body.held_bytes();
        interp.heap.rehold_body_bytes(before, after);
    }
    Ok(None)
}

#[cfg(not(unix))]
fn is_transient(file: &std::fs::File) -> bool {
    crate::host::transient(file)
}

/// No stream of this host is a device file.
#[cfg(target_family = "wasm")]
fn is_device(_file: &std::fs::File) -> bool {
    false
}

#[cfg(windows)]
fn is_device(file: &std::fs::File) -> bool {
    crate::host::file_kind(file) == windows_sys::Win32::Storage::FileSystem::FILE_TYPE_CHAR
}

#[cfg(not(unix))]
fn descriptor_file(descriptor: i32) -> std::io::Result<std::fs::File> {
    crate::host::standard_file(descriptor)
}

#[cfg(not(unix))]
fn descriptor_mode(_file: &std::fs::File) -> correxxt_core::OpenMode {
    correxxt_core::OpenMode {
        read_write: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
