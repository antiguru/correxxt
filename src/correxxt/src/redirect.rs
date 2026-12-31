//! `ADDRESS ... WITH`: the permanent per-environment configuration a program
//! sets, and the per-command context saying where one command's three streams
//! go.
//!
//! A configuration is what the parser built and what an `ADDRESS env WITH ...`
//! stores under the environment name; a context is built at **issue** time by
//! evaluating that configuration's sources and targets in the variable context
//! then in force.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use correxxt_api::callbacks::Surface;
use correxxt_core::{Body, Decoded, HeldBytes, ObjRef};
use correxxt_parse::{
    AddressIo, ExprId, Fragment, Instruction, InstructionKind, OutputOption, ProgramSource,
    Redirection, SymbolId,
};

use crate::activation::{ActivationId, IoConfigs};
use crate::error::{Failure, Raised};
use crate::{Code, Interp, Loud};

/// Drops the issues of `ended` and of any activation it called, as `ended`
/// ends: a raise out of an `ADDRESS ... WITH` clause left them, and nothing
/// that runs later can issue their command. Without this, each call of a
/// routine that caught such a raise left one more issue, and its resolved
/// streams, on the activity.
#[cold]
#[inline(never)]
pub(crate) fn drop_ended_issues(issues: &mut Vec<Issue>, ended: ActivationId) {
    issues.retain(|issue| issue.activation.0 < ended.0);
}

// Test-only instrumentation: the most issues this thread's activity has held
// as a command opened.
#[cfg(test)]
thread_local! {
    static MOST_ISSUES_HELD: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
fn note_issues_held(held: usize) {
    MOST_ISSUES_HELD.with(|most| most.set(most.get().max(held)));
}

/// The most issues this thread's activity has held as a command opened,
/// set back to none.
#[cfg(test)]
pub(crate) fn take_most_issues_held() -> usize {
    MOST_ISSUES_HELD.with(|most| most.replace(0))
}

/// A command an `ADDRESS env command WITH ...` has opened
/// ([`crate::ir::Op::CommandOpen`]) and not yet issued: its command and the
/// redirections resolved so far, which its [`crate::ir::Op::Redirect`]s fill
/// one stream at a time, between the ops that evaluate the instruction's own
/// expressions. The activity holds it, innermost last, so that it outlives
/// those ops and the objects it names stay reachable.
pub(crate) struct Issue {
    /// The activation and the clause that opened it. An issue that a raise
    /// left behind is one of an activation that has since run another clause
    /// or ended: the next [`Interp::command_open`] in that activation drops
    /// it, and so does the activation's end ([`drop_ended_issues`]).
    activation: ActivationId,
    index: usize,
    /// The command, its trace indent and the environment it goes to.
    command: Vec<u8>,
    indent: usize,
    name: Vec<u8>,
    /// The configuration the environment had stored when the command opened.
    stored: Option<Rc<StoredIo>>,
    streams: Streams,
}

impl Issue {
    /// Every object the issue holds.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        self.streams.object_roots(out);
    }
}

/// The three streams of a command's redirection as they are resolved, in the
/// order `INPUT`, `OUTPUT`, `ERROR`.
struct Streams {
    input: Input,
    origin: Origin,
    output: Option<Target>,
    error: Option<Target>,
}

/// The command clause whose redirections are being resolved: the clause, its
/// index and the source it was read from, which a stored configuration's
/// value chunk runs for.
#[derive(Clone, Copy)]
pub(crate) struct Issuing<'a> {
    pub(crate) clause: &'a Instruction,
    pub(crate) index: usize,
    pub(crate) source: Option<&'a ProgramSource>,
}

/// Where a redirection's expression gets its value: from the instruction's
/// own ops, which evaluated it (`None` where none did), or, for a stored
/// configuration, from a value chunk compiled where it resolves.
#[derive(Clone, Copy)]
enum ExprValue {
    Local(Option<ObjRef>),
    Stored,
}

/// One stream's resolution.
enum Resolved {
    Input(Input, Origin),
    Target(Option<Target>),
}

impl Streams {
    fn new() -> Self {
        Streams {
            input: Input::None,
            origin: Origin::Other,
            output: None,
            error: None,
        }
    }

    /// The name the input reads, which an output target that opens the same
    /// file is told.
    fn input_name(&self) -> Option<Vec<u8>> {
        match &self.origin {
            Origin::Name(name) => Some(name.clone()),
            _ => None,
        }
    }

    fn take(&mut self, stream: Stream, resolved: Resolved) {
        match (stream, resolved) {
            (Stream::Input, Resolved::Input(input, origin)) => {
                self.input = input;
                self.origin = origin;
            }
            (Stream::Output, Resolved::Target(target)) => self.output = target,
            (Stream::Error, Resolved::Target(target)) => self.error = target,
            _ => unreachable!("a stream resolved to the other kind of redirection"),
        }
    }

    fn object_roots(&self, out: &mut Vec<ObjRef>) {
        if let Input::Pending(
            Pending::Stem(object) | Pending::Using(object) | Pending::Array(object),
        ) = self.input
        {
            out.push(object);
        }
        if let Origin::Stem(object) | Origin::Stream(object) = self.origin {
            out.push(object);
        }
        out.extend(
            self.output
                .iter()
                .chain(&self.error)
                .filter_map(Target::object),
        );
    }

    /// The context, with the output target that is also the input source
    /// marked as deferred.
    fn context(self) -> IoContext {
        let deferred = if self
            .output
            .as_ref()
            .is_some_and(|target| target.reads_from(&self.origin))
        {
            Some(Stream::Output)
        } else if self
            .error
            .as_ref()
            .is_some_and(|target| target.reads_from(&self.origin))
        {
            Some(Stream::Error)
        } else {
            None
        };
        IoContext {
            input: RefCell::new(self.input),
            output: self.output,
            error: self.error,
            deferred,
            next: [Cell::new(1), Cell::new(1)],
            carry: RefCell::new(Vec::new()),
        }
    }
}

/// One stored `ADDRESS ... WITH` configuration and the code its names were
/// parsed in. Its stems and expressions name symbols of that code's own table,
/// so a configuration an `INTERPRET` stored is evaluated through the fragment
/// it came from, against whatever frame issues the command -- as a
/// configuration holds its own retrievers. Without the origin the fragment's
/// ids were read in the program's table, which named another variable entirely.
pub(crate) struct StoredIo {
    pub(crate) io: AddressIo,
    /// `None` for the program this activation runs, which every activation
    /// sharing the table runs too: an internal call inherits it, and an
    /// `INTERPRET` runs in the same activation.
    pub(crate) fragment: Option<Rc<Fragment>>,
}

/// Which of a command's three streams a redirection names -- the word its
/// `>K>` line carries and the one its errors are worded for.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Stream {
    Input,
    Output,
    Error,
}

impl Stream {
    fn keyword(self) -> &'static str {
        match self {
            Stream::Input => "INPUT",
            Stream::Output => "OUTPUT",
            Stream::Error => "ERROR",
        }
    }
}

/// One command's resolved redirection.
pub(crate) struct IoContext {
    /// Where the command's lines come from. A handler reads each when it asks
    /// for it, and every reader of one command goes on where the last one
    /// stopped (`r[class.commandinput.forwarded]`).
    input: RefCell<Input>,
    output: Option<Target>,
    error: Option<Target>,
    /// The output target that is also the input source, which is buffered: it
    /// is neither emptied nor written until the command has ended. The
    /// output's, else the error's.
    deferred: Option<Stream>,
    /// The output's and the error's next stem tail, from
    /// [`IoContext::begin`] on.
    next: [Cell<usize>; 2],
    /// Output bytes not yet a whole line, or all of a deferred output.
    carry: RefCell<Vec<u8>>,
}

/// A command's redirected input.
enum Input {
    /// No input is redirected.
    None,
    /// The source's object or name, resolved and not touched yet.
    Pending(Pending),
    /// The source from [`IoContext::begin`] on. Its objects are temporaries of
    /// the command's clause, which outlasts every read.
    Open {
        lines: Lines,
        /// What [`IoContext::read_rest`] answered, which it answers again.
        rest: Option<Rc<Vec<Vec<u8>>>>,
    },
}

/// The lines of an input source that are not read yet.
enum Lines {
    End,
    /// A string, which is one line.
    One(ObjRef),
    /// The stem's tails from `next` to `last`, the `stem.0` that the command
    /// began with.
    Stem {
        object: ObjRef,
        next: usize,
        last: usize,
    },
    /// The collection's items as the command began, from the index `next` on.
    Items {
        items: Vec<ObjRef>,
        next: usize,
    },
    /// One `LINEIN` a line, until `ended`. `opened` marks a stream that the
    /// redirection opened, which it closes.
    Stream {
        object: ObjRef,
        opened: bool,
        ended: bool,
    },
}

/// What the next line of an input is made from.
enum NextLine {
    Tail(ObjRef, usize),
    Value(ObjRef),
    LineIn(ObjRef),
}

/// The lines that [`IoContext::read_rest`] answers.
pub(crate) struct Rest {
    pub(crate) lines: Rc<Vec<Vec<u8>>>,
    /// The condition that ended them.
    pub(crate) raised: Option<Failure>,
}

