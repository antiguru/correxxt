//! Block structure: the control stack, and assembling one code body.

use std::collections::BTreeMap;

use rustc_hash::FxHashMap;

use correxxt_inventory::errors::{
    E7_1, E7_2, E8_2, E9_1, E9_2, E10_1, E10_2, E10_3, E10_4, E10_5, E10_6, E10_7, E10_8, E10_9,
    E10_11, E10_12, E10_13, E10_14, E10_15, E14_1, E14_2, E14_3, E14_4, E14_5, E14_901, E47_2,
    E47_3, E47_4, E99_951, E99_952, Msg,
};

use crate::ProgramSource;
use crate::ast::{
    CodeBody, EndStyle, EndTarget, Handlers, Instruction, InstructionKind, LoopKind, Signal,
};
use crate::clause::{ClauseCursor, PendingThen};
use crate::expr::display_value;
use crate::exprs::{Bounds, Exprs};
use crate::instruction::{missing_then, parse_instruction};
use crate::token::{ParseCtx, ParseError, SymbolId, SymbolTable, Tag};

/// What a control-stack frame stands for: the `InstructionKeyword` values that
/// the parser can put on the stack, and nothing else.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Control {
    /// The dummy instruction at the bottom of the stack, which is what tells the
    /// assembler it has closed everything it opened.
    First,
    /// `DO` with no control expression, the one block form that is not a loop.
    Do,
    /// Every other loop form, and `LOOP` itself.
    Loop,
    Select,
    SelectCase,
    Otherwise,
    Catch,
    Finally,
    /// The `THEN` of an `IF`.
    IfThen,
    /// The `THEN` of a `WHEN`.
    WhenThen,
    Else,
    /// An `IF`'s `THEN` branch has been closed and an `ELSE` may still follow.
    EndThen,
    /// A `WHEN`'s branch has been closed.
    EndWhen,
}

impl Control {
    /// Whether an `END` can close this.
    fn is_block(self) -> bool {
        matches!(
            self,
            Control::Do
                | Control::Loop
                | Control::Select
                | Control::SelectCase
                | Control::Otherwise
                | Control::Catch
                | Control::Finally
        )
    }

    /// Whether this frame is a `SELECT` of either spelling, which is what the
    /// membership check and the `WHEN` test use.
    fn is_select(self) -> bool {
        matches!(self, Control::Select | Control::SelectCase)
    }
}

/// One control-stack frame.
#[derive(Copy, Clone, Debug)]
struct Frame {
    kind: Control,
    /// The instruction this frame stands for. `None` for `First` and for the
    /// two branch-end markers, neither of which is an instruction here.
    index: Option<usize>,
    /// For `IfThen` and `WhenThen`, the `IF` or `WHEN` the `THEN` belongs to,
    /// whose `false_target` is written when the frame is popped. For
    /// Otherwise, Catch and Finally, this is the block the clause belongs to.
    parent: Option<usize>,
}

impl Frame {
    /// The instruction a frame that has one stands for.
    fn index(&self) -> usize {
        self.index
            .expect("this frame kind always stands for an instruction")
    }
}

/// Which enclosing block a `WHEN` found, which is all the `WHEN` constructor
/// needs.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum EnclosingSelect {
    /// A plain `SELECT`, so the clause is a logical condition.
    Plain,
    /// A `SELECT CASE`, so the clause is a list of values to compare.
    Case,
    /// No block at all, or one that is not a `SELECT`: error 9.1.
    None,
}

/// One code body being assembled: the chain, the control stack, and the
/// per-body tables that instruction parsing reads.
pub(crate) struct Block<'a> {
    /// Held so that an END's or a label's `SymbolId` can be resolved to its
    /// name.
    symbols: &'a SymbolTable,
    /// Held so that an error can name the line an instruction starts on.
    source: &'a ProgramSource,
    /// The chain, in the order clauses are added, which is why index order is
    /// the chain.
    instructions: Vec<Instruction>,
    labels: BTreeMap<Box<[u8]>, usize>,
    control: Vec<Frame>,
    /// The `IF` or `WHEN` most recently added, and whether it was a `WHEN`.
    pending_then: Option<(usize, bool)>,
    /// The names an `EXPOSE` listed. `None` until the first `EXPOSE`, which is
    /// not the same as empty
    /// -- see `is_exposed`.
    exposed: Option<Vec<Box<[u8]>>>,
    /// The names `USE LOCAL` listed, seeded with the five names always present.
    /// `None` until a `USE LOCAL`.
    local: Option<Vec<Box<[u8]>>>,
    /// The index of the last FORWARD without CONTINUE added, which a FINALLY
    /// compares with its block's own index (`r[instr.finally.forward]`).
    last_forward: Option<usize>,
    /// Where each FINALLY frame stands in `control`, innermost last, so that a
    /// clause finds the FINALLY clause it is in without a walk of the stack.
    open_finally: Vec<usize>,
    /// Where each repetitive loop frame stands in `control`, innermost last:
    /// the blocks an unnamed LEAVE or ITERATE may select.
    open_loops: Vec<usize>,
    /// Where each labelled block frame stands in `control`, innermost last,
    /// by label: the blocks a named LEAVE or ITERATE may select.
    open_labels: FxHashMap<SymbolId, Vec<usize>>,
}

