//! `compile`: the one pass that turns a body into a [`Chunk`] (the plan's
//! Decisions section: "compilation is whole-body and lazy: one body at a
//! time, on first entry, cached").

use correxxt_cast::CastFrom;
use rustc_hash::FxHashMap;

use correxxt_parse::{
    Call, CodeBody, ExprId, ExprRef, Exprs, Instruction, InstructionKind, LoopKind, MessageParts,
    NodeKind, ParseSource, SymbolId, SymbolTable, Use,
};

use super::drive::GuardInfo;
use super::{
    CallLayout, Chunk, ChunkCode, ClauseOpening, ClausePosition, ConditionKeyword, ConditionOps,
    HintLayout, LoopTestOps, Op, ParseOpening, PlanSlot, Refused, SendForm, UseArgOp, ValueRegion,
    Width, Widths,
};
use crate::eval::{SymbolRead, is_arithmetic, is_concatenation, is_native_binary};
use crate::plan::Plan;
use crate::run::{
    FORWARD_ARRAY_SLOT, ForwardPart, HeaderRole, QueueKeyword, ReturnKeyword, if_targets,
    loop_header_plan, otherwise_range, when_targets,
};
use crate::trace::ChunkTrace;

mod invariants;
mod propagate;
use invariants::{
    assert_call_echoes_follow_their_op, assert_exec_regions_hold_nothing_else,
    assert_keyword_echoes_precede_their_value, assert_literal_echoes_follow_their_load,
    assert_node_ops_lie_in_their_clause, assert_operator_echoes_follow_their_op,
    assert_prefix_echoes_follow_their_op, assert_read_echoes_follow_their_load,
    assert_region_ops_name_their_clause, assert_trace_ops_open_a_clause_region,
    assert_value_regions_stand_apart,
};

/// The compile-time register stack (the plan's Decisions section: "register
/// allocation is a compile-time stack, and the chunk records its high-water
/// mark").
struct Registers {
    /// The next index `alloc` hands out.
    next: u16,
    /// How many registers may be live at once ([`Widths::registers`]).
    width: u16,
    /// The largest `next` ever reached, which is what [`crate::ir::ChunkCode::registers`]
    /// records -- the size of the region the driver has to reserve for a run
    /// of this chunk to address every register it names.
    high_water: u16,
}

/// A saved register top, handed back to [`Registers::release`].
#[derive(Clone, Copy)]
struct Mark(u16);

impl Registers {
    fn new(width: u16) -> Registers {
        Registers {
            next: 0,
            width,
            high_water: 0,
        }
    }

    fn mark(&self) -> Mark {
        Mark(self.next)
    }

    /// The next register, or the refusal a body needing more than its width
    /// live at once earns (the plan's Decisions section: "register indices
    /// are `u16`").
    fn alloc(&mut self) -> Result<u16, Width> {
        let index = self.next;
        if index >= self.width {
            return Err(Width::Registers);
        }
        self.next = index + 1;
        self.high_water = self.high_water.max(self.next);
        Ok(index)
    }

    /// Puts the top back to `mark`, so every register allocated since is
    /// handed out again.
    fn release(&mut self, mark: Mark) {
        self.next = mark.0;
    }

    fn high_water(&self) -> u16 {
        self.high_water
    }
}

/// The constant table [`Op::Const`] indexes, built as the pass goes and
/// **interned**: a literal written twice gets one entry.
struct Constants<'a> {
    /// One entry per distinct literal, in the order they were first seen,
    /// which is what [`crate::ir::ChunkCode::consts`] becomes.
    values: Vec<Box<[u8]>>,
    /// Which entry a literal's bytes already have.
    index: FxHashMap<&'a [u8], u32>,
    /// Available for whole bodies with room for derived literals.
    symbols: Option<&'a SymbolTable>,
    /// Original widths still determine where SYNTAX 5 is raised.
    folded: usize,
    reused: usize,
    joins: usize,
    join_room: usize,
}

impl<'a> Constants<'a> {
    fn new() -> Constants<'a> {
        Constants {
            values: Vec::new(),
            index: FxHashMap::default(),
            symbols: None,
            folded: 0,
            reused: 0,
            joins: 0,
            join_room: 0,
        }
    }

    /// The entry `bytes` has, adding one if this is the first occurrence. It
    /// never fails: `compile` compares the table's length with
    /// [`Widths::constants`] once the body is compiled, and an entry past
    /// `u32` answers `u32::MAX`, in a chunk that check refuses.
    fn intern(&mut self, bytes: &'a [u8]) -> u32 {
        if let Some(&at) = self.index.get(bytes) {
            return at;
        }
        let at = u32::try_from(self.values.len()).unwrap_or(u32::MAX);
        self.values.push(Box::from(bytes));
        self.index.insert(bytes, at);
        at
    }
}

/// A jump whose target is an instruction index the forward pass has not
/// reached yet, and the op that has to be rewritten once it has.
struct Patch {
    /// The op to rewrite.
    op: u32,
    /// The instruction it continues at.
    target: usize,
    /// Which of the two ops an instruction can be entered at this jump wants.
    kind: PatchKind,
}

/// An op that has to be emitted in front of an instruction's own first op,
/// so that arriving at that instruction from elsewhere runs it and falling
/// into the instruction from the op before it does not.
enum Before {
    /// The end of an `IF`'s true branch: its clause boundary
    /// ([`Op::EndBranch`]), and the jump past the `ELSE`
    /// when there is one to skip. The `IF` is at `owner`.
    ThenEnd { resume: Option<usize>, owner: usize },
    /// The end of an `IF`'s `ELSE` branch: its clause boundary
    /// ([`Op::EndBranch`]), which the true branch's jump past the `ELSE`
    /// skips. The `IF` is at `owner`.
    ElseEnd { owner: usize },
    /// A `SELECT`'s [`Op::EnterOtherwise`], in front of the `OTHERWISE` marker
    /// whose branch it opens a frame over. The `SELECT` is at this index.
    EnterOtherwise(usize),
    /// A `SELECT` branch runs out in front of this instruction
    /// ([`Op::EndWhen`]): a listed `WHEN`'s own `false_target`, or the end of
    /// the `OTHERWISE` body.
    SelectBranchEnd,
    /// A labelled `DO` block runs out in front of this instruction, its
    /// `END` or its first CATCH or FINALLY clause ([`Op::EndWhen`]). It goes
    /// after the boundaries of any `IF` ending there: they belong inside the
    /// block, and an `IF` whose condition is false lands past them on this
    /// op.
    BlockEnd,
    /// The jump past the CATCH clauses of a block, in front of one of them:
    /// the block's body running off its end, or a CATCH clause running off
    /// its own. It goes last, after every boundary the instructions before
    /// it owe.
    GuardJump { target: usize, kind: PatchKind },
}

/// What a listed `WHEN` needs from the `SELECT` that collected it, recorded
/// when that `SELECT` compiles and read when the `WHEN` itself does.
struct WhenInfo {
    /// The `SELECT` this `WHEN` belongs to.
    select: u32,
    /// The register that `SELECT`'s `CASE` value is in, and `None` for a plain
    /// `SELECT`.
    case: Option<u16>,
    /// Where the scan goes when this `WHEN` does not hold: the next listed
    /// `WHEN`, the `OTHERWISE`, or the `END` whose 7.3 is what "no `WHEN`
    /// matched and there is no `OTHERWISE`" means.
    false_target: usize,
    /// Which of that instruction's entries the scan wants. It is
    /// [`PatchKind::EnterOtherwise`] for an `OTHERWISE`, whose
    /// [`Op::EnterOtherwise`] opens the frame, and [`PatchKind::Enter`] for the
    /// other two. Neither runs the ops the branch before it owes there -- its
    /// close, and the boundaries of the `IF`s it ends with -- because the scan
    /// never entered that branch.
    false_kind: PatchKind,
}

/// Which op a jump to an instruction means, for an instruction that has ops
/// in front of its own ([`Before`]), each owed by a different construct.
#[derive(Clone, Copy)]
enum PatchKind {
    /// The instruction's own first op: run the instruction.
    Enter,
    /// The false path of the `IF` at this index, which [`emit_before`]
    /// records as it emits that `IF`'s [`Before::ThenEnd`]: past that
    /// boundary and the ones of the `IF`s nested in its true branch, and
    /// short of every op an enclosing construct owes there.
    IfFalse(usize),
    /// Where the true path of the `IF` at this index resumes past its `ELSE`,
    /// which [`emit_before`] records as it emits that `IF`'s
    /// [`Before::ElseEnd`]: past that boundary and the ones of the constructs
    /// that end with the `ELSE` branch, and short of every op an enclosing
    /// construct owes there. The branch-end jump in front of the `ELSE` goes
    /// here, so that a true branch finishing -- by falling off its end or by
    /// a nested construct's `Flow::Goto` landing exactly on the boundary --
    /// skips the `ELSE` rather than running it.
    PastElse(usize),
    /// The [`Op::EnterOtherwise`] of the `SELECT` at this index, which
    /// [`emit_before`] records as it emits it: past the ops the last listed
    /// `WHEN`'s branch owes in front of the `OTHERWISE`.
    EnterOtherwise(usize),
    /// The [`Op::LoopNext`] of the loop at this index with CATCH clauses,
    /// which is not its `END`'s first op: that is the `END`'s own clause, run
    /// once a CATCH clause has ended the loop.
    LoopNext(usize),
}

/// Compiles `body` into a [`Chunk`], once, whole.
pub(crate) fn compile(
    body: &CodeBody,
    symbols: &SymbolTable,
    plan: &Plan,
    trace: ChunkTrace,
) -> Result<Chunk, Refused> {
    compile_settled(body, symbols, plan, trace, true)
}

/// [`compile`] for a body whose trace setting can change from outside it between any two of
/// its clauses -- an embedding's trace exit turns tracing on at a clause boundary -- so no
/// clause's setting is settled and every echo keeps its run-time gate.
pub(crate) fn compile_unsettled(
    body: &CodeBody,
    symbols: &SymbolTable,
    plan: &Plan,
    trace: ChunkTrace,
) -> Result<Chunk, Refused> {
    compile_settled(body, symbols, plan, trace, false)
}

fn compile_settled(
    body: &CodeBody,
    symbols: &SymbolTable,
    plan: &Plan,
    trace: ChunkTrace,
    settled: bool,
) -> Result<Chunk, Refused> {
    #[cfg(test)]
    count_compile_call();

    // **Whether a clause carries a value echo at all**, decided here rather
    // than gated per execution: an op that is not in the stream cannot be
    // gated back on, so this decision is only safe where the setting the
    // clause runs under is settled. `trace_flow` settles it per clause, from
    // the setting the chunk is keyed under; a clause it cannot settle answers
    // [`super::trace_flow::Setting::Disagrees`] or
    // [`super::trace_flow::Setting::Unknown`], which keep the echoes and keep
    // their run-time gate.
    let settings = if settled {
        super::trace_flow::analyse(body, plan, trace)
    } else {
        vec![super::trace_flow::Setting::Unknown; body.instructions.len()].into_boxed_slice()
    };
    // An unsettled body widens rather than narrows: its echoes stay where the analysis would
    // have dropped them.
    #[cfg(debug_assertions)]
    if settled {
        assert_analysis_only_narrows(plan, trace, &settings);
    }

    // **A refused clause is rolled back by compiling the body again**, with
    // that clause and the clauses it owns marked: a marked clause compiles to
    // its region and [`Op::Exhausted`] alone. An attempt writes tables indexed
    // by later instructions as well as the body-wide ones, so a fresh attempt is
    // what leaves nothing of the refused clause behind in any of them. An
    // attempt costs a walk of the whole body, so refusals are found together:
    // an attempt that meets one keeps walking and marks every later clause
    // that refuses too ([`compile_attempt`] has why it marks exactly the
    // clauses the next attempt refuses), and the next attempt compiles the
    // chunk. Each attempt that does not answer a chunk marks at least one
    // clause, and a marked clause cannot pass a width of one clause, so the
    // loop ends.
    let widths = Widths::current();
    let mut marks = vec![Marked::No; body.instructions.len()];
    // Whether the last attempt walked the whole body collecting, after which
    // no clause is left to refuse.
    let mut collected_whole = false;
    loop {
        let marked = marked_count(&marks);
        let attempt = compile_attempt(
            body, symbols, plan, trace, settled, &settings, &mut marks, widths,
        );
        debug_assert!(
            !(collected_whole && marked_count(&marks) > marked),
            "an attempt after one that collected the whole body marked another clause"
        );
        match attempt {
            Ok(chunk) => return Ok(chunk),
            // A body refusal met while collecting is not this body's answer:
            // the clauses that attempt walked past were compiled with tables
            // still holding a refused clause's partial entries.
            Err(Attempt::Refused(refusal)) if marked_count(&marks) == marked => {
                return Err(refusal);
            }
            Err(attempt) => {
                debug_assert!(
                    marked_count(&marks) > marked,
                    "an attempt answered no chunk and marked no clause"
                );
                collected_whole = matches!(attempt, Attempt::Clauses);
            }
        }
    }
}

/// How an attempt compiles a clause.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Marked {
    /// As written.
    No,
    /// As a clause that raises `SYNTAX 5`: it passed a width of one clause
    /// when it opened with the register top `top`.
    Refused { top: u16 },
    /// As a clause that raises `SYNTAX 5`, because the header that owns it
    /// ([`owned_by`]) is refused.
    Owned,
}

fn marked_count(marks: &[Marked]) -> usize {
    marks.iter().filter(|&&mark| mark != Marked::No).count()
}

/// Why one attempt at compiling a body answered no chunk.
enum Attempt {
    /// Clauses passed a width of one clause, and are marked for the next
    /// attempt to compile as clauses that raise `SYNTAX 5`.
    Clauses,
    /// The body is refused whole.
    Refused(Refused),
}

/// A width met outside a clause's own emission bounds the body.
impl From<Width> for Attempt {
    fn from(width: Width) -> Attempt {
        Attempt::Refused(Refused::Body(width))
    }
}

impl From<Refused> for Attempt {
    fn from(refusal: Refused) -> Attempt {
        Attempt::Refused(refusal)
    }
}

/// Why a clause's emission stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Emit {
    /// The clause or the body passes a width.
    Width(Width),
    /// The clause holds a node or a slot the compiler has no op for, which
    /// the parser never builds and the image decoder refuses (`Exprs::check`
    /// and `CodeBody::check` in `correxxt-parse`): the compiler is wrong,
    /// and the run ends loudly ([`Refused::Operand`]).
    Operand,
}

impl From<Width> for Emit {
    fn from(width: Width) -> Emit {
        Emit::Width(width)
    }
}

/// The clauses that read what the header at `index` records, and so raise
/// with it when it is refused (`docs/design/expressions.md`, "Where Error 5
/// is raised"): a repeating `DO`/`LOOP`'s `END`, which runs the next pass
/// from the header's registers, and a `SELECT CASE`'s listed `WHEN`s, which
/// read its value's register, and its `END`, which releases it. Read from the
/// tree, as the header's own arm finds them.
///
/// The `END` of a header that opens a guard (`guarded`) is not among them: a
/// CATCH clause that caught the header's `SYNTAX 5`, or a FINALLY clause,
/// runs into it, and it closes the guard there as it does for a header that
/// compiled (`r[instr.catch.ends]`), reading nothing the header records. It
/// compiles as the delegating `END` clause, since a refused loop records no
/// pass boundary for it.
fn owned_by(body: &CodeBody, index: usize, guarded: bool) -> impl Iterator<Item = usize> {
    let len = body.instructions.len();
    let (whens, end): (&[usize], Option<usize>) = match &body.instructions[index].kind {
        InstructionKind::Do(body_node) | InstructionKind::Loop(body_node)
            if !matches!(body_node.kind, LoopKind::Simple) =>
        {
            (&[], body_node.end)
        }
        InstructionKind::Select {
            case: Some(_),
            whens,
            end,
            ..
        } => (whens, Some(otherwise_range(len, *end))),
        _ => (&[], None),
    };
    whens
        .iter()
        .copied()
        .chain(end.filter(|&end| end < len && !guarded))
}

