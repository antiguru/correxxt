use correxxt_cast::CastFrom;
use correxxt_parse::{InstructionKind, NodeKind, SymbolId, SymbolTable, parse_program};

use super::{
    Op, PlanSlot, Registers, SymbolRead, assert_exec_regions_hold_nothing_else,
    assert_literal_echoes_follow_their_load, assert_node_ops_lie_in_their_clause,
    assert_read_echoes_follow_their_load, assert_region_ops_name_their_clause,
    assert_trace_ops_open_a_clause_region, calls_nothing,
};

/// Two sibling clauses reuse the same registers, and a clause nested
/// inside another's mark does not.
#[test]
fn a_released_register_is_handed_out_again_and_a_nested_one_is_not() {
    let mut registers = Registers::new(super::Widths::REAL.registers);

    let outer = registers.mark();
    assert_eq!(registers.alloc().expect("in range"), 0);
    let inner = registers.mark();
    assert_eq!(
        registers.alloc().expect("in range"),
        1,
        "a register allocated while an enclosing one is live must not reuse it"
    );
    registers.release(inner);
    assert_eq!(
        registers.alloc().expect("in range"),
        1,
        "releasing to the inner mark hands the same register out again"
    );
    registers.release(outer);
    assert_eq!(
        registers.alloc().expect("in range"),
        0,
        "releasing to the outer mark hands out the enclosing register too"
    );
}

/// The high-water mark is the deepest the stack ever reached, not the
/// number of registers handed out and not what is live at the end.
#[test]
fn the_high_water_mark_is_the_deepest_the_stack_reached() {
    let mut registers = Registers::new(super::Widths::REAL.registers);
    assert_eq!(registers.high_water(), 0, "an empty body reserves nothing");

    for _ in 0..2 {
        let mark = registers.mark();
        registers.alloc().expect("in range");
        registers.alloc().expect("in range");
        registers.release(mark);
    }

    assert_eq!(registers.high_water(), 2);
}

/// A clause needing more than `u16::MAX` registers live at once passes
/// [`super::Width::Registers`] rather than wrapping: a width of one clause,
/// which raises `SYNTAX 5` when that clause runs.
#[test]
fn a_register_file_wider_than_u16_is_refused() {
    let mut registers = Registers::new(super::Widths::REAL.registers);
    for expected in 0..u16::MAX {
        assert_eq!(registers.alloc().expect("in range"), expected);
    }
    assert_eq!(registers.high_water(), u16::MAX);
    assert_eq!(
        registers.alloc().expect_err("one past the last index"),
        super::Width::Registers
    );
}

/// A trace op that is inside a region but not at its head, which is the
/// half of [`Op::TraceClause`]'s contract that a check for "inside a
/// region" alone would miss.
#[test]
#[should_panic(expected = "not the first op of a Clause region")]
fn a_trace_op_after_the_regions_first_op_is_refused() {
    assert_trace_ops_open_a_clause_region(&[
        Op::Clause { index: 0, end: 4 },
        Op::ExecValue { index: 0, src: 0 },
        Op::TraceClause { index: 0 },
        Op::JumpUnless { reg: 0, target: 4 },
    ]);
}

/// A trace op with no region open at all, the other way the contract is
/// broken: the echo would read whatever value indent the last clause left
/// behind.
#[test]
#[should_panic(expected = "not the first op of a Clause region")]
fn a_trace_op_outside_a_clause_region_is_refused() {
    assert_trace_ops_open_a_clause_region(&[Op::Exec { index: 0 }, Op::TraceClause { index: 1 }]);
}

/// A literal echo in **front** of the load it reads, which is the
/// arrangement that prints whatever the register held before the literal
/// reached it -- and the only line of the transcript it moves is the one
/// carrying the value.
#[test]
#[should_panic(expected = "does not follow the load of the register it reads")]
fn a_literal_echo_in_front_of_its_load_is_refused() {
    assert_literal_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::TraceLiteral { src: 0 },
        Op::Const { dst: 0, konst: 0 },
        Op::Say {
            index: 0,
            src: Some(0),
        },
    ]);
}

