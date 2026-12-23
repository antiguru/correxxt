//! A deep `1 + 1 + ... + 1` chain must parse and drop on a normal,
//! default-stack test thread, not just on the wide thread `rexx` uses.

use correxxt_parse::{MAX_EXPR_DEPTH, parse_program, with_parser_stack};

/// Builds `say (((...('a')...)))` with `depth` levels of parenthesis
/// nesting.
fn deep_paren_program(depth: usize) -> Vec<u8> {
    let mut src = String::from("say ");
    src.push_str(&"(".repeat(depth));
    src.push_str("'a'");
    src.push_str(&")".repeat(depth));
    src.push('\n');
    src.into_bytes()
}

/// Builds `say f(f(...f('a')...))` with `depth` levels of call nesting.
fn deep_call_program(depth: usize) -> Vec<u8> {
    let mut src = String::from("say ");
    src.push_str(&"f(".repeat(depth));
    src.push_str("'a'");
    src.push_str(&")".repeat(depth));
    src.push('\n');
    src.into_bytes()
}

/// Parenthesis nesting past `MAX_EXPR_DEPTH` raises `11.1`
/// (`r[expr.index.nesting]`) instead of aborting with a native stack
/// overflow. The parser recurses to `MAX_EXPR_DEPTH` before it raises, so
/// this also checks that the sized thread's stack holds that many levels.
#[test]
fn a_paren_nesting_past_the_native_cliff_raises_11_1_instead_of_aborting() {
    let bytes = deep_paren_program(100_000);
    let err = with_parser_stack(|| parse_program(bytes))
        .expect("spawns")
        .expect_err("100,000 parens is past MAX_EXPR_DEPTH");
    assert_eq!((err.code(), err.sub()), (11, 1));
}

/// Documents, rather than fixes, a gap: `MAX_EXPR_DEPTH` is chosen for a
/// thread of `PARSER_STACK_BYTES`, and a default-stack thread overflows
/// natively far below it. A caller on a small thread is not protected by the
/// counter, only a sized thread is. Shallow nesting still parses there.
#[test]
fn a_shallow_paren_nesting_still_parses_on_a_default_stack_thread() {
    let program = parse_program(deep_paren_program(300)).expect("parses");
    drop(program);
}

/// Inputs accepted by the grammar can need more stack than the caller's
/// thread. This exercises the same entry point a standalone embedder uses.
#[test]
fn a_deeply_nested_program_parses_on_the_parser_stack() {
    let source = deep_call_program(5_000);
    let line = source.strip_suffix(b"\n").expect("a physical line");
    let program = with_parser_stack(|| correxxt_parse::parse_lines(&[line]))
        .expect("spawns")
        .expect("5,000 nested calls are within the grammar limit");
    assert_eq!(program.main.instructions.len(), 1);
}

/// Builds `total = 1 + 1 + ... + 1` (`terms` copies of `1`) then `say total`,
/// as one flat, left-associative chain.
fn deep_sum_program(terms: usize) -> Vec<u8> {
    let mut src = String::from("total = 1");
    for _ in 0..terms {
        src.push_str(" + 1");
    }
    src.push_str("\nsay total\n");
    src.into_bytes()
}

/// A long flat chain parses and drops on a default-stack test thread. Its
/// length is past where the parser and the drop used to recurse once per
/// term (`examples/depth_probe.rs` finds that depth), so a regression in any
/// of those recursions aborts here.
#[test]
fn a_chain_past_the_pre_fix_cliff_parses_and_drops() {
    let program = parse_program(deep_sum_program(5_000)).expect("parses");
    drop(program);
}

/// A flat chain as long as the oracle still answers parses and drops: the
/// parser must not be shallower than the implementation it is compared with.
#[test]
fn the_depth_the_oracle_still_answers_also_parses_and_drops() {
    let program = parse_program(deep_sum_program(100_000)).expect("parses");
    drop(program);
}

/// Nested calls past the sized thread's native cliff raise `11.1` instead of
/// aborting the process.
#[test]
fn a_call_nesting_past_the_native_cliff_raises_11_1_instead_of_aborting() {
    let err = with_parser_stack(|| parse_program(deep_call_program(100_000)))
        .expect("spawns")
        .expect_err("100,000 nested calls is past MAX_EXPR_DEPTH");
    assert_eq!((err.code(), err.sub()), (11, 1));
}

/// Parentheses and calls share **one** depth budget, and this is the test that
/// makes that a requirement rather than a preference.
#[test]
fn parens_and_calls_share_one_budget_rather_than_one_each() {
    let half = usize::try_from(MAX_EXPR_DEPTH).expect("fits") / 2 + 100;
    let mut src = String::from("say ");
    src.push_str(&"f(".repeat(half));
    src.push_str(&"(".repeat(half));
    src.push_str("'a'");
    src.push_str(&")".repeat(half));
    src.push_str(&")".repeat(half));
    src.push('\n');

    let err = with_parser_stack(|| parse_program(src.into_bytes()))
        .expect("spawns")
        .expect_err("half the budget in each construct must still exceed the shared one");
    assert_eq!((err.code(), err.sub()), (11, 1));
}

