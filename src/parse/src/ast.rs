//! The nodes of instructions and directives. An instruction names its expressions by
//! their [`ExprId`] in the `Exprs` of the body that holds it.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::exprs::{Bounds, ExprId, ExprRef, Exprs, Inconsistent, NodeKind};
use crate::symbols::SymbolId;
use correxxt_forks::{Mutex, Order};

/// The prefix operators.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum PrefixOp {
    Plus,
    Minus,
    Not,
}

impl PrefixOp {
    /// The canonical source spelling, which is what a `>P>` trace line carries
    /// as its tag.
    pub fn spelling(self) -> &'static str {
        match self {
            PrefixOp::Plus => "+",
            PrefixOp::Minus => "-",
            PrefixOp::Not => "\\",
        }
    }
}

/// One tail element of a compound variable, borrowed from the interned name.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Tail<'a> {
    /// A piece that is empty or starts with a digit, so it can never be a
    /// variable name and stands for itself.
    Constant(&'a str),
    /// Anything else: a simple variable whose value supplies this piece.
    Variable(&'a str),
}

/// Splits a compound variable's name into its stem and its tail pieces.
pub fn compound_parts(name: &str) -> (&str, Vec<Tail<'_>>) {
    let dot = name
        .find('.')
        .expect("a compound symbol holds at least one period");
    let (stem, rest) = name.split_at(dot + 1);
    let tails = rest
        .split('.')
        .map(|piece| {
            if piece.is_empty() || piece.starts_with(|c: char| c.is_ascii_digit()) {
                Tail::Constant(piece)
            } else {
                Tail::Variable(piece)
            }
        })
        .collect();
    (stem, tails)
}

/// One code body: its instructions and its labels.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CodeBody {
    /// In the order of the text. A target of an instruction is an index here, and
    /// control goes from each instruction to the next one unless a target says
    /// otherwise.
    pub instructions: Vec<Instruction>,
    /// The index of the label instruction for each name: in upper case for a
    /// symbol, as written for a string, which can hold any byte. Of two labels with
    /// one name the first one counts.
    pub labels: BTreeMap<Box<[u8]>, usize>,
    /// The expressions of every instruction above, each subtree a contiguous
    /// range in evaluation order.
    pub exprs: Exprs,
}

impl CodeBody {
    /// The view of `expr`, an expression slot of one of this body's
    /// instructions.
    pub fn expr(&self, expr: ExprId) -> ExprRef<'_> {
        self.exprs.get(expr)
    }

    /// Checks the arena's invariants against the roots of every
    /// instruction's expression slots, with `bounds` what the nodes index
    /// outside the arena.
    ///
    /// # Errors
    ///
    /// The first instruction the parser never builds
    /// ([`Inconsistent::UnparsedInstruction`]), else the first invariant
    /// found broken, as [`Exprs::check`] reports it.
    pub fn check(&self, bounds: Bounds) -> Result<(), Inconsistent> {
        let mut roots = Vec::new();
        for (index, instruction) in self.instructions.iter().enumerate() {
            if !instruction.kind.is_parsed_shape(&self.exprs) || !self.lists_its_own_whens(index) {
                return Err(Inconsistent::UnparsedInstruction { instruction: index });
            }
            instruction.kind.for_each_root(&mut |root| roots.push(root));
        }
        self.exprs.check(bounds, roots)
    }

    /// Whether the instruction at `index`, where it is a `SELECT`, lists only
    /// `WHEN`s of its own class, as the parser builds them: a plain `WHEN` for
    /// a plain `SELECT` and a `WHEN CASE` for a `SELECT CASE`
    /// (`r[instr.select.case]`). The compiler compiles each listed `WHEN` by
    /// its kind against its `SELECT`'s `CASE` value, so a `WHEN` of the other
    /// class, or an instruction that is no `WHEN`, has no meaning there.
    fn lists_its_own_whens(&self, index: usize) -> bool {
        let Some(InstructionKind::Select { case, whens, .. }) = self
            .instructions
            .get(index)
            .map(|instruction| &instruction.kind)
        else {
            return true;
        };
        whens.iter().all(|&when| {
            match self
                .instructions
                .get(when)
                .map(|instruction| &instruction.kind)
            {
                Some(InstructionKind::When { .. }) => case.is_none(),
                Some(InstructionKind::WhenCase { .. }) => case.is_some(),
                _ => false,
            }
        })
    }
}

/// A directive's code body. A program read from an image (see
/// [`crate::program_from_static_image`]) holds each one still encoded until
/// it is first read; reading it then decodes it, once. Every other body is
/// built decoded. Either way it reads as the [`CodeBody`] it is.
pub struct Body {
    decoded: std::sync::OnceLock<CodeBody>,
    /// The body's image, while it may not have been decoded yet.
    encoded: Option<&'static [u8]>,
}

/// The lock that every [`Body`] is decoded under. One that another thread was
/// decoding as the process forked would stay half decoded in the child.
static DECODING: Mutex<()> = Mutex::new(Order::Decoding, ());

impl Body {
    /// A body that is already decoded.
    pub fn new(code: CodeBody) -> Self {
        Body {
            decoded: std::sync::OnceLock::from(code),
            encoded: None,
        }
    }

    /// A body to decode from `encoded` when it is first read.
    pub(crate) fn encoded(encoded: &'static [u8]) -> Self {
        Body {
            decoded: std::sync::OnceLock::default(),
            encoded: Some(encoded),
        }
    }