/// A literal echo that reads a register the op in front of it did not
/// write, which no ordering check alone would see: the line lands in the
/// right place with the wrong value in it.
#[test]
#[should_panic(expected = "does not follow the load of the register it reads")]
fn a_literal_echo_reading_another_register_is_refused() {
    assert_literal_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::Const { dst: 0, konst: 0 },
        Op::TraceLiteral { src: 1 },
        Op::Say {
            index: 0,
            src: Some(0),
        },
    ]);
}

/// The neighbouring arrangement that must stay accepted, without which both
/// refusals above are satisfied by a check that refuses every stream
/// carrying a literal at all -- which would make every such body a refusal.
#[test]
fn a_literal_echo_behind_its_own_load_is_accepted() {
    assert_literal_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::Const { dst: 0, konst: 0 },
        Op::TraceLiteral { src: 0 },
        Op::Say {
            index: 0,
            src: Some(0),
        },
    ]);
}

/// A read echo in **front** of the load it reads, which prints whatever the
/// register held before the read reached it.
#[test]
#[should_panic(expected = "does not follow the load of the symbol and register it names")]
fn a_read_echo_in_front_of_its_load_is_refused() {
    let (zv, _zw) = two_symbols();
    assert_read_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::TraceRead {
            symbol: zv,
            read: SymbolRead::Simple,
            src: 0,
        },
        Op::Load {
            symbol: zv,
            read: SymbolRead::Simple,
            at: PlanSlot::UNRESOLVED,
            dst: 0,
        },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
    ]);
}

/// A read echo reading a register the op in front of it did not write: the
/// line lands in the right place with the wrong value in it.
#[test]
#[should_panic(expected = "does not follow the load of the symbol and register it names")]
fn a_read_echo_reading_another_register_is_refused() {
    let (zv, _zw) = two_symbols();
    assert_read_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::Load {
            symbol: zv,
            read: SymbolRead::Simple,
            at: PlanSlot::UNRESOLVED,
            dst: 0,
        },
        Op::TraceRead {
            symbol: zv,
            read: SymbolRead::Simple,
            src: 1,
        },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
    ]);
}

/// A read echo naming a **different symbol** from the load in front of it,
/// which is the failure a literal's echo cannot have and which neither
/// ordering nor the register would see: `>V>` is tagged with the name, so
/// the line prints the right value under the wrong one.
#[test]
#[should_panic(expected = "does not follow the load of the symbol and register it names")]
fn a_read_echo_naming_another_symbol_is_refused() {
    let (zv, zw) = two_symbols();
    assert_read_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::Load {
            symbol: zv,
            read: SymbolRead::Simple,
            at: PlanSlot::UNRESOLVED,
            dst: 0,
        },
        Op::TraceRead {
            symbol: zw,
            read: SymbolRead::Simple,
            src: 0,
        },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
    ]);
}

/// The same for the read kind, which decides whether the `>C>` line in
/// front of `>V>` is emitted at all.
#[test]
#[should_panic(expected = "does not follow the load of the symbol and register it names")]
fn a_read_echo_of_another_kind_is_refused() {
    let (zv, _zw) = two_symbols();
    assert_read_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::Load {
            symbol: zv,
            read: SymbolRead::Simple,
            at: PlanSlot::UNRESOLVED,
            dst: 0,
        },
        Op::TraceRead {
            symbol: zv,
            read: SymbolRead::Compound,
            src: 0,
        },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
    ]);
}

/// The neighbouring arrangement that must stay accepted, without which all
/// four refusals above are satisfied by a check that refuses every stream
/// carrying a read at all -- which would make every such body a refusal.
#[test]
fn a_read_echo_behind_its_own_load_is_accepted() {
    let (zv, _zw) = two_symbols();
    assert_read_echoes_follow_their_load(&[
        Op::Clause { index: 0, end: 4 },
        Op::Load {
            symbol: zv,
            read: SymbolRead::Simple,
            at: PlanSlot::of(1),
            dst: 0,
        },
        Op::TraceRead {
            symbol: zv,
            read: SymbolRead::Simple,
            src: 0,
        },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
    ]);
}

/// Two distinct `SymbolId`s, from a table of this test module's own so the
/// ids are the parser's rather than numbers invented here.
fn two_symbols() -> (SymbolId, SymbolId) {
    let mut symbols = SymbolTable::default();
    (symbols.intern("ZV"), symbols.intern("ZW"))
}

