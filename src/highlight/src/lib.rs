//! Classifies the spans of a Rexx program for syntax highlighting, from
//! correxxt's own scanner and parser, so a page shows Rexx as the
//! interpreter reads it.
//!
//! [`highlight`] scans the program and parses it. Every token is classed by
//! what the scanner found; where the program parses, the first word of each
//! keyword instruction is a [`Class::Keyword`], each label a
//! [`Class::Label`], and each directive's `::` and name a
//! [`Class::Directive`]. A program that does not parse keeps its scanner
//! classes, and one the scanner stops on keeps those of the clauses before the
//! error, so an example that is meant to fail still shows.
//!
//! Built for `wasm32-unknown-unknown`, the crate exports [`encoded`] to a
//! page's script through `wasm-bindgen`, in `wasm.rs`.

use std::ops::Range;

use correxxt_parse::{
    CodeBody, DirectiveKind, InstructionKind, ProgramSource, SourceKind, SymbolClass, Tag, Token,
    TokenKind, program_from, scan_to_error,
};

#[cfg(target_arch = "wasm32")]
mod wasm;

/// What a span of a program is, for its colour.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// The first word of a keyword instruction, such as `SAY` or `DO`.
    Keyword,
    /// A variable, a stem or a compound symbol.
    Variable,
    /// A symbol that is a number or another constant.
    Constant,
    /// A symbol that starts with a period and is not a number, such as `.true`.
    Environment,
    /// A quoted literal string.
    String,
    /// An operator or other punctuation.
    Operator,
    /// A comment.
    Comment,
    /// A label's name.
    Label,
    /// A directive's `::` and its name, such as `::ROUTINE`.
    Directive,
}

impl Class {
    /// The number [`encoded`] writes for this class.
    pub fn number(self) -> u32 {
        match self {
            Class::Keyword => 0,
            Class::Variable => 1,
            Class::Constant => 2,
            Class::Environment => 3,
            Class::String => 4,
            Class::Operator => 5,
            Class::Comment => 6,
            Class::Label => 7,
            Class::Directive => 8,
        }
    }
}

/// One classed span: a byte range of the program and its class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub class: Class,
}

/// [`highlight`]'s spans of `text` as a page's script reads them, three `u32`s
/// each: the start and end byte of the span in the text, and its
/// [`Class::number`]. A span past `u32::MAX` bytes is left out.
#[must_use]
pub fn encoded(text: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    for span in highlight(text) {
        if let (Ok(start), Ok(end)) = (
            u32::try_from(span.range.start),
            u32::try_from(span.range.end),
        ) {
            out.extend([start, end, span.class.number()]);
        }
    }
    out
}

/// The classed spans of `text`, in order and apart. Blanks between tokens are
/// in no span.
pub fn highlight(text: &[u8]) -> Vec<Span> {
    let source = ProgramSource::new(text.to_vec(), SourceKind::Program);
    let (scanned, _) = scan_to_error(&source);
    let mut spans: Vec<Span> = Vec::with_capacity(scanned.tokens.len());
    let mut last = 0;
    for token in &scanned.tokens {
        comments(text, last..token.span.start, &mut spans);
        if let Some(class) = token_class(token) {
            spans.push(Span {
                range: token.span.clone(),
                class,
            });
        }
        last = last.max(token.span.end);
    }
    comments(text, last..text.len(), &mut spans);
    if let Ok(program) = program_from(ProgramSource::new(text.to_vec(), SourceKind::Program)) {
        let mut marks = Vec::new();
        body_marks(&program.main, &mut marks);
        for directive in &program.directives {
            marks.push((directive.clause_span.clone(), Class::Directive));
            let body = match &directive.kind {
                DirectiveKind::Method(method) => method.body.as_deref(),
                DirectiveKind::Attribute(attribute) => attribute.body.as_deref(),
                DirectiveKind::Routine(routine) => routine.body.as_deref(),
                _ => None,
            };
            if let Some(body) = body {
                body_marks(body, &mut marks);
            }
        }
        for (clause, class) in marks {
            mark(&scanned.tokens, &mut spans, &clause, class);
        }
    }
    spans
}

/// The class of `token` as the scanner gives it, or `None` for one with no
/// text of its own, such as a clause end at a line's end.
fn token_class(token: &Token) -> Option<Class> {
    if token.span.is_empty() {
        return None;
    }
    Some(match &token.kind {
        TokenKind::Symbol { class, .. } => match class {
            SymbolClass::Constant => Class::Constant,
            SymbolClass::DotSymbol => Class::Environment,
            SymbolClass::Dummy => Class::Operator,
            SymbolClass::Variable | SymbolClass::Stem | SymbolClass::Compound => Class::Variable,
        },
        TokenKind::Literal { .. } => Class::String,
        TokenKind::Blank => return None,
        _ => Class::Operator,
    })
}

