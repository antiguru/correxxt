//! CATCH clauses at run time: the guard a block with CATCH clauses opens over
//! its header and body, and where a raised condition goes while one is open
//! (`r[instr.catch.covers]`, `r[instr.catch.precedence]`).

use std::rc::Rc;

use correxxt_core::{Body, Decoded, ObjRef};
use correxxt_parse::{
    CatchCode, CodeBody, InstructionKind, LoopKind, ProgramSource, SymbolId, SymbolTable,
};

use super::finally::Pending;
use super::{Frame, FrameKind};
use crate::activation::{Activation, ActivationId, Entry, Trap};
use crate::error::Search;
use crate::run::{Flow, LeaveOrigin, TrapInForce, trap_in_force};
use crate::{Code, Failure, Interp, Loud, Raised};

/// One block with CATCH clauses, as the chunk it compiled into records it.
#[derive(Debug)]
pub(crate) struct GuardInfo {
    /// The `DO`, `LOOP` or `SELECT` that owns the clauses.
    pub(crate) owner: usize,
    /// Its `END`.
    pub(crate) end: usize,
    /// The first CATCH clause: one past the block's own instructions.
    pub(crate) handlers: usize,
    /// The name a `LEAVE` or `ITERATE` selects the block by.
    pub(crate) label: Option<SymbolId>,
    /// Whether the owner is a repetitive loop, which an unnamed `LEAVE` or
    /// `ITERATE` selects.
    pub(crate) repeats: bool,
    /// The block's FINALLY clause.
    pub(crate) finally: Option<usize>,
    /// The op the FINALLY clause starts at, where every route out of the
    /// block goes first (`r[instr.finally.runs]`).
    pub(crate) finally_entry: u32,
    /// The CATCH clauses, in source order.
    pub(crate) catches: Box<[CatchInfo]>,
    /// Whether a clause names `LOSTDIGITS` or `ANY`, which arms the check
    /// that raises `LOSTDIGITS` (`r[instr.catch.trapped]`).
    pub(crate) lostdigits: bool,
}

/// One CATCH clause.
#[derive(Debug)]
pub(crate) struct CatchInfo {
    /// The CATCH instruction.
    pub(crate) index: usize,
    /// The op its clause starts at, where a condition it catches resumes.
    pub(crate) entry: u32,
    /// The conditions it names.
    pub(crate) names: Box<[CatchName]>,
}

/// One condition a CATCH clause names, and the code it is restricted to.
#[derive(Debug)]
pub(crate) struct CatchName {
    pub(crate) name: Box<[u8]>,
    pub(crate) code: Option<ClauseCode>,
}

/// The code a CATCH clause names, with a code variable's name resolved
/// against the symbol table of the code the clause is in.
#[derive(Debug)]
pub(crate) enum ClauseCode {
    /// A literal code.
    Literal(Box<[u8]>),
    /// The name of a variable whose value is the code (`r[instr.catch.code]`).
    Variable(Box<[u8]>),
}

impl GuardInfo {
    /// The guard of the block `owner` opens in `body`, whose symbols are in
    /// `symbols`, or `None` where that instruction opens no block with CATCH
    /// clauses. The entries of the clauses are left for the compiler to fill
    /// in.
    pub(crate) fn of(body: &CodeBody, symbols: &SymbolTable, owner: usize) -> Option<GuardInfo> {
        let (handlers, end, label, repeats) = match &body.instructions.get(owner)?.kind {
            InstructionKind::Do(block) | InstructionKind::Loop(block) => (
                block.handlers.as_deref()?,
                block.end?,
                block.label,
                !matches!(block.kind, LoopKind::Simple),
            ),
            InstructionKind::Select {
                handlers,
                end,
                label,
                ..
            } => (handlers.as_deref()?, (*end)?, *label, false),
            _ => return None,
        };
        let first = crate::run::first_handler(handlers)?;
        let catches: Box<[CatchInfo]> = handlers
            .catches
            .iter()
            .filter_map(|&index| match &body.instructions.get(index)?.kind {
                InstructionKind::Catch(catch) => Some(CatchInfo {
                    index,
                    entry: 0,
                    names: catch
                        .conditions
                        .iter()
                        .map(|condition| CatchName {
                            name: condition.name.clone(),
                            code: condition.code.as_ref().map(|code| match code {
                                CatchCode::Literal(text) => ClauseCode::Literal(text.clone()),
                                CatchCode::Variable(id) => {
                                    ClauseCode::Variable(symbols.name(*id).as_bytes().into())
                                }
                            }),
                        })
                        .collect(),
                }),
                _ => None,
            })
            .collect();
        let names = |wanted: &[u8]| {
            catches.iter().any(|catch| {
                catch
                    .names
                    .iter()
                    .any(|name| *name.name == *wanted || *name.name == *b"ANY")
            })
        };
        let lostdigits = names(b"LOSTDIGITS");
        Some(GuardInfo {
            owner,
            end,
            handlers: first,
            label,
            repeats,
            finally: handlers.finally,
            finally_entry: 0,
            catches,
            lostdigits,
        })
    }
}

/// One open guard on the frame stack.
pub(crate) struct GuardFrame {
    pub(super) info: Rc<GuardInfo>,
    /// The activation whose code the block is in.
    pub(super) activation: ActivationId,
    pub(super) state: GuardState,
}

/// How far control has got through a guarded block.
pub(crate) enum GuardState {
    /// The block's own instructions, or its header, are running.
    Body,
    /// One of the block's CATCH clauses is running: the block has ended, and
    /// its clauses catch nothing more (`r[instr.catch.inside]`).
    Catching,
    /// The block's FINALLY clause is running, and what is to happen once it
    /// ends (`r[instr.finally.resume]`).
    Finally(super::finally::Finally),
}