/// A slot too wide for a compiled read's own field is **not** a refusal:
/// the read still has a correct answer and the run-time path is what
/// computes it, so the whole body must not be refused for something that
/// is only an optimisation.
#[test]
fn a_slot_too_wide_for_a_compiled_read_is_unresolved_rather_than_refused() {
    assert_eq!(PlanSlot::of(0).resolved(), Some(0));
    let last = usize::cast_from(u32::MAX) - 1;
    assert_eq!(PlanSlot::of(last).resolved(), Some(last));
    assert_eq!(PlanSlot::of(usize::cast_from(u32::MAX)).resolved(), None);
    assert_eq!(PlanSlot::UNRESOLVED.resolved(), None);
}

/// The neighbouring arrangement that must stay accepted, without which
/// both refusals above are satisfied by a check that refuses every stream
/// carrying a trace op -- which would make every traced body a refusal.
#[test]
fn a_trace_op_at_the_head_of_a_clause_region_is_accepted() {
    assert_trace_ops_open_a_clause_region(&[
        Op::Clause { index: 0, end: 4 },
        Op::TraceClause { index: 0 },
        Op::ExecValue { index: 0, src: 0 },
        Op::JumpUnless { reg: 0, target: 4 },
    ]);
}

/// An op inside a region that names the instruction *next* to the region's
/// clause, which is the arrangement the driver cannot detect.
#[test]
#[should_panic(expected = "names instruction 1 inside the region of clause 0")]
fn a_region_op_naming_a_neighbouring_instruction_is_refused() {
    assert_region_ops_name_their_clause(&[
        Op::Clause { index: 0, end: 3 },
        Op::ExecValue { index: 1, src: 0 },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
    ]);
}

/// An op that drives clauses of its own, inside the region of an `Exec`.
#[test]
#[should_panic(
    expected = "op 2 sits in the Exec region of clause 0, which may hold nothing but its echo"
)]
fn an_exec_region_holding_an_op_that_drives_clauses_is_refused() {
    assert_exec_regions_hold_nothing_else(&[
        Op::Clause { index: 0, end: 4 },
        Op::TraceClause { index: 0 },
        Op::LoopRun { index: 0 },
        Op::Exec { index: 0 },
    ]);
}

/// The two arrangements that must stay accepted: the shape `compile`
/// actually emits, echoed and not, and a region with no `Exec` in it at
/// all, whose ops this check has no opinion about.
#[test]
fn the_emitted_exec_shapes_and_every_other_region_are_accepted() {
    assert_exec_regions_hold_nothing_else(&[
        Op::Clause { index: 0, end: 3 },
        Op::TraceClause { index: 0 },
        Op::Exec { index: 0 },
        Op::Clause { index: 1, end: 5 },
        Op::Exec { index: 1 },
        Op::Clause { index: 2, end: 8 },
        Op::LoopRun { index: 2 },
        Op::LoopNext { index: 2 },
    ]);
}

/// The same for the echo op, which carries an index of its own and reaches
/// a different function with it.
#[test]
#[should_panic(expected = "names instruction 2 inside the region of clause 1")]
fn a_trace_op_naming_a_neighbouring_instruction_is_refused() {
    assert_region_ops_name_their_clause(&[
        Op::Exec { index: 0 },
        Op::Clause { index: 1, end: 4 },
        Op::TraceClause { index: 2 },
        Op::ExecValue { index: 1, src: 0 },
    ]);
}

/// The neighbouring arrangement that must stay accepted: two regions, each
/// of whose ops names its own clause, with an index-bearing op *outside* any
/// region naming a third instruction.
#[test]
fn ops_naming_their_own_region_clause_are_accepted() {
    assert_region_ops_name_their_clause(&[
        Op::Clause { index: 0, end: 3 },
        Op::TraceClause { index: 0 },
        Op::Store {
            index: 0,
            at: PlanSlot::UNRESOLVED,
            src: 0,
            shared: false,
        },
        Op::LoopRun { index: 7 },
        Op::Clause { index: 1, end: 6 },
        Op::Say {
            index: 1,
            src: Some(0),
        },
    ]);
}