    /// Whether the body has been decoded.
    pub fn is_decoded(&self) -> bool {
        self.decoded.get().is_some()
    }
}

impl Default for Body {
    fn default() -> Self {
        Body::new(CodeBody::default())
    }
}

impl std::ops::Deref for Body {
    type Target = CodeBody;

    #[inline]
    fn deref(&self) -> &CodeBody {
        match self.decoded.get() {
            Some(decoded) => decoded,
            None => self.decode(),
        }
    }
}

impl Body {
    /// The body of an image that nothing has read before.
    #[cold]
    #[inline(never)]
    fn decode(&self) -> &CodeBody {
        let _decoding = DECODING.lock();
        self.decoded.get_or_init(|| {
            let encoded = self.encoded.expect("a body is decoded or holds its image");
            crate::image::decode_body(encoded, None)
                .expect("a body image the program's image check accepted decodes")
        })
    }
}

impl std::ops::DerefMut for Body {
    fn deref_mut(&mut self) -> &mut CodeBody {
        let _ = std::ops::Deref::deref(self);
        self.decoded.get_mut().expect("decoded just now")
    }
}

impl Clone for Body {
    fn clone(&self) -> Self {
        Body::new(CodeBody::clone(self))
    }
}

impl PartialEq for Body {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Body {}

impl std::fmt::Debug for Body {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        CodeBody::fmt(self, f)
    }
}

/// One instruction, and the clause `TRACE` prints for it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Instruction {
    pub kind: InstructionKind,
    /// Byte range in the retained source: the clause this instruction was
    /// built from, which is what `TRACE` echoes on its `*-*` line.
    pub clause_span: Range<usize>,
}

/// What an instruction is: one that starts with a keyword, or one of the four
/// clauses that don't.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InstructionKind {
    // Clauses that start with no keyword.
    /// `name = expr`, and also `name (op)= expr`, whose right-hand side is
    /// already the expanded `name op expr`, its read of `name` a node of its
    /// own before the value's.
    Assignment {
        target: ExprId,
        value: ExprId,
    },
    /// `name:`, and also `"name":`. The clause ends at the colon.
    Label {
        name: Box<[u8]>,
    },
    /// A standalone message send, `q~append(1)`, and the message-assignment
    /// forms `q[1] = 2` and `q[1] += 2`.
    Message {
        term: ExprId,
        /// The right-hand side when this is an assignment form. For the
        /// `(op)=` spelling this is already the expanded `term op expr`, over
        /// a copy of the term pushed before the value.
        value: Option<ExprId>,
    },
    /// Anything else: a clause that is an expression is a command, dispatched
    /// through the current `ADDRESS`.
    Command {
        expression: Option<ExprId>,
    },

    // Blocks and branches.
    Do(Box<Loop>),
    Loop(Box<Loop>),
    If {
        condition: ExprId,
        /// Where control goes when `condition` is false: the `ELSE` when there
        /// is one, otherwise the instruction after the `THEN` branch. `None` is
        /// the end of this body.
        false_target: Option<usize>,
    },
    Then,
    Else {
        /// Where control goes when the `THEN` branch finished, which is the
        /// instruction after the `ELSE` branch. `None` is the end of this body.
        then_exit: Option<usize>,
    },
    Select {
        label: Option<SymbolId>,
        /// The value of `SELECT CASE expr`.
        case: Option<ExprId>,
        /// The `WHEN` instructions this `SELECT` collected, in source order.
        whens: Vec<usize>,
        otherwise: Option<usize>,
        /// The `END` that closes this `SELECT`.
        end: Option<usize>,
        /// The CATCH and FINALLY clauses at the end of the block, if any.
        handlers: Option<Box<Handlers>>,
    },
    When {
        condition: ExprId,
        /// Where control goes when `condition` is false: the next `WHEN`, the
        /// `OTHERWISE`, or the enclosing `SELECT`'s `END`.
        false_target: Option<usize>,
        /// Where control goes when this `WHEN`'s branch finished, which is the
        /// instruction after the enclosing `SELECT`'s `END`, because one true
        /// `WHEN` ends the whole `SELECT`. `None` is the end of this body.
        exit: Option<usize>,
    },
    /// A `WHEN` of a `SELECT CASE`, whose expressions are values to compare.
    WhenCase {
        /// At least one, and none may be omitted: an empty element is 35.934.
        values: Vec<ExprId>,
        false_target: Option<usize>,
        exit: Option<usize>,
    },
    Otherwise,
    Catch(Box<Catch>),
    Finally {
        /// The opening instruction. Set when the parser assembles the block.
        block: Option<usize>,
    },
    Leave {
        name: Option<SymbolId>,
    },
    Iterate {
        name: Option<SymbolId>,
    },
    End {
        name: Option<SymbolId>,
        /// The `DO`, `LOOP` or `SELECT` that this `END` closes. Set when the parser
        /// assembles the block.
        block: Option<usize>,
    },

    // Variables and data.
    Drop {
        variables: Vec<VariableRef>,
    },
    Expose {
        variables: Vec<VariableRef>,
    },
    Parse(Box<Parse>),
    Arg(Box<Parse>),
    Pull(Box<Parse>),
    Push {
        expression: Option<ExprId>,
    },
    Queue {
        expression: Option<ExprId>,
    },
    Say {
        expression: Option<ExprId>,
    },

    // Routines and conditions.
    Call(Box<Call>),
    Return {
        expression: Option<ExprId>,
    },
    Procedure {
        variables: Vec<VariableRef>,
    },
    Signal(Box<Signal>),
    Exit {
        expression: Option<ExprId>,
    },
    Interpret {
        expression: ExprId,
    },
    Guard(Box<Guard>),
    Reply {
        expression: Option<ExprId>,
    },
    Forward(Box<Forward>),
    Raise(Box<Raise>),
    /// `THROW`, whose operands are RAISE's without RETURN and EXIT: its
    /// `result` is always `None`.
    Throw(Box<Raise>),
    Use(Box<Use>),

    // Settings.
    Numeric {
        setting: NumericSetting,
        expression: Option<ExprId>,
    },
    Address(Box<Address>),
    Trace(Trace),
    Options {
        expression: ExprId,
    },

    Nop,
}