/// #69: the traits of a long chain's body use no stack per term, on a thread
/// with the default 2 MiB, sized by nothing in this crate.
#[test]
fn a_long_chains_body_clones_compares_formats_and_drops_on_a_default_thread() {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let program = parse_program(deep_sum_program(200_000)).expect("parses");
            let copy = program.main.clone();
            assert!(copy == program.main);
            assert!(!format!("{:?}", program.main).is_empty());
            drop(copy);
            drop(program);
        })
        .expect("spawns")
        .join()
        .expect("runs");
}

/// A run of prefix operators is read in a loop, so its length costs no
/// native stack.
#[test]
fn a_long_prefix_chain_parses_on_a_default_stack_thread() {
    let mut src = String::from("say ");
    src.push_str(&"- ".repeat(100_000));
    src.push_str("1\n");
    // An explicit 2 MiB, so an environment's RUST_MIN_STACK cannot hide a
    // recursion per operator.
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || drop(parse_program(src.into_bytes()).expect("parses")))
        .expect("spawns")
        .join()
        .expect("parses without overflowing");
}

/// The variables a `GUARD ... WHEN` watches are collected in a loop over the
/// condition's nodes (`r[instr.guard.when.exposed]`), so a long condition
/// costs no native stack. The chain nests to the left, where a recursion
/// over it cannot be a tail call.
#[test]
fn a_long_guard_condition_parses_on_a_default_stack_thread() {
    let mut src = String::from("expose x\nguard on when x");
    src.push_str(&" + x".repeat(100_000));
    src.push_str(" = 0\n");
    // An explicit 2 MiB, as in the prefix chain above.
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || drop(parse_program(src.into_bytes()).expect("parses")))
        .expect("spawns")
        .join()
        .expect("parses without overflowing");
}

/// Builds `depth` DO blocks nested inside one another, each closed by a
/// FINALLY clause, with a NOP at the innermost.
fn nested_finally_program(depth: usize) -> Vec<u8> {
    let mut src = "do\n".repeat(depth);
    src.push_str("nop\n");
    src.push_str(&"finally\nnop\nend\n".repeat(depth));
    src.into_bytes()
}

/// Translating nested blocks costs time linear in the clauses: a FINALLY does
/// not walk the body of its block for a FORWARD (`r[instr.finally.forward]`),
/// and a clause does not walk the open blocks for a FINALLY clause it stands in
/// (`r[instr.finally.static]`). Either walk makes this depth quadratic, which
/// is far past the bound; linear work is far under it.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "this test bounds real translation time"
)]
fn nested_blocks_with_finally_translate_in_linear_time() {
    let source = nested_finally_program(300_000);
    let start = std::time::Instant::now();
    let program = with_parser_stack(|| parse_program(source))
        .expect("spawns")
        .expect("parses");
    let spent = start.elapsed();
    drop(program);
    assert!(
        spent < std::time::Duration::from_secs(5),
        "300,000 nested blocks with FINALLY took {spent:?} to translate"
    );
}

/// Builds one block closed by a FINALLY clause, and inside that clause
/// `depth` labelled DO blocks nested inside one another, each holding a LEAVE.
/// With `innermost`, each LEAVE names its own block; otherwise each names the
/// outermost of them.
fn leaves_in_finally_program(depth: usize, innermost: bool) -> Vec<u8> {
    let mut src = String::from("do\nnop\nfinally\n");
    for k in 0..depth {
        let target = if innermost { k } else { 0 };
        src.push_str(&format!("do label a{k}\nleave a{target}\n"));
    }
    src.push_str(&"end\n".repeat(depth));
    src.push_str("end\n");
    src.into_bytes()
}

/// A LEAVE or ITERATE inside a FINALLY clause finds the block it selects
/// without a walk of the blocks opened since the FINALLY
/// (`r[instr.finally.static]`), whether that block is the innermost or the
/// outermost of them. A walk from either end makes one of these depths
/// quadratic, which is far past the bound; linear work is far under it.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "this test bounds real translation time"
)]
fn leaves_inside_a_finally_translate_in_linear_time() {
    for innermost in [true, false] {
        let source = leaves_in_finally_program(100_000, innermost);
        let start = std::time::Instant::now();
        let program = with_parser_stack(|| parse_program(source))
            .expect("spawns")
            .expect("parses");
        let spent = start.elapsed();
        drop(program);
        assert!(
            spent < std::time::Duration::from_secs(5),
            "100,000 LEAVEs inside a FINALLY (innermost: {innermost}) took {spent:?} to translate"
        );
    }
}