/// A call op inside the region of one clause that names the call of the
/// next clause, which the driver would run as this clause's own; and the
/// same op in the next clause's region, which is accepted.
#[test]
fn a_call_op_naming_a_node_outside_its_clause_is_refused() {
    let program = parse_program(b"zz = f(1)\nzz = g(2)\n".to_vec()).expect("test program parses");
    let call = |index: usize| {
        let InstructionKind::Assignment { value, .. } = &program.main.instructions[index].kind
        else {
            panic!("instruction {index} is an assignment");
        };
        assert!(matches!(
            program.main.exprs.node(*value).kind(),
            NodeKind::Call { .. }
        ));
        *value
    };
    let region = |index: u32, node| {
        [
            Op::CallingClause { index, end: 2 },
            Op::CallArgs {
                node,
                site: 0,
                argc: 0,
                dst: 0,
            },
        ]
    };
    assert_node_ops_lie_in_their_clause(&program.main, &region(1, call(1)));
    let refused = std::panic::catch_unwind(|| {
        assert_node_ops_lie_in_their_clause(&program.main, &region(0, call(1)));
    })
    .expect_err("a call op naming the next clause's call is refused");
    let message = refused
        .downcast_ref::<String>()
        .expect("a formatted panic message");
    assert!(
        message.contains(&format!(
            "names node {}, which lies in no expression of clause 0",
            call(1).index()
        )),
        "{message}"
    );
}

/// The source of a `SAY` of an operator chain of `depth` levels over `leaf`,
/// left-deep for a binary chain and nested for a prefix one.
fn chain(depth: usize, prefix: bool, leaf: &str) -> Vec<u8> {
    let mut source = String::from("say ");
    if prefix {
        source.push_str(&"- ".repeat(depth));
        source.push_str(leaf);
    } else {
        source.push_str(leaf);
        source.push_str(&"+1".repeat(depth));
    }
    source.into_bytes()
}

/// `calls_nothing` scans a chain far deeper than a small stack holds frames
/// for, binary and prefix, and still finds a call at its bottom.
#[test]
fn calls_nothing_scans_a_deep_chain_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            for prefix in [false, true] {
                for (leaf, calls) in [("1", false), (".zv", true)] {
                    let program = parse_program(chain(200_000, prefix, leaf))
                        .expect("a chain as deep as the parser accepts parses");
                    let InstructionKind::Say {
                        expression: Some(expression),
                    } = &program.main.instructions[0].kind
                    else {
                        panic!("prefix {prefix}, leaf {leaf}: a SAY with an expression");
                    };
                    assert_eq!(
                        calls_nothing(&program.main.exprs, *expression),
                        !calls,
                        "prefix {prefix}, leaf {leaf}"
                    );
                }
            }
        })
        .expect("a test thread")
        .join()
        .expect("the walk did not overflow");
}

/// Compiles the slot of the `SAY` that is `source`'s one instruction with a
/// fresh emitter, and answers what the slot answered.
fn compile_say_slot(source: Vec<u8>) -> Result<(), super::Emit> {
    let program = parse_program(source).expect("test program parses");
    let InstructionKind::Say {
        expression: Some(expression),
    } = &program.main.instructions[0].kind
    else {
        panic!("a SAY with an expression");
    };
    let plan = crate::plan::Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        crate::plan::BodyKind::Plain,
    );
    let mut registers = Registers::new(super::Widths::REAL.registers);
    let dst = registers.alloc().expect("in range");
    super::compile_slot(
        &mut Vec::new(),
        false,
        &mut super::Constants::new(),
        &mut registers,
        &mut super::HintLayout::new(),
        &mut super::CallLayout::new(),
        &mut Vec::new(),
        &plan,
        &program.main.exprs,
        *expression,
        dst,
    )
}

/// Which width a wide call passes: one wide by omitted positions, which take
/// no register, passes the argument count; one of as many present arguments
/// runs out of registers before its count is looked at.
#[test]
fn a_wide_call_passes_the_argument_count_or_the_registers() {
    let positions = usize::from(u16::MAX) + 1;
    let omitted = format!("say g({}1)", ",".repeat(positions - 1));
    assert_eq!(
        compile_say_slot(omitted.into_bytes()),
        Err(super::Emit::Width(super::Width::CallArguments))
    );
    let present = format!("say g({})", vec!["1"; positions].join(","));
    assert_eq!(
        compile_say_slot(present.into_bytes()),
        Err(super::Emit::Width(super::Width::Registers))
    );
}

