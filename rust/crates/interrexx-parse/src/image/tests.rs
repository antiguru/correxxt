use super::{
    FORMAT, MAGIC, checked_program_image, fingerprint, program_from_image,
    program_from_static_image, program_image,
};
use crate::exprs::{ExprId, Inconsistent, NodeKind};
use crate::token::SymbolId;
use crate::{
    CodeBody, ConstantValue, ControlExpr, Controlled, DirectiveKind, InstructionKind, LoopKind,
    Program, parse_known_program, parse_program,
};

/// An image of `FORMAT_3_TEXT`, written by the layout before
/// the expression arenas.
const FORMAT_3_IMAGE: &[u8] = include_bytes!("format3.rxparsed");
const FORMAT_3_TEXT: &[u8] = include_bytes!("format3.rex");

/// Whether two programs hold the same thing in every field, the text, line
/// index and symbol ids included.
fn assert_same(read: &Program, parsed: &Program, what: &str) {
    assert_eq!(read.source.parts(), parsed.source.parts(), "{what}: source");
    assert_eq!(read.symbols.len(), parsed.symbols.len(), "{what}: symbols");
    for index in 0..parsed.symbols.len() {
        let id = SymbolId::from_index(index).expect("an issued id");
        assert_eq!(
            read.symbols.name(id),
            parsed.symbols.name(id),
            "{what}: symbol"
        );
    }
    assert_eq!(read.main, parsed.main, "{what}: main body");
    assert_eq!(read.directives, parsed.directives, "{what}: directives");
}

fn round_trip(text: &[u8], parsed: &Program, what: &str) {
    let image = program_image(parsed);
    let read = program_from_image(&image, text)
        .unwrap_or_else(|| panic!("{what}: its own image is refused"));
    assert_same(&read, parsed, what);
}

/// The image the library's build embeds is accepted, and holds what parsing
/// the library gives, so starting from it is starting from the parse.
#[test]
fn the_librarys_embedded_image_reads_back_as_it_parses() {
    let library = &interrexx_lib::LIBRARY;
    let parsed = parse_known_program(library.source.to_vec()).expect("the library parses");
    let read = program_from_image(library.image, library.source)
        .expect("the embedded image is this build's image of the library");
    assert_same(&read, &parsed, "the embedded library image");
    round_trip(library.source, &parsed, "the library");
}

/// Read from the image built in, the library's code bodies stay encoded until
/// each is first read, and each then reads as the parse has it.
#[test]
fn the_librarys_bodies_decode_when_first_read() {
    let library = &interrexx_lib::LIBRARY;
    let read = program_from_static_image(library.image, library.source)
        .expect("the embedded image is accepted");
    let bodies = || {
        read.directives
            .iter()
            .filter_map(|directive| match &directive.kind {
                DirectiveKind::Method(method) => method.body.as_ref(),
                DirectiveKind::Attribute(attribute) => attribute.body.as_ref(),
                DirectiveKind::Routine(routine) => routine.body.as_ref(),
                _ => None,
            })
    };
    assert!(bodies().count() > 100);
    assert!(bodies().all(|body| !body.is_decoded()));
    let parsed = parse_known_program(library.source.to_vec()).expect("the library parses");
    assert_same(&read, &parsed, "the lazily read library");
    assert!(bodies().all(|body| body.is_decoded()));
}

/// Every corpus program that parses reads back from its image as it parses,
/// which reaches the constructs the library does not use.
#[test]
fn every_corpus_program_reads_back_as_it_parses() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut directories = vec![corpus];
    let mut programs = 0usize;
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("a readable corpus directory") {
            let path = entry.expect("a readable directory entry").path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rex") {
                continue;
            }
            let text = std::fs::read(&path).expect("a readable corpus program");
            let Ok(parsed) = parse_program(text.clone()) else {
                continue;
            };
            // The source drops what follows a Ctrl-Z; the image is of what it kept.
            let kept = parsed.source.parts().0.to_vec();
            round_trip(&kept, &parsed, &path.display().to_string());
            programs += 1;
        }
    }
    assert!(programs > 1000, "only {programs} corpus programs parsed");
}

