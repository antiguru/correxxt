use super::*;

/// The catalogue uses exact byte spellings; callers perform case folding.
#[test]
fn builtin_names_are_exact_and_case_sensitive() {
    assert!(is_builtin(b"LENGTH"));
    assert!(!is_builtin(b"length"), "the table is not case-folded");
    assert!(!is_builtin(b"ZORKOLO"));
    assert!(!is_builtin(&[0xff, 0xfe]), "and does not need valid UTF-8");
}

/// [`resolve`] partitions the catalogue exactly, and answers `None`
/// for everything outside it.
#[test]
fn resolve_partitions_the_catalogue_into_rows_and_gaps() {
    let mut rows_seen = 0;
    let mut gaps_seen = 0;
    for name in correxxt_inventory::builtins::NAMES {
        let bytes = name.as_bytes();
        match (rows().get(bytes), resolve(bytes)) {
            (Some(row), Some(BuiltinTarget::Row(answered))) => {
                assert_eq!(*row, answered, "{name} resolved to the wrong row");
                rows_seen += 1;
            }
            (None, Some(BuiltinTarget::Gap)) => gaps_seen += 1,
            (row, answered) => {
                panic!("{name}: row map says {row:?}, resolve says {answered:?}")
            }
        }
    }
    assert_eq!(
        rows_seen,
        IMPLEMENTED.len(),
        "every row is reachable by name"
    );

    // **`BuiltinTarget::Gap` is unreachable today, and this is where that
    // is written down.** The independent catalogue and this crate's table are the
    // same names, so no call can produce it.
    assert_eq!(
        gaps_seen,
        0,
        "a catalogued builtin has no row: {} names against {} rows",
        correxxt_inventory::builtins::NAMES.len(),
        IMPLEMENTED.len()
    );

    assert_eq!(resolve(b"ZORKOLO"), None, "not a builtin at all");
    assert_eq!(resolve(b"length"), None, "the table is not case-folded");
    assert_eq!(
        resolve(&[0xff, 0xfe]),
        None,
        "and does not need valid UTF-8"
    );
}

#[test]
fn only_audited_plain_calls_have_a_local_answer() {
    let mut interp = Interp::new();
    let mut unary = Vec::new();
    assert_eq!(affinity(BuiltinTarget::Gap), Affinity::Worker);
    for row in IMPLEMENTED {
        let name = row.name;
        let target = resolve(name).expect("a builtin row");
        let kind = affinity(target);
        assert_eq!(kind != Affinity::Worker, QUIET.contains(&name));
        let Affinity::Unary(op) = kind else { continue };
        unary.push(name);
        for bytes in [
            b"".as_slice(),
            b"abC",
            b"4",
            b"\xffa\tb\0",
            b"1234567",
            b"a longer string",
            b"  a  longer\t string  ",
            b"6463626164636261",
            b"00110110001101110011011000110111",
        ] {
            let arg = interp.text(bytes);
            let Ok(expected) = run(&mut interp, name, target, &[Some(arg)]) else {
                assert!(matches!(name, b"X2C" | b"X2B" | b"B2X"));
                assert!(op.answer(bytes).is_none(), "{name:?} {bytes:?}");
                continue;
            };
            let prepared = op.answer(bytes).expect("bounded input");
            let actual = prepared.finish(&mut interp);
            if matches!(expected.decode(), Decoded::Heap { .. }) {
                let expected = interp.render(expected);
                assert_eq!(
                    interp.render(actual).text(&interp),
                    expected.text(&interp),
                    "{name:?} {bytes:?}"
                );
            } else {
                assert_eq!(actual, expected, "{name:?} {bytes:?}");
            }
        }
    }
    unary.sort_unstable();
    assert_eq!(
        unary,
        [
            b"B2X".as_slice(),
            b"C2X",
            b"LENGTH",
            b"LOWER",
            b"REVERSE",
            b"SPACE",
            b"STRIP",
            b"TRANSLATE",
            b"UPPER",
            b"WORDS",
            b"X2B",
            b"X2C"
        ]
    );
}