/// One attempt at [`compile_settled`]'s body, with the clauses `marks`
/// marks compiled as clauses that raise.
///
/// **A clause that passes a width of one clause is marked, and the walk goes
/// on collecting.** The register top is put back to where the clause opened,
/// the clause's raising region follows what it emitted, and every later
/// clause that refuses is marked as well. The attempt then answers
/// [`Attempt::Clauses`] rather than a chunk, so no chunk is built from the
/// ops and table entries a refused clause left behind. A clause is marked
/// only if it refuses in the next attempt too, by this rule: whether a clause
/// passes a width of one clause depends only on the clause and the register
/// top it opens at, since a register is the one entry it takes that earlier
/// clauses hold, and the other widths of one clause count its own arguments,
/// template and items. A marked clause leaves the top where it found it, and
/// so does a collected one once its top is put back: a header records the
/// release of what it holds (`release_at`) only after its last allocation,
/// so one that refuses has recorded none. The entries a refused clause left
/// in the body-wide tables count towards no width: those tables are checked
/// only against an attempt that collected nothing. The one body refusal a
/// collecting attempt can meet is an op or instruction index past `u32`,
/// which no program reaches; [`compile_settled`] then compiles again. Each
/// marked clause records the top it refused at, and every later attempt
/// asserts the clause opens there.
#[expect(
    clippy::too_many_arguments,
    reason = "one attempt reads the whole compile's inputs"
)]
fn compile_attempt(
    body: &CodeBody,
    symbols: &SymbolTable,
    plan: &Plan,
    trace: ChunkTrace,
    settled: bool,
    settings: &[super::trace_flow::Setting],
    marks: &mut [Marked],
    widths: Widths,
) -> Result<Chunk, Attempt> {
    #[cfg(test)]
    count_compile_attempt();
    let mut collecting = false;
    let len = body.instructions.len();
    let mut ops: Vec<Op> = Vec::with_capacity(len);
    let mut op_of = Vec::with_capacity(len + 1);
    let mut registers = Registers::new(widths.registers);
    let mut consts = Constants::new();
    // At most one literal per source node plus the counter reset (zero).
    // Allow for all nineteen derived single-digit integers, including zero.
    if body.exprs.len().saturating_add(19) <= usize::cast_from(widths.constants) {
        consts.symbols = Some(symbols);
        consts.join_room = usize::cast_from(widths.constants) - body.exprs.len() - 19;
    }
    let mut hints = HintLayout::new();
    let mut calls = CallLayout::new();
    let mut patches: Vec<Patch> = Vec::new();
    // The pending-operand stack every slot's [`compile_slot`] uses in turn,
    // with the capacity an earlier compile on this thread left it.
    let mut stack = PendingStack::take();
    // Indexed by instruction: the op that goes in front of that instruction's
    // own, emitted at its `op_of` entry. A `Vec` keyed by the instruction the
    // op sits in front of, rather than a stack, because each entry belongs to
    // exactly one construct -- an `ELSE` to one `THEN`, an `OTHERWISE` to one
    // `SELECT` -- and the `debug_assert`s below are what say so rather than
    // assuming it. A list per instruction, not one entry: nested `IF`s whose
    // branches end at the same instruction each owe a boundary of their own,
    // which runs as one synthetic instruction per branch. `len + 1` entries,
    // because a branch can end at the body's own end and still owe one.
    let mut before: Vec<Vec<Before>> = Vec::new();
    before.resize_with(len + 1, Vec::new);
    // Indexed by instruction: what a listed `WHEN` compiling at that index
    // needs from the `SELECT` that collected it.
    let mut when_info: Vec<Option<WhenInfo>> = Vec::new();
    when_info.resize_with(len, || None);
    // Indexed by instruction: a register top to put back on reaching it. A
    // `SELECT CASE`'s own value is what needs one -- it is allocated in the
    // enclosing scope so that every member clause's release leaves it alone,
    // and this is where that allocation ends.
    let mut release_at: Vec<Option<Mark>> = vec![None; len];
    // Indexed by instruction, and recorded by `emit_before`: for an `IF`, the
    // op its false path lands on (`PatchKind::IfFalse`), and for a `SELECT`
    // with an `OTHERWISE`, that `OTHERWISE`'s `Op::EnterOtherwise`
    // (`PatchKind::EnterOtherwise`).
    let mut landing: Vec<Option<u32>> = vec![None; len];
    let mut past_else: Vec<Option<u32>> = vec![None; len];

    // Indexed by instruction: for an `END` that closes a repeating
    // `DO`/`LOOP`, that loop's own instruction index. Filled in at the header,
    // which is where the kind and the `END`'s position are both known, and read
    // when the walk reaches the `END` itself.
    let mut loop_of_end: Vec<Option<u32>> = vec![None; len];
    #[cfg(feature = "jit")]
    let mut loop_slots = 0;

    // Indexed by instruction: the instruction's own first op, which is
    // `op_of`'s entry except where a `Before` op sits in front of it.
    // Compile-time only -- the driver never wants it, because `PatchKind`'s
    // own doc comment has why the ops that do are emitted here.
    let mut first_op_of = Vec::with_capacity(len);

    // Indexed by instruction: the register top as its clause opens
    // ([`Chunk::register_tops`]).
    let mut register_tops: Vec<u16> = Vec::with_capacity(len);

    // The loop conditions [`crate::ir::ChunkCode::conditions`] holds, and which loop each
    // belongs to.
    let mut conditions: Vec<Op> = Vec::new();
    let mut condition_of: Vec<Option<ConditionOps>> = vec![None; len];
    let mut loop_test_of: Vec<Option<LoopTestOps>> = vec![None; len];

    // The blocks with CATCH clauses ([`Op::GuardEnter`]), and, by
    // instruction, whether one opens there; for a loop among them, its
    // `Op::LoopNext`, which the body's own end jumps to.
    let mut guards: Vec<GuardInfo> = Vec::new();
    let mut guarded: Vec<bool> = vec![false; len];

    // The value regions ([`Chunk::value_region`]), built apart from the body's
    // ops and appended after its last one once the body is done, each at
    // offsets into `value_ops` until then. A region's ops carry no op index,
    // so moving them changes nothing they say.
    let mut value_ops: Vec<Op> = Vec::new();
    let mut value_regions: Vec<ValueRegion> = Vec::new();
    let mut loop_next_at: Vec<Option<u32>> = vec![None; len];

    for (index, instruction) in body.instructions.iter().enumerate() {
        op_of.push(op_index(&ops)?);
        if let Some(mark) = release_at[index] {
            registers.release(mark);
        }
        let opening = registers.mark();
        register_tops.push(opening.0);
        emit_before(
            &mut ops,
            &mut patches,
            &mut landing,
            &mut past_else,
            &mut before[index],
        )?;
        first_op_of.push(op_index(&ops)?);
        // A block with CATCH clauses opens its guard ahead of its own clause,
        // so that its header is covered (`r[instr.catch.covers]`). Its body
        // running off its end skips the clauses: a loop's to its pass
        // boundary, a block's to its `END` or FINALLY; a `SELECT`'s branches
        // each end ahead of them. A CATCH clause running off its end skips
        // the ones after it.
        //
        // **A refused header opens its guard too**: the `SYNTAX 5` it raises
        // is raised where the header's own expressions are evaluated, which
        // the guard covers, so its CATCH clauses catch it as they catch any
        // error of the header. Its body is never reached, since no label may
        // lie inside the block (`r[lex.clauses.label]`), so a refused loop
        // has no pass boundary
        // and its body's end jumps past the clauses as a block's does. Its
        // `END` stays the clause a CATCH or FINALLY clause runs into
        // ([`owned_by`]).
        if let Some(info) = GuardInfo::of(body, symbols, index) {
            let after = info.finally.unwrap_or(info.end);
            let refused = marks[index] != Marked::No;
            match &instruction.kind {
                InstructionKind::Do(_) | InstructionKind::Loop(_) if info.repeats && !refused => {
                    before[info.handlers].push(Before::GuardJump {
                        target: info.end,
                        kind: PatchKind::LoopNext(index),
                    });
                }
                InstructionKind::Do(_) | InstructionKind::Loop(_) if !info.catches.is_empty() => {
                    before[info.handlers].push(Before::GuardJump {
                        target: after,
                        kind: PatchKind::Enter,
                    });
                }
                _ => {}
            }
            for catch in info.catches.iter().skip(1) {
                before[catch.index].push(Before::GuardJump {
                    target: after,
                    kind: PatchKind::Enter,
                });
            }
            // At most one guard opens per instruction, so a guard's index is
            // never past the instruction's own.
            ops.push(Op::GuardEnter {
                guard: instruction_index(guards.len())?,
            });
            guarded[index] = true;
            guards.push(info);
        }
        // A marked `IF` owes no `Before::ThenEnd` and a marked `WHEN` no
        // `Before::SelectBranchEnd`, so the last clause of the branch falls
        // through into the `ELSE` or into the next `WHEN`'s test. Nothing runs
        // that branch: no label may lie inside an `IF`, `SELECT` or `DO`
        // (`r[lex.clauses.label]`), so the only way into it is through the marked
        // clause, which raises. `SYNTAX` cannot be trapped by `CALL ON` to
        // resume past it, and a CATCH clause that catches it resumes at that
        // CATCH clause, which no branch of its block's body contains.
        if marks[index] != Marked::No {
            debug_assert_no_label_in_branch(body, index);
        }
        match marks[index] {
            Marked::No => {}
            Marked::Refused { top } => {
                debug_assert_eq!(
                    top, opening.0,
                    "clause {index} was marked as refused at another register top than it opens \
                     at, so it may not refuse here"
                );
                push_raising_region(&mut ops, trace, instruction, index)?;
                continue;
            }
            Marked::Owned => {
                push_raising_region(&mut ops, trace, instruction, index)?;
                continue;
            }
        }
        // This clause's own answers, which is where a per-body `bool` used to
        // stand. The `>K>` op asks a different bit than the value echoes:
        // `TraceMode::results`' own doc names `>>>`/`>K>` as the pair it owns,
        // and `>K>` is printed under `R` and `I` and under neither `A` nor `N`
        // (`do i = 1 to 2`).
        let pool = super::trace_flow::for_emission(plan, index, settings[index]);
        let echoes_values = pool.echoes_values();
        let echoes_keyword = pool.echoes_keyword();
        // The clause's own emission, whose width errors say whether the
        // clause or the body is refused.
        let emitted = (|| -> Result<(), Emit> {
            match &instruction.kind {
                // `DO` and `LOOP` are the same construct under two spellings
                // (`step`'s own arm matches them together), so they compile the
                // same way: the header's own clause region, then the op that runs
                // the construct from what that region evaluated.
                InstructionKind::Do(body_node) | InstructionKind::Loop(body_node) => {
                    // Allocated in the *enclosing* scope and released past the
                    // whole loop, because these registers are what roots the
                    // header's values while the loop runs: a `DO OVER`'s target
                    // lives in `LoopState` for the construct's lifetime, and a
                    // register released at a body clause's own boundary would be
                    // handed out again and overwritten while it is still in use.
                    let outer = registers.mark();
                    // Named apart from `plan`, which this arm reads too: a slot
                    // that compiles natively resolves its reads against it,
                    // exactly as an assignment's value does.
                    let header_plan = loop_header_plan(body_node);
                    let roles = header_plan.roles();
                    let mut header = Vec::with_capacity(roles.len());
                    for &role in roles {
                        header.push((role, registers.alloc()?));
                    }
                    let header_top = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    // One group per header expression, and `LoopRun` inside the
                    // region behind them: the whole loop runs inside the `DO` clause.
                    // `close_region` below is
                    // what fixes the region's end, from what was actually pushed.
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    for (slot, &(role, dst)) in header.iter().enumerate() {
                        let slot = instruction_index(slot)?;
                        // The counter's reset value, filed before any header
                        // expression is evaluated; its op echoes it.
                        if role == HeaderRole::Counter {
                            ops.push(Op::Const {
                                dst,
                                konst: consts.intern(b"0"),
                            });
                            ops.push(Op::LoopHeaderValue { role, src: dst });
                            continue;
                        }
                        // A role `loop_header_plan` lists has its expression in
                        // the header, so a slot with none is the compiler wrong.
                        let Some(expr) = crate::run::loop_header_slot(body, body_node, slot) else {
                            return Err(Emit::Operand);
                        };
                        compile_slot(
                            &mut ops,
                            echoes_values,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            &body.exprs,
                            expr.id(),
                            dst,
                        )?;
                        if echoes_keyword && role.keyword().is_some() {
                            ops.push(Op::TraceKeyword { role, src: dst });
                        }
                        ops.push(Op::LoopHeaderValue { role, src: dst });
                    }
                    // **The header's own registers, exactly: neither more nor
                    // fewer.** An equality rather than a bound, because the two
                    // directions are different defects and only one of them is
                    // harmful.
                    debug_assert_eq!(
                        registers.mark().0,
                        header_top.0,
                        "the register top after the header is not the header's own: above it is a \
                     register nothing reuses until the END, below it is a header value handed \
                     to the body while the loop still reads it"
                    );
                    ops.push(Op::LoopRun {
                        index: instruction_index(index)?,
                    });
                    close_region(&mut ops, at)?;
                    // **The `WHILE`/`UNTIL` condition, compiled beside the stream
                    // rather than in it**, for the header to run each pass
                    // without entering a value region. Its registers are taken
                    // after the header's and held as theirs are, to past the
                    // `END`: the body's clauses allocate above them, so a pass
                    // boundary finds them untouched. Only a condition the side
                    // table can run is kept there; every other one is the test
                    // region below.
                    if let Some(conditional) = &body_node.conditional
                        && (echoes_values || !value_only(&body.exprs, conditional.condition))
                    {
                        // **A condition that calls or sends is a region of its own
                        // in the stream**, between the header's region and the
                        // body, because a call op parks the region it is in and
                        // the side table has none. The pass boundary jumps to its
                        // `LoopTest`, which opens the header clause; `LoopTested`
                        // decides the pass. Its register is held to past the `END`
                        // as the header's are. A condition that only reads values
                        // lands here too when its clause echoes values (`TRACE`
                        // shows intermediates, or the clause can change the
                        // setting), so its echo ops run in the test; each echo op
                        // checks the setting as it runs, so a `TRACE()` call part
                        // way through the condition echoes the rest as the new
                        // setting says. A comma list is one item at a time, each
                        // decided by its `ListDecide`.
                        let dst = registers.alloc()?;
                        let test = op_index(&ops)?;
                        ops.push(Op::LoopTest {
                            index: instruction_index(index)?,
                            end: 0,
                        });
                        let list = push_list_value(
                            &mut ops,
                            echoes_values,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            &body.exprs,
                            conditional.condition,
                            dst,
                        )?;
                        ops.push(Op::LoopTested {
                            index: instruction_index(index)?,
                            src: dst,
                            list,
                        });
                        let body = op_index(&ops)?;
                        if let Op::LoopTest { end, .. } = &mut ops[usize::cast_from(test)] {
                            *end = body;
                        }
                        loop_test_of[index] = Some(LoopTestOps { test, body });
                    } else if let Some(conditional) = &body_node.conditional
                        && value_only(&body.exprs, conditional.condition)
                    {
                        let dst = registers.alloc()?;
                        let start = op_index(&conditions)?;
                        compile_slot(
                            &mut conditions,
                            false,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            &body.exprs,
                            conditional.condition,
                            dst,
                        )?;
                        debug_assert!(
                            conditions[usize::cast_from(start)..]
                                .iter()
                                .all(|op| matches!(
                                    op,
                                    Op::Const { .. }
                                        | Op::LoadConstant { .. }
                                        | Op::Load { .. }
                                        | Op::Arith { .. }
                                        | Op::Binary { .. }
                                        | Op::Prefix { .. }
                                )),
                            "a compiled loop condition holds an op `Interp::run_condition` does not run"
                        );
                        condition_of[index] = Some(ConditionOps {
                            start,
                            end: op_index(&conditions)?,
                            dst,
                        });
                    }
                    // A repeating loop's `END` carries the op that ends
                    // a pass. `Simple` has no pass to end, and its `END` stays the
                    // delegating `Op::Exec` region, a no-op clause.
                    if let Some(end) = body_node.end
                        && end < len
                        && !matches!(body_node.kind, LoopKind::Simple)
                    {
                        loop_of_end[end] = Some(instruction_index(index)?);
                        // Headers arrive in instruction order, even for nested
                        // loops whose pass boundaries arrive in reverse.
                        #[cfg(feature = "jit")]
                        {
                            loop_slots = index + 1;
                        }
                    }
                    // A labelled block's `END` closes the frame the driver opened
                    // over its body.
                    if let Some(end) = body_node.end
                        && end < len
                        && matches!(body_node.kind, LoopKind::Simple)
                        && body_node.label.is_some()
                    {
                        before[crate::run::block_body_end(body_node, end)].push(Before::BlockEnd);
                    }
                    // Past the `END`, so nothing between here and there can reuse a
                    // register the running loop still reads. A loop whose `END` is
                    // the body's last instruction has nothing to hang the release
                    // on and needs none: there is nothing after it to hand the
                    // registers to.
                    if let Some(end) = body_node.end
                        && end + 1 < len
                    {
                        release_to(&mut release_at[end + 1], outer);
                    }
                }
                // The `IF` clause is its condition and nothing else -- the branch
                // it chooses is not inside it, which is the boundary
                // `run.rs`'s own `If` arm measured (`SIGL` reports the `IF`'s line,
                // not the branch's). So the region is the condition's ops and the
                // jump that reads them, and the register the condition lands in is
                // released at its end.
                InstructionKind::If {
                    condition,
                    false_target,
                    ..
                } => {
                    let targets = if_targets(&body.instructions, *false_target);
                    let mark = registers.mark();
                    let dst = registers.alloc()?;
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let mut patch = |op| {
                        patches.push(Patch {
                            op,
                            target: targets.false_target,
                            kind: PatchKind::IfFalse(index),
                        })
                    };
                    push_condition(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        *condition,
                        instruction_index(index)?,
                        dst,
                        ConditionKeyword::If,
                        &mut patch,
                    )?;
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                    // Only when the false path lands on an `ELSE`: without one,
                    // the true branch's fallthrough is already the resume, and a
                    // jump to where control was going anyway is an op the driver
                    // would execute for nothing.
                    // The boundary is owed either way; the jump only when the
                    // false path lands on an `ELSE`, since without one the true
                    // branch's fallthrough is already the resume and a jump to
                    // where control was going anyway is an op the driver would run
                    // for nothing.
                    let resume = (targets.resume != targets.false_target).then_some(targets.resume);
                    before[targets.false_target].push(Before::ThenEnd {
                        resume,
                        owner: index,
                    });
                    // An `ELSE` branch owes the same boundary at its end as
                    // the true branch does at its own (`r[cond.halt.raise]`
                    // notices a host request there), and the true branch
                    // jumps past it.
                    if let Some(resume) = resume {
                        before[resume].push(Before::ElseEnd { owner: index });
                    }
                }
                // The `SELECT` clause is its `CASE` expression and nothing else,
                // which is the boundary `run.rs`'s own `Select` arm measured
                // (`SIGL` reports the `SELECT`'s line, not the first `WHEN`'s), and
                // a plain `SELECT` has an empty region rather than none, because
                // the clause and its boundary are owed either way.
                InstructionKind::Select {
                    case,
                    whens,
                    otherwise,
                    end,
                    handlers,
                    ..
                } => {
                    let select_end = otherwise_range(len, *end);
                    // Allocated in the *enclosing* scope, before any member
                    // clause's mark is taken, because the last `WHEN`'s test comes
                    // after every earlier `WHEN`'s branch has already run: a
                    // register released at a clause boundary inside the construct
                    // would be handed out again while this one is still live.
                    let outer = registers.mark();
                    let case_reg = match case {
                        Some(_) => Some(registers.alloc()?),
                        None => None,
                    };
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    if let (Some(dst), Some(case)) =
                        (case_reg, case.as_ref().map(|case| body.expr(*case)))
                    {
                        compile_slot(
                            &mut ops,
                            echoes_values,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            &body.exprs,
                            case.id(),
                            dst,
                        )?;
                        ops.push(Op::SelectCase {
                            index: instruction_index(index)?,
                            src: dst,
                        });
                    }
                    close_region(&mut ops, at)?;
                    // Past the whole construct, so nothing between here and the
                    // `END` can reuse the register. A `select_end` of `len` has no
                    // instruction to hang the release on and needs none: there is
                    // nothing after it to hand the register to.
                    if select_end < len {
                        release_to(&mut release_at[select_end], outer);
                    }
                    // Where the scan goes once no listed `WHEN` is left, which is
                    // also where it starts when there is no `WHEN` at all.
                    let no_match = match otherwise {
                        Some(otherwise_index) => {
                            debug_assert!(
                                !before[*otherwise_index]
                                    .iter()
                                    .any(|before| matches!(before, Before::EnterOtherwise(_))),
                                "two SELECTs want a frame opened in front of instruction \
                             {otherwise_index}, so an OTHERWISE belongs to more than one SELECT"
                            );
                            before[*otherwise_index].push(Before::EnterOtherwise(index));
                            // The `OTHERWISE` body's own end, which is the
                            // `SELECT`'s, or its first CATCH or FINALLY clause:
                            // `otherwise_frame` gives that frame this same range.
                            let branches_end = handlers
                                .as_deref()
                                .and_then(crate::run::first_handler)
                                .unwrap_or(select_end);
                            before[branches_end].push(Before::SelectBranchEnd);
                            (*otherwise_index, PatchKind::EnterOtherwise(index))
                        }
                        // Landing on the `END` is what makes 7.3 the `END`'s own
                        // clause rather than this `SELECT`'s.
                        None => (select_end, PatchKind::Enter),
                    };
                    for (position, &when_index) in whens.iter().enumerate() {
                        let (false_target, false_kind) = match whens.get(position + 1) {
                            Some(&next) => (next, PatchKind::Enter),
                            None => no_match,
                        };
                        when_info[when_index] = Some(WhenInfo {
                            select: instruction_index(index)?,
                            case: case_reg,
                            false_target,
                            false_kind,
                        });
                    }
                    // The first listed `WHEN` is the instruction after this one in
                    // every program that parses, so the scan is reached by falling
                    // through and a jump to it would be an op the driver runs for
                    // nothing. Emitted only when it is not -- a `SELECT` with no
                    // listed `WHEN` at all is the case that reaches this.
                    if whens.first() != Some(&(index + 1)) {
                        let (target, kind) = match whens.first() {
                            Some(&first) => (first, PatchKind::Enter),
                            None => no_match,
                        };
                        let op = op_index(&ops)?;
                        ops.push(Op::Jump { target: 0 });
                        patches.push(Patch { op, target, kind });
                    }
                }
                // A **listed** `WHEN`/`WHEN CASE`: one whose `SELECT` collected it,
                // which is what `when_info` holds an entry for. The parser refuses
                // a `WHEN` anywhere else with 9.1, so every one is listed; the
                // arm below is for one that is not.
                InstructionKind::When { .. } | InstructionKind::WhenCase { .. }
                    if when_info[index].is_some() =>
                {
                    let info = when_info[index]
                        .take()
                        .expect("the guard above just observed one");
                    // **Where this `WHEN`'s branch runs out, taken from the
                    // instruction rather than from the `SELECT`'s scan chain.**
                    // `Interp::when_frame` reads `when_targets` for the frame's
                    // own `op_end`, and the two need not agree, so the branch's end
                    // is the instruction's own.
                    before[when_targets(&instruction.kind, len).body_end]
                        .push(Before::SelectBranchEnd);
                    let mark = registers.mark();
                    let dst = registers.alloc()?;
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let mut patch = |op| {
                        patches.push(Patch {
                            op,
                            target: info.false_target,
                            kind: info.false_kind,
                        })
                    };
                    match &instruction.kind {
                        InstructionKind::When { condition, .. } => {
                            push_condition(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *condition,
                                instruction_index(index)?,
                                dst,
                                ConditionKeyword::When,
                                &mut patch,
                            )?;
                            // Closed before `EnterWhen`, which opens the branch's
                            // frame and is the branch's business rather than the
                            // clause's.
                            close_region(&mut ops, at)?;
                        }
                        InstructionKind::WhenCase { values, .. } => {
                            // **Each value is tested as soon as it has its value**, so
                            // a value after the first that matches never runs
                            // (`r[instr.select.case]`). A value's `Op::CaseTest`
                            // stores whether it missed; a match leaves the region
                            // for the branch through the `JumpUnless` behind it, a
                            // miss falls through to the next value, and a miss at
                            // the last falls off the region onto the `Jump` past
                            // the `WHEN`. The jumps leave the region rather than
                            // cross it, because the driver enters a region only at
                            // its `Op::Clause`.
                            // A `WHEN CASE` listed by a plain `SELECT` is one the
                            // parser never builds and `CodeBody::check` refuses.
                            let Some(case) = info.case else {
                                return Err(Emit::Operand);
                            };
                            let src = registers.alloc()?;
                            let mut matched = Vec::new();
                            for &value in values {
                                let scratch = registers.mark();
                                compile_slot(
                                    &mut ops,
                                    echoes_values,
                                    &mut consts,
                                    &mut registers,
                                    &mut hints,
                                    &mut calls,
                                    &mut stack,
                                    plan,
                                    &body.exprs,
                                    value,
                                    src,
                                )?;
                                registers.release(scratch);
                                ops.push(Op::CaseTest {
                                    index: instruction_index(index)?,
                                    case,
                                    src,
                                    dst,
                                });
                                matched.push(op_index(&ops)?);
                                ops.push(Op::JumpUnless {
                                    reg: dst,
                                    target: 0,
                                });
                            }
                            close_region(&mut ops, at)?;
                            patch(op_index(&ops)?);
                            ops.push(Op::Jump { target: 0 });
                            let branch = op_index(&ops)?;
                            for op in matched {
                                ops[usize::cast_from(op)] = Op::JumpUnless {
                                    reg: dst,
                                    target: branch,
                                };
                            }
                        }
                        _ => unreachable!("the guard admits a WHEN or a WHEN CASE only"),
                    }
                    registers.release(mark);
                    ops.push(Op::EnterWhen {
                        select: info.select,
                        when: instruction_index(index)?,
                    });
                }
                // An assignment's clause is its value expression and the write,
                // both inside the region: the write is what the clause *is*, and
                // the boundary that follows it is where a `CALL ON` handler queued
                // by the value expression runs -- measured, the handler sees the
                // assignment already done.
                InstructionKind::Assignment { target, value } => {
                    let mark = registers.mark();
                    let dst = registers.alloc()?;
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    compile_slot(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        *value,
                        dst,
                    )?;
                    let shared = share_tail_key(
                        &mut ops[usize::cast_from(at)..],
                        &body.exprs,
                        *target,
                        *value,
                    );
                    ops.push(Op::Store {
                        index: instruction_index(index)?,
                        at: write_slot(plan, &body.exprs, *target),
                        src: dst,
                        shared,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // A `SAY` is the same shape with the print in place of the write,
                // and one register fewer when it has no expression: the bare form
                // prints a blank line and traces the null string, which is a
                // decision `Op::Say` carries rather than an empty register.
                InstructionKind::Say { expression } => {
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let src = match expression {
                        Some(expression) => {
                            let dst = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *expression,
                                dst,
                            )?;
                            Some(dst)
                        }
                        None => None,
                    };
                    ops.push(Op::Say {
                        index: instruction_index(index)?,
                        src,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // `SIGNAL`, all three forms. The `SAY` shape, with the expression
                // present only for `VALUE` -- and it goes through `compile_slot`
                // like any other, so a `SIGNAL VALUE` whose expression is a
                // literal or a bare symbol reaches the same native op an
                // assignment's value would.
                InstructionKind::Signal(signal) => {
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let src = match &**signal {
                        correxxt_parse::Signal::Value(expression) => {
                            let dst = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *expression,
                                dst,
                            )?;
                            Some(dst)
                        }
                        correxxt_parse::Signal::Label(_) | correxxt_parse::Signal::Trap(_) => None,
                    };
                    ops.push(Op::Signal {
                        index: instruction_index(index)?,
                        src,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // `PARSE`, `ARG` and `PULL`, which are one instruction with three
                // spellings and reach one `exec_parse`. The `SAY` shape, with the
                // expression present only for `PARSE VALUE expr WITH` -- every
                // other source reads a variable, an argument list or a line, none
                // of which is an expression a register could hold. The template then
                // compiles to its walk, with runs for the operands the stream
                // evaluates where `compiled_template` takes it, and otherwise to
                // the walk's opening alone.
                InstructionKind::Parse(parse)
                | InstructionKind::Arg(parse)
                | InstructionKind::Pull(parse) => {
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let src = match &parse.source {
                        ParseSource::Value(Some(expression)) => {
                            let dst = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *expression,
                                dst,
                            )?;
                            Some(dst)
                        }
                        _ => None,
                    };
                    // Whether a line is traced is the walk's to ask as it goes:
                    // the operands' ops carry the echoes a clause that may trace
                    // owes, as any other expression's do.
                    let opening = parse_opening(&body.exprs, parse, plan);
                    let known_traced = matches!(pool, super::trace_flow::Setting::Known(setting)
                    if setting.results() || setting.intermediates());
                    if !known_traced
                        && let Some(scratch) = src
                        && let Some(writes) = plan.literal_parse(index)
                    {
                        debug_assert!(
                            parse
                                .template
                                .iter()
                                .flatten()
                                .flat_map(|trigger| trigger.targets.iter().flatten())
                                .map(|&target| body
                                    .expr(target)
                                    .variable()
                                    .and_then(|id| plan.slot_for_symbol(id)))
                                .eq(writes.iter().map(|&(slot, _)| Some(usize::cast_from(slot)))),
                            "prepared PARSE writes disagree with the target slots in this body's plan"
                        );
                        ops.push(Op::ParseBegin {
                            index: instruction_index(index)?,
                            src: scratch,
                            base: Op::ARG_OMITTED,
                            to: 0,
                            opening: ParseOpening::Literal,
                        });
                        ops.extend(writes.iter().map(|&(slot, value)| Op::ParseStore {
                            slot,
                            value,
                            scratch,
                        }));
                    } else {
                        push_template(
                            body,
                            &mut ops,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            parse,
                            instruction_index(index)?,
                            src,
                            opening,
                            echoes_values,
                            echoes_keyword,
                        )?;
                    }
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // `RETURN` and `EXIT` are the `SAY` shape with a `Flow` in place
                // of the print, and one arm rather than two because the keyword is
                // all that differs -- read off the kind here exactly as `step`'s
                // own `PUSH`/`QUEUE` arm reads its end of the queue.
                InstructionKind::Return { expression } | InstructionKind::Exit { expression } => {
                    let keyword = if matches!(instruction.kind, InstructionKind::Return { .. }) {
                        ReturnKeyword::Return
                    } else {
                        ReturnKeyword::Exit
                    };
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let src = match expression {
                        Some(expression) => {
                            let dst = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *expression,
                                dst,
                            )?;
                            Some(dst)
                        }
                        None => None,
                    };
                    ops.push(Op::Return {
                        index: instruction_index(index)?,
                        src,
                        keyword,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // `PUSH` and `QUEUE` are the `SAY` shape with the queue in place
                // of the print, one arm for the reason the pair above is one.
                InstructionKind::Push { expression } | InstructionKind::Queue { expression } => {
                    let keyword = if matches!(instruction.kind, InstructionKind::Push { .. }) {
                        QueueKeyword::Push
                    } else {
                        QueueKeyword::Queue
                    };
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let src = match expression {
                        Some(expression) => {
                            let dst = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *expression,
                                dst,
                            )?;
                            Some(dst)
                        }
                        None => None,
                    };
                    ops.push(Op::Queue {
                        index: instruction_index(index)?,
                        src,
                        keyword,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // A named or qualified CALL: its arguments' ops, then the call.
                InstructionKind::Call(call)
                    if matches!(&**call, Call::Named { .. } | Call::Qualified { .. }) =>
                {
                    let (args, qualified) = match &**call {
                        Call::Named { args, .. } => (args, false),
                        Call::Qualified { args, .. } => (args, true),
                        _ => unreachable!("the guard above admits only named or qualified calls"),
                    };
                    let reserve_site = |calls: &mut CallLayout| {
                        if qualified {
                            super::UNCACHED_CALL
                        } else {
                            calls.reserve()
                        }
                    };
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    // **The arguments are ops of their own**, exactly as
                    // `NodeKind::Call`'s arm does it.
                    let argc = push_arguments(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        args.iter().copied(),
                        true,
                    )?;
                    ops.push(Op::CallNamed {
                        index: instruction_index(index)?,
                        site: reserve_site(&mut calls),
                        argc,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // `CALL (expr)`: the target's ops and `Op::CallTarget`, which
                // converts and traces it before any argument runs
                // (r[instr.call.expr]), then the arguments' ops, then the call,
                // which searches for the name once they have run.
                InstructionKind::Call(call) if let Call::Dynamic { target, args } = &**call => {
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let name = registers.alloc()?;
                    compile_slot(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        *target,
                        name,
                    )?;
                    ops.push(Op::CallTarget {
                        index: instruction_index(index)?,
                        src: name,
                    });
                    let argc = push_arguments(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        args.iter().copied(),
                        true,
                    )?;
                    ops.push(Op::CallDynamic {
                        index: instruction_index(index)?,
                        src: name,
                        argc,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // A message send as a whole clause: the receiver, the assigned
                // value of the message-assignment form, the arguments, and the
                // send. The term is slot 0 and the assigned value slot 1.
                InstructionKind::Message { term, value } => {
                    // `correxxt-parse` builds this instruction only from a message
                    // term, and its image check refuses any other.
                    let Some(MessageParts {
                        receiver: target,
                        name,
                        scope: super_class,
                        args,
                        cascade,
                    }) = body.exprs.message(*term)
                    else {
                        return Err(Emit::Operand);
                    };
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let recv = registers.alloc()?;
                    compile_slot(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        target,
                        recv,
                    )?;
                    let scope = push_scope(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        super_class,
                        recv,
                    )?;
                    let assigned = match *value {
                        Some(value) => {
                            let src = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                value,
                                src,
                            )?;
                            ops.push(Op::PushArg { src });
                            if echoes_values {
                                ops.push(Op::TraceArgument { src });
                            }
                            1
                        }
                        None => 0,
                    };
                    let argc = push_arguments(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        body.exprs.present(args),
                        true,
                    )?
                    .checked_add(assigned)
                    .ok_or(Width::CallArguments)?;
                    // The message-assignment form sends the term's name with `=`
                    // appended; it is built as one send whatever the term's own
                    // tilde count, so a `~~` written there is not a cascade. A
                    // `~~` instruction leaves its receiver in `RESULT`
                    // (r[instr.message.result]).
                    let (name, form) = match value {
                        Some(_) => ([&name[..], b"="].concat(), SendForm::Assign),
                        None if cascade => (name.to_vec(), SendForm::CascadeClause),
                        None => (name.to_vec(), SendForm::Clause),
                    };
                    let site = calls.reserve_send(&name);
                    let plain = scope == Op::NO_SCOPE && form != SendForm::CascadeClause;
                    ops.push(if plain {
                        Op::Send {
                            site,
                            recv,
                            argc,
                            dst: recv,
                            form,
                        }
                    } else {
                        Op::SendWith {
                            site,
                            recv,
                            argc,
                            dst: recv,
                            scope,
                            form,
                        }
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // `EXPOSE`. No register and no expression slot: the names come
                // out of the instruction, and a `VariableRef::Indirect` reads its
                // selector through `Interp::read_list_selector`, so what this
                // promotion decides is the clause region around it and nothing
                // about the binding.
                InstructionKind::Expose { .. } => {
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    ops.push(Op::Expose {
                        index: instruction_index(index)?,
                    });
                    close_region(&mut ops, at)?;
                }
                // `LEAVE`/`ITERATE`. No register and no expression slot: the name
                // is in the instruction and the origin is captured at run time
                // from the clause the region has open.
                InstructionKind::Leave { .. } | InstructionKind::Iterate { .. } => {
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    ops.push(Op::Escape {
                        index: instruction_index(index)?,
                    });
                    close_region(&mut ops, at)?;
                }
                // The marker instructions: `step` answers `Ok(Flow::Next)` for
                // each and computes nothing, so the clause region is the whole of
                // what they do and it holds no op but its own echo
                // ([`Op::Clause`]'s own doc comment).
                InstructionKind::Nop
                | InstructionKind::Then
                | InstructionKind::Else { .. }
                | InstructionKind::Otherwise
                | InstructionKind::Label { .. } => {
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    close_region(&mut ops, at)?;
                }
                // The `END` of a repeating loop, which the flattened
                // form reaches by falling out of the body rather than by a range
                // check. An `END` closing anything else keeps the delegating
                // `Op::Exec` region below.
                InstructionKind::End { .. } if loop_of_end[index].is_some() => {
                    let owner = loop_of_end[index].expect("the guard just observed it");
                    let owner_index = usize::cast_from(owner);
                    // A loop with CATCH clauses: the `END`'s own clause comes
                    // first, which a CATCH clause runs into once it has ended the
                    // loop; the body's end jumps past it to the pass boundary.
                    if guarded[owner_index] {
                        let at = op_index(&ops)?;
                        let echo = echoes(trace, instruction);
                        ops.push(Op::Clause {
                            index: instruction_index(index)?,
                            end: 0,
                        });
                        push_echo(&mut ops, echo, instruction_index(index)?);
                        ops.push(Op::Exec {
                            index: instruction_index(index)?,
                        });
                        close_region(&mut ops, at)?;
                        loop_next_at[owner_index] = Some(op_index(&ops)?);
                    }
                    ops.push(Op::LoopNext { index: owner });
                }
                // An instruction whose expression is its first act: the
                // expression's ops, then `Op::ExecValue`, which does the rest.
                // A `REPLY` has `Op::ReplyCheck` ahead of them, the check it makes
                // before evaluating.
                kind if let Some(expression) = crate::Interp::exec_value_expression(body, kind) => {
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    if matches!(kind, InstructionKind::Reply { .. }) {
                        ops.push(Op::ReplyCheck {
                            index: instruction_index(index)?,
                        });
                    }
                    let dst = registers.alloc()?;
                    compile_slot(
                        &mut ops,
                        echoes_values,
                        &mut consts,
                        &mut registers,
                        &mut hints,
                        &mut calls,
                        &mut stack,
                        plan,
                        &body.exprs,
                        expression.id(),
                        dst,
                    )?;
                    // An `ADDRESS` that issues a command opens it after its
                    // expression, which writes the command's `>>>` line, and
                    // then resolves its streams one at a time, `INPUT`,
                    // `OUTPUT`, `ERROR`: each expression of its own `WITH`
                    // redirections runs here, above the command's register,
                    // just before the op that resolves its stream
                    // (`r[instr.address.with.using]`,
                    // `r[instr.address.with.stream]`).
                    if let InstructionKind::Address(address) = kind
                        && address.command.is_some()
                        && let Some(io) = &address.io
                    {
                        let at_index = instruction_index(index)?;
                        ops.push(Op::CommandOpen {
                            index: at_index,
                            src: dst,
                        });
                        for (stream, redirection) in [
                            (crate::redirect::Stream::Input, &io.input),
                            (crate::redirect::Stream::Output, &io.output),
                            (crate::redirect::Stream::Error, &io.error),
                        ] {
                            let held = registers.mark();
                            let src = match redirection {
                                correxxt_parse::Redirection::Stream(root)
                                | correxxt_parse::Redirection::Using(root) => {
                                    let value = registers.alloc()?;
                                    compile_slot(
                                        &mut ops,
                                        echoes_values,
                                        &mut consts,
                                        &mut registers,
                                        &mut hints,
                                        &mut calls,
                                        &mut stack,
                                        plan,
                                        &body.exprs,
                                        *root,
                                        value,
                                    )?;
                                    value
                                }
                                _ => Op::ARG_OMITTED,
                            };
                            ops.push(Op::Redirect {
                                index: at_index,
                                stream,
                                src,
                            });
                            registers.release(held);
                        }
                    }
                    // An instruction whose rest can transfer control or run Rexx
                    // code of its own runs as `Op::Exec` does, from the value.
                    ops.push(if crate::Interp::exec_value_transfers(&instruction.kind) {
                        Op::ExecWith {
                            index: instruction_index(index)?,
                            src: dst,
                        }
                    } else {
                        Op::ExecValue {
                            index: instruction_index(index)?,
                            src: dst,
                        }
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // Bare FORWARD has no option expressions to compile. An
                // `ARRAY` of more items than its slots number past the option
                // parts' is a width of the clause.
                InstructionKind::Forward(forward)
                    if forward.array.is_some()
                        || crate::run::forward_option_parts(body, forward)
                            .iter()
                            .any(|(_, expr)| expr.is_some()) =>
                {
                    if forward.array.as_ref().is_some_and(|array| {
                        array.len() > usize::cast_from(u32::from(u16::MAX) - FORWARD_ARRAY_SLOT)
                    }) {
                        return Err(Width::CallArguments.into());
                    }
                    let mark = registers.mark();
                    let at = op_index(&ops)?;
                    let clause = instruction_index(index)?;
                    ops.push(Op::Clause {
                        index: clause,
                        end: 0,
                    });
                    push_echo(&mut ops, echoes(trace, instruction), clause);
                    ops.push(Op::ForwardPart {
                        index: clause,
                        part: ForwardPart::Method,
                        src: Op::ARG_OMITTED,
                    });
                    let scalars = crate::run::forward_option_parts(body, forward);
                    let base = registers.alloc()?;
                    for _ in 1..scalars.iter().filter(|(_, expr)| expr.is_some()).count() {
                        registers.alloc()?;
                    }
                    let mut src = base;
                    for (part, expr) in scalars {
                        let Some(expr) = expr else { continue };
                        compile_slot(
                            &mut ops,
                            echoes_values,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            &body.exprs,
                            expr.id(),
                            src,
                        )?;
                        ops.push(Op::ForwardPart {
                            index: clause,
                            part,
                            src,
                        });
                        src += 1;
                    }
                    if let Some(items) = &forward.array {
                        for item in items {
                            let src = if let Some(expr) = item {
                                let src = registers.alloc()?;
                                compile_slot(
                                    &mut ops,
                                    echoes_values,
                                    &mut consts,
                                    &mut registers,
                                    &mut hints,
                                    &mut calls,
                                    &mut stack,
                                    plan,
                                    &body.exprs,
                                    *expr,
                                    src,
                                )?;
                                src
                            } else {
                                Op::ARG_OMITTED
                            };
                            ops.push(Op::PushArg { src });
                            if echoes_values {
                                ops.push(Op::TraceArgument { src });
                            }
                        }
                    }
                    ops.push(Op::ExecWith {
                        index: clause,
                        src: base,
                    });
                    close_region(&mut ops, at)?;
                    registers.release(mark);
                }
                // A `RAISE` or `THROW` with an expression: each expression's ops
                // into its part's registers, each followed by the `Op::RaisePart`
                // that does what the instruction does with that value before it
                // evaluates the next (its trace line, its conversion, its checks),
                // then `Op::ExecWith`, which raises or throws from what the parts
                // left (r[instr.raise.order], r[instr.throw.trace]). One with none
                // stays the delegating `Op::Exec` region below; one whose parts
                // take more registers than a `u16` counts is a width of the
                // clause.
                InstructionKind::Raise(raise) | InstructionKind::Throw(raise)
                    if let Some(layout) =
                        crate::run::RaiseLayout::of(raise).map_err(Emit::Width)? =>
                {
                    let mark = registers.mark();
                    let at_op = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    let clause = instruction_index(index)?;
                    ops.push(Op::Clause {
                        index: clause,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, clause);
                    let base = registers.alloc()?;
                    for _ in 1..layout.len {
                        registers.alloc()?;
                    }
                    use crate::run::RaisePart;
                    // In the order `r[instr.raise.order]` evaluates them: each
                    // expression into its register and the part that follows it,
                    // or a part with no expression of its own.
                    let at = |offset: Option<u16>| offset.map(|offset| base + offset);
                    let mut steps: Vec<(Option<ExprRef<'_>>, RaisePart, u16)> = Vec::new();
                    fn value<'a>(
                        expr: Option<ExprRef<'a>>,
                        dst: Option<u16>,
                        part: RaisePart,
                    ) -> Option<(Option<ExprRef<'a>>, RaisePart, u16)> {
                        expr.zip(dst).map(|(expr, dst)| (Some(expr), part, dst))
                    }
                    steps.extend(value(
                        raise.rc.as_ref().map(|e| body.expr(*e)),
                        at(layout.code),
                        RaisePart::Code,
                    ));
                    steps.extend(value(
                        raise.description.as_ref().map(|e| body.expr(*e)),
                        at(layout.description),
                        RaisePart::Description,
                    ));
                    steps.extend(value(
                        raise.additional.as_ref().map(|e| body.expr(*e)),
                        at(layout.additional),
                        RaisePart::Additional,
                    ));
                    if let (Some(items), Some(array)) = (&raise.array, at(layout.array)) {
                        for (k, item) in items.iter().enumerate() {
                            let dst = u16::try_from(k + 1)
                                .ok()
                                .and_then(|k| array.checked_add(k))
                                .ok_or(Width::Registers)?;
                            match item {
                                Some(expr) => {
                                    steps.push((Some(body.expr(*expr)), RaisePart::Item, dst))
                                }
                                None => steps.push((None, RaisePart::Item, Op::ARG_OMITTED)),
                            }
                        }
                        steps.push((None, RaisePart::Array, array));
                    }
                    if let Some(result) = &raise.result {
                        steps.extend(value(
                            result.value.as_ref().map(|e| body.expr(*e)),
                            at(layout.result),
                            RaisePart::Result,
                        ));
                    }
                    for (expr, part, src) in steps {
                        if let Some(expr) = expr {
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                expr.id(),
                                src,
                            )?;
                        }
                        // An item's part is its trace lines and nothing else.
                        if part == RaisePart::Item && !echoes_values {
                            continue;
                        }
                        ops.push(Op::RaisePart {
                            index: clause,
                            part,
                            src,
                        });
                    }
                    ops.push(Op::ExecWith {
                        index: clause,
                        src: base,
                    });
                    close_region(&mut ops, at_op)?;
                    registers.release(mark);
                }
                // A `USE ARG` binds one target per op, and a target with a
                // default skips the ops that compute it when its argument is
                // there. A target past the slots a `u16` numbers is a width
                // of the clause.
                InstructionKind::Use(use_)
                    if let Use::Arg {
                        strict, targets, ..
                    } = &**use_ =>
                {
                    if u16::try_from(targets.len()).is_err() {
                        return Err(Width::CallArguments.into());
                    }
                    let at = op_index(&ops)?;
                    let clause = instruction_index(index)?;
                    ops.push(Op::Clause {
                        index: clause,
                        end: 0,
                    });
                    push_echo(&mut ops, echoes(trace, instruction), clause);
                    if *strict {
                        ops.push(Op::UseArg(UseArgOp::CheckCount));
                    }
                    for (slot, target) in targets.iter().enumerate() {
                        let Some(target) = target else { continue };
                        let slot = u16::try_from(slot).expect("the targets fit u16");
                        let bind = op_index(&ops)?;
                        // A message-term target holds its argument, or its
                        // default, in a register of its own, and its parts'
                        // ops and the assignment follow: its `Hold` skips its
                        // default's ops where the argument is there, and, with
                        // no default, the rest where it is not.
                        if message_target(&body.exprs, target.target) {
                            let mark = registers.mark();
                            let held = registers.alloc()?;
                            ops.push(Op::UseArg(UseArgOp::Hold {
                                slot,
                                held,
                                skip: 0,
                            }));
                            if let Some(default) = &target.default {
                                compile_slot(
                                    &mut ops,
                                    echoes_values,
                                    &mut consts,
                                    &mut registers,
                                    &mut hints,
                                    &mut calls,
                                    &mut stack,
                                    plan,
                                    &body.exprs,
                                    *default,
                                    held,
                                )?;
                                ops.push(Op::UseArg(UseArgOp::BindDefault { slot, src: held }));
                            }
                            let defaulted = op_index(&ops)?;
                            push_target_assignment(
                                &mut ops,
                                echoes_values,
                                echoes_keyword,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                target.target,
                                held,
                            )?;
                            let skip = if target.default.is_some() {
                                defaulted
                            } else {
                                op_index(&ops)?
                            } - bind
                                - 1;
                            ops[usize::cast_from(bind)] =
                                Op::UseArg(UseArgOp::Hold { slot, held, skip });
                            registers.release(mark);
                            continue;
                        }
                        ops.push(Op::UseArg(UseArgOp::Bind { slot, skip: 0 }));
                        if let Some(default) = &target.default {
                            let mark = registers.mark();
                            let src = registers.alloc()?;
                            compile_slot(
                                &mut ops,
                                echoes_values,
                                &mut consts,
                                &mut registers,
                                &mut hints,
                                &mut calls,
                                &mut stack,
                                plan,
                                &body.exprs,
                                *default,
                                src,
                            )?;
                            ops.push(Op::UseArg(UseArgOp::BindDefault { slot, src }));
                            let skip = op_index(&ops)? - bind - 1;
                            ops[usize::cast_from(bind)] = Op::UseArg(UseArgOp::Bind { slot, skip });
                            registers.release(mark);
                        }
                    }
                    close_region(&mut ops, at)?;
                }
                // A `GUARD`: the clause is the delegating `Op::Exec`, which
                // reserves or releases the lock and waits for it. A `WHEN`
                // condition's ops follow it in the same region, then
                // `Op::GuardTest`, which judges the value and, where the
                // condition is false, goes back to the `Op::Exec` in the same
                // clause to wait for a change or to test again. A comma list's
                // items are judged by `Op::ListDecide`s, which leave the list's
                // value for the test. Nothing of the condition runs inside a
                // step function.
                InstructionKind::Guard(guard) => {
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    let exec = op_index(&ops)?;
                    ops.push(Op::Exec {
                        index: instruction_index(index)?,
                    });
                    if let Some(condition) = guard.condition {
                        let mark = registers.mark();
                        let dst = registers.alloc()?;
                        let list = push_list_value(
                            &mut ops,
                            echoes_values,
                            &mut consts,
                            &mut registers,
                            &mut hints,
                            &mut calls,
                            &mut stack,
                            plan,
                            &body.exprs,
                            condition,
                            dst,
                        )?;
                        ops.push(Op::GuardTest {
                            index: instruction_index(index)?,
                            src: dst,
                            list,
                            exec,
                        });
                        registers.release(mark);
                    }
                    close_region(&mut ops, at)?;
                }
                // The kinds whose whole execution is one call into
                // `Interp::exec_instruction`. What the promotion decides is the
                // clause region around that call and nothing about the call: the
                // region owes the echo, the boundary, the temps frame, the
                // deadline count and the failing clause's site, and
                // [`Op::Exec`] owes the work.
                InstructionKind::Command { .. }
                | InstructionKind::End { .. }
                | InstructionKind::Catch(_)
                | InstructionKind::Finally { .. }
                | InstructionKind::Drop { .. }
                | InstructionKind::Call(..)
                | InstructionKind::Procedure { .. }
                | InstructionKind::Interpret { .. }
                | InstructionKind::Reply { .. }
                | InstructionKind::Forward { .. }
                | InstructionKind::Raise { .. }
                | InstructionKind::Throw { .. }
                | InstructionKind::Use { .. }
                | InstructionKind::Numeric { .. }
                | InstructionKind::Address { .. }
                | InstructionKind::Trace { .. }
                | InstructionKind::Options { .. } => {
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    ops.push(Op::Exec {
                        index: instruction_index(index)?,
                    });
                    close_region(&mut ops, at)?;
                }
                // A `WHEN` or `WHEN CASE` no `SELECT` collected, which the parser
                // does not produce (9.1). It is compiled as a clause whose
                // `Op::Exec` reaches `Interp::exec_instruction`, which refuses it
                // loudly rather than guessing at its branch.
                InstructionKind::When { .. } | InstructionKind::WhenCase { .. } => {
                    let at = op_index(&ops)?;
                    let echo = echoes(trace, instruction);
                    ops.push(Op::Clause {
                        index: instruction_index(index)?,
                        end: 0,
                    });
                    push_echo(&mut ops, echo, instruction_index(index)?);
                    ops.push(Op::Exec {
                        index: instruction_index(index)?,
                    });
                    close_region(&mut ops, at)?;
                }
            }
            Ok(())
        })();
        match emitted {
            Ok(()) => {}
            Err(Emit::Width(width)) if width.bounds_a_clause() => {
                marks[index] = Marked::Refused { top: opening.0 };
                for owned in owned_by(body, index, guarded[index]) {
                    if marks[owned] == Marked::No {
                        marks[owned] = Marked::Owned;
                    }
                }
                collecting = true;
                registers.release(opening);
                push_raising_region(&mut ops, trace, instruction, index)?;
            }
            Err(Emit::Width(width)) => return Err(Refused::Body(width).into()),
            Err(Emit::Operand) => return Err(Refused::Operand.into()),
        }
    }
    if collecting {
        return Err(Attempt::Clauses);
    }
    // A branch that ends at the body's own end still owes its boundary, and
    // there is no instruction iteration left to emit it in.
    emit_before(
        &mut ops,
        &mut patches,
        &mut landing,
        &mut past_else,
        &mut before[len],
    )?;
    // One entry past the last instruction, pushed after the loop above:
    // the driver's absorption guard is inclusive, so a construct's
    // resume point can be `end`, one past its last instruction, and a table
    // that stopped at `len - 1` would panic there instead of failing loudly
    // at compile.
    let end = op_index(&ops)?;
    op_of.push(end);
    first_op_of.push(end);
    // The value regions go after the body's end, which `op_of` maps the end of
    // the body to: the driver runs a range of instructions only as far as
    // that op, so no fall-through reaches a region, and no jump names one.
    for region in &mut value_regions {
        region.start = region.start.checked_add(end).ok_or(Width::Ops)?;
        region.end = region.end.checked_add(end).ok_or(Width::Ops)?;
    }
    ops.append(&mut value_ops);
    value_regions.sort_by_key(|region| region.root.index());
    // Each CATCH clause is entered at its own first op, past the ops in
    // front of it that the instructions before it owe.
    for info in &mut guards {
        for catch in &mut info.catches {
            catch.entry = first_op_of[catch.index];
        }
        if let Some(finally) = info.finally {
            info.finally_entry = first_op_of[finally];
        }
    }

    for patch in patches {
        // In range for every target: both tables have an entry per
        // instruction plus the end one, and `if_targets` clamps `None` to
        // `len`.
        let target = match patch.kind {
            PatchKind::Enter => first_op_of[patch.target],
            // Every `IF` pushed its `ThenEnd` at the instruction its false
            // path targets, and every instruction's entries and the end
            // one's were emitted above.
            PatchKind::IfFalse(owner) => landing[owner]
                .expect("an IF's ThenEnd is emitted at its false target before patching"),
            // Every `IF` with an `ELSE` pushed its `ElseEnd` where its true
            // path resumes.
            PatchKind::PastElse(owner) => past_else[owner]
                .expect("an IF's ElseEnd is emitted where it resumes before patching"),
            // Likewise every `SELECT` with an `OTHERWISE` pushed its
            // `EnterOtherwise` in front of it.
            PatchKind::EnterOtherwise(select) => {
                landing[select].expect("a SELECT's EnterOtherwise is emitted before patching")
            }
            // Every guarded loop's `END` recorded its `LoopNext` as it
            // compiled, and every `END` compiled before patching.
            PatchKind::LoopNext(owner) => {
                loop_next_at[owner].expect("a guarded loop's LoopNext is emitted before patching")
            }
        };
        match &mut ops[usize::cast_from(patch.op)] {
            Op::Jump { target: slot }
            | Op::JumpUnless { target: slot, .. }
            | Op::ConditionJump { target: slot, .. } => *slot = target,
            _ => unreachable!("a patch names the op it was recorded beside"),
        }
    }

    let openings = clause_openings(body, plan, &register_tops);
    Ok(finish_chunk(
        Finished {
            trace,
            settled,
            #[cfg(debug_assertions)]
            settings: settings.into(),
            #[cfg(feature = "jit")]
            loop_slots,
            ops,
            op_of,
            registers,
            openings,
            consts,
            hints,
            calls,
            conditions,
            condition_of,
            loop_test_of,
            guards,
            value_regions,
        },
        widths,
        &body.exprs,
        Some(body),
        end,
    )?)
}

/// What one compile has emitted, which [`finish_chunk`] checks and turns into
/// a [`Chunk`].
struct Finished<'a> {
    trace: ChunkTrace,
    settled: bool,
    #[cfg(feature = "jit")]
    loop_slots: usize,
    #[cfg(debug_assertions)]
    settings: Box<[super::trace_flow::Setting]>,
    ops: Vec<Op>,
    op_of: Vec<u32>,
    registers: Registers,
    openings: Box<[super::ClauseOpening]>,
    consts: Constants<'a>,
    hints: HintLayout,
    calls: CallLayout,
    conditions: Vec<Op>,
    condition_of: Vec<Option<ConditionOps>>,
    loop_test_of: Vec<Option<LoopTestOps>>,
    guards: Vec<GuardInfo>,
    value_regions: Vec<ValueRegion>,
}

/// The [`Chunk`] of `finished`, the ops of a body whose value regions start at
/// `body_end`, once its body-wide tables are within `widths` and its op stream
/// holds every invariant `compile` asserts.
///
/// `clauses` is the body whose clauses the ops compile; a value chunk
/// ([`compile_value`]) has `None`, as it compiles no clause, so no node op of
/// it lies in a clause region.
fn finish_chunk(
    finished: Finished<'_>,
    widths: Widths,
    exprs: &Exprs,
    clauses: Option<&CodeBody>,
    body_end: u32,
) -> Result<Chunk, Refused> {
    let Finished {
        trace,
        settled,
        #[cfg(feature = "jit")]
        loop_slots,
        #[cfg(debug_assertions)]
        settings,
        ops,
        op_of,
        registers,
        openings,
        consts,
        hints,
        calls,
        conditions,
        condition_of,
        loop_test_of,
        guards,
        value_regions,
    } = finished;
    // **The body-wide tables are checked once, against the finished body.**
    // Their entries never fail as they are taken, so every clause compiled in
    // full and these lengths are the body's own.
    check_body_widths([
        (
            ops.len() + conditions.len() + 2 * (consts.folded + consts.joins) + consts.reused,
            widths.ops,
            Width::Ops,
        ),
        (consts.values.len(), widths.constants, Width::Constants),
        (
            hints.len() + consts.folded,
            widths.arithmetic_sites,
            Width::ArithmeticSites,
        ),
        (calls.send_names.len(), widths.send_sites, Width::SendSites),
    ])?;

    assert_trace_ops_open_a_clause_region(&ops);
    assert_literal_echoes_follow_their_load(&ops);
    assert_read_echoes_follow_their_load(&ops);
    assert_operator_echoes_follow_their_op(&ops);
    assert_prefix_echoes_follow_their_op(&ops);
    assert_call_echoes_follow_their_op(&ops);
    assert_keyword_echoes_precede_their_value(&ops);
    assert_region_ops_name_their_clause(&ops);
    // Debug builds only: unlike the checks beside it, it walks and sorts
    // every region's slots, a cost every compile pays, `INTERPRET`'s
    // included. Its own tests call it directly, in every profile.
    if cfg!(debug_assertions)
        && let Some(body) = clauses
    {
        assert_node_ops_lie_in_their_clause(body, &ops);
    }
    assert_exec_regions_hold_nothing_else(&ops);
    assert_value_regions_stand_apart(exprs, &ops, body_end, &value_regions);

    let consts = consts.values;
    // Sized from the ops rather than from the program's symbol table, which
    // `compile` does not have. Both the main stream and side-table conditions
    // cache constant symbols, so use the widest id either of them names.
    // `Chunk::interned_symbols` has why the gap in front of a high id is the
    // right trade.
    let widest_constant_symbol = ops
        .iter()
        .chain(&conditions)
        .filter_map(|op| match op {
            Op::LoadConstant { symbol, .. } => Some(symbol.index()),
            _ => None,
        })
        .max();
    let registers = registers.high_water();
    let plain = super::drive::plain::plain_clauses(
        &ops,
        &openings,
        clauses.map(|body| &body.instructions[..]),
    );
    Ok(Chunk::from_code(std::sync::Arc::new(ChunkCode {
        trace,
        settled,
        #[cfg(feature = "jit")]
        loop_slots,
        #[cfg(debug_assertions)]
        settings,
        ops: super::valid::ValidOps::new(ops, registers)?,
        op_of,
        registers,
        plain_initial: plain,
        openings,
        symbol_slots: widest_constant_symbol.map_or(0, |widest| widest + 1),
        consts,
        hint_layout: hints,
        call_layout: calls,
        conditions: super::valid::ValidOps::new(conditions, registers)?,
        condition_of: condition_of.into_boxed_slice(),
        loop_test_of: loop_test_of.into_boxed_slice(),
        guards: (!guards.is_empty())
            .then(|| Box::new(guards.into_iter().map(std::sync::Arc::new).collect())),
        value_regions: (!value_regions.is_empty())
            .then(|| Box::new(value_regions.into_boxed_slice())),
    })))
}

/// That no label lies inside the branches the `IF` or listed `WHEN` at
/// `index` chooses between, which is what lets a marked one drop its branch's
/// end jump.
fn debug_assert_no_label_in_branch(body: &CodeBody, index: usize) {
    if !cfg!(debug_assertions) {
        return;
    }
    let instructions = &body.instructions;
    let end = match &instructions[index].kind {
        InstructionKind::If { false_target, .. } => if_targets(instructions, *false_target).resume,
        kind @ (InstructionKind::When { .. } | InstructionKind::WhenCase { .. }) => {
            when_targets(kind, instructions.len()).body_end
        }
        _ => return,
    };
    debug_assert!(
        !instructions[index + 1..end]
            .iter()
            .any(|instruction| matches!(instruction.kind, InstructionKind::Label { .. })),
        "a label inside the branches of the marked clause {index}"
    );
}

/// The region of a clause marked as refused: its echo and the op that raises
/// `SYNTAX 5` there, so it is traced, trapped and located as the clause is,
/// and raises only if it runs.
fn push_raising_region(
    ops: &mut Vec<Op>,
    trace: ChunkTrace,
    instruction: &Instruction,
    index: usize,
) -> Result<(), Width> {
    let at = op_index(ops)?;
    let clause = instruction_index(index)?;
    ops.push(Op::Clause {
        index: clause,
        end: 0,
    });
    push_echo(ops, echoes(trace, instruction), clause);
    ops.push(Op::Exhausted { index: clause });
    close_region(ops, at)
}

/// The first of `counts` past its width: each entry is a table's length, its
/// width and the width it names.
fn check_body_widths(counts: [(usize, u32, Width); 4]) -> Result<(), Width> {
    match counts
        .into_iter()
        .find(|&(len, width, _)| len > usize::cast_from(width))
    {
        Some((_, _, width)) => Err(width),
        None => Ok(()),
    }
}

/// A chunk of one value region, the slot of `exprs` rooted at `root`, for an
/// expression no chunk compiled with its clause: a stored `ADDRESS ... WITH`
/// redirection, evaluated at each command it applies to in the code it was
/// stored from (`r[instr.address.with.set]`), which
/// [`crate::Interp::run_value_chunk`] runs, and a `::CONSTANT` expression,
/// outside any code body (`r[dir.constant.expression]`), which
/// [`crate::Interp::run_kept_value_chunk`] runs. The chunk has no clause of
/// its own; its region is the whole stream.
///
/// `settled` is [`compile`]'s: `false` keeps every echo op with its run-time
/// gate, for a value whose setting is not the one `trace` names.
pub(crate) fn compile_value(
    exprs: &Exprs,
    root: ExprId,
    plan: &Plan,
    trace: ChunkTrace,
    settled: bool,
) -> Result<Chunk, Refused> {
    let widths = Widths::current();
    let mut ops = Vec::new();
    let mut value_regions = Vec::new();
    let mut consts = Constants::new();
    let mut registers = Registers::new(widths.registers);
    let mut hints = HintLayout::new();
    let mut calls = CallLayout::new();
    let mut stack = PendingStack::take();
    let echoes_values = !settled || trace.intermediates();
    compile_value_region(
        &mut ops,
        &mut value_regions,
        echoes_values,
        &mut consts,
        &mut registers,
        &mut hints,
        &mut calls,
        &mut stack,
        plan,
        exprs,
        root,
    )
    .map_err(|emit| match emit {
        Emit::Width(width) => Refused::Body(width),
        Emit::Operand => Refused::Operand,
    })?;
    finish_chunk(
        Finished {
            trace,
            settled,
            #[cfg(debug_assertions)]
            settings: Box::new([]),
            #[cfg(feature = "jit")]
            loop_slots: 0,
            ops,
            // The body's end, which a region lies past: the stream holds no
            // clause before it.
            op_of: vec![0],
            registers,
            openings: Box::new([]),
            consts,
            hints,
            calls,
            conditions: Vec::new(),
            condition_of: Vec::new(),
            loop_test_of: Vec::new(),
            guards: Vec::new(),
            value_regions,
        },
        widths,
        exprs,
        None,
        0,
    )
}

/// The value region of the slot rooted at `root` ([`Chunk::value_region`]):
/// its ops into `value_ops`, ending in [`Op::Answer`]. No value region is
/// built for a condition, so a comma list is refused. Its registers are allocated from the top in force, above every
/// register the clause holds while the region runs, and released after it.
/// Its echo ops follow the clause's `echoes_values`, as the stream's do.
#[expect(
    clippy::too_many_arguments,
    reason = "the expression emitter's state plus the region sinks"
)]
fn compile_value_region<'a>(
    value_ops: &mut Vec<Op>,
    value_regions: &mut Vec<ValueRegion>,
    echoes_values: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    root: ExprId,
) -> Result<(), Emit> {
    let mark = registers.mark();
    let dst = registers.alloc()?;
    let start = op_index(value_ops)?;
    compile_slot(
        value_ops,
        echoes_values,
        consts,
        registers,
        hints,
        calls,
        stack,
        plan,
        exprs,
        root,
        dst,
    )?;
    value_ops.push(Op::Answer { src: dst });
    registers.release(mark);
    value_regions.push(ValueRegion {
        root,
        start,
        end: op_index(value_ops)?,
    });
    Ok(())
}

/// Whether `target` is a message term, whose parts the stream evaluates
/// when it is assigned.
fn message_target(exprs: &Exprs, target: ExprId) -> bool {
    matches!(exprs.node(target).kind(), NodeKind::Message { .. })
}

/// The ops that assign the value in register `value` through the
/// message-term target `target` of a `PARSE` or `USE ARG`: its receiver's,
/// its scope's and each argument's, in that order, each into a register of
/// its own and each argument's followed by the `>>>` line it owes, and the
/// [`Op::Send`] or, for a traced or scoped one, the [`Op::AssignTarget`] that
/// sends the setter. They run when the target is
/// assigned, after the targets before it (`r[parse.templates.targets]`,
/// `r[instr.use.message]`).
#[expect(
    clippy::too_many_arguments,
    reason = "the emission sinks, the plan a read resolves against, the target and its value"
)]
fn push_target_assignment<'a>(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    echoes_results: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    target: ExprId,
    value: u16,
) -> Result<(), Emit> {
    let Some(MessageParts {
        receiver,
        name,
        scope: super_class,
        args,
        ..
    }) = exprs.message(target)
    else {
        unreachable!("push_target_assignment is given a message term");
    };
    // Where no result is traced, an unscoped setter is sent as the message
    // instruction `receiver~name = value` sends it: from a site of its own,
    // with a method in Rexx run in the driver's loop. That instruction traces
    // its arguments as `>A>` lines and not as results, and checks a `:scope`
    // before them and not after.
    if !echoes_results && !echoes_values && super_class.is_none() {
        let mark = registers.mark();
        let recv = registers.alloc()?;
        compile_slot(
            ops,
            echoes_values,
            consts,
            registers,
            hints,
            calls,
            stack,
            plan,
            exprs,
            receiver,
            recv,
        )?;
        ops.push(Op::PushArg { src: value });
        let argc = push_arguments(
            ops,
            echoes_values,
            consts,
            registers,
            hints,
            calls,
            stack,
            plan,
            exprs,
            exprs.present(args),
            true,
        )?
        .checked_add(1)
        .ok_or(Width::CallArguments)?;
        let site = calls.reserve_send(&[&name[..], b"="].concat());
        ops.push(Op::Send {
            site,
            recv,
            argc,
            dst: recv,
            form: SendForm::Target,
        });
        registers.release(mark);
        return Ok(());
    }
    let first = 1 + usize::from(super_class.is_some());
    let count = u16::try_from(first + args.len()).map_err(|_| Width::CallArguments)?;
    let mark = registers.mark();
    let parts = registers.alloc()?;
    for _ in 1..count {
        registers.alloc()?;
    }
    let roots = std::iter::once(Some(receiver))
        .chain(super_class.map(Some))
        .chain(exprs.present(args));
    for (at, root) in roots.enumerate() {
        let dst = parts + u16::try_from(at).expect("the parts fit u16");
        match root {
            Some(root) => compile_slot(
                ops,
                echoes_values,
                consts,
                registers,
                hints,
                calls,
                stack,
                plan,
                exprs,
                root,
                dst,
            )?,
            None => {
                ops.push(Op::TargetArgument {
                    src: Op::ARG_OMITTED,
                });
                continue;
            }
        }
        if at >= first {
            ops.push(Op::TargetArgument { src: dst });
        }
    }
    ops.push(Op::AssignTarget {
        node: target,
        value,
        parts,
        count,
    });
    registers.release(mark);
    Ok(())
}

/// Whether the slot rooted at `root` is built from reads, literals and
/// operators alone, which is what [`crate::ir::ChunkCode::conditions`] may hold: no call,
/// which would have to park the driver, and no comma list, whose elements are
/// judged one by one.
fn value_only(exprs: &Exprs, root: ExprId) -> bool {
    exprs.range(root).iter().all(|node| {
        matches!(
            node.kind(),
            NodeKind::Literal(_)
                | NodeKind::Constant(_)
                | NodeKind::Variable(_)
                | NodeKind::Stem(_)
                | NodeKind::Compound(_)
                | NodeKind::DotVariable(_)
                | NodeKind::Binary { .. }
                | NodeKind::Prefix { .. }
        )
    })
}

/// A condition branches out of its one clause region when any of its values
/// is false. A comma list's item count is stored nowhere, so it has no width.
#[expect(
    clippy::too_many_arguments,
    reason = "the expression emitter's state plus the branch patch"
)]
fn push_condition<'a>(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    condition: ExprId,
    index: u32,
    dst: u16,
    keyword: ConditionKeyword,
    patch: &mut impl FnMut(u32),
) -> Result<(), Emit> {
    let list = match *exprs.node(condition).kind() {
        NodeKind::Logical(items) => Some(items),
        _ => None,
    };
    let comma_list = list.is_some();
    // A comma list's items, or the condition as its one item, read from the
    // arena as they are compiled.
    let mut items = list
        .into_iter()
        .flat_map(|items| exprs.items(items).flatten())
        .chain((!comma_list).then_some(condition))
        .peekable();
    while let Some(item) = items.next() {
        compile_slot(
            ops,
            echoes_values,
            consts,
            registers,
            hints,
            calls,
            stack,
            plan,
            exprs,
            item,
            dst,
        )?;
        let keyword = if !comma_list {
            keyword
        } else if items.peek().is_none() {
            ConditionKeyword::ListLast
        } else {
            ConditionKeyword::ListItem
        };
        patch(op_index(ops)?);
        ops.push(Op::ConditionJump {
            index,
            reg: dst,
            keyword,
            target: 0,
        });
    }
    Ok(())
}

/// The ops that leave the value of `condition` in register `dst`, in a
/// clause's own stream: its slot's ops, or, for a comma list, each item's
/// ops followed by its [`Op::ListDecide`], a false item skipping to the op
/// behind the last item's. Answers whether `condition` is a comma list.
#[expect(
    clippy::too_many_arguments,
    reason = "compile_slot's own, which each item is compiled with"
)]
fn push_list_value<'a>(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    condition: ExprId,
    dst: u16,
) -> Result<bool, Emit> {
    let items: Vec<ExprId> = match *exprs.node(condition).kind() {
        NodeKind::Logical(items) => exprs.items(items).flatten().collect(),
        _ => {
            compile_slot(
                ops,
                echoes_values,
                consts,
                registers,
                hints,
                calls,
                stack,
                plan,
                exprs,
                condition,
                dst,
            )?;
            return Ok(false);
        }
    };
    let mut decides = Vec::with_capacity(items.len());
    for (item_at, &item) in items.iter().enumerate() {
        compile_slot(
            ops,
            echoes_values,
            consts,
            registers,
            hints,
            calls,
            stack,
            plan,
            exprs,
            item,
            dst,
        )?;
        decides.push(op_index(ops)?);
        ops.push(Op::ListDecide {
            src: dst,
            last: item_at + 1 == items.len(),
            skip: 0,
        });
    }
    // Each false item skips to the op behind the last item's test.
    let behind = op_index(ops)?;
    for decide in decides {
        if let Op::ListDecide { skip, .. } = &mut ops[usize::cast_from(decide)] {
            *skip = behind - decide - 1;
        }
    }
    Ok(true)
}

/// How the opening of `parse` takes it, from what the template and the plan
/// already say. A `PARSE VAR` name with a dot in it is a stem or a compound,
/// which the plan splits; `PARSE VAR name w1 ... rest` keeps the engine's own
/// walk for that shape, whatever the name, unless a target is a message term.
fn parse_opening(exprs: &Exprs, parse: &correxxt_parse::Parse, plan: &Plan) -> ParseOpening {
    match &parse.source {
        ParseSource::Value(_) => ParseOpening::Value,
        ParseSource::Var(id) => {
            if engine_words(exprs, parse) {
                ParseOpening::Engine
            } else if plan.compound(*id).is_some() {
                ParseOpening::Compound
            } else if plan.slot_for_symbol(*id).is_some() && split_template(exprs, parse, plan) {
                ParseOpening::Split
            } else {
                ParseOpening::Var
            }
        }
        ParseSource::Arg => ParseOpening::Arg,
        ParseSource::LineIn | ParseSource::Pull | ParseSource::Source | ParseSource::Version => {
            ParseOpening::Line
        }
    }
}

/// Whether `parse` is `PARSE VAR name w1 ... rest` with no message-term
/// target, which the template engine has a walk of its own for.
fn engine_words(exprs: &Exprs, parse: &correxxt_parse::Parse) -> bool {
    use correxxt_parse::TriggerPlace;
    matches!(
        parse.template.as_slice(),
        [Some(trigger)] if trigger.place == TriggerPlace::Rest
            && !trigger.targets.iter().flatten().any(|&target| message_target(exprs, target))
    )
}

/// A complete two-piece split with no operand or assignment that can
/// suspend the template. The source and delimiter still need runtime checks.
fn split_template(exprs: &Exprs, parse: &correxxt_parse::Parse, plan: &Plan) -> bool {
    use correxxt_parse::TriggerPlace;
    let [Some(left), Some(right)] = parse.template.as_slice() else {
        return false;
    };
    let (TriggerPlace::Text(pattern), TriggerPlace::Rest, [Some(a)], [Some(b)]) = (
        left.place,
        right.place,
        left.targets.as_slice(),
        right.targets.as_slice(),
    ) else {
        return false;
    };
    !parse.upper
        && !parse.lower
        && [pattern, *a, *b].into_iter().all(|expr| {
            matches!(exprs.node(expr).kind(), NodeKind::Variable(id)
            if plan.compound(*id).is_none() && plan.slot_for_symbol(*id).is_some())
        })
}

/// Whether the template of `parse` is walked by [`Op::ParseBegin`] and its
/// [`Op::ParseRun`]s: a source the compiled walk reads in place, folded or
/// not, and a template an op can count. `PARSE VAR name w1 ... rest` keeps the
/// template engine's own walk for that shape where no target is a message
/// term.
fn compiled_template(exprs: &Exprs, parse: &correxxt_parse::Parse) -> bool {
    let source = match &parse.source {
        ParseSource::Var(_) => !engine_words(exprs, parse),
        ParseSource::Value(_)
        | ParseSource::Arg
        | ParseSource::LineIn
        | ParseSource::Pull
        | ParseSource::Source
        | ParseSource::Version => true,
    };
    source && u16::try_from(parse.template.len()).is_ok()
}

/// The ops of a `PARSE`: the walk's opening, alone for an opening that hands
/// the clause to the engine and otherwise, for a template
/// [`compiled_template`] accepts, the opening, which walks the entries up to
/// the first with an operand that is not a literal, and per such entry its
/// operand's ops and the run from it to the next. An operand's ops follow the
/// run before it, because it is evaluated after the earlier pieces' targets
/// are assigned (`r[parse.patterns.variable]`). A literal or a simple
/// variable is read where its run reaches it, as the template engine reads
/// it. A message-term target stops the run it is in the same way: its parts'
/// ops and the setter's send follow, then a run that goes on
/// from the target after it.
#[expect(
    clippy::too_many_arguments,
    reason = "the emission sinks, the plan an operand's reads resolve against, the clause the \
              ops name, how its opening takes it, and whether its operands' ops echo"
)]
fn push_template<'a>(
    body: &'a CodeBody,
    ops: &mut Vec<Op>,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    parse: &'a correxxt_parse::Parse,
    index: u32,
    src: Option<u16>,
    opening: ParseOpening,
    echoes: bool,
    echoes_results: bool,
) -> Result<(), Emit> {
    let runs = opening != ParseOpening::Engine && compiled_template(&body.exprs, parse);
    /// The operand of `entry` that the stream evaluates: one that is not a
    /// literal or a simple variable, which the walk reads where it reaches
    /// it, as the template engine reads them.
    fn evaluated<'a>(
        body: &'a CodeBody,
        entry: &'a Option<correxxt_parse::ParseTrigger>,
    ) -> Option<ExprRef<'a>> {
        entry
            .as_ref()
            .and_then(|trigger| trigger.place.expression())
            .map(|operand| body.expr(operand))
            .filter(|operand| {
                !matches!(
                    body.exprs.node(operand.id()).kind(),
                    NodeKind::Literal(_) | NodeKind::Constant(_) | NodeKind::Variable(_)
                )
            })
    }
    let width = |at: usize| u16::try_from(at).map_err(|_| Width::Template);
    /// Where the walk stops for the stream: at an entry whose operand the
    /// stream evaluates, which a run then starts at, and at a message-term
    /// target, whose parts the stream evaluates and assigns before a run
    /// goes on from the target after it.
    enum Stop<'a> {
        Operand(usize, ExprRef<'a>),
        Target(usize, ExprId),
    }
    // The walk's stops in the order it reaches them, and the template's end.
    // A template the walk runs whole has none.
    let mut stops = Vec::new();
    if runs {
        for (at, entry) in parse.template.iter().enumerate() {
            if let Some(operand) = evaluated(body, entry) {
                stops.push(Stop::Operand(at, operand));
            }
            let targets = entry
                .iter()
                .flat_map(|trigger| trigger.targets.iter().flatten());
            for &target in targets {
                if message_target(&body.exprs, target) {
                    stops.push(Stop::Target(at, target));
                }
            }
        }
    }
    let end = parse.template.len();
    // Where the run from stop `at` on ends: the next entry whose operand the
    // stream evaluates, or the template's end. A run ends early, at a
    // message-term target, where it reaches one.
    let to = |at: usize| {
        let next = stops[at..].iter().find_map(|stop| match stop {
            Stop::Operand(entry, _) => Some(*entry),
            Stop::Target(..) => None,
        });
        width(next.unwrap_or(end))
    };
    let base = if stops.is_empty() {
        Op::ARG_OMITTED
    } else {
        let kept = if stops.iter().any(|stop| matches!(stop, Stop::Target(..))) {
            crate::parse_template::STOPPING_WALK_REGISTERS
        } else {
            crate::parse_template::WALK_REGISTERS
        };
        let base = registers.alloc()?;
        for _ in 1..kept {
            registers.alloc()?;
        }
        base
    };
    ops.push(Op::ParseBegin {
        index,
        src: src.unwrap_or(Op::ARG_OMITTED),
        base,
        to: to(0)?,
        opening,
    });
    for (at, stop) in stops.iter().enumerate() {
        match *stop {
            Stop::Operand(from, operand) => {
                let mark = registers.mark();
                let dst = registers.alloc()?;
                compile_slot(
                    ops,
                    echoes,
                    consts,
                    registers,
                    hints,
                    calls,
                    stack,
                    plan,
                    &body.exprs,
                    operand.id(),
                    dst,
                )?;
                registers.release(mark);
                ops.push(Op::ParseRun {
                    index,
                    base,
                    from: width(from)?,
                    to: to(at + 1)?,
                    operand: dst,
                });
            }
            Stop::Target(from, target) => {
                push_target_assignment(
                    ops,
                    echoes,
                    echoes_results,
                    consts,
                    registers,
                    hints,
                    calls,
                    stack,
                    plan,
                    &body.exprs,
                    target,
                    base + crate::parse_template::HELD,
                )?;
                ops.push(Op::ParseRun {
                    index,
                    base,
                    from: width(from)?,
                    to: to(at + 1)?,
                    operand: Op::ARG_OMITTED,
                });
            }
        }
    }
    Ok(())
}
/// How many arguments a message node with `children` children passes: all
/// but its receiver and, where `scoped`, its scope.
fn message_argc(children: usize, scoped: bool) -> usize {
    children - 1 - usize::from(scoped)
}

/// The ops that push each of `args`, an instruction's own list or a message
/// instruction's arguments, onto the driver's argument stack, and the `>A>`
/// line each owes: an omitted position's too where `trace_omitted`. Each
/// present one is a slot of its own, in a register of its own. Answers how
/// many were pushed.
#[expect(
    clippy::too_many_arguments,
    reason = "the emission sinks and the plan a read resolves its slot against"
)]
fn push_arguments<'a>(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    args: impl ExactSizeIterator<Item = Option<ExprId>>,
    trace_omitted: bool,
) -> Result<u16, Emit> {
    let argc = u16::try_from(args.len()).map_err(|_| Width::CallArguments)?;
    for arg in args {
        let src = match arg {
            None => Op::ARG_OMITTED,
            Some(expr) => {
                let src = registers.alloc()?;
                compile_slot(
                    ops,
                    echoes_values,
                    consts,
                    registers,
                    hints,
                    calls,
                    stack,
                    plan,
                    exprs,
                    expr,
                    src,
                )?;
                src
            }
        };
        ops.push(Op::PushArg { src });
        // Behind the argument's own ops, so its `>L>`/`>V>` lines print
        // first (`r[instr.call.args]`).
        if echoes_values && (trace_omitted || src != Op::ARG_OMITTED) {
            ops.push(Op::TraceArgument { src });
        }
    }
    Ok(argc)
}

/// The ops of a message instruction's `:scope` override, if it has one, into
/// a register of their own, and its check against the receiver in `recv`;
/// answers that register, or [`Op::NO_SCOPE`].
#[expect(
    clippy::too_many_arguments,
    reason = "the emission sinks, the plan a read resolves its slot against, and the receiver"
)]
fn push_scope<'a>(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    scope: Option<ExprId>,
    recv: u16,
) -> Result<u16, Emit> {
    let Some(scope) = scope else {
        return Ok(Op::NO_SCOPE);
    };
    let reg = registers.alloc()?;
    compile_slot(
        ops,
        echoes_values,
        consts,
        registers,
        hints,
        calls,
        stack,
        plan,
        exprs,
        scope,
        reg,
    )?;
    ops.push(Op::SendScope { recv, scope: reg });
    Ok(reg)
}