/// An image of other text, of another format, cut short or carrying more is
/// refused rather than read.
#[test]
fn an_image_that_does_not_fit_is_refused() {
    let text = b"say 'a'\n::routine r\nreturn 1\n";
    let parsed = parse_program(text.to_vec()).expect("parses");
    let image = program_image(&parsed);
    assert!(program_from_image(&image, text).is_some());
    assert!(program_from_image(&image, b"say 'b'\n::routine r\nreturn 1\n").is_none());
    assert!(program_from_image(&image, b"say 'a'\n::routine r\nreturn 1\n\n").is_none());
    let mut other_format = image.clone();
    other_format[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(&(FORMAT + 1).to_le_bytes());
    assert!(program_from_image(&other_format, text).is_none());
    for cut in 0..image.len() {
        assert!(
            program_from_image(&image[..cut], text).is_none(),
            "cut at {cut}"
        );
    }
    let mut longer = image.clone();
    longer.push(0);
    assert!(program_from_image(&longer, text).is_none());
}

/// The THROW tag changed what an `InstructionKind` writes, and so the
/// format: an image that says it has the layout before the tag is refused.
#[test]
fn an_image_of_the_layout_before_throw_is_refused() {
    let text = b"do\n  throw user x\ncatch user x\nend\n";
    let parsed = parse_program(text.to_vec()).expect("parses");
    let image = program_image(&parsed);
    assert!(program_from_image(&image, text).is_some());
    let mut before_throw = image.clone();
    before_throw[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(&5u32.to_le_bytes());
    assert!(program_from_image(&before_throw, text).is_none());
}

/// An image of the layout that wrote expression trees, not arenas, is
/// refused, and the text it was made from parses, which is what the caller
/// then does.
#[test]
fn a_format_3_image_is_refused_and_its_text_parses() {
    assert_eq!(
        FORMAT_3_IMAGE[MAGIC.len()..MAGIC.len() + 4],
        3u32.to_le_bytes(),
        "the fixture is a FORMAT 3 image"
    );
    assert_eq!(
        FORMAT_3_IMAGE[MAGIC.len() + 4..MAGIC.len() + 12],
        fingerprint(FORMAT_3_TEXT).to_le_bytes(),
        "the fixture's fingerprint is that of its text, so only the format refuses it"
    );
    assert!(program_from_image(FORMAT_3_IMAGE, FORMAT_3_TEXT).is_none());
    assert!(parse_program(FORMAT_3_TEXT.to_vec()).is_ok());
}

const ARENA_TEXT: &[u8] = b"a = 1 + 2 * 3\nsay a~abs f(a, , 'x') (>a)~value\nexit\n\
f: return arg(1)\n::class c\n::constant k (1 + 2)\n::routine r\nreturn a b c\n";

/// The image of `ARENA_TEXT` parsed and then edited, which is consistent at
/// the byte level and not as an arena where `edit` broke it.
fn edited_image(edit: impl FnOnce(&mut Program)) -> Vec<u8> {
    let mut program = parse_program(ARENA_TEXT.to_vec()).expect("parses");
    edit(&mut program);
    program_image(&program)
}

fn routine_body(program: &mut Program) -> &mut CodeBody {
    program
        .directives
        .iter_mut()
        .find_map(|directive| match &mut directive.kind {
            DirectiveKind::Routine(routine) => routine.body.as_deref_mut(),
            _ => None,
        })
        .expect("the routine has a body")
}

fn say_root(body: &CodeBody) -> ExprId {
    body.instructions
        .iter()
        .find_map(|instruction| match instruction.kind {
            InstructionKind::Say { expression } => expression,
            _ => None,
        })
        .expect("a SAY with an expression")
}

/// An image whose arena breaks an invariant is refused, one case for each
/// kind of invariant, in the main body, a routine's body and a constant's
/// expression alike, while the unedited image of the same text is read.
#[test]
fn an_image_whose_arena_is_inconsistent_is_refused() {
    let parsed = parse_program(ARENA_TEXT.to_vec()).expect("parses");
    let unedited = program_image(&parsed);
    assert!(program_from_image(&unedited, ARENA_TEXT).is_some());
    let past_the_end = |program: &Program| ExprId::from_index(program.main.exprs.len() + 7);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "a parent link at another node",
            edited_image(|program| {
                let nodes = program.main.exprs.len();
                let id = (0..nodes)
                    .map(ExprId::from_index)
                    .find(|&id| program.main.exprs.node(id).parent().is_some())
                    .expect("a child");
                let other = ExprId::from_index(nodes - 1);
                program.main.exprs.node_mut(id).parent = Some(other);
            }),
        ),
        (
            "a first moved by one",
            edited_image(|program| {
                let root = say_root(&program.main);
                let first = program.main.exprs.node(root).first().index();
                program.main.exprs.node_mut(root).first = ExprId::from_index(first + 1);
            }),
        ),
        (
            "a SAY slot at a node that is not its root",
            edited_image(|program| {
                let root = say_root(&program.main);
                let other = ExprId::from_index(root.index() - 1);
                for instruction in &mut program.main.instructions {
                    if let InstructionKind::Say { expression } = &mut instruction.kind {
                        *expression = Some(other);
                    }
                }
            }),
        ),
        (
            "a child past the node vector",
            edited_image(|program| {
                let beyond = past_the_end(program);
                let exprs = &mut program.main.exprs;
                let id = (0..exprs.len())
                    .map(ExprId::from_index)
                    .find(|&id| matches!(exprs.node(id).kind(), NodeKind::Binary { .. }))
                    .expect("a binary node");
                if let NodeKind::Binary { right, .. } = &mut exprs.node_mut(id).kind {
                    *right = beyond;
                }
            }),
        ),
        (
            "a child after its parent",
            edited_image(|program| {
                let exprs = &mut program.main.exprs;
                let id = (0..exprs.len())
                    .map(ExprId::from_index)
                    .find(|&id| matches!(exprs.node(id).kind(), NodeKind::Binary { .. }))
                    .expect("a binary node");
                let after = ExprId::from_index(id.index() + 1);
                if let NodeKind::Binary { left, .. } = &mut exprs.node_mut(id).kind {
                    *left = after;
                }
            }),
        ),
        (
            "a node reached twice",
            edited_image(|program| {
                let exprs = &mut program.main.exprs;
                let id = (0..exprs.len())
                    .map(ExprId::from_index)
                    .find(|&id| matches!(exprs.node(id).kind(), NodeKind::Binary { .. }))
                    .expect("a binary node");
                if let NodeKind::Binary { left, right, .. } = &mut exprs.node_mut(id).kind {
                    *right = *left;
                }
            }),
        ),
        (
            "a binary operand tagged omitted",
            edited_image(|program| {
                let exprs = &mut program.main.exprs;
                let id = (0..exprs.len())
                    .map(ExprId::from_index)
                    .find_map(|id| match exprs.node(id).kind() {
                        NodeKind::Binary { left, .. } => Some(*left),
                        _ => None,
                    })
                    .expect("a binary node");
                exprs.node_mut(id).kind = NodeKind::Omitted;
            }),
        ),
        (
            "a root that has a parent",
            edited_image(|program| {
                let root = say_root(&program.main);
                program.main.exprs.node_mut(root).parent = Some(ExprId::from_index(0));
            }),
        ),
        (
            "a routine body's root with a parent",
            edited_image(|program| {
                let body = routine_body(program);
                let root = body
                    .instructions
                    .iter()
                    .find_map(|instruction| match instruction.kind {
                        InstructionKind::Return { expression } => expression,
                        _ => None,
                    })
                    .expect("a RETURN with an expression");
                body.exprs.node_mut(root).parent = Some(ExprId::from_index(0));
            }),
        ),
        (
            "a span that runs backwards",
            edited_image(|program| {
                let root = say_root(&program.main);
                let node = program.main.exprs.node_mut(root);
                (node.start, node.end) = (node.end, node.start);
            }),
        ),
        (
            "a span past the end of the text",
            edited_image(|program| {
                let root = say_root(&program.main);
                program.main.exprs.node_mut(root).end =
                    u32::try_from(ARENA_TEXT.len() + 1).expect("a short text");
            }),
        ),
        (
            "a constant's span past the end of the text",
            edited_image(|program| {
                for directive in &mut program.directives {
                    if let DirectiveKind::Constant(constant) = &mut directive.kind
                        && let ConstantValue::Expression { exprs, root } = &mut constant.value
                    {
                        exprs.node_mut(*root).end =
                            u32::try_from(ARENA_TEXT.len() + 1).expect("a short text");
                    }
                }
            }),
        ),
        (
            "a symbol id past the symbol table",
            edited_image(|program| {
                let beyond = SymbolId::from_index(program.symbols.len()).expect("a small table");
                let exprs = &mut program.main.exprs;
                let id = (0..exprs.len())
                    .map(ExprId::from_index)
                    .find(|&id| matches!(exprs.node(id).kind(), NodeKind::Variable(_)))
                    .expect("a variable");
                exprs.node_mut(id).kind = NodeKind::Variable(beyond);
            }),
        ),
        (
            "a constant's expression with a parent",
            edited_image(|program| {
                for directive in &mut program.directives {
                    if let DirectiveKind::Constant(constant) = &mut directive.kind
                        && let ConstantValue::Expression { exprs, root } = &mut constant.value
                    {
                        exprs.node_mut(*root).parent = Some(ExprId::from_index(0));
                    }
                }
            }),
        ),
    ];
    for (what, image) in cases {
        assert_ne!(image, unedited, "{what}: the edit changed the image");
        assert!(
            program_from_image(&image, ARENA_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

/// Whatever one byte of an image is, reading it answers rather than panics.
#[test]
fn an_image_with_a_byte_changed_never_panics_the_reader() {
    let image = program_image(&parse_program(ARENA_TEXT.to_vec()).expect("parses"));
    for at in 0..image.len() {
        for flip in [0xff, 0x01, 0x80] {
            let mut changed = image.clone();
            changed[at] ^= flip;
            let _ = program_from_image(&changed, ARENA_TEXT);
        }
    }
}

/// An image that will be read without the arena check is not written for a
/// program whose arena is inconsistent; a consistent one gets the image
/// [`program_image`] writes.
#[test]
fn a_checked_image_is_refused_for_an_inconsistent_arena() {
    let mut program = parse_program(ARENA_TEXT.to_vec()).expect("parses");
    assert_eq!(checked_program_image(&program), Ok(program_image(&program)));
    let root = say_root(&program.main);
    program.main.exprs.node_mut(root).parent = Some(ExprId::from_index(0));
    assert_eq!(
        checked_program_image(&program),
        Err(Inconsistent::Link { node: root.index() })
    );
}

/// An image does not hold a program's feature set, so one for a program that
/// enabled a feature is refused rather than written to read back without it.
#[test]
fn a_checked_image_is_refused_for_a_program_with_features() {
    let mut program = parse_program(ARENA_TEXT.to_vec()).expect("parses");
    program
        .features
        .insert(crate::feature::Feature::UnicodeLiterals);
    assert_eq!(checked_program_image(&program), Err(Inconsistent::Features));
}

/// The image built into the interpreter is not validated: a program read
/// from one holds the arena the image holds, and the body decodes when read.
#[test]
fn a_built_in_image_is_not_validated() {
    let image = edited_image(|program| {
        let root = say_root(&program.main);
        program.main.exprs.node_mut(root).parent = Some(ExprId::from_index(0));
    });
    assert!(program_from_image(&image, ARENA_TEXT).is_none());
    let image: &'static [u8] = Box::leak(image.into_boxed_slice());
    let read = program_from_static_image(image, ARENA_TEXT).expect("a built-in image is read");
    assert!(read.check().is_err());
}

const CONTROLLED_TEXT: &[u8] =
    b"do i = 1 to 3 by 1\n  say i\nend\n::routine r\ndo j = 1 for 2; end\n";

/// The index of the first controlled `DO` in `body`, and its header.
fn controlled(body: &mut CodeBody) -> (usize, &mut Controlled) {
    body.instructions
        .iter_mut()
        .enumerate()
        .find_map(|(index, instruction)| match &mut instruction.kind {
            InstructionKind::Do(header) => match &mut header.kind {
                LoopKind::Controlled(controlled) => Some((index, &mut **controlled)),
                _ => None,
            },
            _ => None,
        })
        .expect("a controlled DO")
}

/// A controlled header whose evaluation order is not the one the parser
/// records, each of its `TO`, `BY` and `FOR` once and nothing else, is
/// refused: the compiler reads a header slot for each entry of the order.
/// The unedited image of the same text is read.
#[test]
fn an_image_whose_controlled_order_disagrees_with_its_parts_is_refused() {
    let parsed = parse_program(CONTROLLED_TEXT.to_vec()).expect("parses");
    assert!(program_from_image(&program_image(&parsed), CONTROLLED_TEXT).is_some());
    let cases = [
        ("leaves out a BY it holds", false, vec![ControlExpr::To]),
        (
            "names a FOR it does not hold",
            false,
            vec![ControlExpr::To, ControlExpr::By, ControlExpr::For],
        ),
        (
            "names a TO twice",
            false,
            vec![ControlExpr::To, ControlExpr::To, ControlExpr::By],
        ),
        ("in a routine, leaves out its FOR", true, vec![]),
        (
            "in a routine, names a TO in place of its FOR",
            true,
            vec![ControlExpr::To],
        ),
    ];
    for (what, in_routine, order) in cases {
        let mut program = parse_program(CONTROLLED_TEXT.to_vec()).expect("parses");
        let body = if in_routine {
            routine_body(&mut program)
        } else {
            &mut program.main
        };
        let (index, header) = controlled(body);
        header.order = order;
        assert_eq!(
            checked_program_image(&program).err(),
            Some(Inconsistent::UnparsedInstruction { instruction: index }),
            "{what}"
        );
        assert!(
            program_from_image(&program_image(&program), CONTROLLED_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

const MESSAGE_TEXT: &[u8] =
    b"q = .array~new\nq~~append(1)\nsay q\nsay q~items + 1\n::routine r\nsay 2 * 3\n";

/// A message instruction whose term is not a message node is refused: the
/// compiler sends the message the term names. Each case turns the `SAY`
/// whose expression `say` names into a message instruction with that
/// expression as its term, which keeps the arena consistent. The unedited
/// image of the same text is read.
#[test]
fn an_image_whose_message_instruction_holds_no_message_is_refused() {
    let parsed = parse_program(MESSAGE_TEXT.to_vec()).expect("parses");
    assert!(program_from_image(&program_image(&parsed), MESSAGE_TEXT).is_some());
    let cases = [
        ("a variable", false, "q"),
        ("an operator over a message", false, "q~items + 1"),
        ("in a routine, an operator", true, "2 * 3"),
    ];
    for (what, in_routine, say) in cases {
        let mut program = parse_program(MESSAGE_TEXT.to_vec()).expect("parses");
        let body = if in_routine {
            routine_body(&mut program)
        } else {
            &mut program.main
        };
        let text = MESSAGE_TEXT;
        let index = body
            .instructions
            .iter()
            .position(|instruction| match instruction.kind {
                InstructionKind::Say {
                    expression: Some(root),
                } => {
                    let span = body.exprs.get(root).span();
                    &text[span] == say.as_bytes()
                }
                _ => false,
            })
            .expect("the SAY");
        let InstructionKind::Say {
            expression: Some(term),
        } = body.instructions[index].kind
        else {
            unreachable!("found as a SAY with an expression");
        };
        body.instructions[index].kind = InstructionKind::Message { term, value: None };
        assert_eq!(
            checked_program_image(&program).err(),
            Some(Inconsistent::UnparsedInstruction { instruction: index }),
            "{what}"
        );
        assert!(
            program_from_image(&program_image(&program), MESSAGE_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

const SELECT_TEXT: &[u8] =
    b"select case 1\nwhen 1, 2 then nop\nend\nselect\nwhen 1 then nop\nend\n\
      say 3\n::routine r\nselect case 2\nwhen 2 then nop\nend\n";

/// A `SELECT` that lists a `WHEN` of the other class, or an instruction that
/// is no `WHEN`, is refused: the compiler compiles a listed `WHEN` by its kind
/// against its `SELECT`'s `CASE` value. Each case edits the parsed program of
/// `SELECT_TEXT` so that its arena stays consistent, and the refusal names the
/// `SELECT`. The unedited image of the same text is read.
#[test]
fn an_image_whose_select_lists_a_foreign_when_is_refused() {
    let parsed = parse_program(SELECT_TEXT.to_vec()).expect("parses");
    assert!(program_from_image(&program_image(&parsed), SELECT_TEXT).is_some());
    let select_at = |body: &CodeBody, case: bool| {
        body.instructions
            .iter()
            .position(|instruction| {
                matches!(&instruction.kind, InstructionKind::Select { case: c, .. }
                    if c.is_some() == case)
            })
            .expect("the SELECT")
    };
    let first_when = |body: &CodeBody, select: usize| match &body.instructions[select].kind {
        InstructionKind::Select { whens, .. } => whens[0],
        _ => unreachable!("found as a SELECT"),
    };
    type Edit = fn(&mut CodeBody, usize, usize);
    let cases: [(&str, bool, bool, Edit); 4] = [
        (
            "a WHEN CASE listed by a plain SELECT",
            false,
            false,
            |body, _, when| {
                let InstructionKind::When {
                    condition,
                    false_target,
                    exit,
                } = body.instructions[when].kind
                else {
                    unreachable!("a plain SELECT lists a plain WHEN");
                };
                body.instructions[when].kind = InstructionKind::WhenCase {
                    values: vec![condition],
                    false_target,
                    exit,
                };
            },
        ),
        (
            "in a routine, a plain WHEN listed by a SELECT CASE",
            true,
            true,
            |body, _, when| {
                let InstructionKind::WhenCase {
                    ref values,
                    false_target,
                    exit,
                } = body.instructions[when].kind
                else {
                    unreachable!("a SELECT CASE lists a WHEN CASE");
                };
                body.instructions[when].kind = InstructionKind::When {
                    condition: values[0],
                    false_target,
                    exit,
                };
            },
        ),
        (
            "a SELECT CASE listing a SAY",
            false,
            true,
            |body, select, _| {
                let say = body
                    .instructions
                    .iter()
                    .position(|instruction| matches!(instruction.kind, InstructionKind::Say { .. }))
                    .expect("the SAY");
                let InstructionKind::Select { whens, .. } = &mut body.instructions[select].kind
                else {
                    unreachable!("found as a SELECT");
                };
                whens[0] = say;
            },
        ),
        (
            "a plain SELECT listing past the body",
            false,
            false,
            |body, select, _| {
                let past = body.instructions.len();
                let InstructionKind::Select { whens, .. } = &mut body.instructions[select].kind
                else {
                    unreachable!("found as a SELECT");
                };
                whens[0] = past;
            },
        ),
    ];
    for (what, in_routine, case, edit) in cases {
        let mut program = parse_program(SELECT_TEXT.to_vec()).expect("parses");
        let body = if in_routine {
            routine_body(&mut program)
        } else {
            &mut program.main
        };
        let select = select_at(body, case);
        let when = first_when(body, select);
        edit(body, select, when);
        assert_eq!(
            checked_program_image(&program).err(),
            Some(Inconsistent::UnparsedInstruction {
                instruction: select
            }),
            "{what}"
        );
        assert!(
            program_from_image(&program_image(&program), SELECT_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

const WHEN_CASE_TEXT: &[u8] =
    b"select case 1\nwhen 1 then nop\nend\n::routine r\nselect case 2\nwhen 2 then nop\nend\n";

/// A `WHEN CASE` with no value is refused: the compiler compares the `CASE`
/// value with each of its values, and a `WHEN CASE` holds at least one
/// (`r[instr.select.case.syntax]`). Each case moves the value to the `NOP`
/// after its `THEN`, made a `SAY`, which keeps the arena consistent. The
/// unedited image of the same text is read.
#[test]
fn an_image_whose_when_case_holds_no_value_is_refused() {
    let parsed = parse_program(WHEN_CASE_TEXT.to_vec()).expect("parses");
    assert!(program_from_image(&program_image(&parsed), WHEN_CASE_TEXT).is_some());
    for (what, in_routine) in [("in the main body", false), ("in a routine", true)] {
        let mut program = parse_program(WHEN_CASE_TEXT.to_vec()).expect("parses");
        let body = if in_routine {
            routine_body(&mut program)
        } else {
            &mut program.main
        };
        let when = body
            .instructions
            .iter()
            .position(|instruction| matches!(instruction.kind, InstructionKind::WhenCase { .. }))
            .expect("the WHEN CASE");
        let InstructionKind::WhenCase { values, .. } = &mut body.instructions[when].kind else {
            unreachable!("found as a WHEN CASE");
        };
        let value = values.pop().expect("one value");
        let nop = body
            .instructions
            .iter()
            .position(|instruction| matches!(instruction.kind, InstructionKind::Nop))
            .expect("the NOP");
        body.instructions[nop].kind = InstructionKind::Say {
            expression: Some(value),
        };
        assert_eq!(
            checked_program_image(&program).err(),
            Some(Inconsistent::UnparsedInstruction { instruction: when }),
            "{what}"
        );
        assert!(
            program_from_image(&program_image(&program), WHEN_CASE_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

const LOGICAL_TEXT: &[u8] = b"if a, b then nop\nnop\n::routine r\nif a, b then nop\nnop\n";

/// A comma list with no item is refused: the compiler tests each item in
/// turn, so a list of none would test nothing, and the parser builds a list
/// only around at least one item (`r[instr.if.list]`). Each case moves
/// the `IF`'s list to the last `NOP`, made a `SAY`, and gives the `IF` a new
/// empty list, which keeps every other invariant of the arena. The unedited
/// image of the same text is read.
#[test]
fn an_image_whose_comma_list_holds_no_item_is_refused() {
    let parsed = parse_program(LOGICAL_TEXT.to_vec()).expect("parses");
    assert!(program_from_image(&program_image(&parsed), LOGICAL_TEXT).is_some());
    for (what, in_routine) in [("in the main body", false), ("in a routine", true)] {
        let mut program = parse_program(LOGICAL_TEXT.to_vec()).expect("parses");
        let body = if in_routine {
            routine_body(&mut program)
        } else {
            &mut program.main
        };
        let at = body
            .instructions
            .iter()
            .position(|instruction| matches!(instruction.kind, InstructionKind::If { .. }))
            .expect("the IF");
        let InstructionKind::If { condition, .. } = &mut body.instructions[at].kind else {
            unreachable!("found as an IF");
        };
        let list = *condition;
        let items = body.exprs.push_edges(&[]);
        let empty = body.exprs.push(NodeKind::Logical(items), 3..3);
        *condition = empty;
        let nop = body
            .instructions
            .iter()
            .rposition(|instruction| matches!(instruction.kind, InstructionKind::Nop))
            .expect("the last NOP");
        body.instructions[nop].kind = InstructionKind::Say {
            expression: Some(list),
        };
        assert_eq!(
            checked_program_image(&program).err(),
            Some(Inconsistent::Arity {
                node: empty.index()
            }),
            "{what}"
        );
        assert!(
            program_from_image(&program_image(&program), LOGICAL_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

const ADDRESS_TEXT: &[u8] =
    b"address system 'echo a'\nsay 'b'\n::routine r\naddress system 'echo c'\nsay 'd'\n";

/// An `ADDRESS` holding both a computed environment and a command is
/// refused: the parser sets a command only after an environment name
/// (`r[instr.address.command]`), and the compiler compiles the command alone.
/// Each case moves the `SAY`'s expression into the `ADDRESS` as its computed
/// environment and makes the `SAY` a `NOP`, which keeps the arena
/// consistent. The unedited image of the same text is read.
#[test]
fn an_image_whose_address_computes_the_environment_of_a_command_is_refused() {
    let parsed = parse_program(ADDRESS_TEXT.to_vec()).expect("parses");
    assert!(program_from_image(&program_image(&parsed), ADDRESS_TEXT).is_some());
    for (what, in_routine) in [("in the main body", false), ("in a routine", true)] {
        let mut program = parse_program(ADDRESS_TEXT.to_vec()).expect("parses");
        let body = if in_routine {
            routine_body(&mut program)
        } else {
            &mut program.main
        };
        let say = body
            .instructions
            .iter()
            .position(|instruction| matches!(instruction.kind, InstructionKind::Say { .. }))
            .expect("the SAY");
        let InstructionKind::Say {
            expression: Some(environment),
        } = body.instructions[say].kind
        else {
            unreachable!("found as a SAY with an expression");
        };
        body.instructions[say].kind = InstructionKind::Nop;
        let address = body
            .instructions
            .iter()
            .position(|instruction| matches!(instruction.kind, InstructionKind::Address(_)))
            .expect("the ADDRESS");
        let InstructionKind::Address(parts) = &mut body.instructions[address].kind else {
            unreachable!("found as an ADDRESS");
        };
        assert!(
            parts.command.is_some(),
            "{what}: the ADDRESS issues a command"
        );
        parts.dynamic = Some(environment);
        assert_eq!(
            checked_program_image(&program).err(),
            Some(Inconsistent::UnparsedInstruction {
                instruction: address
            }),
            "{what}"
        );
        assert!(
            program_from_image(&program_image(&program), ADDRESS_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}

const LEAVE_TEXT: &[u8] =
    b"do label lab forever; leave lab; end\nsay 2\n::routine r\ndo label m forever; leave m; end\n";

/// The image of `LEAVE_TEXT` parsed and then edited.
fn edited_leave_image(edit: impl FnOnce(&mut Program)) -> Vec<u8> {
    let mut program = parse_program(LEAVE_TEXT.to_vec()).expect("parses");
    edit(&mut program);
    program_image(&program)
}

/// Sets the name of every `LEAVE` in `body` to `id`.
fn set_leave_names(body: &mut CodeBody, id: SymbolId) {
    for instruction in &mut body.instructions {
        if let InstructionKind::Leave { name } = &mut instruction.kind {
            *name = Some(id);
        }
    }
}

/// An image whose instructions name a symbol id past the symbol table, or
/// whose line index holds a line that is not a range of the text, is
/// refused: read, it would panic the first time the id or the line is used.
/// The unedited image of the same text is read.
#[test]
fn an_image_whose_symbol_ids_or_lines_are_out_of_range_is_refused() {
    let unedited = program_image(&parse_program(LEAVE_TEXT.to_vec()).expect("parses"));
    assert!(program_from_image(&unedited, LEAVE_TEXT).is_some());
    let past_the_table = |program: &Program| SymbolId::from_index(program.symbols.len() + 3);
    let line_moved = |line: usize, to: (Option<usize>, Option<usize>)| {
        edited_leave_image(move |program| {
            let (text, lines, kind, interpret_line, traceable, image_name) = program.source.parts();
            let mut lines = lines.to_vec();
            let (start, end) = &mut lines[line];
            if let Some(new) = to.0 {
                *start = new;
            }
            if let Some(new) = to.1 {
                *end = new;
            }
            program.source = crate::source::ProgramSource::from_parts(
                text.to_vec(),
                lines,
                kind,
                interpret_line,
                traceable,
                image_name.map(Box::from),
            );
        })
    };
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "a LEAVE in the main body naming an id past the table",
            edited_leave_image(|program| {
                let beyond = past_the_table(program).expect("an id");
                set_leave_names(&mut program.main, beyond);
            }),
        ),
        (
            "a LEAVE in a routine's body naming an id past the table",
            edited_leave_image(|program| {
                let beyond = past_the_table(program).expect("an id");
                set_leave_names(routine_body(program), beyond);
            }),
        ),
        (
            "a LEAVE naming the id one past the table",
            edited_leave_image(|program| {
                let one_past = SymbolId::from_index(program.symbols.len()).expect("an id");
                set_leave_names(&mut program.main, one_past);
            }),
        ),
        (
            "a line ending past the text",
            line_moved(1, (None, Some(LEAVE_TEXT.len() + 1))),
        ),
        (
            "a line ending before it starts",
            line_moved(1, (Some(12), Some(11))),
        ),
    ];
    for (what, image) in cases {
        assert!(
            program_from_image(&image, LEAVE_TEXT).is_none(),
            "{what}: the image is read"
        );
    }
}
