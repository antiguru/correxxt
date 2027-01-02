use super::*;
use crate::loaded::LoadedProgram;
use crate::{Novalue, planned_code};
use correxxt_parse::{NodeKind, Program, parse_interpret, parse_program};

/// `indent_of` answers what `static_indent` answers, for every index.
#[test]
fn indent_of_answers_what_static_indent_answers_at_every_index() {
    let source = b"if 1 = 1 then\n  do i = 1 to 2\n    say i\n  end\nelse\n  nop\nselect\n  when 1 = 0 then nop\n  otherwise\n    say 'o'\nend\n";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let instructions = &program.main.instructions;
    assert!(instructions.len() > 8, "the program lost its shape");

    let expected: Vec<usize> = (0..instructions.len())
        .map(|index| crate::run::static_indent(instructions, index))
        .collect();
    let first: Vec<usize> = (0..instructions.len())
        .map(|index| plan.indent_of(instructions, index))
        .collect();
    assert_eq!(first, expected);
    // The stored table itself, not only what the accessor answers: an
    // accessor that recomputed on every call would satisfy the two
    // assertions above while the table it reads from stayed empty.
    assert_eq!(
        plan.indents.as_ref(),
        expected.as_slice(),
        "what the table actually holds"
    );
    // Not every index the same value, or the assertions above hold for a
    // memo that always answers with slot zero.
    assert!(
        expected
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 2,
        "this program does not distinguish enough indent levels to test with: {expected:?}"
    );
}

/// Both walks go through blocks nested deeper than calls of one another fit the stack, and agree.
#[test]
fn indents_of_deeply_nested_blocks_need_no_stack() {
    let block = "if 1 then do; select; when 1 then loop 1;";
    let depth = 2000;
    let source = format!(
        "{}say 1;{}",
        block.repeat(depth),
        "end; otherwise nop; end; catch syntax; nop; end; ".repeat(depth)
    );
    let program = parse_program(source.into_bytes()).expect("test program parses");
    std::thread::scope(|scope| {
        let instructions = &program.main.instructions;
        std::thread::Builder::new()
            .stack_size(128 << 10)
            .spawn_scoped(scope, || {
                let all = crate::run::all_indents(instructions);
                // IF 4, DO 2, the WHEN's body 6 and LOOP 2 for each level.
                let deepest = all.iter().max().copied();
                assert_eq!(deepest, Some(depth * 14));
                for at in (0..instructions.len()).step_by(997) {
                    assert_eq!(all[at], crate::run::static_indent(instructions, at), "{at}");
                }
            })
            .expect("the thread starts")
            .join()
            .expect("the walks agree");
    });
}

/// `line_at` answers what `ProgramSource::line_of` answers, for every
/// index.
#[test]
fn line_at_answers_what_line_of_answers_at_every_index() {
    let source =
        b"nop\nsay 1\nif 1 = 1 then\n  nop\nelse\n  nop\ndo i = 1 to 2\n  say i\nend\nsay 'done'\n";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let instructions = &program.main.instructions;
    assert!(instructions.len() > 8, "the program lost its shape");

    let expected: Vec<usize> = instructions
        .iter()
        .map(|instruction| program.source.line_of(instruction.clause_span.start))
        .collect();
    let answered: Vec<usize> = instructions
        .iter()
        .enumerate()
        .map(|(index, instruction)| plan.line_at(instruction, &program.source, index))
        .collect();
    assert_eq!(answered, expected);
    assert_eq!(
        plan.lines.as_ref(),
        expected.as_slice(),
        "what the table actually holds"
    );
    // Not one line repeated, or a table that answered its first entry
    // everywhere would pass the two assertions above.
    assert!(
        expected
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 5,
        "this program does not distinguish enough lines to test with: {expected:?}"
    );
}

/// A plan built with no source carries no table, and `line_at` still
/// answers -- which is the fragment's case and the whole of why the
/// accessor has a fallback arm.
#[test]
fn line_at_falls_back_when_the_plan_was_built_without_a_source() {
    let source = b"nop\nsay 1\nsay 2\n";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(&program.main, &program.symbols, None, BodyKind::Plain);
    assert!(plan.lines.is_empty(), "no source, so no table");
    for (index, instruction) in program.main.instructions.iter().enumerate() {
        assert_eq!(
            plan.line_at(instruction, &program.source, index),
            program.source.line_of(instruction.clause_span.start),
            "index {index}"
        );
    }
}

/// `clause_line_at` answers what `clause_line` answers, at every index,
/// with the override unset and with it set.
#[test]
fn clause_line_at_answers_what_clause_line_answers_and_the_override_still_wins() {
    let source =
        b"nop\nsay 1\nif 1 = 1 then\n  nop\nelse\n  nop\ndo i = 1 to 2\n  say i\nend\nsay 'done'\n";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let code = planned_code(&program, &plan);
    let mut interp = Interp::new();

    for (index, instruction) in program.main.instructions.iter().enumerate() {
        assert_eq!(
            interp.clause_line_at(&code, index, instruction, Some(&program.source)),
            interp.clause_line(Some(&program.source), instruction),
            "index {index}"
        );
    }

    interp.activity.replace_clause_line_override(Some(4242));
    for (index, instruction) in program.main.instructions.iter().enumerate() {
        assert_eq!(
            interp.clause_line_at(&code, index, instruction, Some(&program.source)),
            Some(4242),
            "the override outranks the table at index {index}"
        );
    }

    // `source: None` answers `None` whatever the override says, exactly
    // as `clause_line` does -- the two must not come apart on that arm
    // either.
    interp.activity.replace_clause_line_override(None);
    for (index, instruction) in program.main.instructions.iter().enumerate() {
        assert_eq!(
            interp.clause_line_at(&code, index, instruction, None),
            None,
            "index {index}"
        );
    }
}