impl<'a> Block<'a> {
    fn new(symbols: &'a SymbolTable, source: &'a ProgramSource) -> Self {
        Block {
            symbols,
            source,
            instructions: Vec::new(),
            labels: BTreeMap::new(),
            // `pushDo(instruction)` on the dummy first instruction, which is
            // the bottom of the stack and also what "everything is closed"
            // means.
            control: vec![Frame {
                kind: Control::First,
                index: None,
                parent: None,
            }],
            pending_then: None,
            exposed: None,
            local: None,
            last_forward: None,
            open_finally: Vec::new(),
            open_loops: Vec::new(),
            open_labels: FxHashMap::default(),
        }
    }

    // ---- what instruction parsing reads ----

    /// The top block instruction, reduced to the answer the `WHEN` constructor
    /// acts on.
    pub(crate) fn enclosing_select(&self) -> EnclosingSelect {
        match self
            .control
            .iter()
            .rev()
            .find(|frame| frame.kind.is_block())
            .map(|frame| frame.kind)
        {
            Some(Control::Select) => EnclosingSelect::Plain,
            Some(Control::SelectCase) => EnclosingSelect::Case,
            _ => EnclosingSelect::None,
        }
    }

    /// Whether nothing has been added to this body yet, which is what `EXPOSE`
    /// and `USE LOCAL` require.
    pub(crate) fn at_body_start(&self) -> bool {
        self.instructions.is_empty()
    }

    pub(crate) fn is_exposed(&self, name: &[u8]) -> bool {
        if let Some(exposed) = &self.exposed {
            return exposed.iter().any(|n| n.as_ref() == name);
        }
        if let Some(local) = &self.local {
            return !local.iter().any(|n| n.as_ref() == name);
        }
        false
    }

    /// `expose`, called for each symbol an `EXPOSE` lists.
    pub(crate) fn expose(&mut self, name: Box<[u8]>) {
        self.exposed.get_or_insert_with(Vec::new).push(name);
    }

    /// A `USE LOCAL` inverts the exposure rule, and seeds the local list with
    /// the five special names.
    pub(crate) fn auto_expose(&mut self) {
        self.local = Some(
            [b"SUPER".as_slice(), b"SELF", b"RC", b"RESULT", b"SIGL"]
                .into_iter()
                .map(Box::from)
                .collect(),
        );
    }

    /// Called for each symbol a `USE LOCAL` lists.
    pub(crate) fn local_variable(&mut self, name: Box<[u8]>) {
        self.local.get_or_insert_with(Vec::new).push(name);
    }

    // ---- the stack ----

    fn top(&self) -> Frame {
        *self
            .control
            .last()
            .expect("the First frame is never popped before the body ends")
    }

    fn push(&mut self, kind: Control, index: Option<usize>, parent: Option<usize>) {
        let at = self.control.len();
        let frame = Frame {
            kind,
            index,
            parent,
        };
        match kind {
            Control::Finally => self.open_finally.push(at),
            Control::Loop => self.open_loops.push(at),
            _ => {}
        }
        if let Some(label) = self.label(frame) {
            self.open_labels.entry(label).or_default().push(at);
        }
        self.control.push(frame);
    }

    fn pop(&mut self) -> Frame {
        let frame = self
            .control
            .pop()
            .expect("the First frame is never popped before the body ends");
        match frame.kind {
            Control::Finally => {
                self.open_finally.pop();
            }
            Control::Loop => {
                self.open_loops.pop();
            }
            _ => {}
        }
        if let Some(label) = self.label(frame) {
            self.open_labels
                .get_mut(&label)
                .and_then(Vec::pop)
                .expect("a labelled frame was recorded when it was pushed");
        }
        frame
    }

    // ---- the chain ----

    /// Append, and nothing else.
    fn add_clause(&mut self, instruction: Instruction) -> usize {
        let index = self.instructions.len();
        match &instruction.kind {
            InstructionKind::Label { name } => {
                self.labels.entry(name.clone()).or_insert(index);
            }
            InstructionKind::Forward(forward) if !forward.continue_ => {
                self.last_forward = Some(index);
            }
            _ => {}
        }
        self.instructions.push(instruction);
        index
    }

    /// Whether the instruction just added was a label, which is what forbids an
    /// `ELSE` from following it.
    fn last_is_label(&self) -> bool {
        matches!(
            self.instructions.last().map(|i| &i.kind),
            Some(InstructionKind::Label { .. })
        )
    }

    /// Where control resumes after everything added so far, which is the
    /// instruction after whatever currently ends the chain.
    fn next_index(&self) -> usize {
        self.instructions.len()
    }

