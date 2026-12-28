//! Every `corpus/lang/` program tiles.

mod gate_walk;

use std::ops::Range;

use correxxt_parse::{DirectiveKind, ExprRef, NodeKind, Operator, Program, parse_program};
use gate_walk::{
    DECLARATION_ERRORS, body_of_directive, children_of, corpus_dir, each_expr, rex_files_under,
};

/// The non-whitespace-class bytes of `text[range]`, each with its offset.
fn non_whitespace_class(text: &[u8], range: Range<usize>) -> Vec<(usize, u8)> {
    let mut out = Vec::new();
    let mut i = range.start;
    let end = range.end;
    while i < end {
        match text[i] {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'-' if i + 1 < end && text[i + 1] == b'-' => {
                // A `--` line comment runs to the line terminator.
                while i < end && text[i] != b'\r' && text[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < end && text[i + 1] == b'*' => {
                // Block comments nest (measured against the oracle by the
                // scanner's own tests), so track a depth.
                let mut depth = 1;
                let open = i;
                i += 2;
                while i < end && depth > 0 {
                    if text[i] == b'/' && i + 1 < end && text[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if text[i] == b'*' && i + 1 < end && text[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if depth > 0 {
                    // Unclosed within the range: report the opener rather
                    // than silently swallowing the rest.
                    out.push((open, b'/'));
                }
            }
            b',' | b'-' => {
                // A continuation candidate: it counts as whitespace-class
                // only if nothing but blanks and comments sits between it and
                // the line terminator (or the end of the range).
                let mark = i;
                let rest = non_whitespace_class_line_tail(text, i + 1..end);
                match rest {
                    Some(next) => {
                        i = next;
                    }
                    None => {
                        out.push((mark, text[mark]));
                        i += 1;
                    }
                }
            }
            other => {
                out.push((i, other));
                i += 1;
            }
        }
    }
    out
}

/// If `text[from..]` up to its first line terminator holds only blanks and
/// comments, the offset just past that terminator; otherwise `None`.
fn non_whitespace_class_line_tail(text: &[u8], range: Range<usize>) -> Option<usize> {
    let mut i = range.start;
    let end = range.end;
    while i < end {
        match text[i] {
            b'\r' | b'\n' => return Some(i + 1),
            b' ' | b'\t' => i += 1,
            b'-' if i + 1 < end && text[i + 1] == b'-' => {
                while i < end && text[i] != b'\r' && text[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < end && text[i + 1] == b'*' => {
                let mut depth = 1;
                i += 2;
                while i < end && depth > 0 {
                    if text[i] == b'/' && i + 1 < end && text[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if text[i] == b'*' && i + 1 < end && text[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if depth > 0 {
                    return None;
                }
            }
            _ => return None,
        }
    }
    // The range ended before any line terminator, so the candidate is not a
    // continuation at all. This branch is load-bearing: a binary gap like
    // `n - 1` ends at the right operand's span start, and answering `Some`
    // here would swallow the subtract operator as a phantom continuation,
    // which is exactly what the first version of this scanner did.
    None
}

/// Property 1: every node's span contains its children's spans.
fn containment_errors(e: ExprRef<'_>, errors: &mut Vec<String>) {
    children_of(e, &mut |child| {
        span_containment_errors(e.span(), child.span(), errors)
    });
}

/// Property 1 for one parent and child span.
fn span_containment_errors(parent: Range<usize>, child: Range<usize>, errors: &mut Vec<String>) {
    if child.start < parent.start || child.end > parent.end {
        errors.push(format!(
            "child span {child:?} escapes parent span {parent:?}"
        ));
    }
}

/// A byte that can spell part of a dyadic operator: the ASCII operator
/// characters plus the two single-byte not-sign spellings the scanner maps to
/// `\` (`0xAA` and `0xAC`, see `Operator::spelling`).
fn is_operator_byte(b: u8) -> bool {
    matches!(
        b,
        b'+' | b'-' | b'*' | b'/' | b'%' | b'|' | b'&' | b'=' | b'<' | b'>' | b'\\' | 0xAA | 0xAC
    )
}

/// Property 2: a binary node's operands are ordered and the gap between them
/// holds the operator and nothing else.
fn binary_tightness_errors(text: &[u8], e: ExprRef<'_>, errors: &mut Vec<String>) {
    let exprs = e.exprs();
    if let NodeKind::Binary { op, left, right } = *exprs.node(e.id()).kind() {
        let (left, right) = (exprs.get(left).span(), exprs.get(right).span());
        operand_tightness_errors(text, op, left, right, errors);
    }
}

/// Property 2 for one operator and its operands' spans.
fn operand_tightness_errors(
    text: &[u8],
    op: Operator,
    left: Range<usize>,
    right: Range<usize>,
    errors: &mut Vec<String>,
) {
    if left.end > right.start {
        errors.push(format!(
            "binary {:?}: left operand span {:?} overlaps right operand span {:?}",
            op, left, right
        ));
        return;
    }
    let gap = non_whitespace_class(text, left.end..right.start);
    let synthetic = matches!(op, Operator::Abuttal | Operator::Blank);
    let mut saw_operator_byte = false;
    for &(offset, byte) in &gap {
        if byte == b'(' || byte == b')' {
            continue;
        }
        if is_operator_byte(byte) {
            saw_operator_byte = true;
            continue;
        }
        errors.push(format!(
            "binary {:?}: byte {:?} at offset {} sits between the operand spans \
             {:?} and {:?} but cannot be part of an operator",
            op,
            char::from(byte),
            offset,
            left,
            right
        ));
    }
    if synthetic && saw_operator_byte {
        errors.push(format!(
            "binary {:?}: an operator byte sits between the operand spans {:?} and \
             {:?}, but this operator is synthesised and has no source spelling",
            op, left, right
        ));
    }
    if !synthetic && !saw_operator_byte {
        errors.push(format!(
            "binary {:?}: no operator byte between the operand spans {:?} and {:?}",
            op, left, right
        ));
    }
}

/// A prefix node's span starts before its operand's, because the operator
/// token sits in front. Falsifiable the same way property 2 is.
fn prefix_order_errors(e: ExprRef<'_>, errors: &mut Vec<String>) {
    if let NodeKind::Prefix { operand, .. } = *e.exprs().node(e.id()).kind() {
        prefix_span_errors(e.span(), e.exprs().get(operand).span(), errors);
    }
}

/// The prefix property for one prefix node's span and its operand's.
fn prefix_span_errors(prefix: Range<usize>, operand: Range<usize>, errors: &mut Vec<String>) {
    if prefix.start >= operand.start {
        errors.push(format!(
            "prefix node span {prefix:?} does not start before its operand span {operand:?}"
        ));
    }
}

/// Property 3: the clause spans are ordered, non-overlapping, and every
/// interstice holds only whitespace-class bytes.
fn tiling_errors(text: &[u8], spans: &[Range<usize>], errors: &mut Vec<String>) {
    let mut previous_end = 0;
    for span in spans {
        if span.start > span.end {
            errors.push(format!("clause span {span:?} runs backwards"));
            continue;
        }
        if span.start < previous_end {
            errors.push(format!(
                "clause span {span:?} starts before the previous clause ended at {previous_end}"
            ));
            continue;
        }
        for (offset, byte) in non_whitespace_class(text, previous_end..span.start) {
            let hint = if byte == b';' {
                " (a null clause produces no instruction, so its `;` lands in an \
                 interstice; decide whether to permit it or keep the stricter \
                 dropped-clause net before changing this checker)"
            } else {
                ""
            };
            errors.push(format!(
                "byte {:?} at offset {} sits between clause spans and belongs to \
                 no instruction{}",
                char::from(byte),
                offset,
                hint
            ));
        }
        previous_end = span.end;
    }
    for (offset, byte) in non_whitespace_class(text, previous_end..text.len()) {
        errors.push(format!(
            "byte {:?} at offset {} sits after the last clause span and belongs \
             to no node",
            char::from(byte),
            offset
        ));
    }
}

/// The program's clause spans in source order: the main body's instructions,
/// then each directive's own clause followed by its body's instructions.
fn clause_spans(p: &Program, text: &[u8]) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = p
        .main
        .instructions
        .iter()
        .map(|i| i.clause_span.clone())
        .collect();
    for d in &p.directives {
        spans.push(d.clause_span.clone());
        if let Some(body) = body_of_directive(&d.kind) {
            spans.extend(body.instructions.iter().map(|i| i.clause_span.clone()));
        }
        if let DirectiveKind::Resource(resource) = &d.kind {
            spans.extend(resource.lines.iter().cloned());
            spans.push(resource_span(text, d.clause_span.end, resource));
        }
    }
    spans
}

/// The span of one `::RESOURCE`'s terminator line.
fn resource_span(text: &[u8], after: usize, resource: &correxxt_parse::Resource) -> Range<usize> {
    let from = resource.lines.last().map_or(after, |line| line.end);
    let marker = &resource.end_marker;
    if marker.is_empty() || from >= text.len() {
        return from..from;
    }
    let at = text[from..]
        .windows(marker.len())
        .position(|window| window == marker.as_ref())
        .map_or(from, |offset| from + offset);
    at..at + marker.len()
}

/// [`resource_span`] is total over the marker shapes the parser produces.
#[test]
fn the_resource_span_is_total_over_the_markers_the_parser_produces() {
    for source in [
        b"say 'hi'\n::resource d end ''\nbody line\n\n".to_vec(),
        b"say 'hi'\n::resource d\nbody line\n::END\n".to_vec(),
        b"say 'hi'\n::resource d end 'STOP'\nbody line\nSTOP\n".to_vec(),
    ] {
        let p = parse_program(source.clone())
            .unwrap_or_else(|e| panic!("{source:?} failed to parse: {e:?}"));
        let spans = clause_spans(&p, &source);
        for span in &spans {
            assert!(
                span.start <= span.end && span.end <= source.len(),
                "{source:?} produced the out-of-range span {span:?}"
            );
        }
    }
}

#[test]
fn every_corpus_program_tiles() {
    let files = rex_files_under(&corpus_dir());
    assert!(files.len() >= 14, "corpus went missing: {}", files.len());

    let mut failures = Vec::new();
    for path in &files {
        let text = std::fs::read(path).expect("readable corpus file");
        let p = match parse_program(text.clone()) {
            Ok(p) => p,
            // A program whose subject is what its declarations refuse has no
            // parse to tile.
            Err(e) if DECLARATION_ERRORS.contains(&(e.code(), e.sub())) => continue,
            Err(e) => panic!("{} failed to parse: {e:?}", path.display()),
        };

        let mut errors = Vec::new();
        each_expr(&p, &mut |e| {
            containment_errors(e, &mut errors);
            binary_tightness_errors(&text, e, &mut errors);
            prefix_order_errors(e, &mut errors);
        });
        tiling_errors(&text, &clause_spans(&p, &text), &mut errors);

        for error in errors {
            failures.push(format!("{}: {error}", path.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} tiling violations:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ---- The checkers can fail. ----

// A parser never builds a node that breaks these properties, so each control
// hands its checker the spans of one such node directly.

#[test]
fn the_containment_checker_rejects_a_child_escaping_its_parent() {
    let mut errors = Vec::new();
    span_containment_errors(0..5, 4..9, &mut errors);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("escapes"), "{errors:?}");
}

#[test]
fn the_tightness_checker_rejects_a_mis_nested_operand() {
    // "a + b c": a node that attached `b` to `+` but claims `c`'s span as the
    // right operand keeps containment under widening and must fail here,
    // because the bytes between the operand spans include the symbol `b`.
    let text = b"a + b c";
    let mut errors = Vec::new();
    operand_tightness_errors(text, Operator::Plus, 0..1, 6..7, &mut errors);
    assert!(
        errors
            .iter()
            .any(|m| m.contains("cannot be part of an operator")),
        "{errors:?}"
    );
}

#[test]
fn the_tightness_checker_rejects_overlapping_operands() {
    let text = b"a + b";
    let mut errors = Vec::new();
    operand_tightness_errors(text, Operator::Plus, 0..3, 2..5, &mut errors);
    assert!(errors.iter().any(|m| m.contains("overlaps")), "{errors:?}");
}

#[test]
fn the_tightness_checker_rejects_a_missing_operator() {
    // Both operand spans are right, but the operator between them is absent
    // from the source: a blank sits where `+` claims to be.
    let text = b"a   b";
    let mut errors = Vec::new();
    operand_tightness_errors(text, Operator::Plus, 0..1, 4..5, &mut errors);
    assert!(
        errors.iter().any(|m| m.contains("no operator byte")),
        "{errors:?}"
    );
}

#[test]
fn the_binary_adapter_reports_a_missing_operator_in_the_source() {
    let source = b"x = a + b";
    let program = parse_program(source.to_vec()).expect("the program parses");
    let correxxt_parse::InstructionKind::Assignment { value, .. } =
        &program.main.instructions[0].kind
    else {
        panic!("an assignment");
    };
    let expr = program.main.expr(*value);
    let mut errors = Vec::new();
    binary_tightness_errors(source, expr, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    binary_tightness_errors(b"x = a   b", expr, &mut errors);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("no operator byte"), "{errors:?}");
}

#[test]
fn the_prefix_checker_rejects_an_operator_with_nothing_in_front() {
    let mut errors = Vec::new();
    prefix_span_errors(0..1, 0..1, &mut errors);
    assert_eq!(errors.len(), 1, "{errors:?}");
}

#[test]
fn the_tiling_checker_rejects_a_dropped_clause() {
    // Three clauses in the source, two in the chain: the dropped middle one
    // leaves its bytes in the interstice.
    let text = b"nop\nsay hi\nnop\n";
    let spans = [0..3, 11..14];
    let mut errors = Vec::new();
    tiling_errors(text, &spans, &mut errors);
    assert!(
        errors
            .iter()
            .any(|m| m.contains("belongs to no instruction")),
        "{errors:?}"
    );
}

#[test]
fn the_tiling_checker_rejects_overlapping_clause_spans() {
    let text = b"nop nop\n";
    let spans = [0..5, 4..7];
    let mut errors = Vec::new();
    tiling_errors(text, &spans, &mut errors);
    assert!(
        errors.iter().any(|m| m.contains("starts before")),
        "{errors:?}"
    );
}

#[test]
fn the_tiling_checker_rejects_an_interstitial_semicolon() {
    // A null clause's `;` is real Rexx and still rejected, by choice: see the
    // module comment. This test pins the choice so relaxing it is a visible
    // decision rather than a drive-by edit.
    let text = b"nop\n;\nnop\n";
    let spans = [0..3, 6..9];
    let mut errors = Vec::new();
    tiling_errors(text, &spans, &mut errors);
    assert!(
        errors.iter().any(|m| m.contains("null clause")),
        "{errors:?}"
    );
}

#[test]
fn the_tiling_checker_permits_comments_and_continuations_between_clauses() {
    // Interstices holding a block comment, a `--` comment, a `,` continuation
    // and a `-` continuation are all whitespace-class. The continuation bytes
    // sit in an interstice here; inside a continued clause they would sit
    // inside its span, and both placements are deliberately permitted.
    let text = b"nop\n/* a /* nested */ comment */\n-- line comment\n,\n-\nnop\n";
    let spans = [0..3, (text.len() - 4)..(text.len() - 1)];
    let mut errors = Vec::new();
    tiling_errors(text, &spans, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn the_tiling_checker_rejects_bytes_after_the_last_clause() {
    let text = b"nop\nsay hi\n";
    // Hoisted so the array literal is unambiguous to clippy's
    // single_range_in_vec_init, which cannot tell `[0..3]` from a
    // `[value; len]` repetition.
    let only_clause = 0..3;
    let spans = [only_clause];
    let mut errors = Vec::new();
    tiling_errors(text, &spans, &mut errors);
    assert!(
        errors.iter().any(|m| m.contains("after the last clause")),
        "{errors:?}"
    );
}