impl InstructionKind {
    /// The keyword that the instruction starts with, if it starts with one.
    pub fn keyword(&self) -> Option<&'static str> {
        Some(match self {
            InstructionKind::Assignment { .. }
            | InstructionKind::Label { .. }
            | InstructionKind::Message { .. }
            | InstructionKind::Command { .. } => return None,
            InstructionKind::Do(_) => "DO",
            InstructionKind::Loop(_) => "LOOP",
            InstructionKind::If { .. } => "IF",
            InstructionKind::Then => "THEN",
            InstructionKind::Else { .. } => "ELSE",
            InstructionKind::Select { .. } => "SELECT",
            InstructionKind::When { .. } | InstructionKind::WhenCase { .. } => "WHEN",
            InstructionKind::Otherwise => "OTHERWISE",
            InstructionKind::Catch(_) => "CATCH",
            InstructionKind::Finally { .. } => "FINALLY",
            InstructionKind::Leave { .. } => "LEAVE",
            InstructionKind::Iterate { .. } => "ITERATE",
            InstructionKind::End { .. } => "END",
            InstructionKind::Drop { .. } => "DROP",
            InstructionKind::Expose { .. } => "EXPOSE",
            InstructionKind::Parse(_) => "PARSE",
            InstructionKind::Arg(_) => "ARG",
            InstructionKind::Pull(_) => "PULL",
            InstructionKind::Push { .. } => "PUSH",
            InstructionKind::Queue { .. } => "QUEUE",
            InstructionKind::Say { .. } => "SAY",
            InstructionKind::Call(_) => "CALL",
            InstructionKind::Return { .. } => "RETURN",
            InstructionKind::Procedure { .. } => "PROCEDURE",
            InstructionKind::Signal(_) => "SIGNAL",
            InstructionKind::Exit { .. } => "EXIT",
            InstructionKind::Interpret { .. } => "INTERPRET",
            InstructionKind::Guard(_) => "GUARD",
            InstructionKind::Reply { .. } => "REPLY",
            InstructionKind::Forward(_) => "FORWARD",
            InstructionKind::Raise(_) => "RAISE",
            InstructionKind::Throw(_) => "THROW",
            InstructionKind::Use(_) => "USE",
            InstructionKind::Numeric { .. } => "NUMERIC",
            InstructionKind::Address(_) => "ADDRESS",
            InstructionKind::Trace(_) => "TRACE",
            InstructionKind::Options { .. } => "OPTIONS",
            InstructionKind::Nop => "NOP",
        })
    }
}

impl InstructionKind {
    /// Whether the instruction's parts agree as the parser builds them,
    /// where the compiler relies on more than the arena check: a message
    /// instruction's term, which is a message node (`r[instr.message.clause]`), a
    /// `WHEN CASE`'s values, of which there is at least one
    /// (`r[instr.select.case.syntax]`),
    /// and an `ADDRESS` that issues a command, whose environment is a name
    /// and never a computed one (`r[instr.address.command]`). Every other
    /// instruction answers true.
    fn is_parsed_shape(&self, exprs: &Exprs) -> bool {
        match self {
            // A term outside the arena is the arena check's to report.
            InstructionKind::Message { term, .. } => {
                term.index() >= exprs.len()
                    || matches!(exprs.node(*term).kind(), NodeKind::Message { .. })
            }
            InstructionKind::WhenCase { values, .. } => !values.is_empty(),
            InstructionKind::Address(address) => {
                address.dynamic.is_none() || address.command.is_none()
            }
            _ => true,
        }
    }