thread_local! {
    /// The storage of the last [`PendingStack`] dropped on this thread, so a
    /// program that compiles many bodies, such as `INTERPRET` in a loop,
    /// allocates its pending-operand stack once rather than once per compile.
    static PENDING: std::cell::Cell<Vec<Pending>> = const { std::cell::Cell::new(Vec::new()) };
}

/// A pending-operand stack whose storage is this thread's [`PENDING`]: taken
/// empty, and put back emptied when dropped, on every way out of a compile.
struct PendingStack(Vec<Pending>);

impl PendingStack {
    /// The most capacity a dropped stack keeps for the next compile; a stack
    /// that grew past it for one deep expression is freed instead.
    const KEPT: usize = 256;

    fn take() -> PendingStack {
        let mut stack = PENDING.take();
        stack.clear();
        PendingStack(stack)
    }
}

impl Drop for PendingStack {
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.0);
        if stack.capacity() <= Self::KEPT {
            stack.clear();
            // During the thread's own teardown there is nothing to keep it for.
            let _ = PENDING.try_with(|kept| kept.set(stack));
        }
    }
}

impl std::ops::Deref for PendingStack {
    type Target = Vec<Pending>;

    fn deref(&self) -> &Vec<Pending> {
        &self.0
    }
}

impl std::ops::DerefMut for PendingStack {
    fn deref_mut(&mut self) -> &mut Vec<Pending> {
        &mut self.0
    }
}