    fn set_false_target(&mut self, index: usize, target: usize) {
        match &mut self.instructions[index].kind {
            InstructionKind::If { false_target, .. }
            | InstructionKind::When { false_target, .. }
            | InstructionKind::WhenCase { false_target, .. } => *false_target = Some(target),
            other => panic!("a THEN frame's parent is an IF or a WHEN, not {other:?}"),
        }
    }

    fn set_then_exit(&mut self, index: usize, target: usize) {
        match &mut self.instructions[index].kind {
            InstructionKind::Else { then_exit } => *then_exit = Some(target),
            other => panic!("an ELSE frame's instruction is an ELSE, not {other:?}"),
        }
    }

    /// Close out whatever branch the arrival of `instruction` completes, adding
    /// it in the right place.
    fn flush_control(&mut self, instruction: Option<Instruction>) -> Option<usize> {
        let mut instruction = instruction;
        let mut added = None;
        loop {
            match self.top().kind {
                // A pending ELSE. Its branch is now complete, so the THEN branch
                // of the same IF learns where to resume.
                Control::Else => {
                    let frame = self.pop();
                    if let Some(inst) = instruction.take() {
                        added = Some(self.add_clause(inst));
                    }
                    let target = self.next_index();
                    self.set_then_exit(frame.index(), target);
                    // The loop goes around again rather than breaking, so a
                    // stack of pending ELSEs unwinds in one call.
                }
                // A pending THEN. Its branch is now complete, so the IF or WHEN
                // learns where to go when its condition is false.
                Control::IfThen | Control::WhenThen => {
                    let frame = self.pop();
                    if let Some(inst) = instruction.take() {
                        added = Some(self.add_clause(inst));
                    }
                    let parent = frame
                        .parent
                        .expect("a THEN frame carries the IF or WHEN it belongs to");
                    let target = self.next_index();
                    self.set_false_target(parent, target);
                    let end = match frame.kind {
                        Control::IfThen => Control::EndThen,
                        _ => Control::EndWhen,
                    };
                    self.push(end, None, None);
                    break;
                }
                // Anything else: the instruction just joins the stream.
                _ => {
                    if let Some(inst) = instruction.take() {
                        added = Some(self.add_clause(inst));
                    }
                    break;
                }
            }
        }
        added
    }

    // ---- errors ----

    /// The instruction an error about the state of the block is reported
    /// against.
    fn last_instruction(&self) -> &Instruction {
        self.instructions
            .last()
            .expect("an unclosed block was itself added, so the chain is not empty")
    }

    /// The line an error message names for `byte`, as an insert.
    fn line_insert(&self, byte: usize) -> Vec<u8> {
        let line = self.source.message_line(self.source.line_of(byte));
        line.to_string().into_bytes()
    }

    /// `msg` reported against `byte`, naming the line the instruction at
    /// `index` starts on.
    #[cold]
    #[inline(never)]
    fn error_line(&self, msg: Msg<1>, byte: usize, index: usize) -> ParseError {
        let start = self.instructions[index].clause_span.start;
        ParseError::raise(msg, byte, [self.line_insert(start)])
    }

    /// The missing-`THEN` error at the end of the body, reported against
    /// `byte` and naming the line of the `IF` or `WHEN` starting at `opener`.
    #[cold]
    #[inline(never)]
    fn then_expected(&self, which: PendingThen, opener: usize, byte: usize) -> ParseError {
        ParseError::raise(missing_then(which), byte, [self.line_insert(opener)])
    }

    /// An unclosed block at the end of the body, with one number per block kind,
    /// echoing the last instruction and naming the line of the unclosed one. A
    /// label echoes its whole clause, and so does a THEN the source ends after,
    /// whose error is the one the clause reader raises there.
    #[cold]
    #[inline(never)]
    fn block_error(&self, frame: Frame, at_end: bool) -> ParseError {
        let (msg, named) = match frame.kind {
            // Measured: `do label a` / `nop` is 14.1 too, so a LABEL does not
            // move it to the loop number.
            Control::Do => (E14_1, frame.index()),
            // For both SELECT spellings.
            Control::Select | Control::SelectCase => (E14_2, frame.index()),
            // A THEN the source ends after is checked from the failed
            // next-clause read right after the THEN, naming the IF or WHEN. It
            // reports against the clause holding the THEN, and this against the
            // THEN instruction, whose span is that keyword, so the reported line
            // is the same: `if 1 = 1` / blank / `then` at end of file reports
            // line 5 and names line 3. Anything else after the THEN, a
            // directive, reaches the block-error report, which names the THEN.
            Control::IfThen | Control::WhenThen if at_end => (
                E14_3,
                frame
                    .parent
                    .expect("a THEN frame carries the IF or WHEN it belongs to"),
            ),
            Control::IfThen | Control::WhenThen => (E14_3, frame.index()),
            Control::Else => (E14_4, frame.index()),
            // Measured for `do while 1`, `do 3`, `loop`, `loop forever` and `do
            // i over x`.
            Control::Loop => (E14_5, frame.index()),
            // Whose sub-number is 901 and not
            // 6. Measured, not derived from the position in the table.
            Control::Otherwise => (E14_901, frame.index()),
            Control::Catch | Control::Finally => {
                let block = frame.parent.expect("a CATCH or FINALLY belongs to a block");
                let msg = match &self.instructions[block].kind {
                    InstructionKind::Select { .. } => E14_2,
                    InstructionKind::Do(loop_) if loop_.kind == LoopKind::Simple => E14_1,
                    _ => E14_5,
                };
                (msg, block)
            }
            Control::First | Control::EndThen | Control::EndWhen => {
                unreachable!("neither First nor a branch end is an unclosed block")
            }
        };
        let last = self.last_instruction();
        let error = self.error_line(msg, last.clause_span.start, named);
        let whole = matches!(last.kind, InstructionKind::Label { .. })
            || (at_end && matches!(frame.kind, Control::IfThen | Control::WhenThen));
        if whole {
            error
        } else {
            error.echoing(last.clause_span.clone())
        }
    }