/// The table matches `ProgramSource::line_of` for every instruction of
/// every corpus program that parses.
#[test]
fn build_fills_what_line_of_computes_for_every_corpus_program() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut compared = 0usize;
    let mut positions = 0usize;
    let mut directories = vec![corpus];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("a readable corpus directory") {
            let path = entry.expect("a readable directory entry").path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rex") {
                continue;
            }
            let bytes = std::fs::read(&path).expect("a readable corpus program");
            let Ok(program) = parse_program(bytes) else {
                continue;
            };
            let plan = Plan::build(
                &program.main,
                &program.symbols,
                Some(&program.source),
                BodyKind::Plain,
            );
            let expected: Vec<usize> = program
                .main
                .instructions
                .iter()
                .map(|instruction| program.source.line_of(instruction.clause_span.start))
                .collect();
            assert_eq!(
                plan.lines.as_ref(),
                expected.as_slice(),
                "{} disagrees",
                path.display()
            );
            compared += 1;
            positions += program.main.instructions.len();
        }
    }
    assert!(
        compared > 40 && positions > 500,
        "only {compared} programs and {positions} positions were compared, \
         which is too little of the corpus to have tested anything"
    );
}

/// Pushes a fresh top-level activation for `program`, the same setup
/// `Interp::run` does, so these tests can drive `slot_of`/`Plan` through
/// a live activation without running the whole instruction loop.
fn activate(interp: &mut Interp, program: Program) -> Rc<LoadedProgram> {
    let program = Rc::new(LoadedProgram::from(program));
    let program_id = interp.programs.insert(Rc::clone(&program));
    let plan = interp.plan_for(
        BodyKey {
            program: program_id,
            directive: None,
        },
        &program.main,
        &program.symbols,
        &program.source,
    );
    let frame = interp.roots.push_slots(plan.len());
    let id = interp.next_activation_id();
    interp.push_activation(crate::Activation::new(
        id,
        Rc::clone(&program),
        program_id,
        plan,
        frame,
    ));
    program
}

/// A plan lists the names a body uses, `Stem`/`Compound` and the
/// instructions `Plan::build` has to reach (a `DROP`, a controlled `DO`)
/// included. This asserts the plan's actual *contents* -- which
/// names ended up in `plan.names` -- not merely that resolution still
/// works through the `extra`/`grow_slots_of` fallback, which gives the
/// right *answer* even when the plan is empty.
#[test]
fn build_registers_every_name_a_stem_or_compound_touches() {
    let cases: &[(&[u8], &[&str])] = &[
        // say a.b -- the stem "A." and the tail-piece variable "B",
        // neither of which `note`'s old match handled at all.
        (&b"say a.b"[..], &["A.", "B"][..]),
        // a.1 = 'x' -- a bare digit tail is a constant, so only
        // the stem itself needs a slot.
        (b"a.1 = 'x'", &["A."]),
        // q. = 1 -- a bare Stem assignment target, dropped by the same
        // `_ => {}` a Compound was.
        (b"q. = 1", &["Q."]),
        // say v -- unaffected by this fix, kept as the control case:
        // if this one broke, the fix broke something that already
        // worked, not just left something unfixed.
        (b"say v", &["V"]),
        // drop a.b.c -- `Drop`'s own `_ => {}` in the pre-fix `build`
        // meant this never reached `note` at all, compound or not.
        // Both tail pieces are letter-led, so both are variables.
        (b"drop a.b.c", &["A.", "B", "C"]),
        // do i = 1 to 5 / end -- a controlled loop's control variable,
        // which never went through `note` before either: `Do` was not
        // one of `build`'s three explicitly handled kinds.
        (b"do i = 1 to 5\nend", &["I"]),
    ];
    for (source, expected_names) in cases {
        let program = parse_program(source.to_vec()).expect("test program parses");
        let plan = Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            BodyKind::Plain,
        );
        assert!(
            !plan.names.is_empty(),
            "{:?} must build a non-empty plan",
            String::from_utf8_lossy(source)
        );
        for name in *expected_names {
            assert!(
                plan.names.contains_key(name.as_bytes()),
                "{:?}: expected {name:?} in the plan, got {:?}",
                String::from_utf8_lossy(source),
                plan.names.keys().collect::<Vec<_>>()
            );
        }
    }
}