#[test]
fn started_calls_charge_before_scanning_and_bound_output() {
    let bytes = vec![b'1'; WORK_LIMIT + 1];
    for row in IMPLEMENTED {
        let Affinity::Unary(op) = affinity(resolve(row.name).expect("builtin")) else {
            continue;
        };
        let mut budget = WorkBudget::default();
        let limit = match op {
            Unary::Length => {
                assert!(op.answer_in(&bytes, &mut budget).is_some());
                assert_eq!(budget.0, WORK_LIMIT);
                continue;
            }
            Unary::Upper | Unary::Lower | Unary::Reverse => 4096,
            Unary::Strip | Unary::Words | Unary::C2x => 2048,
            Unary::X2b => 1024,
            Unary::B2x | Unary::X2c | Unary::Space => 512,
        };
        let value = op.answer_in(&bytes[..limit], &mut budget).expect("fits");
        assert_eq!(budget.0, 0, "{op:?}");
        if let LocalResult::Text(out) = value {
            assert!(out.len() <= WORK_LIMIT);
        }
        assert_eq!(op.answer(&bytes[..=limit]), None);
    }
    assert_eq!(WorkBudget::default().charge(Unary::X2b, usize::MAX), None);
    assert_eq!(Unary::B2x.answer(b"120"), None);
    assert_eq!(Unary::X2c.answer(b"XX"), None);
    assert_eq!(Unary::X2b.answer(b"ff z"), None);
}

/// Every implemented row names a real catalogued builtin.
#[test]
fn every_implemented_row_names_a_catalogued_builtin() {
    for builtin in IMPLEMENTED {
        let name = std::str::from_utf8(builtin.name).expect("a builtin name is ASCII");
        assert!(
            is_builtin(builtin.name),
            "{name} has an implementation but is not a catalogued builtin name"
        );
        assert!(
            builtin.max.is_none_or(|max| max >= builtin.min),
            "{name} has a maximum below its minimum"
        );
    }
}

/// `dispatch` answers `None` for a name that is not a builtin, which is
/// the answer resolution needs to carry on past this step.
#[test]
fn dispatch_declines_a_name_that_is_not_a_builtin() {
    let mut interp = Interp::new();
    assert!(dispatch(&mut interp, b"ZORKOLO", &[]).is_none());
}

/// A catalogued name with a missing row stays a loud gap, rather than
/// behaving as an unrecognised name for the subsequent routine search.
#[test]
fn the_gap_answer_is_a_loud_refusal() {
    let mut interp = Interp::new();
    let failure = run(&mut interp, b"LENGTH", BuiltinTarget::Gap, &[]).unwrap_err();
    let Failure::Loud(loud) = failure else {
        panic!("expected Loud, got {failure:?}");
    };
    assert_eq!(loud.message, "routine \"LENGTH\" is not implemented");
}

fn never_run(_: &mut Interp, _: &'static [u8], _: Args<'_>) -> Result<ObjRef, Failure> {
    unreachable!("check_arity never runs the builtin")
}

/// A builtin with a required argument in a middle position, which is the
/// only shape that can reach 40.5. `LENGTH` takes one argument and a lone
/// omitted argument is a trailing omission that never arrives, so its own
/// row cannot produce that sub-code.
fn substr_arity() -> Builtin {
    let row = IMPLEMENTED
        .iter()
        .find(|builtin| builtin.name == b"SUBSTR")
        .expect("SUBSTR has a row");
    Builtin {
        run: never_run,
        ..*row
    }
}