    /// The misplaced-label check: the message a label clause raises here, if
    /// any.
    fn label_error(&self) -> Option<Msg<1>> {
        Some(match self.top().kind {
            Control::IfThen | Control::Else => E47_3,
            Control::Select
            | Control::SelectCase
            | Control::WhenThen
            | Control::EndWhen
            | Control::Otherwise => E47_4,
            // Measured: a label among a SELECT's CATCH or FINALLY instructions
            // is 47.2 too, not the SELECT's 47.4.
            Control::Do | Control::Loop | Control::Catch | Control::Finally => E47_2,
            Control::First | Control::EndThen => return None,
        })
    }

    // ---- matching an END ----

    /// The `END`'s own optional block name.
    fn end_name(&self, end: usize) -> Option<SymbolId> {
        match &self.instructions[end].kind {
            InstructionKind::End { name, .. } => *name,
            other => panic!("end_name on {other:?}"),
        }
    }

    /// The label match and the name half of the `SELECT` end match, for the
    /// block at `block`.
    fn match_label(
        &self,
        block: usize,
        block_label: Option<SymbolId>,
        end_name: Option<SymbolId>,
        is_select: bool,
        end_byte: usize,
    ) -> Result<(), ParseError> {
        // No name on the END always matches, whether the block has a label or
        // not. Measured: `do label a` / `end` is rc 0.
        let Some(end_name) = end_name else {
            return Ok(());
        };
        if block_label == Some(end_name) {
            return Ok(());
        }
        Err(self.end_mismatch(block, block_label, end_name, is_select, end_byte))
    }

    /// The END's name, the block's label, and the block's line, as
    /// the label and end matches insert them.
    #[cold]
    #[inline(never)]
    fn end_mismatch(
        &self,
        block: usize,
        block_label: Option<SymbolId>,
        end_name: SymbolId,
        is_select: bool,
        end_byte: usize,
    ) -> ParseError {
        let name = self.symbols.name(end_name).as_bytes().to_vec();
        let line = self.line_insert(self.instructions[block].clause_span.start);
        match (block_label, is_select) {
            (Some(label), select) => {
                let label = self.symbols.name(label).as_bytes().to_vec();
                let msg = if select { E10_4 } else { E10_2 };
                ParseError::raise(msg, end_byte, [name, label, line])
            }
            (None, select) => {
                let msg = if select { E10_7 } else { E10_3 };
                ParseError::raise(msg, end_byte, [name, line])
            }
        }
    }

    /// The name check, the `WHEN`-count check, the `WHEN` exits, and the `END`
    /// style.
    fn match_select_end(
        &mut self,
        select: usize,
        end: usize,
        end_byte: usize,
    ) -> Result<EndStyle, ParseError> {
        let (label, whens, has_otherwise) = match &mut self.instructions[select].kind {
            InstructionKind::Select {
                label,
                whens,
                otherwise,
                end: slot,
                ..
            } => {
                *slot = Some(end);
                // Cloned rather than taken. The `WHEN` list could be dropped
                // here, because the information has just moved into each WHEN,
                // but the list is not recoverable from the result: which WHENs
                // between a SELECT and its END belong to it is exactly what the
                // list records, and a nested one may not.
                (*label, whens.clone(), otherwise.is_some())
            }
            other => panic!("match_select_end on {other:?}"),
        };
        self.match_label(select, label, self.end_name(end), true, end_byte)?;

        // Reported against the SELECT's OWN location and not the END's, which is
        // the one place in this family where that is true. Measured: `nop` /
        // blank / `select` / blank / `end` reports line 3, the SELECT, with the
        // END on line 5.
        if whens.is_empty() {
            let byte = self.instructions[select].clause_span.start;
            return Err(self.error_line(E7_1, byte, select));
        }

        // One true WHEN ends the whole SELECT, so every WHEN resumes after the
        // END.
        for when in whens {
            match &mut self.instructions[when].kind {
                InstructionKind::When { exit, .. } | InstructionKind::WhenCase { exit, .. } => {
                    *exit = Some(end + 1);
                }
                other => panic!("a SELECT's when list holds WHENs, not {other:?}"),
            }
        }

        Ok(match (has_otherwise, label.is_some()) {
            (false, _) => EndStyle::Select,
            (true, false) => EndStyle::Otherwise,
            (true, true) => EndStyle::LabeledOtherwise,
        })
    }