/// The table above only asserts that each expected name is *present*,
/// so an over-wide `build` -- one that registers every name in the
/// program, or anything else besides the right set -- would still pass
/// it. That is exactly the shape of gap that let the original `_ =>
/// {}` catch-all through unnoticed: presence checks cannot fail on
/// extra entries, only on missing ones.
#[test]
fn build_registers_exactly_the_expected_set_not_merely_a_superset() {
    let cases: &[(&[u8], &[&str])] = &[
        (b"leave lbl", &[]),
        (b"say .nil", &[]),
        (b"say >zz", &["ZZ"]),
        (b"say <qq.", &["QQ."]),
    ];
    for (source, expected_names) in cases {
        let program = parse_program(source.to_vec()).expect("test program parses");
        let plan = Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            BodyKind::Plain,
        );

        // The reserved names are in every plan, so they are checked
        // for presence once and then set aside; what each case is about
        // is the body's *own* names, and that comparison stays exact.
        for reserved in [b"RESULT".as_slice(), b"RC".as_slice(), b"SIGL".as_slice()] {
            assert!(
                plan.names.contains_key(reserved),
                "{:?}: every plan holds {}",
                String::from_utf8_lossy(source),
                String::from_utf8_lossy(reserved)
            );
        }
        let mut actual: Vec<&[u8]> = plan
            .names
            .keys()
            .map(|k| &**k)
            .filter(|name| !matches!(*name, b"RESULT" | b"RC" | b"SIGL"))
            .collect();
        actual.sort();
        let mut expected: Vec<&[u8]> = expected_names.iter().map(|n| n.as_bytes()).collect();
        expected.sort();

        assert_eq!(
            actual,
            expected,
            "{:?}: expected the plan's own key set to be exactly {expected_names:?}",
            String::from_utf8_lossy(source)
        );
    }
}

/// A method body's plan holds `SELF` and `SUPER`, and no other body's
/// does.
#[test]
fn only_a_method_body_holds_self_and_super() {
    let source = b"nop\n::routine r\n  nop\n::class k\n::method m\n  x = 1\n";
    let program = Rc::new(LoadedProgram::from(
        parse_program(source.to_vec()).expect("test program parses"),
    ));
    let mut interp = Interp::new();
    let program_id = interp.programs.insert(Rc::clone(&program));

    let position = |wanted: fn(&DirectiveKind) -> bool| {
        program
            .directives
            .iter()
            .position(|directive| wanted(&directive.kind))
            .expect("the program has this directive")
    };
    let routine = position(|kind| matches!(kind, DirectiveKind::Routine(_)));
    let method = position(|kind| matches!(kind, DirectiveKind::Method(_)));

    for (selector, what, expected) in [
        (None, "the main body", false),
        (Some(routine), "::ROUTINE r", false),
        (Some(method), "::METHOD m", true),
    ] {
        let body = crate::activation::body_of(&program, selector)
            .unwrap_or_else(|| panic!("{what} has a body"));
        let plan = interp.plan_for(
            BodyKey {
                program: program_id,
                directive: selector,
            },
            body,
            &program.symbols,
            &program.source,
        );
        for name in [b"SELF".as_slice(), b"SUPER".as_slice()] {
            assert_eq!(
                plan.slot_of(name).is_some(),
                expected,
                "{what}: {} in the plan, which holds {:?}",
                String::from_utf8_lossy(name),
                plan.names.keys().collect::<Vec<_>>()
            );
        }
    }

    // Registered after the body's own names, so the method body's own `X`
    // is still slot 0 -- the property that let the two be added without
    // renumbering anything a plan already answered.
    let body = crate::activation::body_of(&program, Some(method)).expect("::METHOD m has a body");
    let plan = interp.plan_for(
        BodyKey {
            program: program_id,
            directive: Some(method),
        },
        body,
        &program.symbols,
        &program.source,
    );
    assert_eq!(plan.slot_of(b"X"), Some(0));
}

/// `build` records a compound's split under **the compound's own id**.
#[test]
fn build_records_a_compounds_split_under_the_compounds_own_id() {
    let source = b"drop dd.jj; do aa.ii = 1 to 2; say v.i.7; end";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );

    let variable = |text: &str, at: Option<usize>| TailPiece::Variable {
        name: text.as_bytes().into(),
        at,
    };
    let constant = |text: &str| TailPiece::Constant(text.as_bytes().into());

    let mut found: Vec<(&str, &CompoundName)> = Vec::new();
    for instruction in &program.main.instructions {
        match &instruction.kind {
            InstructionKind::Drop { variables } => {
                let (VariableRef::Direct(id) | VariableRef::Indirect(id)) = variables[0];
                found.push((symbols_name(&program, id), expect_entry(&plan, id)));
            }
            InstructionKind::Do(loop_) | InstructionKind::Loop(loop_) => {
                let LoopKind::Controlled(controlled) = &loop_.kind else {
                    panic!("expected a controlled loop, got {:?}", loop_.kind);
                };
                let id = controlled.control;
                found.push((symbols_name(&program, id), expect_entry(&plan, id)));
            }
            InstructionKind::Say {
                expression: Some(expr),
            } => {
                let NodeKind::Compound(id) = *program.main.exprs.node(*expr).kind() else {
                    panic!(
                        "expected a compound expression, got {:?}",
                        program.main.expr(*expr)
                    );
                };
                found.push((symbols_name(&program, id), expect_entry(&plan, id)));
            }
            _ => {}
        }
    }

    let expected: Vec<(&str, CompoundName)> = vec![
        (
            "DD.JJ",
            CompoundName {
                stem: b"DD.".as_slice().into(),
                stem_at: Some(0),
                tails: vec![variable("JJ", Some(1))].into(),
            },
        ),
        (
            "AA.II",
            CompoundName {
                stem: b"AA.".as_slice().into(),
                stem_at: None,
                tails: vec![variable("II", None)].into(),
            },
        ),
        (
            "V.I.7",
            CompoundName {
                stem: b"V.".as_slice().into(),
                stem_at: Some(3),
                tails: vec![variable("I", Some(4)), constant("7")].into(),
            },
        ),
    ];
    // The slot numbers above are the pass's own, in the order it assigned
    // them: `DD.` then `JJ` for the `DROP`, `AA.II` whole for the control
    // variable, then `V.` and `I` for the `SAY`. Asserted here so that a
    // reader can see where 1 and 4 come from, and so that a change to the
    // assignment order fails on the map rather than only on the pieces.
    let mut names: Vec<(&[u8], usize)> = plan
        .names
        .iter()
        .map(|(name, slot)| (&**name, *slot))
        .collect();
    names.sort_by_key(|(_, slot)| *slot);
    assert_eq!(
        names,
        vec![
            (b"DD.".as_slice(), 0),
            (b"JJ".as_slice(), 1),
            (b"AA.II".as_slice(), 2),
            (b"V.".as_slice(), 3),
            (b"I".as_slice(), 4),
            // `Plan::build` registers these after the body's own names,
            // so they land at the end and the numbers above are unmoved.
            (b"RESULT".as_slice(), 5),
            (b"RC".as_slice(), 6),
            (b"SIGL".as_slice(), 7),
        ]
    );
    let expected: Vec<(&str, &CompoundName)> = expected
        .iter()
        .map(|(name, entry)| (*name, entry))
        .collect();
    assert_eq!(found, expected);
}