/// The three incorrect-call sub-codes and their substitutions, against
/// the oracle transcripts in [`check_arity`]'s own doc.
#[test]
fn the_arity_checks_answer_the_oracles_own_sub_codes() {
    let value = ObjRef::small_int(1).expect("1 is a small int");

    let failure =
        check_arity(&substr_arity(), &[Some(value)]).expect_err("one argument is too few");
    let Failure::Raised(raised) = failure else {
        panic!("expected Raised, got {failure:?}");
    };
    assert_eq!((raised.number, raised.sub), (40, 3));
    assert_eq!(raised.additional, vec![b"SUBSTR".to_vec(), b"2".to_vec()]);

    let five = [Some(value); 5];
    let failure = check_arity(&substr_arity(), &five).expect_err("five arguments are too many");
    let Failure::Raised(raised) = failure else {
        panic!("expected Raised, got {failure:?}");
    };
    assert_eq!((raised.number, raised.sub), (40, 4));
    assert_eq!(raised.additional, vec![b"SUBSTR".to_vec(), b"4".to_vec()]);

    let failure = check_arity(&substr_arity(), &[Some(value), None, Some(value)])
        .expect_err("argument 2 is required");
    let Failure::Raised(raised) = failure else {
        panic!("expected Raised, got {failure:?}");
    };
    assert_eq!((raised.number, raised.sub), (40, 5));
    assert_eq!(raised.additional, vec![b"SUBSTR".to_vec(), b"2".to_vec()]);

    // The adjacent success: an omission *past* the required positions is
    // not an error at all -- measured, `say substr('abc',2,)` prints
    // `bc`.
    check_arity(&substr_arity(), &[Some(value), Some(value), None]).expect("that call is legal");
}