/// The layout of the `RAISE` that is `source`'s one instruction.
fn raise_layout(source: Vec<u8>) -> Result<Option<crate::run::RaiseLayout>, super::Width> {
    let program = parse_program(source).expect("test program parses");
    let InstructionKind::Raise(raise) = &program.main.instructions[0].kind else {
        panic!("a RAISE");
    };
    crate::run::RaiseLayout::of(raise)
}

/// A `RAISE` with nothing to evaluate has no layout and runs as one
/// instruction; one whose parts take more registers than a `u16` counts
/// passes the argument count, which raises `SYNTAX 5` at the clause rather
/// than running it with a layout cut short.
#[test]
fn a_raise_layout_tells_nothing_to_evaluate_from_too_wide() {
    assert_eq!(raise_layout(b"raise halt".to_vec()), Ok(None));
    let one = raise_layout(b"raise syntax 40.1 array(1)".to_vec())
        .expect("one item fits")
        .expect("a code and an item to evaluate");
    assert_eq!((one.code, one.array, one.len), (Some(0), Some(2), 4));
    let items = 65_600;
    let wide = format!("raise syntax 40.1 array({}1)", ",".repeat(items - 1));
    assert_eq!(
        raise_layout(wide.into_bytes()),
        Err(super::Width::CallArguments)
    );
}

/// Compiles `source`'s main program under the normal trace setting.
fn compile_main(source: Vec<u8>) {
    let program = parse_program(source).expect("test program parses");
    let plan = crate::plan::Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        crate::plan::BodyKind::Plain,
    );
    let trace = crate::trace::ChunkTrace::of(crate::trace::TraceMode::NORMAL);
    super::compile(&program.main, &program.symbols, &plan, trace).expect("compiles");
}

/// A compile leaves its pending-operand stack, emptied, for the next one on
/// the thread, unless one expression grew it past what is kept.
#[test]
fn a_compile_keeps_its_pending_operand_stack_for_the_next() {
    super::PENDING.take();
    compile_main(b"say 1 + 2 * 3".to_vec());
    let kept = super::PENDING.take();
    assert!(kept.is_empty());
    assert!(kept.capacity() > 0);
    // The next compile takes the same storage, and puts it back emptied.
    let mut seeded: Vec<super::Pending> = Vec::with_capacity(64);
    seeded.push(super::Pending {
        reg: None,
        mark: super::Mark(0),
    });
    let storage = seeded.as_ptr();
    super::PENDING.set(seeded);
    compile_main(b"say 1 + 2 * 3".to_vec());
    let kept = super::PENDING.take();
    assert_eq!(kept.as_ptr(), storage);
    assert!(kept.is_empty());
    super::PENDING.set(kept);
    // Each argument waits on the stack for the call.
    let deep = format!(
        "say f({})",
        vec!["1"; 2 * super::PendingStack::KEPT].join(",")
    );
    compile_main(deep.into_bytes());
    assert_eq!(super::PENDING.take().capacity(), 0);
    // A value region's compile takes and puts back the same storage.
    let program = parse_program(b"say 1 + 2 * 3".to_vec()).expect("test program parses");
    let InstructionKind::Say {
        expression: Some(root),
    } = &program.main.instructions[0].kind
    else {
        panic!("a SAY with an expression");
    };
    // Seeded with an entry, which only a compile that took the storage
    // empties.
    let mut seeded: Vec<super::Pending> = Vec::with_capacity(64);
    seeded.push(super::Pending {
        reg: None,
        mark: super::Mark(0),
    });
    let storage = seeded.as_ptr();
    super::PENDING.set(seeded);
    let trace = crate::trace::ChunkTrace::of(crate::trace::TraceMode::NORMAL);
    super::compile_value(
        &program.main.exprs,
        *root,
        &crate::plan::Plan::default(),
        trace,
        false,
    )
    .expect("compiles");
    let kept = super::PENDING.take();
    assert_eq!(kept.as_ptr(), storage);
    assert!(kept.is_empty());
}