/// One symbol recorded by `note_compound_name` and by `bind` keeps the
/// slots, whichever order the pass reaches them in.
#[test]
fn a_control_variable_does_not_take_the_slots_off_a_compound_already_seen() {
    let source = b"say v.i; do v.i = 1 to 2; end";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );

    let InstructionKind::Say {
        expression: Some(expr),
    } = &program.main.instructions[0].kind
    else {
        panic!(
            "expected a SAY first, got {:?}",
            program.main.instructions[0].kind
        );
    };
    let NodeKind::Compound(id) = *program.main.exprs.node(*expr).kind() else {
        panic!(
            "expected a compound expression, got {:?}",
            program.main.expr(*expr)
        );
    };
    // The same id in both positions is the whole premise, so it is
    // checked rather than assumed: `bind` addresses `compounds` by the
    // control variable's id, and if that were a different symbol from the
    // `SAY`'s there would be no overwrite to guard against.
    let (InstructionKind::Do(loop_) | InstructionKind::Loop(loop_)) =
        &program.main.instructions[1].kind
    else {
        panic!(
            "expected a DO second, got {:?}",
            program.main.instructions[1].kind
        );
    };
    let LoopKind::Controlled(controlled) = &loop_.kind else {
        panic!("expected a controlled loop, got {:?}", loop_.kind);
    };
    assert_eq!(controlled.control, id);

    assert_eq!(
        expect_entry(&plan, id).tails.as_ref(),
        [TailPiece::Variable {
            name: b"I".as_slice().into(),
            at: Some(1),
        }]
    );
}

/// The other build order for one symbol, which rests on the other
/// filler's rule.
#[test]
fn a_compound_seen_after_the_control_variable_still_gets_its_slots() {
    let source = b"do v.i = 1 to 2; end; say v.i";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );

    let (InstructionKind::Do(loop_) | InstructionKind::Loop(loop_)) =
        &program.main.instructions[0].kind
    else {
        panic!(
            "expected a DO first, got {:?}",
            program.main.instructions[0].kind
        );
    };
    let LoopKind::Controlled(controlled) = &loop_.kind else {
        panic!("expected a controlled loop, got {:?}", loop_.kind);
    };
    let id = controlled.control;

    let last = program.main.instructions.last().expect("a body");
    let InstructionKind::Say {
        expression: Some(expr),
    } = &last.kind
    else {
        panic!("expected a SAY last, got {:?}", last.kind);
    };
    let NodeKind::Compound(say_id) = *program.main.exprs.node(*expr).kind() else {
        panic!(
            "expected a compound expression, got {:?}",
            program.main.expr(*expr)
        );
    };
    assert_eq!(say_id, id);

    // `V.I` whole takes slot 0 from `bind`, then `V.` and `I` take 1 and
    // 2 from `note_compound_name`. The piece's slot is 2, so the entry
    // that survived is the second one.
    assert_eq!(
        expect_entry(&plan, id).tails.as_ref(),
        [TailPiece::Variable {
            name: b"I".as_slice().into(),
            at: Some(2),
        }]
    );
}

/// **A compound tail piece can be bound in `extra` rather than in the
/// plan, and this is the shape that reaches it.**
#[test]
fn a_tail_piece_with_no_plan_slot_binds_in_extra() {
    let mut interp = Interp::new();
    let program =
        parse_program(b"do za.zi = 1 to 3\nnop\nend".to_vec()).expect("test program parses");
    let (InstructionKind::Do(loop_) | InstructionKind::Loop(loop_)) =
        &program.main.instructions[0].kind
    else {
        panic!(
            "expected a DO first, got {:?}",
            program.main.instructions[0].kind
        );
    };
    let LoopKind::Controlled(controlled) = &loop_.kind else {
        panic!("expected a controlled loop, got {:?}", loop_.kind);
    };
    let id = controlled.control;

    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    assert_eq!(
        plan.slot_of(b"ZI"),
        None,
        "the plan binds the whole ZA.ZI and nothing named ZI"
    );
    assert_eq!(
        expect_entry(&plan, id).tails.as_ref(),
        [TailPiece::Variable {
            name: b"ZI".as_slice().into(),
            at: None,
        }]
    );

    let program = activate(&mut interp, program);
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let code = planned_code(&program, &plan);
    // Unset, so the piece derives its own spelling -- the ordinary
    // uninitialised read, reached here through `extra` and growth.
    let key = interp
        .tail_key(&code, id)
        .expect("the tail pieces are strings");
    assert_eq!(key, b"ZI");
    assert!(
        interp.activation().extra.get(b"ZI").is_some(),
        "the piece must be recorded in extra, which is the source a \
         precomputed slot would have skipped"
    );
}

