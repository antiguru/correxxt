//! Puts instructions together into blocks and branches.
//!
//! What is open is a stack, the innermost last: a block of DO, LOOP or SELECT, or a THEN or
//! an ELSE that waits for its instruction. An instruction that is complete may complete
//! those around it, and each of them leaves the stack once, so the time is in proportion to
//! the number of instructions however deep they are nested, and nothing recurses.
//!
//! Most targets of an instruction lead to whatever comes after something: the ELSE, WHEN,
//! END or any other instruction that is added next. [`Blocks::next_is_target`] holds those
//! until it is there. At the end of the body they stay `None`.

use correxxt_inventory::errors;
use rustc_hash::FxHashMap;

use crate::ast::{Handlers, Instruction, InstructionKind};
use crate::error::ParseError;
use crate::source::ProgramSource;
use crate::symbols::{SymbolId, SymbolTable};

/// What an IF and a WHEN differ in. Both are followed by a THEN.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Test {
    If,
    When,
}

/// Something that isn't complete.
#[derive(Copy, Clone, Debug)]
enum Open {
    /// An IF or a WHEN before its THEN.
    Condition {
        test: Test,
        at: usize,
    },
    /// A THEN before the end of its instruction. `at` is its IF or WHEN.
    Then {
        test: Test,
        at: usize,
    },
    /// An IF whose THEN has its instruction. An ELSE may follow, but not after a label
    /// (`labelled`).
    ElseOrEnd {
        labelled: bool,
    },
    /// An ELSE before the end of its instruction.
    Else {
        at: usize,
    },
    Block(Block),
}

/// An open block.
#[derive(Copy, Clone, Debug)]
struct Block {
    kind: BlockKind,
    /// Its DO, LOOP or SELECT.
    at: usize,
    /// What its END, a LEAVE and an ITERATE can call it (instr.do.label).
    name: Option<SymbolId>,
    part: Part,
    /// The innermost block outside of it whose FINALLY is open, as an index of the stack.
    outer_finally: Option<usize>,
    /// The innermost loop outside of it, as an index of the stack.
    outer_loop: Option<usize>,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum BlockKind {
    /// A DO that runs its instructions once.
    Simple,
    Loop,
    Select,
}

/// The part of a block that is being read.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Part {
    /// The instructions of a DO or LOOP, or the WHENs of a SELECT.
    First,
    /// What follows the OTHERWISE at this index.
    Otherwise(usize),
    Catch,
    /// What follows the FINALLY at this index.
    Finally(usize),
}

/// What an error at the end of a body is about.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Place {
    /// The last clause, with an IF, ELSE, OTHERWISE or FINALLY that stands before it in its
    /// line.
    Clause,
    /// The last clause alone.
    Instruction,
    /// What comes after the last clause.
    Next,
}

/// A target that the next instruction will be.
#[derive(Copy, Clone, Debug)]
enum Target {
    /// Where control goes when the condition of this IF or WHEN is false.
    False(usize),
    /// Where control goes after this WHEN and its SELECT.
    WhenExit(usize),
    /// Where control goes from a THEN branch when it comes to this ELSE.
    ThenExit(usize),
}

/// The instructions of a body, and what is still open among them.
pub(super) struct Blocks<'t> {
    source: &'t ProgramSource,
    pub(super) instructions: Vec<Instruction>,
    open: Vec<Open>,
    next_is_target: Vec<Target>,
    /// The innermost block whose FINALLY is open, as an index of the stack.
    finally: Option<usize>,
    /// The innermost loop, as an index of the stack.
    innermost_loop: Option<usize>,
    /// The blocks with a name that were opened in a FINALLY, by it, as indexes of the
    /// stack with the innermost last.
    named: FxHashMap<SymbolId, Vec<usize>>,
    /// The last FORWARD without CONTINUE.
    forward: Option<usize>,
}

impl<'t> Blocks<'t> {
    pub(super) fn new(source: &'t ProgramSource) -> Self {
        Blocks {
            source,
            instructions: Vec::new(),
            open: Vec::new(),
            next_is_target: Vec::new(),
            finally: None,
            innermost_loop: None,
            named: FxHashMap::default(),
            forward: None,
        }
    }