/// A node of a slot that has run and whose parent has not: an operand of an
/// operator still to come.
struct Pending {
    /// The register holding the node's value, or `None` for an omitted
    /// position that took none.
    reg: Option<u16>,
    /// The register top before the node's subtree took any register, which
    /// releasing to frees everything the subtree still holds.
    mark: Mark,
}

/// How many children a node of `kind` has.
fn child_count(exprs: &Exprs, kind: &NodeKind) -> usize {
    match kind {
        NodeKind::Prefix { .. } => 1,
        NodeKind::Binary { .. } => 2,
        NodeKind::Call { args, .. }
        | NodeKind::QualifiedCall { args, .. }
        | NodeKind::Message { children: args, .. }
        | NodeKind::List(args)
        | NodeKind::Logical(args) => exprs.edges(*args).len(),
        NodeKind::Literal(_)
        | NodeKind::Constant(_)
        | NodeKind::Variable(_)
        | NodeKind::Stem(_)
        | NodeKind::Compound(_)
        | NodeKind::DotVariable(_)
        | NodeKind::VariableReference { .. }
        | NodeKind::ClassResolver { .. }
        | NodeKind::Omitted => 0,
    }
}

/// The ops that leave the slot rooted at `root` in register `dst`.
///
/// **One pass over the slot's range, in index order**, which is evaluation
/// order with every node after its children: no recursion, so a chain as long
/// as the parser accepts costs heap rather than stack. `stack` holds one
/// [`Pending`] per node that has run and whose parent has not, which are
/// exactly the operands of the operators still to come; a node with `c`
/// children finds them as the top `c` entries, its first child lowest. The
/// attempt owns `stack` and hands the same one to every slot, so its
/// allocation is made once per attempt rather than once per slot; a slot
/// clears it on entry, because a width refusal leaves the refused slot's
/// entries behind.
///
/// **A node's value lands in its first child's register**, and only a later
/// child takes a register of its own, which is what keeps a left-nested
/// chain's register cost at two however long it runs: each operator writes
/// its result back into the register the next one reads as its left. An op
/// reads every source before it writes its destination, which is the whole of
/// what makes the aliasing safe. The slot's first node takes `dst`, so the
/// root's value ends there.
///
/// **A later child's register is held until its parent's op has run**: a
/// call's, send's or list's arguments are read from their registers by a
/// builtin the JIT calls in place, as well as pushed, and a release any
/// earlier would hand one out to the next argument. An omitted position takes
/// no register; a call or list whose first position is omitted releases its
/// arguments' registers once they are pushed, and its result takes the lowest
/// of them, which the op writes only after reading its arguments.
#[expect(
    clippy::too_many_arguments,
    reason = "the emission sinks, the plan a read resolves its slot against, and the slot"
)]
fn compile_slot<'a>(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    consts: &mut Constants<'a>,
    registers: &mut Registers,
    hints: &mut HintLayout,
    calls: &mut CallLayout,
    stack: &mut Vec<Pending>,
    plan: &Plan,
    exprs: &'a Exprs,
    root: ExprId,
    dst: u16,
) -> Result<(), Emit> {
    let first = exprs.node(root).first();
    let start = ops.len();
    stack.clear();
    for id in exprs.ids(root) {
        let node = exprs.node(id);
        let kind = node.kind();
        let at = stack.len() - child_count(exprs, kind);
        let omitted = matches!(kind, NodeKind::Omitted);
        let (reg, mark) = match stack.get(at) {
            None => {
                let mark = registers.mark();
                let reg = if id == first {
                    Some(dst)
                } else if omitted {
                    None
                } else {
                    Some(registers.alloc()?)
                };
                (reg, mark)
            }
            Some(&Pending {
                reg: Some(reg),
                mark,
            }) => (Some(reg), mark),
            // A call or list whose first position is omitted: every argument
            // is pushed by now, so the registers they hold go back and the
            // result takes the lowest. No op is emitted between this release
            // and the call or list op, and that op reads its arguments before
            // it writes its result, so the shared register is safe.
            Some(&Pending { reg: None, mark }) => {
                registers.release(mark);
                (Some(registers.alloc()?), mark)
            }
        };
        let operands = &stack[at..];
        let operand = |at: usize| {
            operands[at]
                .reg
                .expect("an operator's operand and a message's scope are never omitted")
        };
        // Present for every node but an omitted one.
        let r = reg.unwrap_or(Op::ARG_OMITTED);
        match kind {
            NodeKind::Literal(bytes) => {
                ops.push(Op::Const {
                    dst: r,
                    konst: consts.intern(exprs.bytes(*bytes)),
                });
                // Behind the load rather than in front of it, because
                // `eval.rs` emits this line post-order, with the value in
                // hand.
                if echoes_values {
                    ops.push(Op::TraceLiteral { src: r });
                }
            }
            // A constant symbol's value is its own upcased spelling, which
            // lives in the symbol table rather than in the node -- so the
            // symbol travels in the op and the spelling is read at run time,
            // where the table is in hand. The echo behind it is the literal's,
            // because the line is the same `>L>`.
            NodeKind::Constant(symbol) => {
                ops.push(Op::LoadConstant {
                    symbol: *symbol,
                    dst: r,
                });
                if echoes_values {
                    ops.push(Op::TraceLiteral { src: r });
                }
            }
            // The three bare-symbol reads. **`DotVariable` and
            // `VariableReference` are not among them and are not reads**:
            // they trace `>E>` and `>O>` rather than `>V>`.
            NodeKind::Variable(symbol) => {
                push_read(ops, echoes_values, plan, SymbolRead::Simple, *symbol, r);
            }
            NodeKind::Stem(symbol) => {
                push_read(ops, echoes_values, plan, SymbolRead::Stem, *symbol, r);
            }
            NodeKind::Compound(symbol) => {
                push_read(ops, echoes_values, plan, SymbolRead::Compound, *symbol, r);
            }
            NodeKind::DotVariable(symbol) => {
                ops.push(Op::Load {
                    symbol: *symbol,
                    read: SymbolRead::Environment,
                    at: calls.reserve_environment(),
                    dst: r,
                });
                if echoes_values {
                    ops.push(Op::TraceRead {
                        symbol: *symbol,
                        read: SymbolRead::Environment,
                        src: r,
                    });
                }
            }
            // `>name`/`<name`, which traces as an operator (`>O>`) through
            // the same node-named echo a call's `>F>` uses.
            NodeKind::VariableReference { .. } => {
                ops.push(Op::Reference { node: id, dst: r });
                if echoes_values {
                    ops.push(Op::TraceFunction { node: id, src: r });
                }
            }
            // `namespace:Name`, whose `>N>` line is the node-named echo too.
            NodeKind::ClassResolver { .. } => {
                ops.push(Op::ClassAt { node: id, dst: r });
                if echoes_values {
                    ops.push(Op::TraceFunction { node: id, src: r });
                }
            }
            // Its position's push is its parent's to emit.
            NodeKind::Omitted => {}
            NodeKind::Prefix { op, .. } => {
                ops.push(Op::Prefix {
                    op: *op,
                    src: r,
                    dst: r,
                });
                // Behind the operation rather than in front of it, because
                // `eval.rs` emits this line post-order, with the value in
                // hand -- so an inner operator's line precedes the outer
                // one's.
                if echoes_values {
                    ops.push(Op::TracePrefix { op: *op, src: r });
                }
            }
            NodeKind::Binary { op, left, .. } => {
                let op = *op;
                if !is_native_binary(op) {
                    return Err(Emit::Operand);
                }
                // **Only arithmetic takes a hint slot**, because only
                // arithmetic has a second path for one to choose.
                // `Chunk::hints` is dense over the ops that can specialise, so
                // a slot reserved for an operator that never reads one would
                // shift every later arithmetic site's index by one and hand it
                // somebody else's decision.
                if is_arithmetic(op) {
                    if echoes_values || !consts.propagate(ops, start, op, r, operand(1), id != root)
                    {
                        ops.push(Op::Arith {
                            op,
                            hint: hints.reserve(),
                            lhs: r,
                            rhs: operand(1),
                            dst: r,
                        });
                    }
                } else if echoes_values
                    || id == root
                    || !is_concatenation(op)
                    || !consts.join(ops, start, op, r, operand(1))
                {
                    ops.push(Op::Binary {
                        op,
                        lhs: r,
                        rhs: operand(1),
                        dst: r,
                        text: crate::eval::compares_as_text(exprs, id),
                        // The left operand, whose value is in `r`, ends in its
                        // own concatenation op, which is what `onto` claims.
                        onto: is_concatenation(op)
                            && matches!(
                                exprs.node(*left).kind(),
                                NodeKind::Binary { op: inner, .. } if is_concatenation(*inner)
                            ),
                    });
                }
                // Behind the operation, post-order, as the prefix's line.
                if echoes_values {
                    ops.push(Op::TraceOperator { op, src: r });
                }
            }
            // **The arguments are ops of their own**, pushed as each one ran,
            // and the call op takes their values off the driver's argument
            // stack.
            NodeKind::Call { .. } | NodeKind::QualifiedCall { .. } => {
                let site = if matches!(kind, NodeKind::QualifiedCall { .. }) {
                    super::UNCACHED_CALL
                } else {
                    calls.reserve()
                };
                if site != super::UNCACHED_CALL
                    && let NodeKind::Call {
                        target: correxxt_parse::CallTarget::Symbol(name),
                        ..
                    } = *kind
                    && let Some(answer) = consts.builtin(&ops[start..], site, name, operands.len())
                {
                    calls.folded.push(answer);
                }
                ops.push(Op::CallArgs {
                    node: id,
                    site,
                    argc: u16::try_from(operands.len()).map_err(|_| Width::CallArguments)?,
                    dst: r,
                });
                // Behind the call rather than in front of it, because
                // `eval.rs` emits this line post-order, with the value in
                // hand.
                if echoes_values {
                    ops.push(Op::TraceFunction { node: id, src: r });
                }
            }
            // The receiver is the first child, so its register is the send's
            // own: the send reads it before it writes its answer there.
            NodeKind::Message {
                name,
                cascade,
                scoped,
                ..
            } => {
                let argc = u16::try_from(message_argc(operands.len(), *scoped))
                    .map_err(|_| Width::CallArguments)?;
                let scope = if *scoped { operand(1) } else { Op::NO_SCOPE };
                let site = calls.reserve_send(name);
                ops.push(if !scoped && !cascade {
                    Op::Send {
                        site,
                        recv: r,
                        argc,
                        dst: r,
                        form: SendForm::Value,
                    }
                } else {
                    Op::SendWith {
                        site,
                        recv: r,
                        argc,
                        dst: r,
                        scope,
                        // `~~` answers the receiver.
                        form: if *cascade {
                            SendForm::Cascade
                        } else {
                            SendForm::Value
                        },
                    }
                });
            }
            NodeKind::List(_) => {
                ops.push(Op::List {
                    argc: u16::try_from(operands.len()).map_err(|_| Width::CallArguments)?,
                    dst: r,
                });
            }
            // A comma list is a whole condition, which `push_condition` takes
            // item by item; `Exprs::check` refuses one below a root.
            NodeKind::Logical(_) => return Err(Emit::Operand),
        }
        // The later children's registers, held up to the op that read them.
        if let [Pending { reg: Some(_), .. }, second, ..] = operands {
            registers.release(second.mark);
        }
        stack.truncate(at);
        stack.push(Pending { reg, mark });
        // The slot's root is a child of a node outside the range, if of any:
        // its push is the caller's to emit.
        if id == root {
            continue;
        }
        let parent = node
            .parent()
            .expect("a node of a slot's range below its root has a parent in it");
        match exprs.node(parent).kind() {
            NodeKind::Message { .. } if node.position() == 0 => {}
            NodeKind::Message { scoped: true, .. } if node.position() == 1 => {
                let recv = stack[stack.len() - 2]
                    .reg
                    .expect("a message's receiver is never omitted");
                ops.push(Op::SendScope { recv, scope: r });
            }
            // An omitted item owes no `>A>` line, where an omitted argument
            // owes an empty one.
            parent @ (NodeKind::Call { .. }
            | NodeKind::QualifiedCall { .. }
            | NodeKind::Message { .. }
            | NodeKind::List(_)) => {
                let src = if omitted { Op::ARG_OMITTED } else { r };
                ops.push(Op::PushArg { src });
                // Behind the argument's own ops, so its `>L>`/`>V>` lines
                // print first.
                if echoes_values && !(omitted && matches!(parent, NodeKind::List(_))) {
                    ops.push(Op::TraceArgument { src });
                }
            }
            _ => {}
        }
    }
    debug_assert!(
        matches!(stack.as_slice(), [Pending { reg: Some(reg), .. }] if *reg == dst),
        "a slot leaves exactly its root's value, in dst"
    );
    Ok(())
}