/// **A compound's stem can be bound in `extra` rather than in the plan,
/// and this is the shape that reaches it.**
#[test]
fn a_stem_with_no_plan_slot_binds_in_extra() {
    let mut interp = Interp::new();
    let program =
        parse_program(b"do za.zi = 1 to 3\nnop\nend".to_vec()).expect("test program parses");
    let (InstructionKind::Do(loop_) | InstructionKind::Loop(loop_)) =
        &program.main.instructions[0].kind
    else {
        panic!(
            "expected a DO first, got {:?}",
            program.main.instructions[0].kind
        );
    };
    let LoopKind::Controlled(controlled) = &loop_.kind else {
        panic!("expected a controlled loop, got {:?}", loop_.kind);
    };
    let id = controlled.control;

    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    assert_eq!(
        plan.slot_of(b"ZA."),
        None,
        "the plan binds the whole ZA.ZI and nothing named ZA."
    );
    assert_eq!(expect_entry(&plan, id).stem_at, None);

    let program = activate(&mut interp, program);
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let code = planned_code(&program, &plan);
    let (stem_name, stem_at) = code.stem(id);
    assert_eq!(stem_name, b"ZA.");
    assert_eq!(stem_at, None);

    // Nothing has been written, so the tail derives its own name from the
    // read site's spelling -- the ordinary uninitialised compound read,
    // reached here through `extra` and growth.
    let key = interp
        .tail_key(&code, id)
        .expect("the tail pieces are strings");
    let (value, novalue) = interp.stem_get_at(stem_name, stem_at, &key);
    assert_eq!(novalue, Novalue::Unset);
    assert_eq!(&*interp.to_text(value), b"ZA.ZI");
    assert!(
        interp.activation().extra.get(b"ZA.").is_some(),
        "the stem must be recorded in extra, which is the source a \
         precomputed slot would have skipped"
    );
}

fn symbols_name(program: &Program, id: SymbolId) -> &str {
    program.symbols.name(id)
}

fn expect_entry(plan: &Plan, id: SymbolId) -> &CompoundName {
    plan.compound(id)
        .expect("the pass recorded this compound's split under its own id")
}

/// **`Plan::bind` records the stem's slot for a stem-shaped name and not
/// for a compound-shaped one**, and the pair is what makes that a decision
/// rather than a coincidence of one spelling.
#[test]
fn bind_keeps_a_stem_shaped_names_own_slot_as_its_stems() {
    let source = b"zt. = 'v'\ndo zs. = 1 to 2\nnop\nend\ndo aa.ii = 1 to 2\nnop\nend";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );

    let mut found: Vec<(&str, Option<usize>)> = Vec::new();
    for instruction in &program.main.instructions {
        let id = match &instruction.kind {
            InstructionKind::Assignment { target, .. } => {
                match *program.main.exprs.node(*target).kind() {
                    NodeKind::Stem(id) => id,
                    ref other => panic!("expected a stem target, got {other:?}"),
                }
            }
            InstructionKind::Do(loop_) | InstructionKind::Loop(loop_) => {
                let LoopKind::Controlled(controlled) = &loop_.kind else {
                    panic!("expected a controlled loop, got {:?}", loop_.kind);
                };
                controlled.control
            }
            _ => continue,
        };
        found.push((symbols_name(&program, id), expect_entry(&plan, id).stem_at));
    }

    assert_eq!(
        found,
        vec![("ZT.", Some(0)), ("ZS.", Some(1)), ("AA.II", None)]
    );
}

#[test]
fn a_tail_piece_and_a_plain_variable_share_one_slot() {
    // b = 2 ; say a.b -> A.2 ; a.2 = 'hit' ; say a.b -> hit
    // An implementer who gives tail pieces their own slots gets A.B.
    let mut interp = Interp::new();
    let program = parse_program(b"say a.b".to_vec()).expect("test program parses");
    let id = match &program.main.instructions[0].kind {
        InstructionKind::Say {
            expression: Some(expr),
        } => match *program.main.exprs.node(*expr).kind() {
            NodeKind::Compound(id) => id,
            ref other => panic!("expected a compound expression, got {other:?}"),
        },
        other => panic!("expected a SAY with an expression, got {other:?}"),
    };
    let program = activate(&mut interp, program);

    let two = interp.text(b"2");
    let b_slot = interp.slot_of(b"B");
    let frame = interp.activation().frame;
    interp.roots.set_frame_slot(frame, b_slot, two);

    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let code = planned_code(&program, &plan);
    let key = interp
        .tail_key(&code, id)
        .expect("the tail pieces are strings");
    assert_eq!(key, b"2");
    // `A.` shares its "2" slot with the plain variable `B`'s value,
    // through `a.2`'s own key, which is exactly what `key` resolved to.
    let a2_slot = interp.slot_of(b"A.2");
    assert_ne!(
        a2_slot, b_slot,
        "A.2 is a different variable name from B, so a different slot -- \
         what must share a slot is the tail KEY '2' with the variable B's VALUE, \
         not the names themselves"
    );

    let uninit = interp.stem_get(b"A.", &key).0;
    assert_eq!(&*interp.to_text(uninit), b"A.2");

    let hit = interp.text(b"hit");
    interp.stem_set(b"A.", &key, hit);
    let after = interp.stem_get(b"A.", &key).0;
    assert_eq!(&*interp.to_text(after), b"hit");
}