    /// Calls `f` on the root of each expression slot the instruction holds,
    /// skipping the slots left empty and the omitted positions of a list.
    /// The slots come in the order the fields are declared.
    pub fn for_each_root(&self, f: &mut impl FnMut(ExprId)) {
        let opt = |slot: &Option<ExprId>, f: &mut dyn FnMut(ExprId)| {
            if let Some(expr) = *slot {
                f(expr);
            }
        };
        match self {
            InstructionKind::Assignment { target, value } => {
                f(*target);
                f(*value);
            }
            InstructionKind::Message { term, value } => {
                f(*term);
                opt(value, f);
            }
            InstructionKind::Command { expression }
            | InstructionKind::Push { expression }
            | InstructionKind::Queue { expression }
            | InstructionKind::Say { expression }
            | InstructionKind::Return { expression }
            | InstructionKind::Exit { expression }
            | InstructionKind::Reply { expression }
            | InstructionKind::Numeric { expression, .. } => opt(expression, f),
            InstructionKind::Do(header) | InstructionKind::Loop(header) => header.for_each_root(f),
            InstructionKind::If { condition, .. } | InstructionKind::When { condition, .. } => {
                f(*condition)
            }
            InstructionKind::WhenCase { values, .. } => values.iter().copied().for_each(&mut *f),
            InstructionKind::Select { case, .. } => opt(case, f),
            InstructionKind::Catch(catch) => opt(&catch.variable, f),
            InstructionKind::Label { .. }
            | InstructionKind::Then
            | InstructionKind::Else { .. }
            | InstructionKind::Otherwise
            | InstructionKind::Finally { .. }
            | InstructionKind::Leave { .. }
            | InstructionKind::Iterate { .. }
            | InstructionKind::End { .. }
            | InstructionKind::Drop { .. }
            | InstructionKind::Expose { .. }
            | InstructionKind::Procedure { .. }
            | InstructionKind::Nop => {}
            InstructionKind::Parse(parse)
            | InstructionKind::Arg(parse)
            | InstructionKind::Pull(parse) => parse.for_each_root(f),
            InstructionKind::Call(call) => match &**call {
                Call::Named { args, .. } | Call::Qualified { args, .. } => {
                    args.iter().flatten().copied().for_each(&mut *f)
                }
                Call::Dynamic { target, args } => {
                    f(*target);
                    args.iter().flatten().copied().for_each(&mut *f);
                }
                Call::Trap(_) => {}
            },
            InstructionKind::Signal(signal) => match &**signal {
                Signal::Value(expr) => f(*expr),
                Signal::Label(_) | Signal::Trap(_) => {}
            },
            InstructionKind::Interpret { expression } | InstructionKind::Options { expression } => {
                f(*expression)
            }
            InstructionKind::Guard(guard) => opt(&guard.condition, f),
            InstructionKind::Forward(forward) => {
                let Forward {
                    to,
                    message,
                    class,
                    arguments,
                    array,
                    continue_: _,
                } = &**forward;
                for slot in [to, message, class, arguments] {
                    opt(slot, f);
                }
                array.iter().flatten().flatten().copied().for_each(&mut *f);
            }
            InstructionKind::Raise(raise) | InstructionKind::Throw(raise) => {
                let Raise {
                    condition: _,
                    propagate: _,
                    rc,
                    description,
                    additional,
                    array,
                    result,
                } = &**raise;
                for slot in [rc, description, additional] {
                    opt(slot, f);
                }
                array.iter().flatten().flatten().copied().for_each(&mut *f);
                if let Some(result) = result {
                    opt(&result.value, f);
                }
            }
            InstructionKind::Use(using) => match &**using {
                Use::Arg { targets, .. } => {
                    for target in targets.iter().flatten() {
                        f(target.target);
                        opt(&target.default, f);
                    }
                }
                Use::Local { .. } => {}
            },
            InstructionKind::Address(address) => {
                opt(&address.dynamic, f);
                opt(&address.command, f);
                if let Some(io) = &address.io {
                    for redirection in [&io.input, &io.output, &io.error] {
                        match redirection {
                            Redirection::Stream(expr) | Redirection::Using(expr) => f(*expr),
                            Redirection::Default | Redirection::Normal | Redirection::Stem(_) => {}
                        }
                    }
                }
            }
            InstructionKind::Trace(Trace::Value(expr)) => f(*expr),
            InstructionKind::Trace(Trace::Default | Trace::Setting(_) | Trace::Skip(_)) => {}
        }
    }
}

/// Where the CATCH and FINALLY clauses of a DO, LOOP or SELECT block stand
/// (`r[instr.finally.form]`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Handlers {
    /// The CATCH instructions, in source order.
    pub catches: Vec<usize>,
    /// The FINALLY instruction.
    pub finally: Option<usize>,
}

/// A condition handler at the end of a DO, LOOP or SELECT block.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Catch {
    /// Where to assign the condition object on entry, if specified.
    pub variable: Option<ExprId>,
    /// The listed conditions, in the order they were written.
    pub conditions: Vec<CatchCondition>,
    /// The opening instruction. Set when the parser assembles the block.
    pub block: Option<usize>,
}

/// A CATCH match, optionally restricted to an error or return code.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CatchCondition {
    /// An uppercase condition name, with the name after USER included.
    pub name: Box<[u8]>,
    pub code: Option<CatchCode>,
}

/// A CATCH code is a constant or a simple name read when matching.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CatchCode {
    Literal(Box<[u8]>),
    Variable(SymbolId),
}

/// One name in a `DROP`, `EXPOSE`, `PROCEDURE EXPOSE` or `USE LOCAL` list.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum VariableRef {
    /// A name written out: a simple variable, a stem, or a compound. Which
    /// of the three follows from the spelling, as it does for an expression leaf.
    Direct(SymbolId),
    /// `(name)`, where the *value* of `name` names the variable to act on.
    Indirect(SymbolId),
}