impl GuardFrame {
    /// Whether one of the block's CATCH clauses is running.
    fn catching(&self) -> bool {
        matches!(self.state, GuardState::Catching)
    }

    /// Whether the block's FINALLY clause is still to run when control
    /// leaves the block.
    pub(super) fn finally_owed(&self) -> bool {
        self.info.finally.is_some() && !matches!(self.state, GuardState::Finally(_))
    }
}

/// The code a raised condition carries, which a CATCH clause's code is
/// compared with (`r[instr.catch.code]`).
#[derive(Clone, Copy)]
pub(crate) enum RaisedCode<'a> {
    /// None the clause can compare with.
    None,
    /// A `SYNTAX` condition's error number.
    Syntax(u16, u16),
    /// An `ERROR` or `FAILURE` condition's return code, a string.
    Text(&'a [u8]),
    /// An `ERROR` or `FAILURE` condition's return code, an object that is
    /// not a string (`r[instr.catch.code.object]`).
    Object(ObjRef),
}

impl<'a> RaisedCode<'a> {
    /// The code `raised` carries.
    pub(crate) fn of(raised: &'a Raised) -> RaisedCode<'a> {
        match raised.condition.as_ref() {
            "SYNTAX" => RaisedCode::Syntax(raised.number, raised.sub),
            "ERROR" | "FAILURE" => match (raised.rc_object(), &raised.rc) {
                (Some(object), _) => RaisedCode::Object(object),
                (None, Some(rc)) => RaisedCode::Text(rc),
                (None, None) => RaisedCode::None,
            },
            _ => RaisedCode::None,
        }
    }
}

/// The code a CATCH clause names, as it is compared.
enum ClauseValue<'a> {
    /// A literal, or a variable whose value is a string or that has none.
    Text(&'a [u8]),
    /// A variable whose value is not a string.
    Object(ObjRef),
}

/// A code variable's value as a clause compares it.
enum VariableValue {
    Text(Vec<u8>),
    Object(ObjRef),
}

impl VariableValue {
    fn as_clause(&self) -> ClauseValue<'_> {
        match self {
            VariableValue::Text(text) => ClauseValue::Text(text),
            VariableValue::Object(object) => ClauseValue::Object(*object),
        }
    }
}

/// The answers `==` gave in the CATCH searches being resolved
/// (`r[instr.catch.code.object]`): one level per search, innermost last, as
/// a `==` may raise a condition that is searched for in turn.
#[derive(Default)]
pub(crate) struct CatchCompares {
    levels: Vec<CompareLevel>,
    /// The first code the search running at the innermost level has no
    /// answer for, which ends that search.
    needed: std::cell::Cell<Option<ObjRef>>,
}

struct CompareLevel {
    /// The return code the codes are compared with.
    rc: ObjRef,
    /// Values the searching site holds while `==` runs.
    keep: Vec<ObjRef>,
    /// Each code compared, with `==`'s answer, `None` while it runs.
    answers: Vec<(ObjRef, Option<bool>)>,
    /// The activation that was running when `==` was sent, while it runs.
    sender: Option<ActivationId>,
    /// The state describing the condition being matched, held while `==`
    /// runs: a condition `==` raises and takes itself does not take the
    /// condition's `RC`, `ADDITIONAL` or traceback in its place.
    held: Option<super::finally::FailureState>,
}

impl CatchCompares {
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        for level in &self.levels {
            out.push(level.rc);
            out.extend(level.keep.iter().copied());
            out.extend(level.answers.iter().map(|(code, _)| *code));
            if let Some(held) = &level.held {
                held.object_roots(out);
            }
        }
    }
}

/// Where a condition a CATCH clause took sends control.
pub(crate) enum Caught {
    /// The CATCH clause, at this op.
    At(u32),
    /// A `CALL ON` handler owed by the raising clause ended the program.
    Exit(Option<ObjRef>),
}

/// An answer of [`Interp::callers_catch`] that holds for a range of levels of
/// one activity.
///
/// A level below the running one runs nothing before the levels above it have
/// left, so its traps and open guards stay as they are. What a level learned
/// about its callers therefore still holds for each of those callers when the
/// condition reaches it, whatever ran in between, and for the same condition
/// raised again there. Only the traps and guards of the asking level itself may
/// have changed.
#[derive(Debug)]
pub(crate) struct CallersCaught {
    condition: Box<[u8]>,
    code: CaughtCode,
    /// The trap in force at the level that asked.
    trap: Option<Trap>,
    /// The level that asked.
    from: ActivationId,
    /// The level the walk ended at: the one whose CATCH clause takes the
    /// condition, or the first one that keeps it from its callers. The answer
    /// holds for the levels above it.
    until: ActivationId,
    caught: bool,
}

/// A [`RaisedCode`] that is kept with an answer. An object is not: whether it
/// matches is the program's to say.
#[derive(Debug, PartialEq, Eq)]
enum CaughtCode {
    None,
    Syntax(u16, u16),
    Text(Box<[u8]>),
}

impl CaughtCode {
    fn of(code: RaisedCode<'_>) -> Option<CaughtCode> {
        match code {
            RaisedCode::None => Some(CaughtCode::None),
            RaisedCode::Syntax(number, sub) => Some(CaughtCode::Syntax(number, sub)),
            RaisedCode::Text(text) => Some(CaughtCode::Text(text.into())),
            RaisedCode::Object(_) => None,
        }
    }

    fn is(&self, code: RaisedCode<'_>) -> bool {
        match (self, code) {
            (CaughtCode::None, RaisedCode::None) => true,
            (CaughtCode::Syntax(number, sub), RaisedCode::Syntax(of, minor)) => {
                (*number, *sub) == (of, minor)
            }
            (CaughtCode::Text(kept), RaisedCode::Text(text)) => **kept == *text,
            _ => false,
        }
    }
}