/// Each comment in `gap`, the text of `text` between two tokens, from its
/// `/*` or `--` to the gap's last character that is not a blank.
fn comments(text: &[u8], gap: Range<usize>, spans: &mut Vec<Span>) {
    let Some(bytes) = text.get(gap.clone()) else {
        return;
    };
    let start = bytes
        .windows(2)
        .position(|pair| pair == b"/*" || pair == b"--");
    let end = bytes.iter().rposition(|byte| !byte.is_ascii_whitespace());
    if let (Some(start), Some(end)) = (start, end)
        && start <= end
    {
        spans.push(Span {
            range: gap.start + start..gap.start + end + 1,
            class: Class::Comment,
        });
    }
}

/// The clause of each instruction in `body` that a keyword opens, as a
/// [`Class::Keyword`], and of each label, as a [`Class::Label`].
fn body_marks(body: &CodeBody, marks: &mut Vec<(Range<usize>, Class)>) {
    for instruction in &body.instructions {
        let class = match instruction.kind {
            InstructionKind::Label { .. } => Class::Label,
            InstructionKind::Assignment { .. }
            | InstructionKind::Message { .. }
            | InstructionKind::Command { .. } => continue,
            _ => Class::Keyword,
        };
        marks.push((instruction.clause_span.clone(), class));
    }
}

/// Gives the first word of `clause` the class `class`: its first symbol, or,
/// for a directive, its `::` and the symbol after it.
fn mark(tokens: &[Token], spans: &mut [Span], clause: &Range<usize>, class: Class) {
    let first = tokens.partition_point(|token| token.span.start < clause.start);
    let words: Vec<&Token> = tokens[first..]
        .iter()
        .take_while(|token| token.span.start < clause.end)
        .filter(|token| !token.span.is_empty())
        .take(2)
        .collect();
    let marked: &[&Token] = match (class, words.as_slice()) {
        (Class::Directive, [colons, name])
            if colons.kind.tag() == Tag::DColon && name.kind.tag() == Tag::Symbol =>
        {
            &words[..2]
        }
        (Class::Keyword, [word, ..]) | (Class::Label, [word, ..])
            if word.kind.tag() == Tag::Symbol =>
        {
            &words[..1]
        }
        _ => &[],
    };
    for token in marked {
        let at = spans.partition_point(|span| span.range.start < token.span.start);
        if let Some(span) = spans.get_mut(at)
            && span.range == token.span
        {
            span.class = class;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three numbers of each span, as the page's script reads them.
    #[test]
    fn encoded_spans_are_start_end_and_class() {
        assert_eq!(encoded(b"say 1"), vec![0, 3, 0, 4, 5, 2]);
    }

    /// `text`'s spans as `(text, class)`, to read in a test.
    fn classes(text: &str) -> Vec<(&str, Class)> {
        highlight(text.as_bytes())
            .into_iter()
            .map(|span| (&text[span.range], span.class))
            .collect()
    }

    #[test]
    fn a_keyword_instruction_s_first_word_is_a_keyword() {
        assert_eq!(
            classes("say 'hi' x + 1 -- done\n"),
            vec![
                ("say", Class::Keyword),
                ("'hi'", Class::String),
                ("x", Class::Variable),
                ("+", Class::Operator),
                ("1", Class::Constant),
                ("-- done", Class::Comment),
            ]
        );
    }

    #[test]
    fn an_assignment_s_first_word_stays_a_variable() {
        assert_eq!(
            classes("say = .true /* c */\n"),
            vec![
                ("say", Class::Variable),
                ("=", Class::Operator),
                (".true", Class::Environment),
                ("/* c */", Class::Comment),
            ]
        );
    }

    #[test]
    fn labels_directives_and_their_bodies() {
        assert_eq!(
            classes("call f\nexit\nf: return\n::routine r\n  return 1\n"),
            vec![
                ("call", Class::Keyword),
                ("f", Class::Variable),
                ("exit", Class::Keyword),
                ("f", Class::Label),
                (":", Class::Operator),
                ("return", Class::Keyword),
                ("::", Class::Directive),
                ("routine", Class::Directive),
                ("r", Class::Variable),
                ("return", Class::Keyword),
                ("1", Class::Constant),
            ]
        );
    }

    /// A program that does not parse keeps its scanner classes, and one the
    /// scanner stops on keeps the clauses before the error.
    #[test]
    fn a_program_that_fails_still_shows() {
        assert_eq!(
            classes("say (1\n"),
            vec![
                ("say", Class::Variable),
                ("(", Class::Operator),
                ("1", Class::Constant),
            ]
        );
        assert_eq!(
            classes("x = 1\ny = 'open\n"),
            vec![
                ("x", Class::Variable),
                ("=", Class::Operator),
                ("1", Class::Constant),
            ]
        );
    }
}