    /// The end match for a `DO` or `LOOP`.
    fn match_do_end(
        &mut self,
        block: usize,
        end: usize,
        end_byte: usize,
    ) -> Result<EndStyle, ParseError> {
        let (label, simple) = match &self.instructions[block].kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                (body.label, body.kind == LoopKind::Simple)
            }
            other => panic!("match_do_end on {other:?}"),
        };
        self.match_label(block, label, self.end_name(end), false, end_byte)?;
        match &mut self.instructions[block].kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => body.end = Some(end),
            other => panic!("match_do_end on {other:?}"),
        }
        // The block form distinguishes a LABEL where every loop form answers as
        // a plain loop block regardless.
        Ok(match (simple, label) {
            (true, None) => EndStyle::Do,
            (true, Some(_)) => EndStyle::LabeledDo,
            (false, _) => EndStyle::Loop,
        })
    }

    /// The CATCH or FINALLY at `index` joins the block it ends
    /// (`r[instr.finally.form]`, `r[instr.finally.errors]`).
    fn add_handler(&mut self, index: usize, byte: usize) -> Result<(), ParseError> {
        let finally = matches!(
            self.instructions[index].kind,
            InstructionKind::Finally { .. }
        );
        match self.top().kind {
            Control::Catch => {
                self.pop();
            }
            Control::Finally => {
                return Err(self.error_line(E10_15, byte, self.top().index()));
            }
            _ => {}
        }
        let frame = self.top();
        let owner = match frame.kind {
            Control::Do | Control::Loop | Control::Select | Control::SelectCase => frame.index(),
            Control::Otherwise => frame.parent.expect("an OTHERWISE belongs to a SELECT"),
            _ => {
                let msg = if finally { E10_12 } else { E10_8 };
                return Err(ParseError::raise(msg, byte, []));
            }
        };
        if finally {
            self.forward_in_block(owner, byte)?;
        }
        let (control, slot) = match &mut self.instructions[index].kind {
            InstructionKind::Catch(handler) => (Control::Catch, &mut handler.block),
            InstructionKind::Finally { block } => (Control::Finally, block),
            other => unreachable!("only a CATCH or a FINALLY opens a handler, not {other:?}"),
        };
        *slot = Some(owner);
        let handlers = match &mut self.instructions[owner].kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => &mut body.handlers,
            InstructionKind::Select { handlers, .. } => handlers,
            other => panic!("a handler's owner is a DO, LOOP or SELECT, not {other:?}"),
        };
        let handlers = handlers.get_or_insert_with(Box::<Handlers>::default);
        if finally {
            handlers.finally = Some(index);
        } else {
            handlers.catches.push(index);
        }
        self.push(control, Some(index), Some(owner));
        Ok(())
    }

    /// 99.952 for a FINALLY of the block opened at `owner`, where a FORWARD
    /// without CONTINUE stands in that block before it, naming the line of the
    /// last such FORWARD (`r[instr.finally.forward]`). Every clause added since
    /// `owner` stands in its block, which is still open, so the last FORWARD
    /// added is in it exactly when its index is past `owner`'s.
    fn forward_in_block(&self, owner: usize, byte: usize) -> Result<(), ParseError> {
        match self.last_forward.filter(|&forward| forward > owner) {
            Some(forward) => {
                let line = self.line_insert(self.instructions[forward].clause_span.start);
                Err(ParseError::raise(E99_952, byte, [line]))
            }
            None => Ok(()),
        }
    }

    /// 99.951 for `instruction` where it stands inside a FINALLY clause and
    /// would transfer control out of it (`r[instr.finally.static]`), naming
    /// the innermost FINALLY clause's line.
    fn leaves_finally(&self, instruction: &Instruction) -> Result<(), ParseError> {
        let Some(&at) = self.open_finally.last() else {
            return Ok(());
        };
        let leaves = match &instruction.kind {
            InstructionKind::Return { .. }
            | InstructionKind::Exit { .. }
            | InstructionKind::Reply { .. } => true,
            InstructionKind::Signal(signal) => !matches!(**signal, Signal::Trap(_)),
            InstructionKind::Raise(raise) => raise.result.is_some(),
            InstructionKind::Forward(forward) => !forward.continue_,
            // The innermost block the name selects is the target, so the
            // instruction leaves the clause exactly when that block stands
            // below the FINALLY or there is none.
            InstructionKind::Leave { name } | InstructionKind::Iterate { name } => {
                let innermost = match name {
                    Some(name) => self.open_labels.get(name).and_then(|open| open.last()),
                    None => self.open_loops.last(),
                };
                innermost.is_none_or(|&target| target < at)
            }
            _ => false,
        };
        if !leaves {
            return Ok(());
        }
        let keyword = instruction
            .kind
            .keyword()
            .expect("each of these instructions has a keyword");
        Err(self.finally_left(at, keyword, instruction.clause_span.start))
    }

    /// 99.951 for a RAISE at `byte` whose RETURN or EXIT option has just been
    /// read, where the RAISE stands inside a FINALLY clause. The fault is
    /// found at the option's keyword, before its value is parsed, so a
    /// malformed value does not hide it (`r[instr.finally.static]`; which of
    /// the two faults is reported is `r[conv.error.precedence]`'s choice).
    pub(crate) fn raise_result_in_finally(&self, byte: usize) -> Result<(), ParseError> {
        match self.open_finally.last() {
            Some(&at) => Err(self.finally_left(at, "RAISE", byte)),
            None => Ok(()),
        }
    }

    /// 99.951 for the instruction `keyword` at `byte`, naming the line of the
    /// FINALLY clause that the control entry `at` stands for.
    fn finally_left(&self, at: usize, keyword: &str, byte: usize) -> ParseError {
        let finally = self.control[at].index();
        let line = self.line_insert(self.instructions[finally].clause_span.start);
        ParseError::raise(E99_951, byte, [keyword.as_bytes().to_vec(), line])
    }

    /// The label a LEAVE or ITERATE with a name selects the block `frame`
    /// stands for by (`r[instr.leave.target]`), if it is a labelled block.
    fn label(&self, frame: Frame) -> Option<SymbolId> {
        match frame.kind {
            Control::Do | Control::Loop => match &self.instructions[frame.index()].kind {
                InstructionKind::Do(body) | InstructionKind::Loop(body) => body.label,
                other => panic!("a DO or LOOP frame stands for a loop, not {other:?}"),
            },
            Control::Select | Control::SelectCase => match &self.instructions[frame.index()].kind {
                InstructionKind::Select { label, .. } => *label,
                other => panic!("a SELECT frame stands for a SELECT, not {other:?}"),
            },
            _ => None,
        }
    }

    /// The `END` arm of the block translation's switch.
    fn match_end(&mut self, end: usize, end_byte: usize) -> Result<(), ParseError> {
        let mut frame = self.pop();
        if matches!(frame.kind, Control::Catch | Control::Finally) {
            frame = self.pop();
        }
        if !frame.kind.is_block() {
            // An END right after a THEN or an ELSE was refused before the
            // flush, so what is on top here is no pending branch.
            return Err(ParseError::raise(E10_1, end_byte, []));
        }
        // An END on an OTHERWISE really closes the SELECT behind it.
        let frame = match frame.kind {
            Control::Otherwise => self.pop(),
            _ => frame,
        };
        let block = frame.index();
        let style = if frame.kind.is_select() {
            self.match_select_end(block, end, end_byte)?
        } else {
            self.match_do_end(block, end, end_byte)?
        };
        match &mut self.instructions[end].kind {
            InstructionKind::End { closes, .. } => *closes = Some(EndTarget { block, style }),
            other => panic!("match_end on {other:?}"),
        }
        Ok(())
    }

    // ---- finishing ----

    /// Turns every jump target that points one past the end of the chain into
    /// `None`, which is what "control falls out of this body" means.
    fn resolve_targets(&mut self) {
        let len = self.instructions.len();
        for instruction in &mut self.instructions {
            let (first, second) = match &mut instruction.kind {
                InstructionKind::If { false_target, .. } => (Some(false_target), None),
                InstructionKind::Else { then_exit } => (Some(then_exit), None),
                InstructionKind::When {
                    false_target, exit, ..
                }
                | InstructionKind::WhenCase {
                    false_target, exit, ..
                } => (Some(false_target), Some(exit)),
                _ => (None, None),
            };
            for target in [first, second].into_iter().flatten() {
                if target.is_some_and(|t| t >= len) {
                    *target = None;
                }
            }
        }
    }

    fn finish(mut self, exprs: Exprs) -> CodeBody {
        self.resolve_targets();
        // `assert!` rather than `debug_assert!`: this is the only thing standing
        // between a release consumer and a `None` that the field's contract says
        // cannot occur, and `resolve_targets` has just walked the same list, so
        // the cost is not worth trading the guarantee for.
        assert!(
            self.instructions.iter().all(|i| match &i.kind {
                InstructionKind::Do(body) | InstructionKind::Loop(body) => body.end.is_some(),
                InstructionKind::Select { end, .. } => end.is_some(),
                InstructionKind::End { closes, .. } => closes.is_some(),
                InstructionKind::Catch(handler) => handler.block.is_some(),
                InstructionKind::Finally { block } => block.is_some(),
                _ => true,
            }),
            "every block and every END is matched in a body that assembled"
        );
        let body = CodeBody {
            instructions: self.instructions,
            labels: self.labels,
            exprs,
        };
        debug_assert_eq!(
            body.check(Bounds {
                text: self.source.parts().0.len(),
                symbols: self.symbols.len(),
            }),
            Ok(()),
            "a body's arena is consistent"
        );
        body
    }
}