/// Whether the write of `target = value` can use the tail key a read of the
/// same compound in `value` resolves, which is so where `value` calls
/// nothing: no function, no message, no environment symbol. Its operators
/// can still run code, an operator being a message to an object, and so can
/// a tail's string request and a NOVALUE hook, but each of those pushes an
/// activation or enters a native call, and either drops the key the read
/// holds, as a switch to another activity does. Where the answer is yes,
/// the reads of the compound among `ops`, the ops compiled for `value`, are
/// marked [`SymbolRead::CompoundShared`].
pub(crate) fn share_tail_key(ops: &mut [Op], exprs: &Exprs, target: ExprId, value: ExprId) -> bool {
    let NodeKind::Compound(id) = *exprs.node(target).kind() else {
        return false;
    };
    // The write takes the key of the last read before it, so every read of
    // the compound has to run before the write does, unconditionally.
    if !calls_nothing(exprs, value)
        || ops.iter().any(|op| {
            matches!(
                op,
                Op::Jump { .. } | Op::JumpUnless { .. } | Op::ConditionJump { .. }
            )
        })
    {
        return false;
    }
    // The echo behind a read repeats its kind, so it is marked with it.
    let mut shared = false;
    for op in ops {
        if let Op::Load { symbol, read, .. } | Op::TraceRead { symbol, read, .. } = op
            && *symbol == id
            && *read == SymbolRead::Compound
        {
            *read = SymbolRead::CompoundShared;
            shared = true;
        }
    }
    shared
}