/// Whether the clause code `want` matches `code`: the major number alone or
/// the whole error number for `SYNTAX`, the return code compared as a string
/// for `ERROR` and `FAILURE` (`r[instr.catch.code]`). Where neither is a
/// string, `objects` answers; where one is, they do not match
/// (`r[instr.catch.code.object]`).
fn code_matches(
    want: ClauseValue<'_>,
    code: RaisedCode<'_>,
    objects: &dyn Fn(ObjRef, ObjRef) -> bool,
) -> bool {
    let want = match want {
        ClauseValue::Text(want) => want,
        ClauseValue::Object(want) => {
            return match code {
                RaisedCode::Object(rc) => objects(want, rc),
                _ => false,
            };
        }
    };
    match code {
        RaisedCode::None | RaisedCode::Object(_) => false,
        RaisedCode::Text(text) => want == text,
        RaisedCode::Syntax(number, sub) => {
            let mut parts = want.splitn(2, |&byte| byte == b'.');
            let major = parts.next().and_then(whole);
            let minor = parts.next().map(whole);
            match (major, minor) {
                (Some(major), None) => major == u32::from(number),
                (Some(major), Some(Some(minor))) => {
                    major == u32::from(number) && minor == u32::from(sub)
                }
                _ => false,
            }
        }
    }
}

/// `text` as a whole number written in decimal digits alone.
fn whole(text: &[u8]) -> Option<u32> {
    if text.is_empty() || text.len() > 9 || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(
        text.iter()
            .fold(0, |value, digit| value * 10 + u32::from(digit - b'0')),
    )
}

/// Whether the clause naming `names` takes `condition` with `code`.
/// `variable` reads the code variable it is given the name of, as the clause
/// compares it, and `objects` answers for a code and a return code neither of
/// which is a string.
fn clause_takes(
    names: &[CatchName],
    condition: &[u8],
    code: RaisedCode<'_>,
    variable: &mut dyn FnMut(&[u8]) -> VariableValue,
    objects: &dyn Fn(ObjRef, ObjRef) -> bool,
) -> bool {
    names.iter().any(|name| {
        if *name.name != *b"ANY" && *name.name != *condition {
            return false;
        }
        match &name.code {
            None => true,
            Some(ClauseCode::Literal(want)) => code_matches(ClauseValue::Text(want), code, objects),
            Some(ClauseCode::Variable(name)) => {
                code_matches(variable(name).as_clause(), code, objects)
            }
        }
    })
}

impl Interp {
    /// Opens the guard `info` describes for the running activation.
    pub(crate) fn enter_guard(&mut self, info: &Rc<GuardInfo>) {
        if info.lostdigits {
            self.lostdigits_armed = true;
        }
        let activation = self.activation().id;
        self.activity.frames.push(Frame {
            op_end: u32::MAX,
            start: info.owner + 1,
            end: info.handlers,
            kind: FrameKind::Guard(GuardFrame {
                info: Rc::clone(info),
                activation,
                state: GuardState::Body,
            }),
        });
    }

    /// Whether any guard is open on this activity's frame stack.
    pub(super) fn guards_open(&self) -> bool {
        self.activity.frames.guards_open()
    }

    /// The code variable `name`'s value in `activation`: its own name where
    /// it is unset, with no `NOVALUE` (`r[instr.catch.code]`).
    fn code_variable(&self, activation: &Activation, name: &[u8]) -> VariableValue {
        let slot = activation
            .plan
            .slot_of(name)
            .or_else(|| activation.extra.get(name));
        let running = self
            .running_activation()
            .is_some_and(|running| running.id == activation.id);
        let value = slot.and_then(|slot| match running {
            true => self.variable(activation.frame, slot),
            false => self.roots.frame_slot(activation.frame, slot),
        });
        self.code_value(value, name)
    }

    /// A code variable named `name` with `value` as a clause compares it.
    fn code_value(&self, value: Option<ObjRef>, name: &[u8]) -> VariableValue {
        match value {
            Some(value) if !self.is_plain_string(value) => VariableValue::Object(value),
            Some(value) => match self.plain_code_text(value) {
                Some(text) => VariableValue::Text(text),
                None => VariableValue::Text(name.to_vec()),
            },
            None => VariableValue::Text(name.to_vec()),
        }
    }

    /// `rc` where it is an object that is not a string, which a CATCH clause
    /// compares as it is (`r[instr.catch.code.object]`).
    pub(crate) fn rc_object(&self, rc: Option<ObjRef>) -> Option<ObjRef> {
        rc.filter(|rc| !self.is_plain_string(*rc))
    }