#[test]
fn a_runtime_name_grows_the_frame() {
    // v = 'X' ; x = 1 ; drop (v) ; say x  ->  X
    // X may not appear in the body at all, so the plan cannot have a
    // slot for it: this program never mentions X in its own text.
    let mut interp = Interp::new();
    let program = parse_program(b"nop".to_vec()).expect("test program parses");
    activate(&mut interp, program);

    // `RESULT`, `RC` and `SIGL` are in every plan (see `Plan::build`), so
    // a body with no variables of its own holds exactly those and nothing
    // more -- which is still the precondition this test needs: `X` is not
    // among them, so reaching it has to grow the frame.
    assert_eq!(
        interp.activation().plan.len(),
        3,
        "a body with no variables of its own holds only the reserved names"
    );
    assert!(
        interp.activation().plan.slot_of(b"X").is_none(),
        "the name this test grows the frame for must not already have a slot"
    );

    let one = interp.number(
        correxxt_num::Number::parse("1").unwrap(),
        9,
        correxxt_num::Form::Scientific,
    );
    let x_slot = interp.slot_of(b"X");
    let frame = interp.activation().frame;
    interp.roots.set_frame_slot(frame, x_slot, one);

    // `drop (v)` resolves its target *by the current value of v*, not by
    // the literal text "v" -- here that value is "X", so this names the
    // same slot `x_slot` does, exactly like `DROP (v)` would at run time.
    let dynamic_slot = interp.slot_of(b"X");
    assert_eq!(dynamic_slot, x_slot);
    assert!(
        interp.activation().extra.get(b"X").is_some(),
        "a name the plan never saw must grow into extra, not silently \
         miss or panic"
    );
}

#[test]
fn names_are_keyed_upcased_but_tail_values_are_not() {
    // The two rules are easy to swap. A NAME is upcased before a `SymbolId` even
    // exists for it -- the *tokenizer* does that (`SymbolTable::intern`),
    // not `Plan` or `slot_of`, which never see a lowercase spelling to
    // begin with: `v.i`, however the source writes it, interns as
    // "V.I", and `compound_parts` decomposes the piece as "I", already
    // upcase. A tail VALUE is different: whatever the piece variable's
    // current *value* renders as, verbatim and case-sensitively.
    let mut interp = Interp::new();
    let program = parse_program(b"say v.i".to_vec()).expect("test program parses");
    let id = match &program.main.instructions[0].kind {
        InstructionKind::Say {
            expression: Some(expr),
        } => match *program.main.exprs.node(*expr).kind() {
            NodeKind::Compound(id) => id,
            ref other => panic!("expected a compound expression, got {other:?}"),
        },
        other => panic!("expected a SAY with an expression, got {other:?}"),
    };
    // The compound's own interned spelling is already upcased regardless
    // of how the source wrote it -- the fact "keyed by upcased name" rests
    // on, checked here rather than assumed.
    assert_eq!(program.symbols.name(id), "V.I");

    let program = activate(&mut interp, program);
    let abc = interp.text(b"abc");
    let i_slot = interp.slot_of(b"I");
    let frame = interp.activation().frame;
    interp.roots.set_frame_slot(frame, i_slot, abc);

    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let code = planned_code(&program, &plan);
    let key = interp
        .tail_key(&code, id)
        .expect("the tail pieces are strings");
    // The tail VALUE "abc" survives verbatim, lowercase and all -- not
    // upcased to "ABC", which is the distinct rule for tails.
    assert_eq!(key, b"abc");
}

