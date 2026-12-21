use super::*;

const TOTAL: Slot = Slot(0);
const TEST: Slot = Slot(1);
const TEMP: Slot = Slot(2);
const START: BlockId = BlockId(0);
const LOOP: BlockId = BlockId(1);
const LATCH: BlockId = BlockId(2);
const END: BlockId = BlockId(3);
const CLAUSE: SiteId = SiteId(0);

fn move_to(dst: Slot, src: Arg) -> Op {
    Op::Move { dst, src }
}

fn site() -> Site {
    Site {
        instruction: 8,
        line: 5,
        resume_locals: vec![ResumeLocal {
            local: 2,
            slot: TOTAL,
        }],
    }
}

fn block(ops: Vec<Op>, end: Terminator) -> Block {
    Block {
        checkpoint: None,
        ops,
        end,
    }
}

fn counted_loop() -> Program {
    Program {
        slots: vec![
            SlotDecl {
                ty: Ty::I64,
                kind: SlotKind::Local,
            },
            SlotDecl {
                ty: Ty::Bool,
                kind: SlotKind::Temp,
            },
            SlotDecl {
                ty: Ty::I64,
                kind: SlotKind::Temp,
            },
        ],
        inputs: vec![],
        sites: vec![site()],
        blocks: vec![
            block(vec![move_to(TOTAL, Arg::I64(0))], Terminator::Jump(LOOP)),
            Block {
                checkpoint: Some(CLAUSE),
                ops: vec![Op::Compare {
                    dst: TEST,
                    pred: Predicate::Lt,
                    lhs: Arg::Slot(TOTAL),
                    rhs: Arg::I64(5),
                }],
                end: Terminator::Branch {
                    test: Arg::Slot(TEST),
                    yes: LATCH,
                    no: END,
                },
            },
            block(
                vec![Op::Add {
                    dst: TOTAL,
                    lhs: Arg::Slot(TOTAL),
                    rhs: Arg::I64(1),
                }],
                Terminator::Jump(LOOP),
            ),
            block(vec![], Terminator::Halt),
        ],
        entry: START,
    }
}

#[test]
fn accepts_explicit_back_edge_with_initialized_source_projection() {
    let program = counted_loop();
    assert!(std::ptr::eq(program.verify().unwrap().program(), &program));
}

#[test]
fn entry_predecessor_prevents_a_back_edge_from_initializing_first_use() {
    let mut program = counted_loop();
    program.blocks.remove(0);
    program.blocks[0].end = Terminator::Branch {
        test: Arg::Slot(TEST),
        yes: BlockId(1),
        no: BlockId(2),
    };
    program.blocks[1].ops = vec![move_to(TOTAL, Arg::I64(1))];
    program.blocks[1].end = Terminator::Jump(START);
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::Uninitialized {
            block: START,
            slot: TOTAL
        }
    );
    program.inputs.push(TOTAL);
    assert!(program.verify().is_ok());
}

#[test]
fn rejects_missing_false_target_even_for_a_constant_test() {
    let mut program = counted_loop();
    program.blocks[LOOP.0].end = Terminator::Branch {
        test: Arg::Bool(true),
        yes: LATCH,
        no: BlockId(100),
    };
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::MissingTarget {
            from: LOOP,
            target: BlockId(100)
        }
    );
}

#[test]
fn two_predecessors_must_both_initialize_a_slot_at_a_later_block() {
    let mut program = counted_loop();
    let join = END;
    program.sites.clear();
    program.blocks = vec![
        block(
            vec![],
            Terminator::Branch {
                test: Arg::Bool(true),
                yes: LOOP,
                no: LATCH,
            },
        ),
        // This path reaches the join before the longer path that does not
        // initialize TOTAL. Both structural predecessors matter.
        block(vec![move_to(TOTAL, Arg::I64(3))], Terminator::Jump(join)),
        block(vec![], Terminator::Jump(BlockId(4))),
        block(vec![move_to(TEMP, Arg::Slot(TOTAL))], Terminator::Halt),
        block(vec![], Terminator::Jump(join)),
    ];
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::Uninitialized {
            block: join,
            slot: TOTAL
        }
    );
    program.blocks[4].ops.push(move_to(TOTAL, Arg::I64(5)));
    assert!(program.verify().is_ok());
}