/// Whether the slot rooted at `root` is literals, symbols and operators only:
/// a scan of its range, so that an operator chain as deep as the parser
/// accepts costs no stack.
fn calls_nothing(exprs: &Exprs, root: ExprId) -> bool {
    exprs.range(root).iter().all(|node| {
        matches!(
            node.kind(),
            NodeKind::Literal(_)
                | NodeKind::Constant(_)
                | NodeKind::Variable(_)
                | NodeKind::Stem(_)
                | NodeKind::Compound(_)
                | NodeKind::Prefix { .. }
                | NodeKind::Binary { .. }
        )
    })
}

/// The slot one assignment *target* resolves to, or [`PlanSlot::UNRESOLVED`]
/// for a target that does not write a slot by name.
fn write_slot(plan: &Plan, exprs: &Exprs, target: ExprId) -> PlanSlot {
    match *exprs.node(target).kind() {
        NodeKind::Variable(id) => plan
            .slot_for_symbol(id)
            .map_or(PlanSlot::UNRESOLVED, PlanSlot::of),
        _ => PlanSlot::UNRESOLVED,
    }
}

/// The two ops one bare-symbol read is: the load, and the `>V>`/`>C>` line
/// that reading it owes.
fn push_read(
    ops: &mut Vec<Op>,
    echoes_values: bool,
    plan: &Plan,
    read: SymbolRead,
    symbol: SymbolId,
    dst: u16,
) {
    let at = match read {
        SymbolRead::Simple | SymbolRead::Stem => plan
            .slot_for_symbol(symbol)
            .map_or(PlanSlot::UNRESOLVED, PlanSlot::of),
        SymbolRead::Compound | SymbolRead::CompoundShared => PlanSlot::UNRESOLVED,
        SymbolRead::Environment => unreachable!("a `.NAME` read is compiled with its memo site"),
    };
    ops.push(Op::Load {
        symbol,
        read,
        at,
        dst,
    });
    // Behind the load rather than in front of it, because `eval.rs` emits
    // these lines post-order, with the value in hand.
    if echoes_values {
        ops.push(Op::TraceRead {
            symbol,
            read,
            src: dst,
        });
    }
}