/// `msg` for a misplaced label, which names the first token of the source clause
/// holding the label. That token is the label itself, unless a THEN, an ELSE or
/// an OTHERWISE was trimmed off the clause's front. Then it is the IF, WHEN,
/// THEN, ELSE or OTHERWISE keyword, or a label opening the source clause ahead
/// of it. Measured: `if 1 = 1 then lab: nop` is 47.3 `found "IF"`, and `a: if 1
/// = 1 then b: nop` is 47.3 `found "A"`.
#[cold]
#[inline(never)]
fn misplaced_label(
    ctx: &ParseCtx,
    cursor: &ClauseCursor,
    msg: Msg<1>,
    label: &Instruction,
) -> ParseError {
    let (start, first) = cursor.origin(label.clause_span.start);
    let first = &ctx.tokens[first];
    ParseError::raise(msg, start, [display_value(ctx, Some(first))])
}

/// Which stack frame a block instruction opens.
fn opens(kind: &InstructionKind) -> Option<Control> {
    match kind {
        InstructionKind::Do(body) | InstructionKind::Loop(body) => Some(match body.kind {
            LoopKind::Simple => Control::Do,
            _ => Control::Loop,
        }),
        InstructionKind::Select { case: None, .. } => Some(Control::Select),
        InstructionKind::Select { case: Some(_), .. } => Some(Control::SelectCase),
        _ => None,
    }
}