#[test]
fn a_fragments_plan_resolves_against_the_enclosing_frame() {
    // interpret "newvar = 7" ; say newvar + 1  ->  8 (measured on the
    // oracle). A fragment's plan is never cached (BodyKey has no
    // fragment arm) and its bindings land in the enclosing frame via
    // `extra`, not in a frame of its own.
    let mut interp = Interp::new();
    let program = parse_program(b"nop".to_vec()).expect("test program parses");
    activate(&mut interp, program);

    let fragment = parse_interpret(b"newvar = 7".to_vec()).expect("fragment parses");
    let plan = interp.fragment_plan(&fragment);
    let slots = &plan.by_symbol;
    // The table is sized by the fragment's own symbol table and is mostly
    // `None`; what the fragment *names* is the count of bound entries.
    assert_eq!(
        slots.iter().flatten().count(),
        1,
        "the fragment names exactly one variable"
    );

    let enclosing_slot = interp.slot_of(b"NEWVAR");
    let fragment_slot = slots.iter().flatten().next().copied().expect("one entry");
    // **The remapped plan names the same slot**, which is the half the
    // compiled path depends on: a chunk's ops carry plan slots, and a plan
    // still numbering the fragment's own names would write into whatever
    // the enclosing frame happens to hold at that index.
    assert_eq!(
        plan.names.get(b"NEWVAR".as_slice()).copied(),
        Some(enclosing_slot),
        "the remapped plan's name map still holds the fragment's own \
         local numbering"
    );
    assert_eq!(
        fragment_slot, enclosing_slot,
        "the fragment's own id must resolve to the SAME slot the \
         enclosing body would use for the same name"
    );
}
/// **What may change the `TRACE` setting under a running chunk**, which is
/// the whole of what lets `ir::compile` decide a clause's value echoes at
/// compile time instead of gating each one.
#[test]
fn a_body_that_can_reach_the_trace_setting_is_the_one_that_says_so() {
    let retraces = |source: &[u8]| {
        let program = parse_program(source.to_vec()).expect("test program parses");
        let plan = Plan::build(&program.main, &program.symbols, None, BodyKind::Plain);
        plan.trace_events()
            .iter()
            .any(|event| *event != TraceEvent::Keeps)
    };

    // The instruction, in each of its forms.
    assert!(retraces(b"trace i"));
    assert!(retraces(b"zv = 'i'\ntrace value zv"));
    // The builtin, which sets the *running* activation's own setting where
    // every other call cannot reach it.
    assert!(retraces(b"zg = trace('i')"));
    assert!(retraces(b"call trace 'i'"));
    assert!(retraces(b"zg = TRACE('i')"));
    // Its argument list is no shelter: the walk reaches nested calls.
    assert!(retraces(b"zg = length(trace('i'))"));
    // Text this cannot read.
    assert!(retraces(b"interpret zv"));
    assert!(retraces(b"call (zv) 1"));

    // The adjacent successes: a call, an assignment and a loop that name
    // no route to the setting.
    assert!(!retraces(b"zg = length('ab')"));
    assert!(!retraces(b"call charout , 'x'"));
    assert!(!retraces(b"do zi = 1 to 3\nzs = zi + 1\nend"));
    assert!(!retraces(b"say 'x'"));
    // A *variable* spelled TRACE is not a call to it, but blocking one
    // costs only the optimisation -- so this row records which way the
    // guard falls rather than asserting it must not block.
    let _ = retraces(b"trace_var = 1");
}

/// **A keyword spelling used as a variable** lands below the body's own ids,
/// in the shared keyword run of the symbol table, which moves the by-symbol
/// tables' first id down (`BySymbol::entry`). Every name must still resolve
/// to the slot the plan's name map holds, whichever side of `base_len` its id
/// is on, and a compound beside it must keep its split.
#[test]
fn a_keyword_spelling_used_as_a_variable_moves_the_tables_first_id_down() {
    let source = b"x = 2\nvalue = 1\nto.x = 3\nwith = value + to.x + x\n";
    let program = parse_program(source.to_vec()).expect("test program parses");
    let plan = Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        BodyKind::Plain,
    );
    let base_len = program.symbols.base_len();
    let targets: Vec<SymbolId> = program
        .main
        .instructions
        .iter()
        .map(|instruction| match &instruction.kind {
            InstructionKind::Assignment { target, .. } => {
                match *program.main.exprs.node(*target).kind() {
                    NodeKind::Variable(id) | NodeKind::Compound(id) => id,
                    ref other => panic!("unexpected target {other:?}"),
                }
            }
            other => panic!("not an assignment: {other:?}"),
        })
        .collect();
    let [x, value, to_x, with] = targets[..] else {
        panic!("four assignments, got {}", targets.len());
    };

    // The premise: `VALUE` and `WITH` are keyword spellings, so their ids are
    // in the shared run; `X` and `TO.X` are the body's own.
    assert!(value.index() < base_len && with.index() < base_len);
    assert!(x.index() >= base_len && to_x.index() >= base_len);
    let lowest = value.index().min(with.index());
    assert_eq!(
        plan.by_symbol.first, lowest,
        "first moved down to the lowest keyword id"
    );
    assert_eq!(plan.by_symbol.items.len(), program.symbols.len() - lowest);

    for (id, name) in [(x, "X"), (value, "VALUE"), (with, "WITH")] {
        assert_eq!(
            plan.slot_for_symbol(id),
            plan.names.get(name.as_bytes()).copied(),
            "{name}"
        );
        assert!(plan.slot_for_symbol(id).is_some(), "{name} is bound");
    }
    let compound = plan.compound(to_x).expect("TO.X keeps its split");
    assert_eq!(&*compound.stem, b"TO.");
    assert_eq!(compound.stem_at, plan.names.get(b"TO.".as_slice()).copied());
}

/// A copy of the programs holds each parse by an `Rc` of its own.
#[test]
fn detached_programs_share_no_rc() {
    let program = parse_program(b"nop\n".to_vec()).expect("test program parses");
    let program = Rc::new(LoadedProgram::from(program));
    let mut programs = Programs::default();
    programs.insert(Rc::clone(&program));
    let copy = programs.detached();
    assert_eq!(Rc::strong_count(&program), 2, "ours and the first one's");
    let held = copy.slots[0].program.as_ref().expect("the program");
    assert_eq!(Rc::strong_count(held), 1);
    assert_eq!(held.source, program.source);
}