    /// The line of the text that holds the byte `at`, as a message names it.
    pub(super) fn line_at(&self, at: usize) -> Vec<u8> {
        let line = self.source.message_line(self.source.line_of(at));
        line.to_string().into_bytes()
    }

    /// The line of an instruction, as a message names it.
    fn line(&self, instruction: usize) -> Vec<u8> {
        self.line_at(self.instructions[instruction].clause_span.start)
    }

    /// Adds an instruction and answers its index. This says nothing about what it
    /// completes or opens.
    fn add(&mut self, instruction: Instruction) -> usize {
        let index = self.instructions.len();
        if !self.next_is_target.is_empty() {
            self.reach(index);
        }
        self.instructions.push(instruction);
        index
    }

    /// Makes `index` the target of all that wait for the next instruction.
    fn reach(&mut self, index: usize) {
        for target in self.next_is_target.drain(..) {
            let (Target::False(from) | Target::WhenExit(from) | Target::ThenExit(from)) = target;
            let slot = match (target, &mut self.instructions[from].kind) {
                (
                    Target::False(_),
                    InstructionKind::If { false_target, .. }
                    | InstructionKind::When { false_target, .. }
                    | InstructionKind::WhenCase { false_target, .. },
                ) => false_target,
                (
                    Target::WhenExit(_),
                    InstructionKind::When { exit, .. } | InstructionKind::WhenCase { exit, .. },
                ) => exit,
                (Target::ThenExit(_), InstructionKind::Else { then_exit }) => then_exit,
                _ => unreachable!("a target of the instruction that was added for it"),
            };
            *slot = Some(index);
        }
    }

    // Instructions that are no part of another one.

    /// Adds a whole instruction, such as SAY or an assignment.
    pub(super) fn instruction(&mut self, instruction: Instruction) -> Result<usize, ParseError> {
        self.start_instruction(&instruction)?;
        let index = self.add(instruction);
        self.complete();
        Ok(index)
    }

    /// Adds a DO or a LOOP, which opens a block. `is_loop` tells whether it is more than a
    /// simple group.
    pub(super) fn open_loop(
        &mut self,
        instruction: Instruction,
        is_loop: bool,
        label: Option<SymbolId>,
    ) -> Result<(), ParseError> {
        let kind = if is_loop {
            BlockKind::Loop
        } else {
            BlockKind::Simple
        };
        self.open_block(instruction, kind, label)
    }

    /// Adds a SELECT, which opens a block.
    pub(super) fn open_select(
        &mut self,
        instruction: Instruction,
        label: Option<SymbolId>,
    ) -> Result<(), ParseError> {
        self.open_block(instruction, BlockKind::Select, label)
    }

    fn open_block(
        &mut self,
        instruction: Instruction,
        kind: BlockKind,
        name: Option<SymbolId>,
    ) -> Result<(), ParseError> {
        self.start_instruction(&instruction)?;
        let at = self.add(instruction);
        let place = self.open.len();
        self.open.push(Open::Block(Block {
            kind,
            at,
            name,
            part: Part::First,
            outer_finally: self.finally,
            outer_loop: self.innermost_loop,
        }));
        if kind == BlockKind::Loop {
            self.innermost_loop = Some(place);
        }
        if let Some(name) = name
            && self.finally.is_some()
        {
            self.named.entry(name).or_default().push(place);
        }
        Ok(())
    }

    /// Adds an IF, which waits for its THEN.
    pub(super) fn open_if(&mut self, instruction: Instruction) -> Result<(), ParseError> {
        self.start_instruction(&instruction)?;
        let at = self.add(instruction);
        self.open.push(Open::Condition { test: Test::If, at });
        Ok(())
    }