/// `lines` as one text, each with the system's line end.
pub(crate) fn joined_lines(lines: &[Vec<u8>]) -> Vec<u8> {
    let mut text = Vec::new();
    for line in lines {
        text.extend_from_slice(line);
        text.extend_from_slice(crate::version::LINE_END);
    }
    text
}

/// An input source resolved at issue time and read later.
#[derive(Clone)]
enum Pending {
    /// Nothing to read: a default or normal source.
    Empty,
    /// `WITH INPUT STEM`: the stem object.
    Stem(ObjRef),
    /// `WITH INPUT USING` a string, a stem or a stream object.
    Using(ObjRef),
    /// The array that another object of `WITH INPUT USING` is or answered.
    Array(ObjRef),
    /// `WITH INPUT STREAM`, or a File object of `USING`: the name, opened and
    /// closed around the read.
    Stream(Vec<u8>),
}

/// Where an input source reads from, as the buffering test compares it with an
/// output target: a stem object, a stream object or a stream name. Any other
/// source is never an output target.
enum Origin {
    Stem(ObjRef),
    Stream(ObjRef),
    Name(Vec<u8>),
    Other,
}

/// A write that a stream could not do, as its `NOTREADY` tells it.
pub(crate) struct RefusedWrite {
    /// The stream's name, the condition's `DESCRIPTION`.
    pub(crate) name: Vec<u8>,
    /// The stream object, its `ADDITIONAL`.
    pub(crate) stream: ObjRef,
    /// What the write answered, its `RESULT`.
    pub(crate) result: ObjRef,
}

/// A message to a stream that a redirection writes, while it runs.
pub(crate) struct TargetWrite {
    /// The activation that a `NOTREADY` of the stream's own method is
    /// raised in.
    pub(crate) writer: ActivationId,
    /// The first one.
    pub(crate) refused: Option<RefusedWrite>,
}

/// Where one redirected output stream's lines end up. A target that is also
/// the input source is written after the command has ended
/// (`IoContext::deferred`), any other as the lines come.
enum Target {
    /// A stem object, whose tails this rewrites.
    Stem { object: ObjRef, append: bool },
    /// An `OrderedCollection`: `EMPTY`, then one `APPEND` per line, so the
    /// class's own methods decide what that means.
    Collection { object: ObjRef, append: bool },
    /// A `RexxQueue`, one `QUEUE` per line.
    Queue { object: ObjRef },
    /// The stream object of a `USING`, one `LINEOUT` per line. The program
    /// owns it and it stays open -- measured, its `~state` is still `READY`
    /// after the command while its bytes are on disk.
    ///
    /// `refused` is the first write that a stream could not do, which
    /// [`IoContext::end_targets`] raises.
    Stream {
        object: ObjRef,
        refused: RefCell<Option<RefusedWrite>>,
    },
    /// A file named by `STREAM` or by a File object of `USING`, one `LINEOUT`
    /// per line. [`IoContext::begin`] opens `stream`, which the end of the
    /// command closes: a command no handler takes with its redirection opens
    /// and empties nothing.
    ///
    /// `emptied_late` marks a `REPLACE` of the file the input reads: it is
    /// opened without emptying it, so that an open that fails still keeps the
    /// command from running, and emptied only where its deferred lines are
    /// written, after the command has ended.
    ///
    /// `refused` says that a line could not be written, which
    /// [`IoContext::end_targets`] raises.
    Named {
        name: Vec<u8>,
        append: bool,
        emptied_late: bool,
        stream: Cell<Option<ObjRef>>,
        refused: Cell<bool>,
    },
}

impl Target {
    /// Whether this target is the input source `origin`,
    /// which is decided by kind and then by object, or for a named
    /// stream by name.
    fn reads_from(&self, origin: &Origin) -> bool {
        match (self, origin) {
            (Target::Stem { object, .. }, Origin::Stem(source)) => object == source,
            (Target::Named { name, .. }, Origin::Name(source)) => name == source,
            (Target::Stream { object, .. }, Origin::Stream(source)) => object == source,
            _ => false,
        }
    }

    /// The object the lines go to, `None` for a file that is not open yet.
    fn object(&self) -> Option<ObjRef> {
        match self {
            Target::Stem { object, .. }
            | Target::Collection { object, .. }
            | Target::Queue { object }
            | Target::Stream { object, .. } => Some(*object),
            Target::Named { stream, .. } => stream.get(),
        }
    }

    /// Whether two targets are one destination.
    ///
    /// **Two named streams compare on the qualified name, not on identity**, --
    /// `g.txt` with `g.txt` and `h.txt` with `./h.txt` each collapse to a
    /// single file the two streams interleave into.
    fn same_target(&self, other: &Target) -> bool {
        match (self, other) {
            (Target::Named { name: one, .. }, Target::Named { name: two, .. }) => one == two,
            (Target::Named { .. }, _) | (_, Target::Named { .. }) => false,
            _ => self.object() == other.object(),
        }
    }
}