/// Whether a promoted clause of `instruction` echoes under `trace`.
fn echoes(trace: ChunkTrace, instruction: &Instruction) -> bool {
    trace.echoes(
        matches!(instruction.kind, InstructionKind::Label { .. }),
        crate::trace::echoes_as_command(&instruction.kind),
    )
}

/// Pushes the clause echo op, if `echo`, as the **first** op of the region
/// that follows -- the position clause unit echoes at,
/// before anything the clause computes.
fn push_echo(ops: &mut Vec<Op>, echo: bool, index: u32) {
    if echo {
        ops.push(Op::TraceClause { index });
    }
}

/// Emits the ops that go in front of one instruction, innermost first.
fn emit_before(
    ops: &mut Vec<Op>,
    patches: &mut Vec<Patch>,
    landing: &mut [Option<u32>],
    past_else: &mut [Option<u32>],
    before: &mut [Before],
) -> Result<(), Width> {
    before.reverse();
    // **A `SELECT` branch's close goes in front of everything else here**,
    // which is where the driver used to ask the question: it tested for an
    // ended frame before fetching the op at all, so a `WHEN` whose body is an
    // `IF` left the branch -- and jumped to the `SELECT`'s own end -- without
    // ever reaching that `IF`'s [`Op::EndBranch`]. Emitting the close second
    // runs that boundary first, which is a clause boundary that did not run
    // before. The sort is stable, so nested branches keep the innermost-first
    // order the reverse above gives them.
    before.sort_by_key(|entry| match entry {
        Before::SelectBranchEnd => 0,
        Before::ThenEnd { .. } | Before::ElseEnd { .. } | Before::EnterOtherwise(_) => 1,
        Before::BlockEnd => 2,
        Before::GuardJump { .. } => 3,
    });
    debug_assert!(
        before.iter().rev().skip(1).all(|entry| !matches!(
            entry,
            Before::ThenEnd {
                resume: Some(_),
                ..
            }
        )),
        "an op in front of an instruction carries a jump with more ops behind it, which \
         nothing would reach"
    );
    // **Where an `IF` whose true branch ends here lands when its condition is
    // false**: past its own boundary and those of the `IF`s nested in that
    // branch, which come before it here, and short of everything else. A
    // branch close in front of it is never skipped, because the `IF` is
    // inside that branch and its false path ends the branch as surely as its
    // true path does -- so then the false path lands where the true path
    // falls, on the close, which leaves the `SELECT` before any boundary
    // behind it runs. Past the close is the next `WHEN` or the `OTHERWISE`,
    // with the branch's frame still open.
    let start = op_index(ops)?;
    let closes = matches!(before.first(), Some(Before::SelectBranchEnd));
    for entry in before.iter() {
        match entry {
            Before::ThenEnd { resume, owner } => {
                ops.push(Op::EndBranch);
                if let Some(resume) = resume {
                    let op = op_index(ops)?;
                    ops.push(Op::Jump { target: 0 });
                    patches.push(Patch {
                        op,
                        target: *resume,
                        kind: PatchKind::PastElse(*owner),
                    });
                }
                landing[*owner] = Some(if closes { start } else { op_index(ops)? });
            }
            // The true path lands past it as the false path lands past a
            // `ThenEnd`, on the close when one goes first.
            Before::ElseEnd { owner } => {
                ops.push(Op::EndBranch);
                past_else[*owner] = Some(if closes { start } else { op_index(ops)? });
            }
            Before::SelectBranchEnd | Before::BlockEnd => ops.push(Op::EndWhen),
            Before::GuardJump { target, kind } => {
                let op = op_index(ops)?;
                ops.push(Op::Jump { target: 0 });
                patches.push(Patch {
                    op,
                    target: *target,
                    kind: *kind,
                });
            }
            Before::EnterOtherwise(select) => {
                landing[*select] = Some(op_index(ops)?);
                ops.push(Op::EnterOtherwise {
                    select: instruction_index(*select)?,
                });
            }
        }
    }
    Ok(())
}