/// Whether the instruction joins the chain immediately instead of going through
/// the control flush.
fn is_control(kind: &InstructionKind) -> bool {
    opens(kind).is_some() || matches!(kind, InstructionKind::If { .. })
}

/// Assembles one code body, from the clause the cursor is sitting on up to the
/// first `::` directive clause or the end of the source.
pub(crate) fn translate_block(
    ctx: &ParseCtx,
    cursor: &mut ClauseCursor,
) -> Result<CodeBody, ParseError> {
    let mut block = Block::new(ctx.symbols, ctx.source);

    loop {
        // Consume label clauses, which are not instructions and take no part in
        // the control stack beyond being checked against it.
        let mut pending = None;
        while let Some(clause) = cursor.peek() {
            // A directive terminates the body, and the cursor is left sitting on
            // it for the caller.
            if ctx.tokens[clause.tokens.start].kind.tag() == Tag::DColon {
                break;
            }
            let instruction = parse_instruction(ctx, cursor, &mut block)?;
            if !matches!(instruction.kind, InstructionKind::Label { .. }) {
                pending = Some(instruction);
                break;
            }
            if let Some(msg) = block.label_error() {
                return Err(misplaced_label(ctx, cursor, msg, &instruction));
            }
            block.add_clause(instruction);
        }

        let Some(instruction) = pending else {
            // End of the body with an IF or WHEN whose THEN never arrived.
            if let Some((which, opener)) = cursor.take_expected_then() {
                let byte = cursor.peek().map_or(opener, |clause| clause.span.start);
                return Err(block.then_expected(which, opener, byte));
            }
            // Close out any finished branch, then everything opened must be
            // closed.
            while matches!(block.top().kind, Control::EndThen | Control::EndWhen) {
                block.pop();
                block.flush_control(None);
            }
            let top = block.top();
            if top.kind != Control::First {
                return Err(block.block_error(top, cursor.peek().is_none()));
            }
            block.pop();
            let body = block.finish(ctx.take_exprs());
            if let Some(required_level) = ctx.required_level {
                required_level.finish_body(|name| body.labels.contains_key(name));
            }
            return Ok(body);
        };

        // A THEN is not dispatched at all: the block translation builds it
        // itself inside the IF arm and goes straight back to the top of the
        // loop. That placement matters, because a THEN reaching the
        // SELECT-membership check below would be rejected as a non-WHEN inside
        // a SELECT: `select` / `when 1 = 1` / `then nop` / `end` is rc 0.
        if matches!(instruction.kind, InstructionKind::Then) {
            let (parent, is_when) = block
                .pending_then
                .take()
                .expect("a THEN instruction only exists where one was expected");
            let index = block.add_clause(instruction);
            let kind = if is_when {
                Control::WhenThen
            } else {
                Control::IfThen
            };
            block.push(kind, Some(index), Some(parent));
            continue;
        }

        let byte = instruction.clause_span.start;
        let opened = opens(&instruction.kind);
        let is_else = matches!(instruction.kind, InstructionKind::Else { .. });
        let is_when = matches!(
            instruction.kind,
            InstructionKind::When { .. } | InstructionKind::WhenCase { .. }
        );
        let is_end = matches!(instruction.kind, InstructionKind::End { .. });
        let is_catch = matches!(instruction.kind, InstructionKind::Catch(_));
        let is_finally = matches!(instruction.kind, InstructionKind::Finally { .. });
        let is_otherwise = matches!(instruction.kind, InstructionKind::Otherwise);
        let is_if = matches!(instruction.kind, InstructionKind::If { .. });
        let control = is_control(&instruction.kind);
        // Held rather than moved, because an ELSE is added further down: it takes
        // no part in step 1 below, so the checks between here and there see the
        // stack as it stood when the ELSE arrived.
        let mut held = Some(instruction);

        // Anything but an ELSE may have finished branches to close first. More
        // than one can be pending, which is why this loops.
        if !is_else {
            while matches!(block.top().kind, Control::EndThen | Control::EndWhen) {
                block.pop();
                block.flush_control(None);
            }
        }

        // An END cannot be the instruction of a pending THEN or ELSE
        // (`r[instr.if.syntax]`). The flush below would take it as that
        // instruction, so this is checked first.
        if is_end || is_catch || is_finally {
            let (then, else_) = if is_catch {
                (E10_9, E10_11)
            } else if is_finally {
                (E10_13, E10_14)
            } else {
                (E10_5, E10_6)
            };
            match block.top().kind {
                Control::IfThen | Control::WhenThen => {
                    return Err(ParseError::raise(then, byte, []));
                }
                Control::Else => return Err(ParseError::raise(else_, byte, [])),
                _ => {}
            }
        }

        // Found as the instruction arrives, ahead of the SELECT membership
        // check below: measured, a RETURN directly inside a SELECT inside a
        // FINALLY is 99.951, not 7.2.
        block.leaves_finally(held.as_ref().expect("held until consumed"))?;

        // A control instruction joins the chain at once. Anything else but an
        // ELSE goes through the control flush, which may close a branch first,
        // and an ELSE is added by its own arm below.
        let index = if is_else {
            None
        } else if control {
            Some(block.add_clause(held.take().expect("held until consumed")))
        } else {
            block.flush_control(held.take())
        };

        if is_catch || is_finally {
            block.add_handler(index.expect("the CATCH or FINALLY was just added"), byte)?;
            continue;
        }

        // Only WHEN, OTHERWISE and END may appear directly inside a SELECT. This
        // runs for an ELSE too, and gets there first: measured, `select` /
        // `else nop` / `end` is 7.2, while `select` / `when 1 = 1 then nop` /
        // `else nop` / `end` is 8.2, because the WHEN's branch end is on top by
        // then. The error is reported against the offending clause with the
        // SELECT's line as a substitution.
        let top = block.top();
        if top.kind.is_select() && !(is_when || is_otherwise || is_end) {
            return Err(block.error_line(E7_2, byte, top.index()));
        }

        if is_if || is_when {
            let index = index.expect("an IF or a WHEN was just added");
            block.pending_then = Some((index, is_when));
        }

        if is_when {
            // The WHEN joins the list of the SELECT on top.
            let frame = block.top();
            if !frame.kind.is_select() {
                // Anything else on top is a THEN that took this WHEN as its
                // instruction: the WHEN belongs to no SELECT
                // (`r[instr.select.syntax]`).
                return Err(ParseError::raise(E9_1, byte, []));
            }
            let when = index.expect("the WHEN was just added");
            match &mut block.instructions[frame.index()].kind {
                InstructionKind::Select { whens, .. } => whens.push(when),
                other => panic!("a SELECT frame stands for a SELECT, not {other:?}"),
            }
            continue;
        }

        if is_else {
            // Only a finished IF branch can take an ELSE. A finished WHEN branch
            // cannot, which is measured rather than assumed: `select` / `when 1
            // = 1 then nop` / `else nop` is
            // 8.2.
            if block.top().kind != Control::EndThen {
                return Err(ParseError::raise(E8_2, byte, []));
            }
            // No label may sit immediately in front of an ELSE. There is no
            // label name to hand here, so the string "ELSE" is substituted,
            // which is why the message reads `found "ELSE"`.
            if block.last_is_label() {
                return Err(ParseError::raise(E47_3, byte, [b"ELSE".to_vec()]));
            }
            let index = block.add_clause(held.take().expect("an ELSE is added here"));
            block.pop();
            block.push(Control::Else, Some(index), None);
            continue;
        }

        if is_otherwise {
            let frame = block.top();
            if !frame.kind.is_select() {
                return Err(ParseError::raise(E9_2, byte, []));
            }
            let otherwise = index.expect("the OTHERWISE was just added");
            match &mut block.instructions[frame.index()].kind {
                InstructionKind::Select {
                    otherwise: slot, ..
                } => *slot = Some(otherwise),
                other => panic!("a SELECT frame stands for a SELECT, not {other:?}"),
            }
            block.push(Control::Otherwise, Some(otherwise), Some(frame.index()));
            continue;
        }

        if is_end {
            let end = index.expect("the END was just added");
            block.match_end(end, byte)?;
            // The block that just closed may itself have been an IF's or a
            // WHEN's instruction, so any pending branch is flushed now.
            block.flush_control(None);
            continue;
        }

        if let Some(kind) = opened {
            let index = index.expect("a block instruction was just added");
            block.push(kind, Some(index), None);
        }
    }
}

#[cfg(test)]
mod tests;