/// A `DO` or `LOOP` header.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Loop {
    /// The name that an `END`, a `LEAVE` or an `ITERATE` can give: that of `DO LABEL
    /// name`, or else that of the control variable of a controlled or `OVER` loop.
    pub label: Option<SymbolId>,
    /// `DO COUNTER name`.
    pub counter: Option<SymbolId>,
    pub kind: LoopKind,
    /// A `WHILE` or an `UNTIL` at the end. There is never more than one.
    pub conditional: Option<LoopConditional>,
    /// The `END` that closes this block.
    pub end: Option<usize>,
    /// The CATCH and FINALLY clauses at the end of the block, if any.
    pub handlers: Option<Box<Handlers>>,
}

impl Loop {
    /// [`InstructionKind::for_each_root`] for a `DO` or `LOOP` header.
    fn for_each_root(&self, f: &mut impl FnMut(ExprId)) {
        match &self.kind {
            LoopKind::Simple | LoopKind::Forever => {}
            LoopKind::Count(count) => count.iter().copied().for_each(&mut *f),
            LoopKind::Controlled(controlled) => {
                f(controlled.initial);
                [controlled.to, controlled.by, controlled.for_count]
                    .into_iter()
                    .flatten()
                    .for_each(&mut *f);
            }
            LoopKind::Over {
                target, for_count, ..
            }
            | LoopKind::With {
                target, for_count, ..
            } => {
                f(*target);
                for_count.iter().copied().for_each(&mut *f);
            }
        }
        if let Some(conditional) = &self.conditional {
            f(conditional.condition);
        }
    }
}

/// Which loop a `DO` or `LOOP` header is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LoopKind {
    /// `DO` alone: a block, not a loop. `LOOP` alone is `Forever` instead.
    Simple,
    /// `DO FOREVER`, and `LOOP` with no control at all.
    Forever,
    /// `DO expr`, repeated that many times.
    Count(Option<ExprId>),
    /// `DO i = 1 TO 9 BY 2 FOR 3`.
    Controlled(Box<Controlled>),
    /// `DO name OVER expr`.
    Over {
        control: SymbolId,
        target: ExprId,
        for_count: Option<ExprId>,
    },
    /// `DO WITH INDEX i ITEM v OVER expr`. At least one of the two variables
    /// is present.
    With {
        index: Option<SymbolId>,
        item: Option<SymbolId>,
        target: ExprId,
        for_count: Option<ExprId>,
    },
}

/// The control expressions of `DO i = initial TO t BY b FOR f`. They are evaluated in
/// the order they are written in (`r[instr.do.control]`), which is the order of their
/// ids.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Controlled {
    pub control: SymbolId,
    pub initial: ExprId,
    pub to: Option<ExprId>,
    pub by: Option<ExprId>,
    pub for_count: Option<ExprId>,
}

/// A `WHILE` or `UNTIL` on a loop.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LoopConditional {
    /// True for `UNTIL`, which is tested after the body rather than before.
    pub until: bool,
    pub condition: ExprId,
}

/// A `PARSE`, `ARG` or `PULL` instruction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Parse {
    pub source: ParseSource,
    /// `PARSE UPPER`, and implied by the `ARG` and `PULL` spellings.
    pub upper: bool,
    pub lower: bool,
    pub caseless: bool,
    /// The templates, one after the other, with `None` for the comma between two.
    pub template: Vec<Option<ParseTrigger>>,
}

impl Parse {
    /// [`InstructionKind::for_each_root`] for a `PARSE`, `ARG` or `PULL`.
    fn for_each_root(&self, f: &mut impl FnMut(ExprId)) {
        if let ParseSource::Value(Some(value)) = self.source {
            f(value);
        }
        for trigger in self.template.iter().flatten() {
            trigger.for_each_root(f);
        }
    }
}

/// Where a `PARSE` gets its string.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ParseSource {
    Arg,
    LineIn,
    Pull,
    Source,
    Version,
    Var(SymbolId),
    /// `PARSE VALUE expr WITH`. The expression is optional and defaults to
    /// the null string.
    Value(Option<ExprId>),
}

/// One part of a template: the targets, and then the trigger that ends their piece of the
/// string (parse.index.pieces). A piece may have no target, as at the start of
/// `parse arg 5 a`.
///
/// Whoever runs a part first evaluates the expression of the trigger and finds the place in
/// the string, and only then assigns the targets (parse.index.order). In the
/// [`Exprs`] the targets stand first, because the text has them first.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParseTrigger {
    /// What the piece is assigned to, in order: a variable or a message term, or `None` for
    /// a period.
    pub targets: Vec<Option<ExprId>>,
    /// Where the piece ends.
    pub place: TriggerPlace,
}

/// The place in the string where a part of a template looks (parse.index.elements). A
/// number is a node for its symbol, and nothing has checked it yet (parse.patterns.number).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum TriggerPlace {
    /// The end of the string, for the targets after the last trigger of a template. A part
    /// with this place has at least one target.
    Rest,
    /// Where the value next occurs: a string or `(x)`.
    Text(ExprId),
    /// A position from the start of the string: `n`, `=n` or `=(x)`.
    At(ExprId),
    /// So many characters after the start of the previous break: `+n` or `+(x)`.
    Forward(ExprId),
    /// So many characters before it: `-n` or `-(x)`.
    Backward(ExprId),
    /// A length after it: `>n` or `>(x)`.
    LengthForward(ExprId),
    /// A length before it: `<n` or `<(x)`.
    LengthBackward(ExprId),
}