    /// The code an `ERROR` or `FAILURE` whose return code is `rc`, and the
    /// string `text` where that is one, carries (`r[instr.catch.code]`).
    pub(crate) fn return_code<'a>(
        &self,
        rc: Option<ObjRef>,
        text: Option<&'a [u8]>,
    ) -> RaisedCode<'a> {
        match (rc, text) {
            (Some(rc), _) if !self.is_plain_string(rc) => RaisedCode::Object(rc),
            (_, Some(text)) => RaisedCode::Text(text),
            _ => RaisedCode::None,
        }
    }

    /// Whether the code `code` matches the return code `rc`, neither a
    /// string: the answer `==` gave in the search being resolved. Where it
    /// has given none yet, `code` is noted for [`Interp::resolve_catch`] to
    /// send it to, and the search ends here, answering `true` so that it
    /// stops.
    fn objects_match(&self, code: ObjRef, rc: ObjRef) -> bool {
        let compares = &self.activity.catch_compares;
        let Some(level) = compares.levels.last().filter(|level| level.rc == rc) else {
            debug_assert!(false, "a CATCH search compared objects unresolved");
            return false;
        };
        match level.answers.iter().find(|(known, _)| *known == code) {
            Some((_, answer)) => answer.unwrap_or(false),
            None => {
                if compares.needed.get().is_none() {
                    compares.needed.set(Some(code));
                }
                true
            }
        }
    }

    /// Whether `caller` is the activation a CATCH search was running in when
    /// it sent the `==` that is running: the search, not `caller`, is the
    /// method's caller, so a condition its `RAISE` raises in its caller is
    /// raised nowhere (`r[instr.catch.code.object]`).
    pub(crate) fn sent_by_catch_search(&self, caller: ActivationId) -> bool {
        self.activity
            .catch_compares
            .levels
            .iter()
            .any(|level| level.sender == Some(caller))
    }

    /// `search`'s answer for a condition with `code`, once `==` has been sent
    /// for each pair of codes it compares that are not strings, in the order
    /// it compares them, stopping at the clause that matches
    /// (`r[instr.catch.code.object]`). A condition `==` raises that leaves it
    /// is the answer instead. `keep` are values the caller holds meanwhile.
    pub(crate) fn resolve_catch<R>(
        &mut self,
        code: RaisedCode<'_>,
        keep: &[ObjRef],
        search: impl Fn(&Self) -> R,
    ) -> Result<R, Failure> {
        let RaisedCode::Object(rc) = code else {
            return Ok(search(self));
        };
        if !self.guards_open() {
            return Ok(search(self));
        }
        self.activity.catch_compares.levels.push(CompareLevel {
            rc,
            keep: keep.to_vec(),
            answers: Vec::new(),
            sender: None,
            held: None,
        });
        let resolved = loop {
            let answer = search(self);
            let Some(code) = self.activity.catch_compares.needed.take() else {
                break Ok(answer);
            };
            let sender = self.running_activation().map(|running| running.id);
            let held = self.activity.take_failure_state();
            let level = self.activity.catch_compares.levels.last_mut();
            let level = level.expect("the level this search pushed");
            level.answers.push((code, None));
            let at = level.answers.len() - 1;
            level.sender = sender;
            level.held = Some(held);
            let caller = self.caller();
            let sent = self.send_message(code, b"==", None, &[Some(rc)], caller);
            let level = self.activity.catch_compares.levels.last_mut();
            let level = level.expect("the level this search pushed");
            level.sender = None;
            let held = level.held.take().expect("the state held while `==` ran");
            // The answer is read as an IF reads its value
            // (`r[expr.logical.truth]`), and no answer raises 91.999 as an
            // IF's does.
            let read = match sent {
                Ok(Some(answer)) => {
                    level.held = Some(held);
                    let read = self.truth(answer, crate::run::raised_if_not_logical);
                    let level = self.activity.catch_compares.levels.last_mut();
                    let level = level.expect("the level this search pushed");
                    let held = level.held.take().expect("the state held while it was read");
                    read.map(|holds| (holds, held))
                }
                Ok(None) => Err(Raised::no_result(b"==").into()),
                Err(failure) => Err(failure),
            };
            match read {
                Ok((holds, held)) => {
                    let level = self.activity.catch_compares.levels.last_mut();
                    let level = level.expect("the level this search pushed");
                    level.answers[at].1 = Some(holds);
                    self.activity.restore_failure_state(held);
                }
                // The condition that left `==`, or the error its answer
                // raises, replaces the one being matched, and its own state
                // replaces the held one.
                Err(failure) => break Err(failure),
            }
        };
        self.activity.catch_compares.levels.pop();
        resolved
    }

    /// `value`'s bytes where it is a string the heap holds as one, which is
    /// what a code variable compared with a condition's code holds.
    pub(crate) fn plain_code_text(&self, value: ObjRef) -> Option<Vec<u8>> {
        match value.decode() {
            Decoded::SmallInt(n) => Some(n.to_string().into_bytes()),
            Decoded::Text(inline) => Some(inline.to_vec()),
            Decoded::Heap { .. } => match self.heap.get(value).map(|object| &object.body) {
                Some(Body::Text { bytes, .. }) => Some(bytes.to_vec()),
                // A number's string value, under the settings it was made
                // with, whether or not it has been asked for yet.
                Some(Body::Num {
                    value,
                    created_digits,
                    created_form,
                    text,
                }) => Some(match text {
                    Some(text) => text.clone(),
                    None => value
                        .format_form(u64::from(*created_digits), *created_form)
                        .into_bytes(),
                }),
                _ => None,
            },
            Decoded::Nil => None,
        }
    }

    /// Whether an open guard of `activation` whose CATCH clauses are active
    /// takes `condition` with `code`.
    fn guards_take(&self, activation: &Activation, condition: &[u8], code: RaisedCode<'_>) -> bool {
        self.guards_take_from(0, activation, condition, code)
    }

    /// [`Interp::guards_take`] for the guards from the frame `base` up.
    fn guards_take_from(
        &self,
        base: usize,
        activation: &Activation,
        condition: &[u8],
        code: RaisedCode<'_>,
    ) -> bool {
        let mut end = self.activity.frames.len();
        self.guards_take_below(base, &mut end, activation, condition, code, &mut |name| {
            self.code_variable(activation, name)
        })
    }

    /// [`Interp::guards_take`] for the guards in the frames from `base` to
    /// `end`, which is moved out to the frames of the levels below
    /// `activation`, so that a walk over the levels passes each frame once.
    /// `variable` reads a code variable of `activation`.
    fn guards_take_below(
        &self,
        base: usize,
        end: &mut usize,
        activation: &Activation,
        condition: &[u8],
        code: RaisedCode<'_>,
        variable: &mut dyn FnMut(&[u8]) -> VariableValue,
    ) -> bool {
        while *end > base {
            if let FrameKind::Guard(guard) = &self.activity.frames[*end - 1].kind {
                if guard.activation < activation.id {
                    return false;
                }
                if guard.activation == activation.id
                    && matches!(guard.state, GuardState::Body)
                    && guard.info.catches.iter().any(|catch| {
                        clause_takes(&catch.names, condition, code, variable, &|want, rc| {
                            self.objects_match(want, rc)
                        })
                    })
                {
                    return true;
                }
            }
            *end -= 1;
        }
        false
    }

    /// Whether an active CATCH clause of `activation` takes `condition` with
    /// `code`, where no guard is open answered without a walk.
    pub(crate) fn catch_at(
        &self,
        activation: &Activation,
        condition: &[u8],
        code: RaisedCode<'_>,
    ) -> bool {
        self.guards_open() && self.guards_take(activation, condition, code)
    }

    /// The trap that takes `condition`, raised now with `code`, or
    /// [`Trap::caught`] where an active CATCH clause takes it first
    /// (`r[instr.catch.precedence]`): one of the raising activation, or one
    /// that [`Interp::callers_catch`] finds.
    pub(crate) fn trap_or_catch_for(&self, condition: &[u8], code: RaisedCode<'_>) -> Option<Trap> {
        self.trap_or_catch(condition, code, true)
    }

    /// [`Interp::trap_or_catch_for`] for a condition that is leaving the
    /// raising activation already. A `CALL ON` trap can't take it, and doesn't
    /// come before a CATCH clause either.
    pub(crate) fn signal_or_catch_for(
        &self,
        condition: &[u8],
        code: RaisedCode<'_>,
    ) -> Option<Trap> {
        self.trap_or_catch(condition, code, false)
    }

    fn trap_or_catch(&self, condition: &[u8], code: RaisedCode<'_>, calls: bool) -> Option<Trap> {
        let trap = self.trap_for(condition).filter(|trap| calls || !trap.call);
        if !self.guards_open() {
            return trap;
        }
        let Some(frame) = self.trap_frame() else {
            return trap;
        };
        if frame.flags.debug_pause() && condition != b"SYNTAX" {
            if self.pause_line_catches(frame, condition, code) {
                return Some(Trap::caught());
            }
            return trap;
        }
        let held = trap_in_force(frame, condition).filter(|held| calls || !held.trap.call);
        if self.guards_take(frame, condition, code)
            || self.callers_catch(frame, condition, code, held)
        {
            return Some(Trap::caught());
        }
        trap
    }

    /// Whether a CATCH clause of a caller of `frame`, an internal routine,
    /// takes `condition` before a trap does. The walk up the internal calls
    /// ends at the level that set `trap`, the one in force at `frame`, and at
    /// the first level that is not an internal routine. The other traps the
    /// levels set don't end it (`r[instr.catch.precedence.callers]`). The CATCH
    /// clauses of `frame` itself are the caller's to ask about.
    pub(crate) fn callers_catch(
        &self,
        frame: &Activation,
        condition: &[u8],
        code: RaisedCode<'_>,
        trap: Option<TrapInForce<'_>>,
    ) -> bool {
        if !self.guards_open() {
            return false;
        }
        let mut levels = self
            .frames()
            .skip_while(|activation| activation.id != frame.id)
            .peekable();
        let mut end = self.activity.frames.len();
        // A variable can change while its level waits, so an answer that read
        // one is not kept.
        let mut read_variable = false;
        while let Some(level) = levels.next() {
            let caller = levels.peek().copied();
            let (until, caught) = match caller {
                Some(caller)
                    if level.entry == Entry::InternalCall
                        && trap.is_none_or(|trap| trap.inherited_from(caller)) =>
                {
                    if level.id == frame.id
                        && let Some(caught) =
                            self.kept_callers_caught(level.id, condition, code, trap)
                    {
                        return caught;
                    }
                    let taken =
                        self.guards_take_below(0, &mut end, caller, condition, code, &mut |name| {
                            read_variable = true;
                            self.code_variable(caller, name)
                        });
                    if !taken {
                        continue;
                    }
                    (caller.id, true)
                }
                _ => (level.id, false),
            };
            if until < frame.id
                && !read_variable
                && let Some(code) = CaughtCode::of(code)
            {
                *self.activity.callers_caught.borrow_mut() = Some(CallersCaught {
                    condition: condition.into(),
                    code,
                    trap: trap.map(|trap| trap.trap.clone()),
                    from: frame.id,
                    until,
                    caught,
                });
            }
            return caught;
        }
        false
    }

    /// What the callers of `level` do with `condition`, where a level above it
    /// has asked already ([`CallersCaught`]).
    fn kept_callers_caught(
        &self,
        level: ActivationId,
        condition: &[u8],
        code: RaisedCode<'_>,
        trap: Option<TrapInForce<'_>>,
    ) -> Option<bool> {
        let kept = self.activity.callers_caught.borrow();
        let kept = kept.as_ref()?;
        (kept.until < level
            && level <= kept.from
            && *kept.condition == *condition
            && kept.code.is(code)
            && match (&kept.trap, trap) {
                (None, None) => true,
                (Some(kept), Some(trap)) => trap.is(kept),
                _ => false,
            })
        .then_some(kept.caught)
    }

    /// Walking out from the innermost guard down to `base`: the first guard
    /// with a CATCH clause that takes `condition` with `code`, where the
    /// condition is `offered`, and the index of that clause; or the guard
    /// owing a FINALLY clause that comes before any such.
    #[expect(
        clippy::type_complexity,
        reason = "the guard and clause found, and the FINALLY owed"
    )]
    fn catching_guard(
        &self,
        base: usize,
        offered: bool,
        condition: &[u8],
        code: RaisedCode<'_>,
    ) -> (Option<(usize, Rc<GuardInfo>, usize)>, Option<usize>) {
        let frames = self.activity.frames.len();
        for at in (base..frames).rev() {
            let FrameKind::Guard(guard) = &self.activity.frames[at].kind else {
                continue;
            };
            // The failure leaves this FINALLY clause, and what it held is
            // lost; a trap that took a condition it held stays off.
            if let GuardState::Finally(_) = &guard.state {
                continue;
            }
            if offered && matches!(guard.state, GuardState::Body) {
                let info = Rc::clone(&guard.info);
                let activation = guard.activation;
                let clause = info.catches.iter().position(|catch| {
                    clause_takes(
                        &catch.names,
                        condition,
                        code,
                        &mut |name| match self.running_activation() {
                            Some(running) if running.id == activation => {
                                self.running_code_variable(name)
                            }
                            _ => VariableValue::Text(name.to_vec()),
                        },
                        &|want, rc| self.objects_match(want, rc),
                    )
                });
                if let Some(clause) = clause {
                    return (Some((at, info, clause)), None);
                }
            }
            if guard.info.finally.is_some() {
                return (None, Some(at));
            }
        }
        (None, None)
    }

    /// Where `failure`, which has left a clause of this level, goes while a
    /// guard this level opened above `base` is open. A CATCH clause of one of
    /// them that takes it closes the frames above that guard, takes the
    /// condition as a trap takes one, with `CATCH` as its instruction, and
    /// runs (`r[instr.catch.ends]`). A FINALLY clause owed on the way runs
    /// first, holding the failure until it ends (`r[instr.finally.order]`); a
    /// FINALLY clause the failure leaves loses what it held
    /// (`r[instr.finally.replace]`). Answers the failure back where no guard
    /// takes it and no FINALLY clause is owed.
    pub(crate) fn catch_failure(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        failure: Failure,
    ) -> Result<Caught, Failure> {
        let open = self.activity.frames.get(base..).is_some_and(|frames| {
            frames
                .iter()
                .any(|frame| matches!(frame.kind, FrameKind::Guard(_)))
        });
        if !open {
            return Err(failure);
        }
        // A condition is offered to CATCH clauses where a trap of this level
        // could take it; an `EXIT` reached through a function call only runs
        // the FINALLY clauses it leaves.
        // The report of an untrapped HALT or NOMETHOD that a RAISE below
        // this level raised passes the CATCH clauses of the INTERPRET text it
        // leaves; those of the level's own code take it
        // (`r[instr.catch.covers]`).
        let offered = match &failure {
            Failure::Raised(raised) => {
                let passes = raised.delivery.marks.uncaught_report()
                    && raised.delivery.search == Search::Top
                    && self.fragments_within(0) > 0;
                !passes && self.offered_here(raised)
            }
            Failure::Exited(_) => false,
            _ => return Err(failure),
        };
        let (claimed, stopped) = match &failure {
            Failure::Raised(raised) => (
                raised.delivery.marks.claimed(),
                raised.delivery.marks.stopped_clause(),
            ),
            _ => (false, false),
        };
        let code_of = match &failure {
            Failure::Raised(raised) if offered && !claimed => RaisedCode::of(raised),
            _ => RaisedCode::None,
        };
        let condition = match &failure {
            Failure::Raised(raised) => raised.condition.as_bytes(),
            _ => b"",
        };
        let searched = self.resolve_catch(code_of, &[], |interp| {
            interp.catching_guard(base, offered && !claimed, condition, code_of)
        });
        let (found, owed) = match searched {
            Ok(searched) => searched,
            // A condition `==` raised replaces the one it was comparing for,
            // and is offered here in its place (`r[instr.catch.code.object]`).
            Err(replaced) => return self.catch_failure(code, source, base, replaced),
        };
        if let Some((at, info, clause)) = found {
            let Failure::Raised(raised) = failure else {
                unreachable!("only a raised condition is offered to a CATCH clause")
            };
            // A failure leaving a native method's message send settles it
            // first, as it does for a trap (`r[class.message.send.settled]`).
            if let Some(replaced) = self.notify_slot_failure(&raised) {
                return self.catch_failure(code, source, base, replaced);
            }
            self.unwind_frames(at + 1);
            // The clauses run from the first CATCH to the block's END: a jump
            // that stays among them, such as an inner loop's exit, stays
            // inside the guard, which closes at that END.
            if let Some(Frame {
                kind: FrameKind::Guard(guard),
                start,
                end,
                ..
            }) = self.activity.frames.last_mut()
            {
                guard.state = GuardState::Catching;
                *start = guard.info.handlers;
                *end = guard.info.end;
            }
            let index = info.catches[clause].index;
            let opening = crate::run::CatchOpening {
                code,
                source,
                index,
            };
            // An error a `CALL ON` routine raises and does not take itself
            // leaves the CATCH clause as one its own instructions raise: the
            // block's CATCH clauses don't cover each other, so it goes past
            // the block, running its FINALLY clause, to a guard or trap
            // further out (`r[instr.catch.covers]`, `r[instr.finally.runs]`).
            return match self.take_caught_condition(raised, opening) {
                Ok(Some(exit)) => Ok(Caught::Exit(exit)),
                Ok(None) => Ok(Caught::At(info.catches[clause].entry)),
                Err(failure) => self.catch_failure(code, source, base, failure),
            };
        }
        let Some(at) = owed else {
            return Err(failure);
        };
        // A failed send of this level is settled before the FINALLY clauses
        // run, whatever then takes the condition
        // (`r[class.message.send.settled]`).
        if let Failure::Raised(raised) = &failure
            && let Some(replaced) = self.notify_slot_failure(raised)
        {
            return self.catch_failure(code, source, base, replaced);
        }
        // This level's trap that takes the condition is taken now, before
        // the FINALLY clauses run, and is off while they do
        // (`r[instr.finally.replace]`). An error a line typed at a pause
        // raised at the stopped clause is first offered to them once the
        // first FINALLY clause it reaches has run, and from there goes on as
        // any error does (`r[env.debugging.input.raise]`).
        // The trap of a level that the condition passes on its way to a CATCH
        // clause of a caller is offered it after the clauses as well, as they
        // leave the traps (`r[instr.catch.precedence.callers]`).
        let mut failure = failure;
        let mut passing = false;
        if let Failure::Raised(raised) = &mut failure {
            if stopped {
                raised.delivery.marks.clear_stopped_clause();
            }
            passing = raised.delivery.marks.passes_traps();
            raised.delivery.marks.set_passes_traps(false);
        }
        let claim = match claimed {
            false if offered && !stopped && !passing => match self.claim_trap(&mut failure) {
                Ok(claim) => claim,
                Err(replaced) => return self.catch_failure(code, source, base, replaced),
            },
            false => None,
            true => self.claim_in_flight(&failure),
        };
        self.unwind_frames(at + 1);
        // The FINALLY clause, and its own indentation, which its handlers
        // run at.
        let finally = match &self.activity.frames[at].kind {
            FrameKind::Guard(guard) => guard.info.finally,
            _ => None,
        };
        let indent = finally.map(|finally| self.printed_indent(code, finally) + 2);
        let site = self.activity.failure_site.clone();
        let transferring = claim.is_some();
        let held = self.hold_failure(failure, claim);
        let entry = self.open_finally(code, source, super::finally::Pending::Failure(held))?;
        if transferring {
            self.defer_pending_calls();
            return Ok(Caught::At(entry));
        }
        // The `CALL ON` handlers the failing clause queued run at its
        // boundary, which is the start of the FINALLY clause: they run before
        // its first instruction, called from inside it
        // (`r[instr.finally.handlers]`). A condition one of them raises
        // replaces the held failure, as one the clause raises does, and its
        // traceback names the failing clause as the handler's caller, at the
        // FINALLY clause's indentation.
        if let Some(indent) = indent {
            self.activity.clause_state.current_value_indent = indent;
        }
        let delivered = self.deliver_failed_clause_traps_at_finally(code, source, finally);
        match delivered {
            Ok(Some(exit)) => Ok(Caught::Exit(exit.value())),
            Ok(None) => Ok(Caught::At(entry)),
            Err(failure) => {
                if self.activity.failure_site.is_none() {
                    self.activity.failure_site = match indent {
                        Some(indent) => site.map(|site| site.at_indent(indent)),
                        None => site,
                    };
                }
                self.catch_failure(code, source, base, failure)
            }
        }
    }

    /// Whether a CATCH clause of a line typed at a pause of `activation` takes
    /// `condition` with `code`: while the line runs, the paused code's traps
    /// and CATCH clauses take nothing but SYNTAX, and the line's own CATCH
    /// clauses take a condition raised in it, but for a `RAISE` in the line's
    /// own clauses, which its caller sees to; a `RAISE` with no `RETURN`
    /// below the line is offered past it (`r[env.debugging.input.raise]`).
    pub(crate) fn pause_line_catches(
        &self,
        activation: &Activation,
        condition: &[u8],
        code: RaisedCode<'_>,
    ) -> bool {
        self.guards_open()
            && self
                .activity
                .fragments
                .iter()
                .rev()
                .find(|level| level.pause && level.owner == activation.id)
                .is_some_and(|level| {
                    self.guards_take_from(level.frames_base, activation, condition, code)
                })
    }

    /// Whether `activation` is running the clauses of a line typed at its
    /// pause itself, not an `INTERPRET` in that line.
    pub(crate) fn running_pause_line(&self, activation: &Activation) -> bool {
        self.activity
            .fragments
            .last()
            .is_some_and(|level| level.pause && level.owner == activation.id)
    }

    /// Whether `raised`, raised at the clause where `activation` is stopped,
    /// leaves a block of it through a FINALLY clause with no CATCH clause of
    /// its open blocks taking it (`r[env.debugging.input.raise]`).
    pub(crate) fn pause_error_meets_finally(
        &self,
        activation: &Activation,
        raised: &Raised,
    ) -> bool {
        let code = RaisedCode::of(raised);
        if self.guards_take(activation, raised.condition.as_bytes(), code) {
            return false;
        }
        self.activity.frames.iter().any(|frame| match &frame.kind {
            FrameKind::Guard(guard) => {
                guard.activation == activation.id
                    && guard.info.finally.is_some()
                    && !matches!(guard.state, GuardState::Finally(_))
            }
            _ => false,
        })
    }

    /// The running activation's code variable `name`.
    fn running_code_variable(&self, name: &[u8]) -> VariableValue {
        let value = self
            .bound_slot_of(name)
            .and_then(|slot| self.variable(self.activation().frame, slot));
        self.code_value(value, name)
    }

    /// What a `Flow` leaving the guarded block `guard` does to it: a `LEAVE`
    /// or `ITERATE` in one of its CATCH clauses that selects the block is
    /// 28.6 or 28.7 (`r[instr.catch.inside]`); anything else leaves it.
    pub(super) fn leave_guard(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        guard: &GuardFrame,
        flow: Flow,
    ) -> Result<Flow, Failure> {
        if guard.catching() {
            let selects = |name: Option<SymbolId>| match name {
                Some(name) => guard.info.label == Some(name),
                None => guard.info.repeats,
            };
            let refused = match &flow {
                Flow::Leave(name, origin) if selects(*name) => Some((6, origin)),
                Flow::Iterate(name, origin) if selects(*name) => Some((7, origin)),
                _ => None,
            };
            if let Some((sub, origin)) = refused {
                let origin: &LeaveOrigin = origin;
                self.record_leave_failure(origin);
                let owner = guard.info.owner;
                let line = code
                    .body
                    .instructions
                    .get(owner)
                    .and_then(|instruction| self.clause_line_at(code, owner, instruction, source))
                    .unwrap_or(0);
                return Err(Raised::syntax(28, sub, vec![line.to_string().into_bytes()]).into());
            }
        }
        Ok(flow)
    }

    /// The `END` of a block with CATCH or FINALLY clauses, before it runs as
    /// any `END` does: `Some` with the `Flow` it answers once its guard is
    /// closed, where the guard of the block `owner` is the frame on top.
    /// Falling into the `END` from the block's body closes the guard; from a
    /// CATCH clause it closes it and, for a loop, ends the loop
    /// (`r[instr.catch.ends]`). From a FINALLY clause it does what the
    /// clause held: goes on past the block, completes the transfer of
    /// control that left it, or raises the condition again
    /// (`r[instr.finally.resume]`). A `SELECT` whose `WHEN`s were all false
    /// raises 7.3 there, at its first CATCH or FINALLY clause, inside the
    /// guard (`r[instr.catch.covers]`).
    pub(crate) fn end_guarded_block(
        &mut self,
        code: &Code<'_>,
        owner: usize,
        end: usize,
        source: Option<&ProgramSource>,
    ) -> Result<Option<Flow>, Failure> {
        let here = self.activation().id;
        let Some(Frame {
            kind: FrameKind::Guard(guard),
            ..
        }) = self.activity.frames.last()
        else {
            return Ok(None);
        };
        if guard.info.owner != owner || guard.activation != here {
            return Ok(None);
        }
        let repeats = guard.info.repeats;
        let first = guard.info.handlers;
        let select = matches!(
            code.body.instructions.get(owner).map(|i| &i.kind),
            Some(InstructionKind::Select {
                otherwise: None,
                ..
            })
        );
        if matches!(guard.state, GuardState::Body) && select {
            let Some(instruction) = code.body.instructions.get(first) else {
                return Err(Loud::chunk_map_too_short().into());
            };
            if let Some(line) = self.clause_line_at(code, first, instruction, source) {
                self.activity.clause_state.relocate(line);
            }
            self.record_failure_site(code, first, source, instruction);
            return Err(crate::run::raised::raised_select_no_when().into());
        }
        let Some(Frame {
            kind: FrameKind::Guard(guard),
            ..
        }) = self.activity.frames.pop()
        else {
            unreachable!("the guard was observed on top just above")
        };
        let ended = match repeats {
            true => Flow::Goto(end + 1),
            false => Flow::Next,
        };
        let (pending, clause) = match guard.state {
            GuardState::Body => return Ok(Some(Flow::Next)),
            GuardState::Catching => return Ok(Some(ended)),
            GuardState::Finally(finally) => (finally.pending, finally.clause),
        };
        // An `EXIT` or `RETURN` going on from here ends the level at the
        // clause that left the block, whose line the level's `<I<` frame and
        // a stream table that fails to close report
        // (`r[env.security.stream.close]`).
        if pending.ends_level() {
            self.activity.clause_state.current_clause_index = clause;
            self.activation_mut().flags.set_left_finally(true);
        }
        match pending {
            Pending::Fallthrough => Ok(Some(ended)),
            // The `END` itself, which the `OTHERWISE` branch running off its
            // end goes to: it runs now.
            Pending::Flow(Flow::Goto(target)) if target == end => Ok(Some(Flow::Next)),
            Pending::Flow(flow) => Ok(Some(flow)),
            Pending::Signal { target, sigl } => {
                if let Some(sigl) = sigl {
                    self.restore_sigl(sigl);
                }
                Ok(Some(Flow::Signal(target)))
            }
            Pending::Failure(held) => {
                // A condition the FINALLY clause of a method, a routine or a
                // program held goes on from the `END` as one that came back
                // to it, which a stream table that fails to close leaves
                // standing; in an internal routine or an `INTERPRET` string
                // it goes on as it was raised
                // (`r[env.security.stream.close.kept]`).
                let mut failure = self.restore_failure(held);
                if self.call_trap_takes(&failure)? {
                    let indent = self.printed_indent(code, end);
                    return Ok(Some(match self.run_unwound_call(&failure, indent)? {
                        Some(exit) => Flow::Exit(exit.value()),
                        None => ended,
                    }));
                }
                if self.activation().entry != Entry::InternalCall
                    && self.fragments_within(0) == 0
                    && let Failure::Raised(raised) = &mut failure
                {
                    raised.delivery.marks.set_came_back();
                    raised.delivery.marks.set_raise_owned(false);
                }
                Err(failure)
            }
        }
    }
}

impl Interp {
    /// A CATCH clause control has just reached by catching a condition: its
    /// variable, if it names one, is assigned a copy of the condition object
    /// (`r[instr.catch.variable]`).
    pub(crate) fn enter_catch_clause(
        &mut self,
        code: &Code<'_>,
        catch: &correxxt_parse::Catch,
    ) -> Result<(), Failure> {
        let Some(target) = catch.variable else {
            return Ok(());
        };
        let Some(object) = self
            .activation()
            .condition()
            .and_then(|caught| caught.object)
        else {
            return Ok(());
        };
        let copy = self.condition_copy(object)?;
        // Traced at the depth of the clause's instructions, below the clause.
        let indent = self.activity.clause_state.current_value_indent + 2;
        self.assign_expr_target(code, code.body.expr(target), copy, indent, None)
    }
}
