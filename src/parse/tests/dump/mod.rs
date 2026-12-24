//! Writes what was read from a text in the form that `format.md` describes.

use std::fmt::Write;

use correxxt_parse::{
    ParseError, ProgramSource, SourceKind, SymbolKind, SymbolTable, Token, TokenKind, Tokens,
};

/// The clauses, the tokens and the error of `text`, a line each.
pub fn dump(text: &[u8], kind: SourceKind) -> String {
    dump_source(&ProgramSource::new(text.to_vec(), kind))
}

/// The clauses, the tokens and the error of `source`, a line each.
pub fn dump_source(source: &ProgramSource) -> String {
    let mut symbols = SymbolTable::default();
    let tokens = Tokens::scan(source, &mut symbols);
    dump_tokens(&tokens, &symbols)
}

/// The clauses, the tokens and the error of `tokens`, a line each.
pub fn dump_tokens(tokens: &Tokens<'_>, symbols: &SymbolTable) -> String {
    let mut out = String::new();
    let mut line = |text: String| writeln!(out, "{text}").expect("a string takes any text");
    for clause in tokens.clauses() {
        let range = clause.range();
        if let Some(name) = clause.label() {
            let name = hex(text_of(tokens, symbols, name));
            line(format!("label {}..{} {name}", range.start, range.end));
            continue;
        }
        line(format!("clause {}..{}", range.start, range.end));
        for token in clause.tokens() {
            if token.blank_before() {
                line("  blank".to_owned());
            }
            line(format!("  {}", token_line(tokens, symbols, token)));
        }
        if let Some(lines) = clause.data_lines() {
            let ranges = lines.map(|n| {
                let range = tokens.source().line_span(n).expect("a line of the source");
                format!(" {}..{}", range.start, range.end)
            });
            line(format!("  data{}", ranges.collect::<String>()));
        }
    }
    if let Some(fault) = tokens.fault() {
        line(error_line(fault));
    }
    out
}

fn token_line(tokens: &Tokens<'_>, symbols: &SymbolTable, token: &Token) -> String {
    let range = format!("{}..{}", token.start(), token.end());
    let special = |characters: &str| format!("special {range} {characters}");
    match token.kind() {
        TokenKind::Symbol(kind) => {
            let kind = match kind {
                SymbolKind::Constant => "constant",
                SymbolKind::Environment => "environment",
                SymbolKind::Simple => "simple",
                SymbolKind::Stem => "stem",
                SymbolKind::Compound => "compound",
            };
            let id = token.symbol().expect("a symbol has an id");
            format!("symbol {range} {} {kind}", symbols.name(id))
        }
        TokenKind::String => {
            format!("string {range} {}", hex(text_of(tokens, symbols, token)))
        }
        TokenKind::Operator(operator) => format!("operator {range} {}", operator.spelling()),
        TokenKind::Assignment(operator) => {
            format!("assignment {range} {}=", operator.spelling())
        }
        TokenKind::LeftParenthesis => special("("),
        TokenKind::RightParenthesis => special(")"),
        TokenKind::LeftBracket => special("["),
        TokenKind::RightBracket => special("]"),
        TokenKind::Comma => special(","),
        TokenKind::Colon => special(":"),
        TokenKind::DoubleColon => special("::"),
        TokenKind::Tilde => special("~"),
        TokenKind::DoubleTilde => special("~~"),
    }
}

fn error_line(error: &ParseError) -> String {
    let range = error.clause();
    let mut line = format!(
        "error {}.{} {}..{}",
        error.code(),
        error.sub(),
        range.start,
        range.end
    );
    for insert in error.inserts() {
        line.push(' ');
        line.push_str(&hex(insert));
    }
    line
}

/// The spelling of a symbol, or the value of a string.
fn text_of<'t>(tokens: &'t Tokens<'_>, symbols: &'t SymbolTable, token: &Token) -> &'t [u8] {
    match token.symbol() {
        Some(id) => symbols.name(id).as_bytes(),
        None => tokens.value(token).expect("a symbol or a string"),
    }
}

/// `bytes` in hexadecimal, or `-` where there are none.
fn hex(bytes: &[u8]) -> String {
    match bytes {
        [] => "-".to_owned(),
        _ => bytes.iter().map(|byte| format!("{byte:02X}")).collect(),
    }
}