impl TriggerPlace {
    /// The expression of the trigger, which every place but the rest has.
    pub fn expression(self) -> Option<ExprId> {
        match self {
            TriggerPlace::Rest => None,
            TriggerPlace::Text(expr)
            | TriggerPlace::At(expr)
            | TriggerPlace::Forward(expr)
            | TriggerPlace::Backward(expr)
            | TriggerPlace::LengthForward(expr)
            | TriggerPlace::LengthBackward(expr) => Some(expr),
        }
    }
}

impl ParseTrigger {
    /// [`InstructionKind::for_each_root`] for one part of a template.
    fn for_each_root(&self, f: &mut impl FnMut(ExprId)) {
        self.targets.iter().flatten().copied().for_each(&mut *f);
        self.place.expression().into_iter().for_each(f);
    }
}

/// A `CALL` instruction, in all four of its forms.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Call {
    /// `CALL name arg, arg`. `literal` is true for `CALL "name"`, which
    /// is no label of this body.
    Named {
        name: Box<[u8]>,
        literal: bool,
        args: Vec<Option<ExprId>>,
    },
    /// `CALL (expr) arg`, whose target is only known at run time.
    Dynamic {
        target: ExprId,
        args: Vec<Option<ExprId>>,
    },
    /// `CALL ns:name arg`, restricted to public routines of that namespace.
    Qualified {
        namespace: SymbolId,
        name: SymbolId,
        args: Vec<Option<ExprId>>,
    },
    /// `CALL ON cond NAME label` and `CALL OFF cond`.
    Trap(ConditionTrap),
}

/// A `SIGNAL` instruction, in all three of its forms.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Signal {
    /// `SIGNAL label` and `SIGNAL "label"`.
    Label(Box<[u8]>),
    /// `SIGNAL VALUE expr`, and the implicit form where the target is not a
    /// symbol or a literal.
    Value(ExprId),
    /// `SIGNAL ON cond NAME label` and `SIGNAL OFF cond`.
    Trap(ConditionTrap),
}

/// The shared shape of `CALL ON`/`OFF` and `SIGNAL ON`/`OFF`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConditionTrap {
    pub on: bool,
    /// The condition name, `USER name` spelled out for a user condition.
    pub condition: Box<[u8]>,
    /// The label to go to, which `OFF` has none of.
    pub label: Option<Box<[u8]>>,
}

/// A `GUARD ON`/`OFF` instruction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Guard {
    pub on: bool,
    /// `GUARD ON WHEN expr`.
    pub condition: Option<ExprId>,
    /// The exposed variables `condition` names, each once, upcased: what a
    /// wait watches.
    pub watched: Vec<Box<[u8]>>,
}

/// A `FORWARD` instruction's options, all of them optional.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Forward {
    pub to: Option<ExprId>,
    pub message: Option<ExprId>,
    pub class: Option<ExprId>,
    /// `FORWARD ARGUMENTS expr`, mutually exclusive with `array`.
    pub arguments: Option<ExprId>,
    /// `FORWARD ARRAY (a, b)`.
    pub array: Option<Vec<Option<ExprId>>>,
    pub continue_: bool,
}

/// A `RAISE` instruction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Raise {
    /// The condition name, with `USER ` prefixed for a user condition.
    pub condition: Box<[u8]>,
    pub propagate: bool,
    /// The argument `ERROR`, `FAILURE` and `SYNTAX` take.
    pub rc: Option<ExprId>,
    pub description: Option<ExprId>,
    /// `ADDITIONAL expr`, mutually exclusive with `array`.
    pub additional: Option<ExprId>,
    pub array: Option<Vec<Option<ExprId>>>,
    /// `RETURN expr` or `EXIT expr`, whose value is optional either way.
    pub result: Option<RaiseResult>,
}

/// `RAISE ... RETURN expr` versus `RAISE ... EXIT expr`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RaiseResult {
    pub exit: bool,
    pub value: Option<ExprId>,
}

/// A `USE ARG`, `USE STRICT ARG` or `USE LOCAL` instruction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Use {
    Arg {
        strict: bool,
        /// True when the list ended with `...`, which stops argument-count
        /// checking at that point.
        allow_optionals: bool,
        /// An omitted position, written as a bare comma, is `None`.
        targets: Vec<Option<UseTarget>>,
    },
    Local {
        variables: Vec<VariableRef>,
    },
}

/// One target of a `USE ARG` list.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UseTarget {
    /// A variable or a message term.
    pub target: ExprId,
    /// `USE ARG a = 1`, a constant expression. Never present with `alias`.
    pub default: Option<ExprId>,
    /// `USE ARG >a`, which aliases the caller's variable rather than copying.
    /// `<` is the same thing.
    pub alias: bool,
}

/// An `ADDRESS` instruction.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Address {
    /// `ADDRESS env`: the name of a symbol in upper case, or the value of a string.
    pub environment: Option<Box<[u8]>>,
    /// `ADDRESS VALUE expr`, and the implicit form where the target is
    /// neither a symbol nor a literal.
    pub dynamic: Option<ExprId>,
    /// `ADDRESS env command`.
    pub command: Option<ExprId>,
    /// The redirections, where there is a `WITH`.
    pub io: Option<Box<AddressIo>>,
}

/// `ADDRESS ... WITH` input and output redirection.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct AddressIo {
    pub input: Redirection,
    pub output: Redirection,
    pub error: Redirection,
    pub output_option: OutputOption,
    pub error_option: OutputOption,
}