impl IoContext {
    /// Every object a target holds, those of a write that it refused included.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        for target in self.output.iter().chain(&self.error) {
            out.extend(target.object());
            if let Target::Stream { refused, .. } = target
                && let Some(write) = &*refused.borrow()
            {
                out.extend([write.stream, write.result]);
            }
        }
    }

    pub(crate) fn redirects_input(&self) -> bool {
        !matches!(&*self.input.borrow(), Input::None)
    }

    /// Makes the input source ready to read: a named file is opened, a stem's
    /// `stem.0` is read, and a collection's items are copied. No line is read.
    fn open_input(&self, interp: &mut Interp) -> Result<(), Failure> {
        let pending = match &*self.input.borrow() {
            Input::Pending(pending) => pending.clone(),
            Input::None | Input::Open { .. } => return Ok(()),
        };
        let lines = match pending {
            Pending::Empty => Lines::End,
            Pending::Stem(object) => interp.stem_input(object)?,
            Pending::Using(object) if is_string(interp, object) => Lines::One(object),
            Pending::Using(object) if interp.is_stem_object(object) => interp.stem_input(object)?,
            Pending::Using(object) => Lines::Stream {
                object,
                opened: false,
                ended: false,
            },
            Pending::Array(object) => {
                let slots = interp.array_slots_of(object).unwrap_or_default();
                let items: Vec<ObjRef> = slots.iter().copied().flatten().collect();
                // The handler can empty the collection, so an array holds them.
                let copy = Surface::new_array(interp, &slots);
                interp.roots.activity_mut().push_temp(copy);
                Lines::Items { items, next: 0 }
            }
            Pending::Stream(name) => {
                let object = interp.open_named_stream(&name, b"READ", true)?;
                interp.roots.activity_mut().push_temp(object);
                Lines::Stream {
                    object,
                    opened: true,
                    ended: false,
                }
            }
        };
        *self.input.borrow_mut() = Input::Open { lines, rest: None };
        Ok(())
    }

    /// What the next line is made from, which is then behind the reading, or
    /// `None` at the end.
    fn advance(&self) -> Option<NextLine> {
        let mut input = self.input.borrow_mut();
        let Input::Open { lines, .. } = &mut *input else {
            return None;
        };
        match lines {
            Lines::End => None,
            Lines::One(object) => {
                let object = *object;
                *lines = Lines::End;
                Some(NextLine::Value(object))
            }
            Lines::Stem { object, next, last } => (*next <= *last).then(|| {
                *next += 1;
                NextLine::Tail(*object, *next - 1)
            }),
            Lines::Items { items, next } => {
                let item = items.get(*next).copied()?;
                *next += 1;
                Some(NextLine::Value(item))
            }
            Lines::Stream { object, ended, .. } => (!*ended).then_some(NextLine::LineIn(*object)),
        }
    }

    /// The next line of the input, `None` at its end or with none. A `LINEIN`
    /// that answers nothing gives no line either, and does not end the input.
    ///
    /// **An item that is not a string follows the string argument rule**:
    /// `REQUEST('STRING')` (so `MAKESTRING`) first, then `STRING`. A tail with
    /// no value of its own contributes the stem's **default**, and with no
    /// default its own derived name -- measured, a stem holding `IN.1` and
    /// `IN.3` with `IN.0 = 3` feeds `one`, `IN.` and `three`, as an ordinary
    /// read of the tail does.
    pub(crate) fn read_line(&self, interp: &mut Interp) -> Result<Option<Vec<u8>>, Failure> {
        let value = match self.advance() {
            None => return Ok(None),
            Some(NextLine::Tail(stem, index)) => {
                interp.stem_object_read(stem, index.to_string().as_bytes())
            }
            Some(NextLine::Value(value)) => value,
            Some(NextLine::LineIn(stream)) => {
                let (answered, ended) = interp.stream_line(stream);
                if ended
                    && let Input::Open { lines, .. } = &mut *self.input.borrow_mut()
                    && let Lines::Stream { ended, .. } = lines
                {
                    *ended = true;
                }
                return answered;
            }
        };
        let line = interp.required_string_value(value)?;
        interp.string_value_text(line).map(Some)
    }

    /// Every line of the input that is not read yet, or what the last call
    /// answered, and the condition a stream raised that ended them, which is
    /// raised once they are used (`r[instr.throw.propagation]`). `None` with no
    /// input redirected. A condition that the conversion of a line raises is
    /// the error.
    pub(crate) fn read_rest(&self, interp: &mut Interp) -> Result<Option<Rest>, Failure> {
        let left = match &*self.input.borrow() {
            Input::None | Input::Pending(_) => return Ok(None),
            Input::Open {
                rest: Some(rest), ..
            } => {
                return Ok(Some(Rest {
                    lines: Rc::clone(rest),
                    raised: None,
                }));
            }
            Input::Open {
                lines: Lines::Stem { next, last, .. },
                ..
            } => (last + 1).saturating_sub(*next),
            Input::Open { .. } => 0,
        };
        let mut lines = Vec::new();
        lines
            .try_reserve_exact(left)
            .map_err(|_| Failure::from(Raised::system_resources()))?;
        let raised = loop {
            match self.read_line(interp) {
                Ok(Some(line)) => lines.push(line),
                Ok(None) => break None,
                Err(failure @ Failure::Raised(_)) if self.stream_ended() => break Some(failure),
                Err(failure) => return Err(failure),
            }
        };
        let lines = Rc::new(lines);
        if let Input::Open { rest, .. } = &mut *self.input.borrow_mut() {
            *rest = Some(Rc::clone(&lines));
        }
        self.close_input(interp)?;
        Ok(Some(Rest { lines, raised }))
    }

    /// Whether the input is a stream that a `LINEIN` ended.
    fn stream_ended(&self) -> bool {
        matches!(
            &*self.input.borrow(),
            Input::Open {
                lines: Lines::Stream { ended: true, .. },
                ..
            }
        )
    }

    /// Closes the file that the redirection opened to read, which has no more
    /// lines from then on.
    fn close_input(&self, interp: &mut Interp) -> Result<(), Failure> {
        let object = match &mut *self.input.borrow_mut() {
            Input::Open { lines, .. } => match *lines {
                Lines::Stream {
                    object,
                    opened: true,
                    ..
                } => {
                    *lines = Lines::End;
                    object
                }
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        interp.roots.activity_mut().push_temp(object);
        let caller = interp.caller();
        interp.send_message(object, b"CLOSE", None, &[], caller)?;
        Ok(())
    }

    /// What a child reads on standard input: the lines that
    /// [`IoContext::read_rest`] read, each with the system's line end, the last
    /// one included -- measured, `'cat -A' with input using 'x'` prints `x$`
    /// (`env.objects.line-end.windows`).
    pub(crate) fn input_bytes(&self) -> Option<Vec<u8>> {
        match &*self.input.borrow() {
            Input::Open {
                rest: Some(rest), ..
            } => Some(joined_lines(rest)),
            _ => None,
        }
    }

    /// The streams a redirecting command handler reads and writes.
    pub(crate) fn redirector(&self) -> correxxt_api::redirect::Redirector {
        correxxt_api::redirect::Redirector::new(
            self.redirects_input(),
            self.output.is_some(),
            self.error.is_some(),
            self.shares_one_target(),
        )
    }

    pub(crate) fn redirects_output(&self) -> bool {
        self.output.is_some()
    }

    pub(crate) fn redirects_error(&self) -> bool {
        self.error.is_some()
    }

    /// Whether both output streams resolved to one object, in which case the
    /// child writes them down a single pipe and they interleave in the order
    /// it wrote them -- measured, `echo out1; echo err1 1>&2; echo out2` with
    /// both streams on one stem fills it with `out1`, `err1`, `out2`.
    pub(crate) fn shares_one_target(&self) -> bool {
        match (&self.output, &self.error) {
            (Some(output), Some(error)) => output.same_target(error),
            _ => false,
        }
    }

    /// Before a handler that takes the redirection runs the command: the
    /// input's source and then the output's target and the error's are made
    /// ready in turn. A named file is opened, a `REPLACE` stem is emptied with
    /// `stem.0` set to 0, an `APPEND` one reads its `stem.0`, and a `REPLACE`
    /// collection is sent `EMPTY`. A deferred target and an error target
    /// shared with the output are opened alone, and the rest is left for later.
    ///
    /// Nothing the redirection names is touched before this, so a command that
    /// no handler takes, or one that takes no redirection, or a security
    /// manager or an exit does, leaves it all as it is.
    pub(crate) fn begin(&self, interp: &mut Interp) -> Result<(), Failure> {
        self.open_input(interp)?;
        let begun = self.begin_targets(interp);
        if let Err(Failure::Raised(_)) = &begun {
            interp.behind_condition(|interp| self.close_input(interp))?;
        }
        begun
    }

    /// [`IoContext::begin`] for a command that a child runs. Every line it reads
    /// is gathered **before a target is touched**, and that is what lets one
    /// object be a command's input and its output at once: the doc's `sort`
    /// example reads the array before the target empties it.
    pub(crate) fn begin_child(&self, interp: &mut Interp) -> Result<(), Failure> {
        self.open_input(interp)?;
        if let Some(Rest {
            raised: Some(raised),
            ..
        }) = self.read_rest(interp)?
        {
            interp.activity.input_dispatch_syntax = Some(raised);
        }
        self.begin_targets(interp)
    }

    fn begin_targets(&self, interp: &mut Interp) -> Result<(), Failure> {
        if let Some(target) = &self.output {
            interp.open_named_target(target, false)?;
            if self.deferred != Some(Stream::Output) {
                self.begin_target(interp, target, 0)?;
            }
        }
        if let Some(target) = &self.error {
            let shared = self.shares_one_target();
            interp.open_named_target(target, shared)?;
            if !shared && self.deferred != Some(Stream::Error) {
                self.begin_target(interp, target, 1)?;
            }
        }
        Ok(())
    }

    fn begin_target(&self, interp: &mut Interp, target: &Target, at: usize) -> Result<(), Failure> {
        let next = pinned!(
            interp,
            crate::pinning::PinKind::RedirectWrapper,
            interp.begin_target(target)
        )?;
        self.next[at].set(next);
        Ok(())
    }

    /// Hands the whole lines of `bytes`, standard output's next piece, to the
    /// output target as they arrive, and keeps a trailing part line for the
    /// next piece. A deferred output keeps everything.
    ///
    /// A line the target raises on ends this piece: its later lines and its
    /// part line are dropped, as the unwind out of the buffer write drops them,
    /// and the next piece is offered as usual.
    pub(crate) fn write_output(&self, interp: &mut Interp, bytes: &[u8]) -> Result<(), Failure> {
        let Some(target) = &self.output else {
            return Ok(());
        };
        let lines = {
            let mut carry = self.carry.borrow_mut();
            carry.extend_from_slice(bytes);
            if self.deferred == Some(Stream::Output) {
                return Ok(());
            }
            whole_lines(&mut carry)
        };
        let written = self.write_lines(interp, target, 0, &lines);
        if written.is_err() {
            self.carry.borrow_mut().clear();
        }
        written
    }

    /// Hands what the child wrote to the targets once it has ended, in this
    /// order: `out`, standard output's last piece, then standard error, then
    /// the cleanup, which writes the output's last part line, or all of a
    /// deferred output, and closes each named stream.
    ///
    /// `held` is the condition a target raised on an earlier piece. A condition
    /// raised here replaces it ([`Interp::write_holding_last`]); one standing
    /// once standard error has been offered is raised again at the command's
    /// clause and answered, after the cleanup ([`IoContext::ended_by`]).
    ///
    /// Under [`IoContext::shares_one_target`] the caller has already merged
    /// both streams into `out` and `err` is empty.
    pub(crate) fn finish(
        &self,
        interp: &mut Interp,
        out: &[u8],
        err: &[u8],
        held: Option<Failure>,
    ) -> Result<(), Failure> {
        let mut held = held;
        if let Err(failure) =
            interp.write_holding_last(&mut held, |interp| self.write_output(interp, out))
        {
            return Err(self.ended_by(interp, failure, false));
        }
        let error = self.error.as_ref().filter(|_| !self.shares_one_target());
        if let Some(target) = error {
            let written = interp.write_holding_last(&mut held, |interp| {
                if self.deferred == Some(Stream::Error) {
                    self.begin_target(interp, target, 1)?;
                }
                self.write_lines(interp, target, 1, &split_lines(err))
            });
            if let Err(failure) = written {
                return Err(self.ended_by(interp, failure, true));
            }
        }
        if let Some(held) = held {
            // Raised again at the command's clause, which the report names.
            interp.reraise_failure_levels();
            return Err(self.ended_by(interp, held, true));
        }
        let rest = self.take_carry();
        self.write_rest(interp, &rest, None)?;
        self.end_targets(interp)
    }

    /// The lines of the output that are not written yet, a part line last.
    fn take_carry(&self) -> Vec<Vec<u8>> {
        split_lines(&std::mem::take(&mut *self.carry.borrow_mut()))
    }

    /// Ends the redirection of a command of the built-in handler that
    /// `failure` ends, where it is a condition, and answers what goes on.
    /// `error_offered` is whether the error target has been offered its lines.
    pub(crate) fn ended_by(
        &self,
        interp: &mut Interp,
        failure: Failure,
        error_offered: bool,
    ) -> Failure {
        if !matches!(failure, Failure::Raised(_)) {
            return failure;
        }
        let rest = self.take_carry();
        let err: Option<&[Vec<u8>]> = if error_offered { None } else { Some(&[]) };
        match self.end_behind_condition(interp, &rest, err) {
            Ok(()) => failure,
            Err(other) => other,
        }
    }

    /// Ends the redirection of a command that a condition ended and that is
    /// raised after this: the remaining lines are written as
    /// [`IoContext::write_rest`] writes them, and each named stream is closed,
    /// also when a target refused a line. A condition met here is ignored
    /// (`r[class.commandhandler.conditions.redirected]`).
    pub(crate) fn end_behind_condition(
        &self,
        interp: &mut Interp,
        out: &[Vec<u8>],
        err: Option<&[Vec<u8>]>,
    ) -> Result<(), Failure> {
        interp.behind_condition(|interp| self.write_rest(interp, out, err))?;
        interp.behind_condition(|interp| self.end_targets(interp))
    }

    /// Hands each redirected stream's remaining lines to its target, a
    /// deferred one emptied first. `err` is `None` where the error target has
    /// its lines. Under [`IoContext::shares_one_target`] every line is in
    /// `out`.
    pub(crate) fn write_rest(
        &self,
        interp: &mut Interp,
        out: &[Vec<u8>],
        err: Option<&[Vec<u8>]>,
    ) -> Result<(), Failure> {
        if let Some(target) = &self.output {
            if self.deferred == Some(Stream::Output) {
                self.begin_target(interp, target, 0)?;
            }
            self.write_lines(interp, target, 0, out)?;
            self.write_deferred_again(interp, out)?;
        }
        // **One object for both streams is written once.** Everything the
        // command produced is in `out` and `err` is empty.
        let error = self.error.as_ref().filter(|_| !self.shares_one_target());
        if let (Some(target), Some(err)) = (error, err) {
            if self.deferred == Some(Stream::Error) {
                self.begin_target(interp, target, 1)?;
            }
            self.write_lines(interp, target, 1, err)?;
        }
        Ok(())
    }

    /// The lines of a deferred output, written once more to an error target
    /// it shares: measured, a stem that is the input, the output and the error
    /// ends up holding everything the command wrote twice over, the second
    /// time after the first, and so does a file.
    fn write_deferred_again(&self, interp: &mut Interp, lines: &[Vec<u8>]) -> Result<(), Failure> {
        if self.deferred != Some(Stream::Output) || !self.shares_one_target() {
            return Ok(());
        }
        let Some(error) = &self.error else {
            return Ok(());
        };
        self.write_lines(interp, error, 0, lines)
    }

    /// Closes each named stream this redirection opened, the input's and an
    /// error target that shares the output's file among them, which is a stream
    /// of its own, and raises the one `NOTREADY` that a stream gets for all the lines it
    /// could not write (`r[instr.address.with.stream.refused]`).
    pub(crate) fn end_targets(&self, interp: &mut Interp) -> Result<(), Failure> {
        let input = self.close_input(interp);
        let mut told = Vec::new();
        for target in self.output.iter().chain(&self.error) {
            match target {
                Target::Stream { refused, .. } => told.extend(refused.take()),
                Target::Named {
                    name,
                    stream,
                    refused,
                    ..
                } => {
                    let Some(object) = stream.get() else {
                        continue;
                    };
                    let caller = interp.caller();
                    if !refused.get() {
                        interp.send_message(object, b"CLOSE", None, &[], caller)?;
                        continue;
                    }
                    let (_, closing) = interp.keeping_refusals(|interp| {
                        interp.send_message(object, b"CLOSE", None, &[], caller)
                    })?;
                    // A close that writes all that was still held raises nothing,
                    // and the line it did not get is told all the same.
                    let result = match closing {
                        Some(write) => write.result,
                        None => interp.counted(1),
                    };
                    told.push(RefusedWrite {
                        name: name.clone(),
                        stream: object,
                        result,
                    });
                }
                _ => {}
            }
            for write in &told {
                interp.roots.activity_mut().push_temp(write.stream);
                interp.roots.activity_mut().push_temp(write.result);
            }
        }
        // Every stream is closed before the first condition can leave.
        input?;
        for write in told {
            interp.raise_notready(&write.name, write.stream, write.result)?;
        }
        Ok(())
    }

    /// Hands `lines`, which a handler written in Rexx or a command it
    /// forwarded wrote to standard error where `error` says so and otherwise to
    /// standard output, to their target at once. Those for a deferred target
    /// are answered back, for [`IoContext::finish_lines`].
    pub(crate) fn write_now(
        &self,
        interp: &mut Interp,
        error: bool,
        lines: Vec<Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, Failure> {
        let (target, stream, at) = match error && !self.shares_one_target() {
            true => (&self.error, Stream::Error, 1),
            false => (&self.output, Stream::Output, 0),
        };
        match target {
            None => Ok(Vec::new()),
            Some(_) if self.deferred == Some(stream) => Ok(lines),
            Some(target) => {
                self.write_lines(interp, target, at, &lines)?;
                Ok(Vec::new())
            }
        }
    }

    /// Hands each redirected stream's remaining lines to its target, then
    /// closes each named stream. Under [`IoContext::shares_one_target`]
    /// every line is in `out`.
    pub(crate) fn finish_lines(
        &self,
        interp: &mut Interp,
        out: &[Vec<u8>],
        err: &[Vec<u8>],
    ) -> Result<(), Failure> {
        self.write_rest(interp, out, Some(err))?;
        self.end_targets(interp)
    }

    fn write_lines(
        &self,
        interp: &mut Interp,
        target: &Target,
        at: usize,
        lines: &[Vec<u8>],
    ) -> Result<(), Failure> {
        if lines.is_empty() {
            return Ok(());
        }
        let next = pinned!(
            interp,
            crate::pinning::PinKind::RedirectWrapper,
            interp.write_target(target, self.next[at].get(), lines)
        )?;
        self.next[at].set(next);
        Ok(())
    }
}

/// The whole lines at the front of `carry`, taken out of it, each without its
/// terminator as [`split_lines`] reads one; the part line after the last `\n`
/// stays.
fn whole_lines(carry: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let Some(last) = carry.iter().rposition(|byte| *byte == b'\n') else {
        return Vec::new();
    };
    let rest = carry.split_off(last + 1);
    let lines = split_lines(carry);
    *carry = rest;
    lines
}

/// One captured stream as lines.
///
/// `\n` ends a line and a `\r` immediately before it is part of that one
/// terminator; a `\r` anywhere else is data, as a NUL always is; and a
/// trailing remainder with no terminator is a line of its own. Measured:
/// `printf "a\nb"` gives two, `printf "a\r\nb\r\n"` gives two whose first is
/// one byte long, `printf "a\0b\n"` gives one of three bytes, and
/// `printf ""` gives none.
pub(crate) fn split_lines(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at..].iter().position(|byte| *byte == b'\n') {
            Some(offset) => {
                let mut end = at + offset;
                if end > at && bytes[end - 1] == b'\r' {
                    end -= 1;
                }
                lines.push(bytes[at..end].to_vec());
                at += offset + 1;
            }
            None => {
                lines.push(bytes[at..].to_vec());
                break;
            }
        }
    }
    lines
}