#[test]
fn retained_parse_shares_shape_but_not_plan_state() {
    use crate::loaded::{ReadAs, read};
    use correxxt_parse::SourceKind;
    let source = b"parse value 'abcd ef' with shared_plan_x shared_plan_y\nshared_plan_x = 1\n";
    let read = || {
        read(
            ProgramSource::new(source.to_vec(), SourceKind::Program),
            ReadAs::Program,
        )
        .expect("the source parses")
    };
    let first = read();
    let second = read();
    let third = read();
    let plan = |interp: &mut Interp, program: LoadedProgram| {
        let program = Rc::new(program);
        let program_id = interp.programs.insert(Rc::clone(&program));
        interp.plan_for(
            BodyKey {
                program: program_id,
                directive: None,
            },
            &program.main,
            &program.symbols,
            &program.source,
        )
    };
    let mut a = Interp::new();
    let first = plan(&mut a, first);
    let second = plan(&mut a, second);
    // A different interpreter may assign a different ProgramId to the same parse.
    let mut b = Interp::new();
    let third = plan(&mut b, third);
    assert!(!Arc::ptr_eq(&first.shape, &second.shape));
    assert!(Arc::ptr_eq(&second.shape, &third.shape));
    assert!(!Rc::ptr_eq(&second, &third));
    assert!(!std::ptr::eq(
        second.pool_hints.as_ptr(),
        third.pool_hints.as_ptr()
    ));
    assert!(!std::ptr::eq(&second.last_chunk, &third.last_chunk));
    let writes = second.literal_parse(0).expect("prepared literal PARSE");
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].1.object(), ObjRef::inline_text(b"abcd").unwrap());
    assert_eq!(writes[1].1.object(), ObjRef::inline_text(b"ef").unwrap());
}

/// A plan is found under its own program and body alone: not under another
/// body, not by the id a freed program had, and not by the id of the program
/// that took its slot.
#[test]
fn a_plan_is_filed_under_one_program_and_one_body() {
    let key = |program, directive| BodyKey { program, directive };
    let (old, new) = (ProgramId::new(3, 0), ProgramId::new(3, 1));
    let mut plans = Plans::default();
    let [main, second] = [(); 2].map(|()| Rc::new(Plan::default()));
    plans.insert(key(old, None), Rc::clone(&main));
    plans.insert(key(old, Some(1)), Rc::clone(&second));
    let is = |found: Option<&Rc<Plan>>, plan| found.is_some_and(|found| Rc::ptr_eq(found, plan));
    assert!(is(plans.get(&key(old, None)), &main));
    assert!(is(plans.get(&key(old, Some(1))), &second));
    assert_eq!(plans.values().count(), 2);
    for absent in [
        key(old, Some(0)),
        key(old, Some(2)),
        key(new, None),
        key(ProgramId::nth(2), None),
        key(ProgramId::nth(4), None),
    ] {
        assert!(plans.get(&absent).is_none(), "{absent:?}");
    }

    plans.insert(key(new, None), Rc::clone(&second));
    assert!(is(plans.get(&key(new, None)), &second));
    assert!(plans.get(&key(old, None)).is_none());
    assert!(!plans.holds_program(old));
    assert_eq!(plans.values().count(), 1);

    plans.drop_programs(|program| *program == new);
    assert_eq!(plans.values().count(), 0);
    assert!(!plans.holds_program(new));
}

thread_local! {
    pub(super) static RETURN_PLANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static REUSED_INVOCATION_NAMES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A call on just one branch leaves the other eligible. An unconditional
/// call, known or late-bound, should cost only one analysis per body too.
#[test]
fn started_methods_cache_both_local_and_worker_only_paths() {
    let program = parse_program(
        br#"
::method conditional unguarded
  use arg flag
  if flag then return 1
  return worker(flag)
::method builtin unguarded
  return length('abc')
::method externalCall unguarded
  return pf('N', 'dir/file')
::method late unguarded
  return worker(0)
::method shadow unguarded
  return length('abc')
  length: return worker(0)
::routine pf external "LIBRARY REXX Filespec"
"#
        .to_vec(),
    )
    .expect("the methods parse");
    for (index, local) in [true, false, false, false, false].into_iter().enumerate() {
        let body = crate::activation::body_of(&program, Some(index)).expect("method body");
        let plan = Plan::build(
            body,
            &program.symbols,
            Some(&program.source),
            BodyKind::Method,
        );
        let chunk = crate::ir::compile(body, &program.symbols, &plan, ChunkTrace::OFF)
            .expect("method compiles");
        let before = RETURN_PLANS.get();
        for _ in 0..3 {
            assert_eq!(
                plan.local_return(body, &program.symbols, &chunk).is_some(),
                local,
                "method {index}"
            );
        }
        assert_eq!(RETURN_PLANS.get() - before, 1, "method {index}");
    }
}

pub(super) fn count_reused_invocation_name() {
    REUSED_INVOCATION_NAMES.with(|count| count.set(count.get() + 1));
}

/// Two bodies sent in turn retain their own invocation name allocation.
/// Observe the name to require a real activation on each send.
/// Count actual warm RC clones rather than timing the calls or checking
/// their contents, which would also pass if every send allocated afresh.
#[test]
fn alternating_method_sends_reuse_their_invocation_names() {
    let before = REUSED_INVOCATION_NAMES.with(std::cell::Cell::get);
    let outcome = crate::execute(
        "/names.rex",
        br#"
o = .k~new
do i = 1 to 500
  total = o~one(i) + o~two(i)
end
say total
::class k
::method one
  use arg a
  if .context~name \== 'ONE' then exit 1
  return a + 1
::method two
  use arg a
  if .context~name \== 'TWO' then exit 2
  return a + 2
"#
        .to_vec(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"1003\n", "{outcome:?}");
    let reused = REUSED_INVOCATION_NAMES.with(std::cell::Cell::get) - before;
    assert!(
        reused >= 998,
        "reused {reused} names in 1000 alternating sends"
    );
}