/// Where one of the three command streams goes.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Redirection {
    /// Not mentioned at all.
    #[default]
    Default,
    /// `NORMAL`, which resets this stream to the default.
    Normal,
    /// `STEM name.`.
    Stem(SymbolId),
    /// `STREAM expr`, a constant expression naming a file.
    Stream(ExprId),
    /// `USING expr`, an object decided at run time.
    Using(ExprId),
}

/// `APPEND` or `REPLACE` on an output redirection.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum OutputOption {
    #[default]
    Default,
    Replace,
    Append,
}

/// Which setting a `NUMERIC` instruction changes.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum NumericSetting {
    Digits,
    Fuzz,
    /// `NUMERIC FORM` alone, which resets to the package default.
    FormDefault,
    FormScientific,
    FormEngineering,
    /// `NUMERIC FORM VALUE expr`, and the implicit form where what follows
    /// `FORM` is not a symbol.
    FormValue,
}

/// A `TRACE` instruction, in its four forms.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Trace {
    /// `TRACE` alone: the default setting.
    Default,
    /// A valid setting, as written.
    Setting(Box<[u8]>),
    /// A whole number, negative for `TRACE -n`.
    Skip(i64),
    /// `TRACE VALUE expr`, and the implicit form where what follows is not a
    /// symbol, a literal, or a signed number.
    Value(ExprId),
}

/// One `::` directive, and the clause it was built from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Directive {
    pub kind: DirectiveKind,
    /// Byte range in the retained source: the directive clause.
    pub clause_span: Range<usize>,
}

/// What a directive is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DirectiveKind {
    Annotate(Box<Annotate>),
    Attribute(Box<AttributeDirective>),
    Class(Box<ClassDirective>),
    Constant(Box<ConstantDirective>),
    Method(Box<MethodDirective>),
    /// Its options in the order they are written. One may stand here more than once,
    /// and the last one counts.
    Options(Vec<PackageOption>),
    Requires(Box<Requires>),
    Resource(Box<Resource>),
    Routine(Box<RoutineDirective>),
}

impl DirectiveKind {
    /// The directive keyword that introduced this node.
    pub fn keyword(&self) -> &'static str {
        match self {
            DirectiveKind::Annotate(_) => "ANNOTATE",
            DirectiveKind::Attribute(_) => "ATTRIBUTE",
            DirectiveKind::Class(_) => "CLASS",
            DirectiveKind::Constant(_) => "CONSTANT",
            DirectiveKind::Method(_) => "METHOD",
            DirectiveKind::Options(_) => "OPTIONS",
            DirectiveKind::Requires(_) => "REQUIRES",
            DirectiveKind::Resource(_) => "RESOURCE",
            DirectiveKind::Routine(_) => "ROUTINE",
        }
    }
}

/// A method's or routine's access scope.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum Access {
    #[default]
    Default,
    Private,
    Public,
    Package,
}

/// Whether a method runs with the object's method protection.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum Protection {
    #[default]
    Default,
    Protected,
    Unprotected,
}

/// Whether a method takes the object's guard lock.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum GuardOption {
    #[default]
    Default,
    Guarded,
    Unguarded,
}

/// A decoded `EXTERNAL` specification.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExternalSpec {
    /// True for the `REGISTERED` spelling, which only `::ROUTINE` accepts and
    /// which resolves an old-style external function instead of a library
    /// entry point.
    pub registered: bool,
    /// The library name, as written after the first word.
    pub library: Box<[u8]>,
    /// The entry point, when the specification named a third word.
    pub entry: Option<Box<[u8]>>,
}

/// A `::CLASS` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ClassDirective {
    /// The name as written.
    pub name: Box<[u8]>,
    /// `PUBLIC` or `PRIVATE`, never `Package`.
    pub access: Access,
    pub abstract_: bool,
    /// The class of `SUBCLASS c` or `MIXINCLASS c`.
    pub subclass: Option<ClassRef>,
    /// True when the subclass came from `MIXINCLASS`.
    pub mixin: bool,
    pub metaclass: Option<ClassRef>,
    /// `INHERIT a b c`, which consumes every remaining token of the clause.
    pub inherit: Vec<ClassRef>,
}

/// A class reference on a `::CLASS` directive: the argument of `SUBCLASS`,
/// `MIXINCLASS`, `METACLASS`, or one entry of `INHERIT`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ClassRef {
    /// `ns:name`, restricted to the symbol spelling. A literal cannot carry a
    /// namespace.
    pub namespace: Option<SymbolId>,
    /// In upper case, also where it is written as a string.
    pub name: Box<[u8]>,
}

/// A `::METHOD` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MethodDirective {
    /// The name as written. The method is looked up by it in upper case.
    pub name: Box<[u8]>,
    /// `CLASS`, making this a class method rather than an instance method.
    pub class_method: bool,
    /// `ATTRIBUTE`, which generates a getter and a setter pair.
    pub attribute: bool,
    pub abstract_: bool,
    pub access: Access,
    pub protection: Protection,
    pub guard: GuardOption,
    pub external: Option<ExternalSpec>,
    /// `DELEGATE property`, forwarding every message to that property's value.
    /// It is always written as a symbol.
    pub delegate: Option<SymbolId>,
    /// The code that follows the directive.
    pub body: Option<Body>,
}