/// The maximum is checked before the required positions, which is the one
/// ordering a program can tell apart.
#[test]
fn too_many_arguments_wins_over_a_missing_required_one() {
    let value = ObjRef::small_int(1).expect("1 is a small int");
    let failure = check_arity(
        &substr_arity(),
        &[None, Some(value), Some(value), Some(value), Some(value)],
    )
    .expect_err("five arguments are too many");
    let Failure::Raised(raised) = failure else {
        panic!("expected Raised, got {failure:?}");
    };
    assert_eq!((raised.number, raised.sub), (40, 4));
}
/// The oracle's own source is what says which argument positions are
/// fetched raw, and this re-derives [`RAW_ARGUMENT_POSITIONS`] from it.
#[test]
fn the_raw_argument_table_re_derives_from_the_oracles_own_source() {
    /// The blocks that pass positions on without naming a constant for
    /// them, which the derivation below cannot classify. See this test's
    /// own doc for what ruled them.
    const EXTRA_ARGUMENT_BLOCKS: &[&str] = &["MAX", "MIN"];
    /// The accessors that run the protocol on the position they fetch.
    const CONVERTING: &[&str] = &[
        "required_string",
        "optional_string",
        "required_integer",
        "optional_integer",
        "required_big_integer",
        "optional_big_integer",
        "optional_pad",
    ];
    /// The accessors that only peek at the stack and convert nothing.
    const RAW: &[&str] = &["get_arg", "optional_argument", "arg_exists", "arg_omitted"];

    let path = std::path::PathBuf::from(concat!(
        env!("REXX_UPSTREAM"),
        "/interpreter/expression/BuiltinFunctions.cpp"
    ));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read {} -- the builtin bodies this table derives from are part of \
             the read-only C++ tree, so a missing one means the tree moved rather than \
             that the fact is gone: {e}",
            path.display()
        )
    });

    let lines: Vec<&str> = text.lines().collect();
    let mut derived: Vec<(String, Vec<usize>)> = Vec::new();
    let mut blocks = 0usize;
    let mut extra_argument_blocks: Vec<String> = Vec::new();
    let mut at = 0usize;
    while at < lines.len() {
        let Some(name) = lines[at]
            .strip_prefix("BUILTIN(")
            .and_then(|rest| rest.trim_end().strip_suffix(')'))
        else {
            at += 1;
            continue;
        };
        // Brace-matched from the line after the signature, which is the
        // opening `{`, so a nested block cannot end the body early.
        let mut depth = 0isize;
        let mut end = at + 1;
        while end < lines.len() {
            depth += isize::try_from(lines[end].matches('{').count()).expect("a short line");
            depth -= isize::try_from(lines[end].matches('}').count()).expect("a short line");
            if depth == 0 && lines[end].contains('}') {
                break;
            }
            end += 1;
        }
        let body = lines[at + 1..end.min(lines.len())].join("\n");
        blocks += 1;
        if body.contains("stack->arguments(") {
            extra_argument_blocks.push(name.to_string());
        }

        // `const size_t <NAME>_<arg> = N;`, the block's own position
        // constants. `Min` and `Max` are the arity pair and not positions.
        let mut positions: Vec<(String, usize)> = Vec::new();
        for line in body.lines() {
            let Some(rest) = line.trim_start().strip_prefix("const size_t ") else {
                continue;
            };
            let Some((declared, value)) = rest.split_once('=') else {
                continue;
            };
            let Some(argument) = declared.trim().strip_prefix(&format!("{name}_")) else {
                continue;
            };
            if argument == "Min" || argument == "Max" {
                continue;
            }
            let Ok(value) = value.trim().trim_end_matches(';').trim().parse::<usize>() else {
                continue;
            };
            positions.push((argument.to_string(), value));
        }

        let mentions = |family: &[&str], argument: &str| {
            family.iter().any(|macro_name| {
                body.contains(&format!("{macro_name}({name}, {argument})"))
                    || body.contains(&format!("{macro_name}({name},{argument})"))
            })
        };
        let mut raw_only: Vec<usize> = positions
            .iter()
            .filter(|(argument, _)| mentions(RAW, argument) && !mentions(CONVERTING, argument))
            .map(|(_, value)| *value)
            .collect();
        raw_only.sort_unstable();
        if !raw_only.is_empty() {
            derived.push((name.to_string(), raw_only));
        }
        at = end + 1;
    }

    assert!(
        blocks > 0,
        "no BUILTIN(x) block parsed out of {} -- the file's shape moved",
        path.display()
    );
    extra_argument_blocks.sort();
    assert_eq!(
        extra_argument_blocks,
        EXTRA_ARGUMENT_BLOCKS
            .iter()
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>(),
        "the set of blocks that pass positions on without a constant has moved, and this \
         derivation cannot classify those positions -- run the probes this test's doc names \
         against the new member before widening the list"
    );

    // Restricted to what this crate can reach, for the reason the doc
    // gives.
    // A position past this crate's own arity for the builtin cannot be
    // given here (40.4), so it is no row either.
    let mut derived: Vec<(String, Vec<usize>)> = derived
        .into_iter()
        .filter_map(|(name, positions)| {
            let row = IMPLEMENTED.iter().find(|row| row.name == name.as_bytes())?;
            let positions: Vec<usize> = positions
                .into_iter()
                .filter(|&position| row.max.is_none_or(|max| position <= max))
                .collect();
            (!positions.is_empty()).then_some((name, positions))
        })
        .collect();
    derived.sort();
    let mut committed: Vec<(String, Vec<usize>)> = RAW_ARGUMENT_POSITIONS
        .iter()
        .map(|(name, positions)| {
            (
                String::from_utf8_lossy(name).into_owned(),
                positions.to_vec(),
            )
        })
        .collect();
    committed.sort();
    assert_eq!(
        derived,
        committed,
        "RAW_ARGUMENT_POSITIONS disagrees with {} -- a position the oracle fetches raw and \
         this table does not exempt is a silent wrong answer, and one it exempts and the \
         oracle converts is another",
        path.display()
    );
}

/// Every row of [`RAW_ARGUMENT_POSITIONS`] names a builtin this crate
/// implements, at a position that builtin can be given, and the table is
/// not empty.
#[test]
fn every_raw_argument_row_names_a_builtin_and_a_position_it_can_take() {
    assert!(
        !RAW_ARGUMENT_POSITIONS.is_empty(),
        "RAW_ARGUMENT_POSITIONS is empty, which passes every arm below \
         vacuously -- the oracle has at least one raw argument position and \
         `the_raw_argument_table_re_derives_from_the_oracles_own_source` \
         is what says which"
    );
    for (name, positions) in RAW_ARGUMENT_POSITIONS {
        let builtin = IMPLEMENTED
            .iter()
            .find(|row| row.name == *name)
            .unwrap_or_else(|| {
                panic!(
                    "RAW_ARGUMENT_POSITIONS names {}, which is not an implemented builtin",
                    String::from_utf8_lossy(name)
                )
            });
        assert!(
            !positions.is_empty(),
            "{} has an empty raw-position list, which is what omitting the row means",
            String::from_utf8_lossy(name)
        );
        for position in *positions {
            assert!(
                builtin.max.is_none_or(|max| *position <= max),
                "{} declares a raw position {position} past its own maximum",
                String::from_utf8_lossy(name)
            );
        }
    }
}