    /// Checks that `instruction` may stand where it comes: anywhere but among the WHENs of
    /// a SELECT (instr.select.body).
    fn start_instruction(&mut self, instruction: &Instruction) -> Result<(), ParseError> {
        self.end_ifs();
        match self.open.last() {
            Some(Open::Block(block)) if block.takes_whens() => Err(ParseError::raise(
                errors::E7_2,
                instruction.clause_span.start,
                [self.line(block.at)],
            )),
            _ => Ok(()),
        }
    }

    /// Notes that the instruction that is innermost is complete, and with it each THEN and
    /// ELSE that ends with it.
    fn complete(&mut self) {
        while let Some(&open) = self.open.last() {
            match open {
                Open::Then { test: Test::If, at } => {
                    self.open.pop();
                    self.open.push(Open::ElseOrEnd { labelled: false });
                    self.next_is_target.push(Target::False(at));
                    return;
                }
                Open::Then {
                    test: Test::When,
                    at,
                } => {
                    self.open.pop();
                    self.next_is_target.push(Target::False(at));
                    return;
                }
                Open::Else { at } => {
                    self.open.pop();
                    self.next_is_target.push(Target::ThenExit(at));
                }
                Open::Condition { .. } | Open::ElseOrEnd { .. } | Open::Block(_) => return,
            }
        }
    }

    /// Ends each IF that only an ELSE could go on with, when something else comes
    /// (instr.if.else).
    fn end_ifs(&mut self) {
        while let Some(Open::ElseOrEnd { .. }) = self.open.last() {
            self.open.pop();
            self.complete();
        }
    }

    // Labels.

    /// Adds a label, which `value` stands for in a message.
    ///
    /// A label may stand outside of blocks. In a block or a branch it may only come right
    /// after the instruction of the THEN of an IF, where an ELSE could come too
    /// (lex.clauses.label).
    pub(super) fn label(
        &mut self,
        instruction: Instruction,
        value: impl FnOnce() -> Vec<u8>,
    ) -> Result<usize, ParseError> {
        let message = match self.open.last() {
            None | Some(Open::ElseOrEnd { .. }) => None,
            Some(Open::Then { test: Test::If, .. } | Open::Else { .. }) => Some(errors::E47_3),
            Some(Open::Then {
                test: Test::When, ..
            }) => Some(errors::E47_4),
            Some(Open::Block(block)) => match (block.kind, block.part) {
                (BlockKind::Select, Part::First | Part::Otherwise(_)) => Some(errors::E47_4),
                _ => Some(errors::E47_2),
            },
            Some(Open::Condition { .. }) => unreachable!("a THEN has come"),
        };
        if let Some(message) = message {
            let at = instruction.clause_span.start;
            return Err(ParseError::raise(message, at, [value()]));
        }
        if let Some(Open::ElseOrEnd { labelled }) = self.open.last_mut() {
            *labelled = true;
        }
        Ok(self.add(instruction))
    }

    // The parts of IF and SELECT.

    /// The error for whatever comes in place of the THEN that is due, and `None` when none
    /// is due (instr.if.syntax, instr.select.syntax).
    pub(super) fn missing_then(&self, byte: usize) -> Option<ParseError> {
        let Some(&Open::Condition { test, at }) = self.open.last() else {
            return None;
        };
        let message = match test {
            Test::If => errors::E18_1,
            Test::When => errors::E18_2,
        };
        Some(ParseError::raise(message, byte, [self.line(at)]))
    }

    /// Whether a THEN is due.
    pub(super) fn awaits_then(&self) -> bool {
        matches!(self.open.last(), Some(Open::Condition { .. }))
    }

    /// Adds a THEN.
    pub(super) fn then(&mut self, instruction: Instruction) -> Result<(), ParseError> {
        let Some(&Open::Condition { test, at }) = self.open.last() else {
            let byte = instruction.clause_span.start;
            return Err(ParseError::raise(errors::E8_1, byte, []));
        };
        self.add(instruction);
        self.open.pop();
        self.open.push(Open::Then { test, at });
        Ok(())
    }