/// The file `name` as an output target, which is not opened yet.
fn named_target(name: Vec<u8>, append: bool, input_name: Option<&[u8]>) -> Target {
    Target::Named {
        emptied_late: !append && input_name == Some(name.as_slice()),
        name,
        append,
        stream: Cell::new(None),
        refused: Cell::new(false),
    }
}

/// The stream of a named target, which [`IoContext::begin`] opened before
/// anything is written.
fn opened(stream: &Cell<Option<ObjRef>>) -> Result<ObjRef, Failure> {
    stream
        .get()
        .ok_or_else(|| Loud::command_not_opened().into())
}

/// One stream's effective redirection and the option that came with it.
///
/// **The local configuration decides only where it says something.**
/// `NORMAL` is a reset rather than silence, a local target replaces the
/// permanent one, and a stream the local configuration does not mention keeps
/// the permanent target -- measured, a permanent `with output stem o.` and a
/// one-off `with error stem e.` fill both. The option travels with whichever
/// configuration supplied the target.
/// The answer's `bool` is whether the local configuration supplied it, which
/// decides the code its names are read in.
fn merge<'a>(
    local: Option<(&'a Redirection, OutputOption)>,
    global: Option<(&'a Redirection, OutputOption)>,
) -> Option<(&'a Redirection, OutputOption, bool)> {
    match local {
        Some((Redirection::Normal, _)) => None,
        Some((Redirection::Default, _)) | None => match global {
            Some((Redirection::Default | Redirection::Normal, _)) | None => None,
            Some((found, option)) => Some((found, option, false)),
        },
        Some((found, option)) => Some((found, option, true)),
    }
}

impl Interp {
    /// The permanent configuration stored for `environment`, looked up by the
    /// **upcased** name -- measured, `address sh with output stem o.` still
    /// redirects after a later `address SH`.
    fn io_config(&self, environment: &[u8]) -> Option<Rc<StoredIo>> {
        let upper = environment.to_ascii_uppercase();
        self.activation()
            .io_configs
            .as_ref()?
            .get(upper.as_slice())
            .cloned()
    }

    /// Makes `io` the configuration for `environment`.
    ///
    /// The table is cloned first when this activation inherited one:
    /// a lazy copy, which keeps a callee's write off
    /// its caller.
    pub(crate) fn add_io_config(&mut self, environment: &[u8], io: Rc<StoredIo>) {
        let upper = environment.to_ascii_uppercase().into_boxed_slice();
        let table = self
            .activation_mut()
            .io_configs
            .get_or_insert_with(|| Rc::new(IoConfigs::default()));
        Rc::make_mut(table).insert(upper, io);
    }

    /// The second half of an `ADDRESS`: the `WITH` configuration that the
    /// instruction carried becomes the one stored under the name it just set.
    ///
    /// An instruction with no `WITH` stores nothing and leaves whatever that
    /// name already holds in place.
    /// `code` is the code the instruction sits in: the configuration keeps
    /// the fragment it came from, where it came from one.
    pub(crate) fn store_io_config(
        &mut self,
        code: &Code<'_>,
        environment: &[u8],
        address: &correxxt_parse::Address,
    ) {
        if let Some(io) = &address.io {
            let fragment = self
                .activity
                .fragments
                .iter()
                .rev()
                .filter_map(|level| level.fragment.as_ref())
                .find(|fragment| std::ptr::eq(&fragment.symbols, code.symbols))
                .cloned();
            let stored = StoredIo {
                io: io.as_ref().clone(),
                fragment,
            };
            self.add_io_config(environment, Rc::new(stored));
        }
    }

    /// The configuration for a command whose instruction carries no
    /// `WITH` of its own: the context it runs under, or `None` where the
    /// environment has stored no configuration.
    ///
    /// Sources and targets are evaluated here, at issue time and in the
    /// variable context in force -- so a permanent configuration inherited by
    /// a callee fills the **callee's** own stem, measured. The order is
    /// `INPUT`, `OUTPUT`, `ERROR`, which their `>K>` lines show. An
    /// `ADDRESS env command WITH ...` resolves the same streams in the same
    /// order through its own ops instead ([`Interp::command_open`]).
    pub(crate) fn io_context(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        environment: &[u8],
    ) -> Result<Option<IoContext>, Failure> {
        let Some(stored) = self.io_config(environment) else {
            return Ok(None);
        };
        let mut streams = Streams::new();
        for stream in [Stream::Input, Stream::Output, Stream::Error] {
            let input_name = streams.input_name();
            let resolved = self.resolve_redirection(
                code,
                issuing,
                Some(&stored),
                None,
                stream,
                None,
                input_name.as_deref(),
            )?;
            streams.take(stream, resolved);
        }
        Ok(Some(streams.context()))
    }

    /// [`crate::ir::Op::CommandOpen`]: the `ADDRESS env command WITH ...` at
    /// `index` opens the command whose value is `value`, at the trace indent
    /// `indent` its clause read before evaluating it -- the string request and
    /// the `>>>` line, then the configuration its environment has stored,
    /// which its [`crate::ir::Op::Redirect`]s merge with the instruction's
    /// own.
    ///
    /// **The redirections come after the command string and its `>>>`** --
    /// measured under `trace i`, a one-off carrying both shows `>L>` and
    /// `>>>` for the command and only then each target's own echo and `>K>`
    /// line.
    pub(crate) fn command_open(
        &mut self,
        clause: &Instruction,
        index: usize,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let InstructionKind::Address(address) = &clause.kind else {
            return Err(Loud::instruction(&clause.kind).into());
        };
        // A computed environment is never written with a command
        // (`r[instr.address.command]`), and the image decoder refuses one.
        if address.dynamic.is_some() {
            return Err(Loud::instruction(&clause.kind).into());
        }
        // Before the expression's ops, the clause read this indent, and they
        // put it back: a call in the expression that returns has restored it,
        // and one that does not (a `SIGNAL` out of the callee, a raise) leaves
        // the clause before this op runs.
        let indent = self.activity.clause_state.current_value_indent;
        self.roots.activity_mut().push_temp(value);
        let value = self.required_string_value(value)?;
        let command = self.to_text(value).into_owned();
        // Before the command runs, and observably so: under `TRACE C` a
        // command writing to its own standard error shows this line first.
        self.trace_command_value(indent, &command);
        let name = address.environment.as_deref().unwrap_or_default().to_vec();
        let stored = self.io_config(&name);
        // **One issue is open per activation.** An expression of the clause
        // runs no clause of its own activation, so an issue this activation,
        // or one called since, still holds was left behind by a raise out of
        // its clause; activation ids only grow down a call chain.
        let activation = self.activation().id;
        self.activity
            .issues
            .retain(|issue| issue.activation.0 < activation.0);
        self.activity.issues.push(Issue {
            activation,
            index,
            command,
            indent,
            name,
            stored,
            streams: Streams::new(),
        });
        #[cfg(test)]
        note_issues_held(self.activity.issues.len());
        Ok(())
    }

    /// [`crate::ir::Op::Redirect`]: resolves the `stream` redirection of the
    /// command the `ADDRESS` at `index` opened, from `value` where the
    /// instruction's own `WITH` names an expression for that stream.
    pub(crate) fn redirect_op(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        stream: Stream,
        value: Option<ObjRef>,
    ) -> Result<(), Failure> {
        let index = issuing.index;
        let InstructionKind::Address(address) = &issuing.clause.kind else {
            return Err(Loud::instruction(&issuing.clause.kind).into());
        };
        let activation = self.activation().id;
        let Some(issue) = self
            .activity
            .issues
            .last()
            .filter(|issue| issue.activation == activation && issue.index == index)
        else {
            return Err(Loud::command_not_opened().into());
        };
        let stored = issue.stored.clone();
        let input_name = issue.streams.input_name();
        let frame = self.roots.activity_mut().push_frame();
        let resolved = pinned!(
            self,
            crate::pinning::PinKind::RedirectWrapper,
            self.resolve_redirection(
                code,
                issuing,
                stored.as_deref(),
                address.io.as_deref(),
                stream,
                value,
                input_name.as_deref(),
            )
        );
        self.roots.activity_mut().pop_frame(frame);
        let resolved = resolved?;
        // The issue this op found is still the innermost one: what resolved
        // the stream ran no clause of this activation.
        let Some(issue) = self.activity.issues.last_mut() else {
            return Err(Loud::command_not_opened().into());
        };
        issue.streams.take(stream, resolved);
        Ok(())
    }

    /// The command the `ADDRESS` at `index` opened, with its redirections
    /// resolved, for [`crate::ir::Op::ExecWith`] to issue: its command, its
    /// trace indent, its environment and its context. Every object the
    /// context names is pushed as a temporary of the caller's frame, as the
    /// issue held them until now.
    pub(crate) fn command_opened(
        &mut self,
        index: usize,
    ) -> Result<(Vec<u8>, usize, Vec<u8>, IoContext), Failure> {
        let activation = self.activation().id;
        let Some(issue) = self
            .activity
            .issues
            .pop_if(|issue| issue.activation == activation && issue.index == index)
        else {
            return Err(Loud::command_not_opened().into());
        };
        let mut roots = Vec::new();
        issue.object_roots(&mut roots);
        for object in roots {
            self.roots.activity_mut().push_temp(object);
        }
        let Issue {
            command,
            indent,
            name,
            streams,
            ..
        } = issue;
        Ok((command, indent, name, streams.context()))
    }

    /// One stream's redirection, from the instruction's own `WITH` (`local`)
    /// where it says something for that stream and from the stored
    /// configuration otherwise ([`merge`]). `value` is the value of the
    /// instruction's own expression for that stream, which its ops
    /// evaluated; an expression of the stored configuration is compiled and
    /// run here ([`Interp::redirect_value`]).
    #[expect(
        clippy::too_many_arguments,
        reason = "the two configurations, the stream, its local value and the input it reads"
    )]
    fn resolve_redirection(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        stored: Option<&StoredIo>,
        local: Option<&AddressIo>,
        stream: Stream,
        value: Option<ObjRef>,
        input_name: Option<&[u8]>,
    ) -> Result<Resolved, Failure> {
        let global = stored.map(|stored| &stored.io);
        let picked = match stream {
            Stream::Input => merge(
                local.map(|io| (&io.input, OutputOption::Default)),
                global.map(|io| (&io.input, OutputOption::Default)),
            ),
            Stream::Output => merge(
                local.map(|io| (&io.output, io.output_option)),
                global.map(|io| (&io.output, io.output_option)),
            ),
            Stream::Error => merge(
                local.map(|io| (&io.error, io.error_option)),
                global.map(|io| (&io.error, io.error_option)),
            ),
        };
        let Some((redirection, option, is_local)) = picked else {
            return Ok(match stream {
                Stream::Input => Resolved::Input(Input::None, Origin::Other),
                Stream::Output | Stream::Error => Resolved::Target(None),
            });
        };
        let fragment = match (is_local, stored) {
            (false, Some(stored)) => stored.fragment.clone(),
            _ => None,
        };
        let value = if is_local {
            ExprValue::Local(value)
        } else {
            ExprValue::Stored
        };
        self.in_code_for(code, is_local, fragment.as_ref(), |it, code| {
            Ok(match stream {
                Stream::Input => {
                    let (pending, origin) = it.resolve_input(code, issuing, value, redirection)?;
                    Resolved::Input(Input::Pending(pending), origin)
                }
                Stream::Output | Stream::Error => Resolved::Target(Some(it.output_target(
                    code,
                    issuing,
                    value,
                    redirection,
                    option,
                    stream,
                    input_name,
                )?)),
            })
        })
    }

    /// Runs `run` in the code a redirection's names are read in: `code` for
    /// the instruction's own (`local`), and for a stored one the code the
    /// configuration was stored from -- the fragment it came from, planned
    /// against this frame as an `INTERPRET` plans one, or the program when
    /// `code` is a fragment.
    fn in_code_for<R>(
        &mut self,
        code: &Code<'_>,
        local: bool,
        fragment: Option<&Rc<Fragment>>,
        run: impl FnOnce(&mut Self, &Code<'_>) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        if local {
            return run(self, code);
        }
        let program = Rc::clone(&self.activation().program);
        let program_plan = Rc::clone(&self.activation().plan);
        let body = self.activation().body;
        let program_body = crate::activation::body_of(&program, body);
        let fragment_planned = match fragment {
            Some(fragment) if !std::ptr::eq(&fragment.symbols, code.symbols) => {
                Some(self.fragment_plan(fragment))
            }
            _ => None,
        };
        let stored_code = match (fragment, &fragment_planned, program_body) {
            (Some(fragment), Some(plan), _) => Some(Code {
                body: &fragment.body,
                symbols: &fragment.symbols,
                plan: Some(plan),
            }),
            (None, _, Some(body)) if !std::ptr::eq(&program.symbols, code.symbols) => Some(Code {
                body,
                symbols: &program.symbols,
                plan: Some(&program_plan),
            }),
            _ => None,
        };
        run(self, stored_code.as_ref().unwrap_or(code))
    }

    /// What a redirected input reads from, resolved but not read, and where it
    /// reads.
    fn resolve_input(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        value: ExprValue,
        source: &Redirection,
    ) -> Result<(Pending, Origin), Failure> {
        Ok(match source {
            // `merge` answers `None` for both, so neither reaches here.
            Redirection::Default | Redirection::Normal => (Pending::Empty, Origin::Other),
            Redirection::Stem(id) => {
                let object = self.redirect_stem(code, *id, Stream::Input)?;
                (Pending::Stem(object), Origin::Stem(object))
            }
            Redirection::Using(expression) => {
                let object = self.redirect_value(code, issuing, value, *expression)?;
                self.roots.activity_mut().push_temp(object);
                self.trace_redirect_target(Stream::Input, object)?;
                self.using_input(object)?
            }
            Redirection::Stream(expression) => {
                let name =
                    self.redirect_stream_name(code, issuing, value, *expression, Stream::Input)?;
                (Pending::Stream(name.clone()), Origin::Name(name))
            }
        })
    }

    /// A stem read as input: `stem.1` through `stem.<stem.0>`.
    fn stem_input(&mut self, object: ObjRef) -> Result<Lines, Failure> {
        match self.redirect_stem_count(object)? {
            Some(last) => Ok(Lines::Stem {
                object,
                next: 1,
                last,
            }),
            None => {
                let name = self.stem_object_name(object);
                Err(Raised::stem_without_a_size(&name).into())
            }
        }
    }

    /// `WITH INPUT USING expr`, whose object decides what it means.
    ///
    /// The kinds are tried in this order: a String is one line; a stem
    /// is read as `STEM` reads one; an Array contributes its items and skips
    /// its holes; anything else is asked for an array and is 98.924 if it
    /// does not answer one -- measured, `.nil` and `42` are the two ends of
    /// that, `42` being a String. The object is asked here, for a command that
    /// no handler takes too, and the source is read later.
    fn using_input(&mut self, object: ObjRef) -> Result<(Pending, Origin), Failure> {
        if is_string(self, object) {
            return Ok((Pending::Using(object), Origin::Other));
        }
        if self.is_stem_object(object) {
            return Ok((Pending::Using(object), Origin::Stem(object)));
        }
        if self.is_input_stream_object(object) {
            return Ok((Pending::Using(object), Origin::Stream(object)));
        }
        if let Some(path) = self.file_object_path(object)? {
            return Ok((Pending::Stream(path.clone()), Origin::Name(path)));
        }
        let array = match self.array_slots_of(object) {
            Some(_) => object,
            None => {
                let caller = self.caller();
                let selector = self.text(b"ARRAY");
                self.roots.activity_mut().push_temp(selector);
                let answered = self
                    .send_message(object, b"REQUEST", None, &[Some(selector)], caller)?
                    .unwrap_or(ObjRef::NIL);
                self.roots.activity_mut().push_temp(answered);
                answered
            }
        };
        if self.array_slots_of(array).is_none() {
            let shown = self.error_name_text(object)?;
            return Err(Raised::address_input_source(&shown).into());
        }
        Ok((Pending::Array(array), Origin::Other))
    }

    /// `WITH OUTPUT`/`ERROR`, whose target is resolved but not yet written.
    #[expect(
        clippy::too_many_arguments,
        reason = "where the target's expression runs from, beside the target and its stream"
    )]
    fn output_target(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        value: ExprValue,
        target: &Redirection,
        option: OutputOption,
        stream: Stream,
        input_name: Option<&[u8]>,
    ) -> Result<Target, Failure> {
        let append = option == OutputOption::Append;
        match target {
            // `merge` answers `None` for both, so neither reaches here.
            Redirection::Default | Redirection::Normal => {
                unreachable!("a stream `merge` answered `None` for reached the target builder")
            }
            Redirection::Stem(id) => {
                let object = self.redirect_stem(code, *id, stream)?;
                Ok(Target::Stem { object, append })
            }
            Redirection::Using(expression) => {
                let object = self.redirect_value(code, issuing, value, *expression)?;
                self.roots.activity_mut().push_temp(object);
                self.trace_redirect_target(stream, object)?;
                self.using_output_target(object, option, input_name)
            }
            Redirection::Stream(expression) => {
                let name = self.redirect_stream_name(code, issuing, value, *expression, stream)?;
                Ok(named_target(name, append, input_name))
            }
        }
    }

    /// Opens the file of a named target, emptied now for a `REPLACE` unless
    /// it is the file the input reads. `shared` marks an error target that is
    /// the output's file, which the output's option alone empties or keeps.
    /// Any other target has nothing to open.
    fn open_named_target(&mut self, target: &Target, shared: bool) -> Result<(), Failure> {
        let Target::Named {
            name,
            append,
            emptied_late,
            stream,
            ..
        } = target
        else {
            return Ok(());
        };
        let mode: &[u8] = match *append || *emptied_late || shared {
            true => b"WRITE APPEND",
            false => b"WRITE REPLACE",
        };
        stream.set(Some(self.open_named_stream(name, mode, false)?));
        Ok(())
    }

    /// `WITH OUTPUT USING expr`, whose kinds are tried in this order: a stem,
    /// then a stream-shaped object, then an `OrderedCollection`, and 98.996
    /// for anything else.
    fn using_output_target(
        &mut self,
        object: ObjRef,
        option: OutputOption,
        input_name: Option<&[u8]>,
    ) -> Result<Target, Failure> {
        let append = option == OutputOption::Append;
        // **Whether an option was written matters here, not just which one.**
        // Neither `REPLACE` nor `APPEND` means anything to an object that is
        // not a file, and both are refused rather than ignored.
        let optioned = option != OutputOption::Default;
        if self.is_stem_object(object) {
            return Ok(Target::Stem { object, append });
        }
        if self.is_rexx_queue(object) {
            if optioned {
                return Err(Raised::queue_target_option().into());
            }
            return Ok(Target::Queue { object });
        }
        if self.is_output_stream_object(object) {
            if optioned {
                return Err(Raised::stream_target_option().into());
            }
            return Ok(Target::Stream {
                object,
                refused: RefCell::new(None),
            });
        }
        if let Some(path) = self.file_object_path(object)? {
            return Ok(named_target(path, append, input_name));
        }
        if self.is_ordered_collection(object) {
            return Ok(Target::Collection { object, append });
        }
        let shown = self.error_name_text(object)?;
        Err(Raised::address_output_target(&shown).into())
    }

    /// The stem object a `STEM name.` redirection names, read where the
    /// command is issued.
    ///
    /// The read echoes as an ordinary variable read before the `>K>` line --
    /// measured under `trace i`, `>V> OO. => "OO."` then
    /// `>K> "OUTPUT" => "OO."`.
    fn redirect_stem(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        stream: Stream,
    ) -> Result<ObjRef, Failure> {
        let name = code.symbols.name(id).as_bytes().to_vec();
        let object = self.read_stem(&name);
        self.roots.activity_mut().push_temp(object);
        self.echo_symbol_read(code, id, object)?;
        self.trace_redirect_target(stream, object)?;
        Ok(object)
    }

    /// The `>K>` line naming an evaluated target.
    /// Gated on the same flag [`Interp::trace_keyword`] is, because the
    /// string value it shows can cost a `makeString` send.
    fn trace_redirect_target(&mut self, stream: Stream, value: ObjRef) -> Result<(), Failure> {
        if !self.trace_mode().results {
            return Ok(());
        }
        let text = self.traced_string_value_text(value)?;
        let indent = self.activity.clause_state.current_value_indent;
        self.trace_keyword(indent, stream.keyword(), &text);
        Ok(())
    }

    /// `init` of one target, answering the stem tail its first line goes to.
    ///
    /// Emptying a stem drops every tail and **keeps the stem's own default**,
    /// measured: a stem with `o. = 'dflt'` and `o.7` set answers `dflt` for
    /// `o.7` again after one line of output. An `APPEND` stem with no `stem.0`
    /// of its own is emptied too -- a default is not a size count, measured
    /// with both `drop p.` and `q. = 'q'`.
    fn begin_target(&mut self, target: &Target) -> Result<usize, Failure> {
        match *target {
            Target::Stem { object, append } => {
                if append && let Some(count) = self.redirect_stem_count(object)? {
                    return Ok(count + 1);
                }
                self.stem_object_clear(object);
                let zero = self.counted(0);
                self.stem_object_write(object, b"0", zero);
                Ok(1)
            }
            Target::Collection { object, append } => {
                if !append {
                    let caller = self.caller();
                    self.send_message(object, b"EMPTY", None, &[], caller)?;
                }
                Ok(1)
            }
            Target::Named {
                ref name,
                emptied_late: true,
                ref stream,
                ..
            } => {
                let object = opened(stream)?;
                let caller = self.caller();
                self.send_message(object, b"CLOSE", None, &[], caller)?;
                let option = self.text(b"WRITE REPLACE");
                self.roots.activity_mut().push_temp(option);
                let caller = self.caller();
                let answer = self
                    .send_message(object, b"OPEN", None, &[Some(option)], caller)?
                    .unwrap_or(ObjRef::NIL);
                let answered = self.string_value_text(answer)?;
                if answered != b"READY:" {
                    return Err(Raised::stream_not_writeable(name, &answered).into());
                }
                Ok(1)
            }
            // A named file was emptied for `REPLACE` where it was opened.
            Target::Named { .. } | Target::Stream { .. } | Target::Queue { .. } => Ok(1),
        }
    }

    /// Writes `lines` to one target, a stem's from tail `next` on with
    /// `stem.0` after each, answering the next tail.
    fn write_target(
        &mut self,
        target: &Target,
        mut next: usize,
        lines: &[Vec<u8>],
    ) -> Result<usize, Failure> {
        for line in lines {
            let value = self.text(line);
            self.roots.activity_mut().push_temp(value);
            match *target {
                Target::Stem { object, .. } => {
                    let key = next.to_string().into_bytes();
                    self.stem_object_write(object, &key, value);
                    let count = self.counted(next);
                    self.stem_object_write(object, b"0", count);
                }
                Target::Collection { object, .. } => {
                    let caller = self.caller();
                    self.send_message(object, b"APPEND", None, &[Some(value)], caller)?;
                }
                Target::Stream {
                    object,
                    ref refused,
                } => {
                    let caller = self.caller();
                    let (_, refusal) = self.keeping_refusals(|interp| {
                        interp.send_message(object, b"LINEOUT", None, &[Some(value)], caller)
                    })?;
                    if let Some(write) = refusal
                        && refused.borrow().is_none()
                    {
                        self.roots.activity_mut().push_temp(write.stream);
                        self.roots.activity_mut().push_temp(write.result);
                        refused.replace(Some(write));
                    }
                }
                Target::Named {
                    ref stream,
                    ref refused,
                    ..
                } => {
                    let object = opened(stream)?;
                    let caller = self.caller();
                    let (_, refusal) = self.keeping_refusals(|interp| {
                        interp.send_message(object, b"LINEOUT", None, &[Some(value)], caller)
                    })?;
                    if refusal.is_some() {
                        refused.set(true);
                    }
                }
                Target::Queue { object } => {
                    let caller = self.caller();
                    self.send_message(object, b"QUEUE", None, &[Some(value)], caller)?;
                }
            }
            next += 1;
        }
        Ok(next)
    }

    /// Runs `send`, a message to a stream that the redirection writes, and
    /// answers with its answer the first write that the stream refused, whose
    /// `NOTREADY` is not raised.
    fn keeping_refusals<R>(
        &mut self,
        send: impl FnOnce(&mut Interp) -> Result<R, Failure>,
    ) -> Result<(R, Option<RefusedWrite>), Failure> {
        let outer = self.activity.target_write.replace(TargetWrite {
            writer: self.activation().id,
            refused: None,
        });
        for write in outer.iter().filter_map(|outer| outer.refused.as_ref()) {
            self.roots.activity_mut().push_temp(write.stream);
            self.roots.activity_mut().push_temp(write.result);
        }
        let answer = send(self);
        let write = std::mem::replace(&mut self.activity.target_write, outer);
        Ok((answer?, write.and_then(|write| write.refused)))
    }

    /// The value of a redirection's expression `expression`, of `code`.
    ///
    /// The issuing instruction's own came from its ops (`value`). A stored
    /// one's code is the code the configuration was stored from, which can be
    /// a fragment whose chunk is gone, and its variables are the ones in force
    /// now (`r[instr.address.with.set]`), so no chunk compiled it: it is
    /// compiled here, at each command, against that code's plan, and run for
    /// the issuing clause. It is compiled unsettled: the expression can change
    /// the setting as it runs (a `TRACE()` call in it), and what it echoes
    /// after that follows the new setting, so every echo keeps its run-time
    /// gate.
    fn redirect_value(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        value: ExprValue,
        expression: ExprId,
    ) -> Result<ObjRef, Failure> {
        match value {
            ExprValue::Local(Some(value)) => return Ok(value),
            // The compiler evaluates every expression of the instruction's own
            // `WITH` ahead of its stream's op.
            ExprValue::Local(None) => return Err(Loud::command_not_opened().into()),
            ExprValue::Stored => {}
        }
        // Only a `::CONSTANT` expression's code has no plan, and an expression
        // issues no command: every code that runs a command issuing, and every
        // one `in_code_for` builds, carries its plan.
        let plan = code
            .plan
            .expect("a code that stored an ADDRESS configuration has a plan");
        let chunk = match crate::ir::compile_value(
            &code.body.exprs,
            expression,
            plan,
            self.chunk_trace(),
            false,
        ) {
            Ok(chunk) => chunk,
            Err(crate::ir::Refused::Body(_)) => {
                return Err(Raised::system_resources().into());
            }
            Err(crate::ir::Refused::Operand) => return Err(Loud::chunk_refused().into()),
        };
        self.run_value_chunk(code, &chunk, issuing.index, issuing.source)
    }

    /// The qualified name a `STREAM expr` redirection resolves to, echoed as
    /// the keyword result every other target is.
    fn redirect_stream_name(
        &mut self,
        code: &Code<'_>,
        issuing: Issuing<'_>,
        value: ExprValue,
        expression: ExprId,
        stream: Stream,
    ) -> Result<Vec<u8>, Failure> {
        let value = self.redirect_value(code, issuing, value, expression)?;
        self.roots.activity_mut().push_temp(value);
        self.trace_redirect_target(stream, value)?;
        let value = self.required_string_value(value)?;
        let name = self.to_text(value).into_owned();
        Ok(crate::builtin::platform::qualify_name(self, &name))
    }

    /// A `.Stream` opened for one redirection.
    ///
    /// **The open happens before the command runs**, and its failure is
    /// 98.999 for reading or 98.920 for writing, each carrying the qualified
    /// name and the `ERROR:n` the open answered. Measured: a command whose
    /// output stream cannot be opened never spawns, and a file it would have
    /// written is absent afterwards.
    fn open_named_stream(
        &mut self,
        qualified: &[u8],
        mode: &[u8],
        reading: bool,
    ) -> Result<ObjRef, Failure> {
        let Some(class) = self.rexx_package_class(b"STREAM") else {
            // Only before the library program has installed `Stream`, which is
            // the library bootstrap's own step.
            return Err(Loud::environment_symbol(b".STREAM").into());
        };
        let argument = self.text(qualified);
        self.roots.activity_mut().push_temp(argument);
        let caller = self.caller();
        let object = self
            .send_message(class, b"NEW", None, &[Some(argument)], caller)?
            .ok_or_else(|| Failure::from(Raised::no_result(b"NEW")))?;
        self.roots.activity_mut().push_temp(object);
        let option = self.text(mode);
        self.roots.activity_mut().push_temp(option);
        let caller = self.caller();
        let answer = self
            .send_message(object, b"OPEN", None, &[Some(option)], caller)?
            .unwrap_or(ObjRef::NIL);
        let answered = self.string_value_text(answer)?;
        if answered != b"READY:" {
            let raised = match reading {
                true => Raised::stream_not_readable(qualified, &answered),
                false => Raised::stream_not_writeable(qualified, &answered),
            };
            return Err(raised.into());
        }
        Ok(object)
    }

    /// One `LINEIN` of the input stream `stream`: the line, `None` where it
    /// answers nothing, and whether it ended the input.
    ///
    /// A condition the send raises ends the input, `NOTREADY` at the end of a
    /// stream, and the line it answered with is not one. A SYNTAX or thrown
    /// condition is the error, any other one goes no further.
    ///
    /// **The condition decides, not the answer.** A blank line answers `''`
    /// and so does the read past the end -- measured over a file of `l1`,
    /// `l2`, an empty line and `l4`, four reads answer with `state` `READY`
    /// throughout and only the fifth is `NOTREADY`, so stopping on an empty
    /// answer would swallow every line after a blank one.
    fn stream_line(&mut self, stream: ObjRef) -> (Result<Option<Vec<u8>>, Failure>, bool) {
        let caller = self.caller();
        let (answered, trapped) =
            self.dispatching(|interp| interp.send_message(stream, b"LINEIN", None, &[], caller));
        match answered {
            Ok(_) if trapped => (Ok(None), true),
            Ok(None) => (Ok(None), false),
            Ok(Some(value)) => (self.string_value_text(value).map(Some), false),
            Err(failure) => {
                let ended = matches!(&failure, Failure::Raised(raised) if raised.travels());
                (Err(failure), ended)
            }
        }
    }

    /// Whether a condition raised now, by the activation `raiser` or by a
    /// native method running in it, is raised straight into the dispatcher in
    /// force ([`Interp::dispatching`]), which then takes it.
    pub(crate) fn dispatcher_takes(&mut self, raiser: Option<ActivationId>) -> bool {
        if self.activity.dispatcher.is_none() || raiser != self.activity.dispatcher {
            return false;
        }
        self.activity.dispatcher_trapped = true;
        true
    }

    /// `stem.0` as a count, or `None` where the stem carries none of its own.
    ///
    /// **The default does not answer here**, which is what parts this from an
    /// ordinary tail read: measured, `q. = 'q'` then an `APPEND` output
    /// target starts at 1 rather than reporting `q` as a bad count.
    fn redirect_stem_count(&mut self, object: ObjRef) -> Result<Option<usize>, Failure> {
        let Some(value) = self.stem_object_tail(object, b"0") else {
            return Ok(None);
        };
        self.roots.activity_mut().push_temp(value);
        let converted = self.number_string_value(value)?;
        let text = self.string_value_text(converted)?;
        match whole_number(&text) {
            Some(count) => Ok(Some(count)),
            None => {
                let name = self.stem_object_name(object);
                let text = self.string_value_text(value)?;
                Err(Raised::stem_size_not_whole(&name, &text).into())
            }
        }
    }

    /// One tail's own value, with no fallback to the stem's default and none
    /// to a derived name. A tombstone answers `None`, as an absent tail does.
    pub(crate) fn stem_object_tail(&self, object: ObjRef, key: &[u8]) -> Option<ObjRef> {
        let Body::Stem { tails, exposed, .. } = &self.heap.get(object)?.body else {
            return None;
        };
        // An exposed tail is read where it was exposed from.
        if let Some(home) = crate::stem::exposed_home(exposed, key) {
            return self.tail_value(home, key);
        }
        tails.get(key).flatten()
    }

    /// One tail as a read of it answers: its own value, else the
    /// stem's default.
    ///
    /// **A stem with no default answers its own name, with no tail appended**
    /// -- measured, a stem holding `IN.1` and `IN.3` under `IN.0 = 3` feeds a
    /// command `one`, `IN.` and `three`. That is not the `IN.2` an ordinary
    /// `say in.2` derives: this read goes through the stem object, whose
    /// unset value is the name it was created under.
    fn stem_object_read(&mut self, object: ObjRef, key: &[u8]) -> ObjRef {
        let resolved = {
            let Some(found) = self.heap.get(object) else {
                return ObjRef::NIL;
            };
            let Body::Stem {
                default,
                tails,
                exposed,
                ..
            } = &found.body
            else {
                return ObjRef::NIL;
            };
            match crate::stem::exposed_home(exposed, key) {
                Some(home) => self.tail_value(home, key),
                None => match tails.get(key) {
                    Some(value) => value,
                    None => *default,
                },
            }
        };
        match resolved {
            Some(value) => value,
            None => {
                let name = self.stem_object_name(object);
                self.text(&name)
            }
        }
    }

    /// Writes one tail of a stem object, keeping the insertion ordinal a tail
    /// already has -- the order `allIndexes` answers in depends on it.
    pub(crate) fn stem_object_write(&mut self, object: ObjRef, key: &[u8], value: ObjRef) {
        let Some(found) = self.heap.get_mut(object) else {
            return;
        };
        let Body::Stem { tails, exposed, .. } = &mut found.body else {
            return;
        };
        if let Some(home) = crate::stem::exposed_home(exposed, key) {
            self.set_tail(home, key, Some(value));
            return;
        }
        let before = tails.held_bytes();
        tails.set(self.hash_seed, key, Some(value));
        let after = tails.held_bytes();
        self.rehold_charged(before, after);
    }

    /// Drops every tail **in place**, leaving the stem's default and the
    /// variable's binding alone.
    ///
    /// Not `stem_drop`, which allocates a fresh object and rebinds the
    /// variable for the stem aliasing rule: here the object is the one the
    /// redirection resolved to and the program's own name for it may not even
    /// be in scope.
    fn stem_object_clear(&mut self, object: ObjRef) {
        let Some(found) = self.heap.get_mut(object) else {
            return;
        };
        let Body::Stem { tails, exposed, .. } = &mut found.body else {
            return;
        };
        let before = tails.held_bytes();
        tails.clear();
        *exposed = None;
        let after = tails.held_bytes();
        self.heap.release_body_bytes(before - after);
    }

    /// A stem object's own name, its trailing period included.
    fn stem_object_name(&self, object: ObjRef) -> Vec<u8> {
        match self.heap.get(object).map(|found| &found.body) {
            Some(Body::Stem { name, .. }) => name.to_vec(),
            _ => Vec::new(),
        }
    }

    /// Whether `value` is a stem object.
    pub(crate) fn is_stem_object(&self, value: ObjRef) -> bool {
        matches!(value.decode(), Decoded::Heap { .. })
            && matches!(
                self.heap.get(value).map(|found| &found.body),
                Some(Body::Stem { .. })
            )
    }

    /// Whether `value` is a `RexxQueue`.
    fn is_rexx_queue(&mut self, value: ObjRef) -> bool {
        self.is_instance_of_rexx_class(value, b"REXXQUEUE")
    }

    /// Whether `value` is an object a redirection reads with `LINEIN`: an
    /// InputStream or InputOutputStream. A `Monitor` counts, which treats one
    /// as a stream on both sides.
    fn is_input_stream_object(&mut self, value: ObjRef) -> bool {
        self.is_instance_of_rexx_class(value, b"INPUTSTREAM")
            || self.is_instance_of_rexx_class(value, b"INPUTOUTPUTSTREAM")
            || self.is_instance_of_rexx_class(value, b"MONITOR")
    }

    /// Whether `value` is an object a redirection writes with `LINEOUT`: an
    /// OutputStream or InputOutputStream, or a `Monitor`.
    fn is_output_stream_object(&mut self, value: ObjRef) -> bool {
        self.is_instance_of_rexx_class(value, b"OUTPUTSTREAM")
            || self.is_instance_of_rexx_class(value, b"INPUTOUTPUTSTREAM")
            || self.is_instance_of_rexx_class(value, b"MONITOR")
    }

    /// A `.File`'s absolute path, or `None` for anything that is not one. A
    /// `File` redirection is a stream named by that path, not an object driven
    /// directly.
    fn file_object_path(&mut self, value: ObjRef) -> Result<Option<Vec<u8>>, Failure> {
        if !self.is_instance_of_rexx_class(value, b"FILE") {
            return Ok(None);
        }
        let caller = self.caller();
        let answer = self
            .send_message(value, b"ABSOLUTEPATH", None, &[], caller)?
            .unwrap_or(ObjRef::NIL);
        Ok(Some(self.string_value_text(answer)?))
    }

    /// Whether `value` is an `OrderedCollection`.
    fn is_ordered_collection(&mut self, value: ObjRef) -> bool {
        self.is_instance_of_rexx_class(value, b"ORDEREDCOLLECTION")
    }

    /// `isInstanceOf` against a class the `REXX` package defines, answering
    /// `false` where that class is not defined at all.
    pub(crate) fn is_instance_of_rexx_class(&mut self, value: ObjRef, upper: &[u8]) -> bool {
        let Some(class) = self.rexx_package_class(upper) else {
            return false;
        };
        let Some(of) = self.class_of_value(value) else {
            return false;
        };
        self.classes().is_a(of, class)
    }
}