/// A `::ATTRIBUTE` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AttributeDirective {
    /// The name as written, which also names the instance variable the
    /// generated methods read and write.
    pub name: Box<[u8]>,
    pub style: AttributeStyle,
    pub class_method: bool,
    pub abstract_: bool,
    pub access: Access,
    pub protection: Protection,
    pub guard: GuardOption,
    pub external: Option<ExternalSpec>,
    pub delegate: Option<SymbolId>,
    /// The code that follows the directive.
    pub body: Option<Body>,
}

/// Which of the attribute method pair a `::ATTRIBUTE` directive defines.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum AttributeStyle {
    /// Neither `GET` nor `SET`, so both methods are generated and no body may
    /// follow.
    #[default]
    Both,
    Get,
    Set,
}

/// A `::CONSTANT` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConstantDirective {
    pub name: Box<[u8]>,
    pub value: ConstantValue,
}

/// What a `::CONSTANT` directive's value is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ConstantValue {
    /// No value at all, whose value is the constant's own name AS WRITTEN and
    /// not upcased.
    Name,
    /// A string, a symbol, or a sign and a number, as text. A blank after the sign is
    /// left out, so `::CONSTANT c - 5` is `-5`.
    Text(Box<[u8]>),
    /// `(expr)`, which is evaluated when the package is installed rather than
    /// now. The expression is outside any code body, so it has an arena of
    /// its own, whose one root is `root`.
    Expression { exprs: Exprs, root: ExprId },
}

impl ConstantValue {
    /// Checks the arena of an `(expr)` value's invariants, with `bounds`
    /// what the nodes index outside the arena; `Ok` for the other forms,
    /// which hold none.
    ///
    /// # Errors
    ///
    /// The first invariant found broken, as [`Exprs::check`] reports it.
    pub fn check(&self, bounds: Bounds) -> Result<(), Inconsistent> {
        match self {
            ConstantValue::Expression { exprs, root } => exprs.check(bounds, [*root]),
            ConstantValue::Name | ConstantValue::Text(_) => Ok(()),
        }
    }
}

/// A `::ANNOTATE` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Annotate {
    pub target: AnnotationTarget,
    /// The `symbol value` pairs, in order. An `::ANNOTATE` may carry none.
    pub annotations: Vec<Annotation>,
}

/// What a `::ANNOTATE` directive annotates.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AnnotationTarget {
    Package,
    Class(Box<[u8]>),
    Routine(Box<[u8]>),
    Method(Box<[u8]>),
    /// The name of the attribute, whose two methods are annotated.
    Attribute(Box<[u8]>),
    Constant(Box<[u8]>),
}

/// One `name value` pair of a `::ANNOTATE` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Annotation {
    /// The name, which is always written as a symbol.
    pub name: SymbolId,
    /// The value as text, with the same three forms a `::CONSTANT` value has
    /// minus the parenthesised one, which is not accepted here.
    pub value: Box<[u8]>,
}

/// One option of a `::OPTIONS` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PackageOption {
    /// `DIGITS n`, always at least 1.
    Digits(usize),
    Fuzz(usize),
    Form(OptionsForm),
    /// A valid setting of TRACE, as written.
    Trace(Box<[u8]>),
    /// One of the seven conditions that can be raised as a SYNTAX error
    /// instead of as a condition. `syntax` is true for the `SYNTAX` spelling
    /// and false for `CONDITION`.
    Condition {
        which: ConditionOption,
        syntax: bool,
    },
    /// `PROLOG` and `NOPROLOG`, true for the first.
    Prolog(bool),
    /// `NUMERIC INHERIT` and `NUMERIC NOINHERIT`, true for the first.
    NumericInherit(bool),
}

/// `::OPTIONS FORM`'s two settings.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum OptionsForm {
    Scientific,
    Engineering,
}

/// Which condition a `::OPTIONS` condition option selects.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum ConditionOption {
    All,
    Error,
    Failure,
    LostDigits,
    NoString,
    NotReady,
    NoValue,
}

/// A `::REQUIRES` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Requires {
    /// The name as written, so `::REQUIRES "Mixed.cls"` keeps its case while
    /// the symbol spelling arrives upcased.
    pub name: Box<[u8]>,
    /// `LIBRARY`, which makes this a native library rather than a package
    /// file. Never true together with a namespace.
    pub library: bool,
    /// `NAMESPACE ns`, always written as a symbol, and never `REXX`.
    pub namespace: Option<SymbolId>,
}

/// A `::RESOURCE` directive and its verbatim body.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Resource {
    /// The name as written. The package's resource table is keyed by the
    /// upcased spelling.
    pub name: Box<[u8]>,
    /// The line that ends the body, `::END` unless the directive named
    /// another. Compared against the source verbatim, so a lower-case `::end`
    /// does NOT end a body that expects `::END`.
    pub end_marker: Box<[u8]>,
    /// Byte range of each body line in the retained source, line terminators
    /// and the marker line excluded.
    pub lines: Vec<Range<usize>>,
}

/// A `::ROUTINE` directive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RoutineDirective {
    /// The name as written and NOT upcased, because a quoted routine name is
    /// looked up case-sensitively.
    pub name: Box<[u8]>,
    /// `PUBLIC` or `PRIVATE`, never `Package`.
    pub access: Access,
    pub external: Option<ExternalSpec>,
    /// The code that follows the directive. It is there for every routine that isn't
    /// external.
    pub body: Option<Body>,
}

#[cfg(test)]
mod tests;