    /// Adds an ELSE, which belongs to the innermost IF that has none (instr.if.else).
    pub(super) fn else_(&mut self, instruction: Instruction) -> Result<(), ParseError> {
        let byte = instruction.clause_span.start;
        match self.open.last() {
            Some(Open::ElseOrEnd { labelled: false }) => {
                let at = self.add(instruction);
                self.open.pop();
                self.open.push(Open::Else { at });
                Ok(())
            }
            Some(Open::ElseOrEnd { labelled: true }) => {
                Err(ParseError::raise(errors::E47_3, byte, [b"ELSE".to_vec()]))
            }
            Some(Open::Block(block)) if block.takes_whens() && self.whens(block.at).is_empty() => {
                Err(ParseError::raise(errors::E7_2, byte, [self.line(block.at)]))
            }
            _ => Err(ParseError::raise(errors::E8_2, byte, [])),
        }
    }

    /// The SELECT that a WHEN or an OTHERWISE belongs to here. `None` when there is none.
    pub(super) fn select(&mut self) -> Option<usize> {
        self.end_ifs();
        match self.open.last() {
            Some(Open::Block(block)) if block.takes_whens() => Some(block.at),
            _ => None,
        }
    }

    /// Adds a WHEN to `select`, which [`select`](Self::select) answered.
    pub(super) fn open_when(&mut self, select: usize, instruction: Instruction) {
        let at = self.add(instruction);
        let InstructionKind::Select { whens, .. } = &mut self.instructions[select].kind else {
            unreachable!("a WHEN belongs to a SELECT");
        };
        whens.push(at);
        self.open.push(Open::Condition {
            test: Test::When,
            at,
        });
    }

    /// Whether `select` is a SELECT CASE.
    pub(super) fn has_case(&self, select: usize) -> bool {
        matches!(
            self.instructions[select].kind,
            InstructionKind::Select { case: Some(_), .. }
        )
    }

    fn whens(&self, select: usize) -> &[usize] {
        match &self.instructions[select].kind {
            InstructionKind::Select { whens, .. } => whens,
            _ => &[],
        }
    }

    /// Adds an OTHERWISE (instr.select.otherwise).
    pub(super) fn otherwise(&mut self, instruction: Instruction) -> Result<(), ParseError> {
        let Some(select) = self.select() else {
            let byte = instruction.clause_span.start;
            return Err(ParseError::raise(errors::E9_2, byte, []));
        };
        let at = self.add(instruction);
        let InstructionKind::Select { otherwise, .. } = &mut self.instructions[select].kind else {
            unreachable!("an OTHERWISE belongs to a SELECT");
        };
        *otherwise = Some(at);
        self.enter(Part::Otherwise(at));
        Ok(())
    }

    /// Goes on to another part of the block that is innermost.
    fn enter(&mut self, part: Part) {
        let Some(Open::Block(block)) = self.open.last_mut() else {
            unreachable!("a part belongs to a block");
        };
        block.part = part;
    }

    // The handlers and the end of a block.

    /// Adds a CATCH (instr.catch.form).
    pub(super) fn catch(&mut self, mut instruction: Instruction) -> Result<(), ParseError> {
        let block = self.block_for_handler(
            instruction.clause_span.start,
            [errors::E10_8, errors::E10_9, errors::E10_11],
        )?;
        if let InstructionKind::Catch(catch) = &mut instruction.kind {
            catch.block = Some(block);
        }
        let at = self.add(instruction);
        self.handlers(block).catches.push(at);
        self.enter(Part::Catch);
        Ok(())
    }

    /// Adds a FINALLY (instr.finally.form).
    pub(super) fn finally(&mut self, mut instruction: Instruction) -> Result<(), ParseError> {
        let byte = instruction.clause_span.start;
        let block =
            self.block_for_handler(byte, [errors::E10_12, errors::E10_13, errors::E10_14])?;
        // instr.finally.forward
        if let Some(forward) = self.forward.filter(|&forward| forward > block) {
            return Err(ParseError::raise(
                errors::E99_952,
                byte,
                [self.line(forward)],
            ));
        }
        instruction.kind = InstructionKind::Finally { block: Some(block) };
        let at = self.add(instruction);
        self.handlers(block).finally = Some(at);
        self.enter(Part::Finally(at));
        self.finally = Some(self.open.len() - 1);
        Ok(())
    }