#[test]
fn rejects_bool_assignment_to_integer_local() {
    let mut program = counted_loop();
    program.blocks[START.0].ops = vec![move_to(TOTAL, Arg::Bool(true))];
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::WrongType {
            block: START,
            expected: Ty::I64,
            got: Ty::Bool
        }
    );
}

#[test]
fn rejects_integer_condition_without_implicit_truth_conversion() {
    let mut program = counted_loop();
    program.blocks[LOOP.0].end = Terminator::Branch {
        test: Arg::Slot(TOTAL),
        yes: LATCH,
        no: END,
    };
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::WrongType {
            block: LOOP,
            expected: Ty::Bool,
            got: Ty::I64
        }
    );
}

#[test]
fn a_checkpoint_precedes_the_first_write_in_its_block() {
    let mut program = counted_loop();
    program.blocks[START.0].checkpoint = Some(CLAUSE);
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::Uninitialized {
            block: START,
            slot: TOTAL
        }
    );
}

#[test]
fn rejects_nonexistent_checkpoint_and_duplicate_source_provenance() {
    let mut program = counted_loop();
    program.blocks[LOOP.0].checkpoint = Some(SiteId(9));
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::UnknownCheckpoint {
            block: LOOP,
            site: SiteId(9)
        }
    );
    program.blocks[LOOP.0].checkpoint = Some(CLAUSE);
    program.sites.push(site());
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::DuplicateSourceInstruction {
            first: CLAUSE,
            duplicate: SiteId(1)
        }
    );
}

#[test]
fn rejects_duplicate_or_temporary_resume_locations() {
    let mut program = counted_loop();
    program.sites[0].resume_locals.push(ResumeLocal {
        local: 3,
        slot: TOTAL,
    });
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::DuplicateResumeSlot {
            site: CLAUSE,
            slot: TOTAL
        }
    );
    program.sites[0].resume_locals[1].slot = TEMP;
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::ResumeTemporary {
            site: CLAUSE,
            slot: TEMP
        }
    );
}

fn resume_program() -> Program {
    let mut program = counted_loop();
    program.blocks.truncate(2);
    program.blocks[LOOP.0] = block(vec![], Terminator::Resume { site: CLAUSE });
    program
}

#[test]
fn accepts_resume_without_opening_the_canonical_clause() {
    let program = resume_program();
    assert!(program.verify().is_ok());
}

#[test]
fn rejects_resume_with_checkpoint_that_would_open_the_clause_twice() {
    let mut program = resume_program();
    program.blocks[LOOP.0].checkpoint = Some(CLAUSE);
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::ResumeWithCheckpoint(LOOP)
    );
}

#[test]
fn rejects_missing_resume_site_even_without_a_checkpoint() {
    let mut program = resume_program();
    program.blocks[LOOP.0].end = Terminator::Resume { site: SiteId(9) };
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::UnknownResumeSite {
            block: LOOP,
            site: SiteId(9)
        }
    );
}

#[test]
fn verifies_resume_locals_at_the_bailout_entry() {
    let mut program = resume_program();
    program.blocks[START.0].ops.clear();
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::Uninitialized {
            block: LOOP,
            slot: TOTAL
        }
    );
}

#[test]
fn rejects_resume_with_operations_instead_of_replaying_a_local_write() {
    let mut program = resume_program();
    program.blocks[LOOP.0].ops.push(move_to(TOTAL, Arg::I64(2)));
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::ResumeWithOps(LOOP)
    );
    program.blocks[LOOP.0].ops = vec![move_to(TEMP, Arg::I64(2))];
    assert_eq!(
        program.verify().unwrap_err(),
        VerifyError::ResumeWithOps(LOOP)
    );
}