/// Whether `value` is a String.
///
/// Every string-valued primitive is one, a whole number in the handle's own
/// tag included -- `receiver_kind` answers `Primitive::String` for a literal
/// and `Primitive::SmallInt` for a small integer, and both take the `String`
/// class. Measured, `with input using 42` feeds one line rather than being
/// asked for an array.
pub(crate) fn is_string(interp: &Interp, value: ObjRef) -> bool {
    match value.decode() {
        Decoded::Text(_) | Decoded::SmallInt(_) => true,
        Decoded::Heap { .. } => matches!(
            interp.heap.get(value).map(|found| &found.body),
            Some(Body::Text { .. } | Body::Num { .. })
        ),
        Decoded::Nil => false,
    }
}

/// `text` as a non-negative whole number, or `None` for anything else --
/// what a `stem.0` has to be. Any spelling of a whole number counts (`1.0`,
/// `1e0`, `+1`, `' 1 '`), bounded by the argument rule's 18 digits whatever
/// the NUMERIC DIGITS setting.
fn whole_number(text: &[u8]) -> Option<usize> {
    let number = correxxt_num::Number::parse_bytes(text)?;
    let whole = number.whole_value(correxxt_num::ARGUMENT_DIGITS)?;
    usize::try_from(whole).ok()
}