    /// The block that a CATCH or a FINALLY at `byte` belongs to. The errors are those for
    /// one outside of a block, one after a THEN and one after an ELSE.
    fn block_for_handler(
        &mut self,
        byte: usize,
        [no_block, after_then, after_else]: [errors::Msg<0>; 3],
    ) -> Result<usize, ParseError> {
        self.end_ifs();
        let message = match self.open.last() {
            None => no_block,
            Some(Open::Then { .. }) => after_then,
            Some(Open::Else { .. }) => after_else,
            Some(Open::Block(block)) => {
                return match block.part {
                    Part::Finally(at) => {
                        Err(ParseError::raise(errors::E10_15, byte, [self.line(at)]))
                    }
                    _ => Ok(block.at),
                };
            }
            Some(Open::Condition { .. } | Open::ElseOrEnd { .. }) => {
                unreachable!("a THEN has come, and the IFs are over")
            }
        };
        Err(ParseError::raise(message, byte, []))
    }

    fn handlers(&mut self, block: usize) -> &mut Handlers {
        let handlers = match &mut self.instructions[block].kind {
            InstructionKind::Do(header) | InstructionKind::Loop(header) => &mut header.handlers,
            InstructionKind::Select { handlers, .. } => handlers,
            _ => unreachable!("only a block has handlers"),
        };
        handlers.get_or_insert_default()
    }

    /// Adds an END, whose name is `name` (instr.do.end, instr.select.label). `echo` gives an
    /// error the part of the text that the report shows, for a clause that is shown without
    /// what stands before it.
    pub(super) fn end(
        &mut self,
        mut instruction: Instruction,
        name: Option<SymbolId>,
        symbols: &SymbolTable,
        echo: impl Fn(ParseError, usize) -> ParseError,
    ) -> Result<(), ParseError> {
        self.end_ifs();
        let byte = instruction.clause_span.start;
        let block = match self.open.last() {
            Some(Open::Block(block)) => *block,
            Some(Open::Then { .. }) => return Err(ParseError::raise(errors::E10_5, byte, [])),
            Some(Open::Else { .. }) => return Err(ParseError::raise(errors::E10_6, byte, [])),
            _ => return Err(ParseError::raise(errors::E10_1, byte, [])),
        };
        let is_select = block.kind == BlockKind::Select;
        if let Some(name) = name
            && block.name != Some(name)
        {
            let shown = |name| symbols.name(name).as_bytes().to_vec();
            let line = self.line(block.at);
            let error = match block.name {
                Some(expected) => {
                    let message = if is_select {
                        errors::E10_4
                    } else {
                        errors::E10_2
                    };
                    ParseError::raise(message, byte, [shown(name), shown(expected), line])
                }
                None => {
                    let message = if is_select {
                        errors::E10_7
                    } else {
                        errors::E10_3
                    };
                    ParseError::raise(message, byte, [shown(name), line])
                }
            };
            return Err(echo(error, byte));
        }
        if is_select && self.whens(block.at).is_empty() {
            let select = self.instructions[block.at].clause_span.start;
            let error = ParseError::raise(errors::E7_1, select, [self.line(block.at)]);
            return Err(echo(error, select));
        }
        instruction.kind = InstructionKind::End {
            name,
            block: Some(block.at),
        };
        let at = self.add(instruction);
        match &mut self.instructions[block.at].kind {
            InstructionKind::Do(header) | InstructionKind::Loop(header) => header.end = Some(at),
            InstructionKind::Select { end, whens, .. } => {
                *end = Some(at);
                let exits = whens.iter().copied().map(Target::WhenExit);
                self.next_is_target.extend(exits);
            }
            _ => unreachable!("an END closes a block"),
        }
        self.close(&block);
        self.complete();
        Ok(())
    }