/// An interpreter with a live top-level activation over a `NOP`, as the
/// numeric tests build one: where builtins read the `NUMERIC` settings.
#[cfg(feature = "jit")]
fn interp_with_activation() -> Box<Interp> {
    use crate::plan::BodyKey;
    let mut interp = Interp::new();
    let program = std::rc::Rc::new(crate::loaded::LoadedProgram::from(
        correxxt_parse::parse_program(b"nop".to_vec()).expect("a NOP program parses"),
    ));
    let program_id = interp.programs.insert(std::rc::Rc::clone(&program));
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
    let activation = interp.next_activation_id();
    interp.push_activation(crate::Activation::new(
        activation, program, program_id, plan, frame,
    ));
    interp
}

/// What a call to a [`QUIET`] builtin may not change: what the JIT host
/// mirrors (`NUMERIC` and `TRACE` settings, the running frame's slot window,
/// whether a clause boundary is steady) and anything a pending trap, a frame,
/// a clause or a resolution would leave behind.
#[cfg(feature = "jit")]
fn quiet_state(interp: &mut Interp) -> String {
    let activation = interp.activation();
    let settings = (
        activation.settings.digits(),
        activation.settings.fuzz(),
        activation.clock,
        activation.exposed.is_some(),
    );
    let mode = interp.trace_mode();
    let trace = (mode.results, mode.all);
    let frame = interp.activation().frame;
    let window = interp
        .roots
        .top_window(frame)
        .map(|window| (window.as_ptr().addr(), window.len()));
    let activity = &interp.activity;
    format!(
        "{settings:?} {trace:?} {window:?} {:?}",
        (
            activity.pending_traps.len(),
            interp.clause_exits,
            activity.rerun_pending(),
            activity.clause_line_override().is_some(),
            activity.procedure_permitted(),
            activity.region_procedure_permitted(),
            activity.value_buffer.len(),
            activity.depth,
            interp.routine_generation,
            interp.clause_countdown,
        )
    )
}

/// Every [`QUIET`] name is a row, and a call to each, over a spread of plain
/// arguments that succeed and fail, leaves [`quiet_state`] as it was: so a
/// quiet call that fails can be made again by the full path.
#[cfg(feature = "jit")]
#[test]
fn quiet_builtins_leave_the_interpreter_as_they_found_it() {
    let values: [&[u8]; 7] = [b"", b"abc", b"3", b"-2", b"1.5", b"ff", b"1E+400"];
    let mut calls = 0;
    for name in QUIET {
        let target = resolve(name).expect("a quiet builtin is a builtin");
        assert!(quiet(target), "{}", String::from_utf8_lossy(name));
        let row = &IMPLEMENTED[match target {
            BuiltinTarget::Row(row) => usize::from(row),
            BuiltinTarget::Gap => panic!("a quiet builtin has a row"),
        }];
        let most = row.max.unwrap_or(4).min(3);
        for argc in row.min.min(most)..=most {
            let mut picks = vec![0usize; argc];
            loop {
                let mut interp = interp_with_activation();
                let args: Vec<_> = picks
                    .iter()
                    .map(|&pick| Some(interp.text(values[pick])))
                    .collect();
                let before = quiet_state(&mut interp);
                let _ = run(&mut interp, b"", target, &args);
                assert_eq!(
                    before,
                    quiet_state(&mut interp),
                    "{} over {:?}",
                    String::from_utf8_lossy(name),
                    picks
                );
                calls += 1;
                // The next combination, or done.
                let Some(k) = picks.iter().position(|&pick| pick + 1 < values.len()) else {
                    break;
                };
                picks[k] += 1;
                for pick in &mut picks[..k] {
                    *pick = 0;
                }
            }
        }
    }
    assert!(calls > 1000, "{calls}");
}