/// Records that `mark` is dead by the time the instruction this slot belongs to
/// is reached, keeping **the lowest** mark any construct wants released there.
fn release_to(slot: &mut Option<Mark>, mark: Mark) {
    let lowest = match *slot {
        Some(existing) if existing.0 <= mark.0 => existing,
        _ => mark,
    };
    *slot = Some(lowest);
}

/// Rewrites the [`Op::Clause`] at `at` so that its `end` is the position one
/// past everything pushed since -- the region's own end -- and so that it is
/// an [`Op::CallingClause`] where the region holds an op a callee resumes.
fn close_region(ops: &mut [Op], at: u32) -> Result<(), Width> {
    let end = op_index(ops)?;
    let (head, region) = ops[usize::cast_from(at)..].split_at_mut(1);
    let calling = region.iter().any(|op| {
        matches!(
            op,
            Op::CallArgs { .. } | Op::Send { .. } | Op::SendWith { .. }
        )
    });
    match &mut head[0] {
        Op::Clause { index, .. } if calling => {
            head[0] = Op::CallingClause { index: *index, end };
        }
        Op::Clause { end: slot, .. } => *slot = end,
        _ => unreachable!("close_region is given the index of the Clause op it closes"),
    }
    Ok(())
}

/// Every clause's [`ClauseOpening`]: its register top from `register_tops`,
/// and its position where the plan can supply one for every clause.
fn clause_openings(body: &CodeBody, plan: &Plan, register_tops: &[u16]) -> Box<[ClauseOpening]> {
    let positions = clause_positions(body, plan);
    register_tops
        .iter()
        .enumerate()
        .map(|(index, &register_top)| match &positions {
            Some(positions) => ClauseOpening {
                position: positions[index],
                tabled: true,
                register_top,
            },
            None => ClauseOpening {
                position: ClausePosition { line: 0, indent: 0 },
                tabled: false,
                register_top,
            },
        })
        .collect()
}

/// Every clause's [`ClausePosition`], or `None` where the plan cannot supply
/// one for each.
fn clause_positions(body: &CodeBody, plan: &Plan) -> Option<Vec<ClausePosition>> {
    let len = body.instructions.len();
    if plan.lines.len() != len || plan.indents.len() != len {
        return None;
    }
    let mut positions = Vec::with_capacity(len);
    for (line, indent) in plan.lines.iter().zip(plan.indents.iter()) {
        let (Ok(line), Ok(indent)) = (u32::try_from(*line), u32::try_from(*indent)) else {
            return None;
        };
        positions.push(ClausePosition { line, indent });
    }
    Some(positions)
}

/// The index the next op will be pushed at, refused rather than wrapped.
fn op_index(ops: &[Op]) -> Result<u32, Width> {
    u32::try_from(ops.len()).map_err(|_| Width::Ops)
}

/// An instruction index as an op payload, refused rather than wrapped.
fn instruction_index(index: usize) -> Result<u32, Width> {
    u32::try_from(index).map_err(|_| Width::Instructions)
}

/// **What wiring the analysis into emission may and may not do**, asserted
/// while it is not yet wired in, so that the commit that wires it in cannot
/// be the one that discovers either.
///
/// * A body nothing in which can change the setting, entered outside
///   interactive debug, has one answer at every clause, and it is the setting
///   this chunk is keyed under -- so no such body loses the compile-time
///   decision it already has. Under debug a line typed at a pause can change
///   the setting, and `trace_flow::analyse` answers `Unknown`.
/// * No clause gains an echo the body-wide bool does not already carry, in
///   either of the two questions those bools answer. A body entered in debug
///   is answered `Unknown` throughout and asks nothing of either.
#[cfg(debug_assertions)]
fn assert_analysis_only_narrows(
    plan: &Plan,
    trace: ChunkTrace,
    settings: &[super::trace_flow::Setting],
) {
    // The two body-wide decisions this analysis replaced, restated here
    // because this is now the only thing that reads them.
    let never_retraces = plan
        .trace_events()
        .iter()
        .all(|event| *event == crate::trace::TraceEvent::Keeps);
    let echoes_values = trace.intermediates() || !never_retraces;
    let echoes_keyword = trace.results() || !never_retraces;
    debug_assert!(
        !never_retraces
            || trace.debugging()
            || settings
                .iter()
                .all(|setting| *setting == super::trace_flow::Setting::Known(trace)),
        "nothing in this body can change the TRACE setting and it is not entered in debug, so \
         every clause runs under the one the chunk is keyed to: {settings:?}"
    );
    debug_assert!(
        trace.debugging()
            || settings
                .iter()
                .all(|setting| (!setting.echoes_values() || echoes_values)
                    && (!setting.echoes_keyword() || echoes_keyword)),
        "a clause's own answer asks for an echo this chunk does not emit today: {settings:?}"
    );
}

// Test-only instrumentation: how many times `compile` has actually run. The
// chunk-cache test (`golden_tests.rs`) needs this to tell "the chunk cache
// compiled the body once" apart from "the second lookup happened not to
// fail" -- an implementation that recompiles on every call and returns an
// equal-looking `Chunk` would still pass a check that only inspects the
// result, and a `thread_local` counter is what lets the test inspect the
// call count instead.
#[cfg(test)]
thread_local! {
    static COMPILE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count_compile_call() {
    COMPILE_CALLS.with(|calls| calls.set(calls.get() + 1));
}

#[cfg(test)]
pub(crate) fn compile_calls() -> usize {
    COMPILE_CALLS.with(|calls| calls.get())
}

// How many attempts the compiles on this thread made, which is what tells a
// body whose refusals were found together from one compiled again per
// refusal: both answer the same chunk.
#[cfg(test)]
thread_local! {
    static COMPILE_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count_compile_attempt() {
    COMPILE_ATTEMPTS.with(|attempts| attempts.set(attempts.get() + 1));
}

#[cfg(test)]
pub(crate) fn compile_attempts() -> usize {
    COMPILE_ATTEMPTS.with(|attempts| attempts.get())
}

#[cfg(test)]
mod tests;