    /// Takes `block`, the innermost one, from the stack.
    fn close(&mut self, block: &Block) {
        self.open.pop();
        self.finally = block.outer_finally;
        self.innermost_loop = block.outer_loop;
        if let Some(name) = block.name
            && self.finally.is_some()
        {
            self.named.get_mut(&name).and_then(Vec::pop);
        }
    }

    // What a FINALLY and its block may hold.

    /// The error for an instruction that would leave the FINALLY that it stands in
    /// (instr.finally.static), and `None` outside of any.
    pub(super) fn leaves_finally(&self, keyword: &str, byte: usize) -> Option<ParseError> {
        let Some(Open::Block(Block {
            part: Part::Finally(at),
            ..
        })) = self.finally.map(|place| self.open[place])
        else {
            return None;
        };
        Some(ParseError::raise(
            errors::E99_951,
            byte,
            [keyword.into(), self.line(at)],
        ))
    }

    /// Whether the block that a LEAVE or an ITERATE selects lies outside of the innermost
    /// FINALLY around it, or is none at all (instr.finally.static).
    pub(super) fn selects_outside(&self, name: Option<SymbolId>) -> bool {
        let selected = match name {
            None => self.innermost_loop,
            Some(name) => self
                .named
                .get(&name)
                .and_then(|places| places.last())
                .copied(),
        };
        // `None` is less than any place, and no FINALLY is nothing to be outside of.
        self.finally.is_some() && selected <= self.finally
    }

    /// Notes that the last instruction is a FORWARD without CONTINUE, which the FINALLY of a
    /// block around it refuses (instr.finally.forward).
    pub(super) fn note_forward(&mut self) {
        self.forward = self.instructions.len().checked_sub(1);
    }

    // The end of the body.

    /// Checks that nothing is open where the body ends. `byte` is where the last clause of
    /// it starts, and `next` the directive that ends it.
    ///
    /// `Err` holds the error, and what it is about (instr.trace.text.error).
    pub(super) fn finish(
        &mut self,
        byte: usize,
        next: Option<usize>,
    ) -> Result<(), (ParseError, Place)> {
        // instr.if.syntax: a directive comes in place of the THEN like any other clause.
        if let Some(error) = self.missing_then(next.unwrap_or(byte)) {
            let place = if next.is_some() {
                Place::Next
            } else {
                Place::Clause
            };
            return Err((error, place));
        }
        // The last instruction may complete an IF that is the instruction of another
        // branch.
        let in_branch = matches!(
            self.open.as_slice(),
            [
                ..,
                Open::Then { .. } | Open::Else { .. },
                Open::ElseOrEnd { .. }
            ]
        );
        self.end_ifs();
        let place = match self.open.last() {
            None => return Ok(()),
            Some(Open::Block(_)) if in_branch => Place::Next,
            Some(Open::Block(_)) => Place::Instruction,
            Some(_) => Place::Clause,
        };
        let (message, line) = match self.open.last() {
            Some(&Open::Then { at, .. }) => {
                // The THEN itself is the last instruction.
                let at = if next.is_some() {
                    self.instructions.len() - 1
                } else {
                    at
                };
                (errors::E14_3, at)
            }
            Some(&Open::Else { at }) => (errors::E14_4, at),
            Some(Open::Block(block)) => match (block.kind, block.part) {
                (BlockKind::Simple, _) => (errors::E14_1, block.at),
                (BlockKind::Loop, _) => (errors::E14_5, block.at),
                (BlockKind::Select, Part::Otherwise(at)) => (errors::E14_901, at),
                (BlockKind::Select, _) => (errors::E14_2, block.at),
            },
            None | Some(Open::Condition { .. } | Open::ElseOrEnd { .. }) => {
                unreachable!("something is open, a THEN has come, and the IFs are over")
            }
        };
        Err((ParseError::raise(message, byte, [self.line(line)]), place))
    }
}

impl Block {
    /// Whether it is a SELECT before its OTHERWISE and its handlers, where only a WHEN and
    /// what ends the WHENs may stand.
    fn takes_whens(&self) -> bool {
        self.kind == BlockKind::Select && self.part == Part::First
    }
}
