//! Reads a whole program: the main body, the directives and their bodies.

use std::thread;

use correxxt_inventory::errors;

use crate::ast::{CodeBody, Directive, DirectiveKind};
use crate::body::{read_body, shown_clause};
use crate::codepoints;
use crate::directive::{
    Earlier, experimental_features, has_external, read_directive, starts_directive,
};
use crate::error::ParseError;
use crate::expression::ExprParser;
use crate::exprs::{Bounds, Inconsistent};
use crate::feature::{Feature, Features, NIGHTLY};
use crate::keywords;
use crate::level::LanguageLevel;
use crate::source::{ProgramSource, SourceKind};
use crate::symbols::SymbolTable;
use crate::tokens::Tokens;

/// The size of a stack on which any program can be read.
pub const PARSER_STACK_BYTES: usize = 512 * 1024 * 1024;

/// Runs `work` on a new thread with [`PARSER_STACK_BYTES`] of stack, waits for it, and
/// answers what it answered. `work` may borrow from the caller.
///
/// # Errors
///
/// The thread can't be made.
///
/// # Panics
///
/// When `work` panics, with the same value.
///
/// # Examples
///
/// ```no_run
/// let program = correxxt_parse::with_parser_stack(|| {
///     correxxt_parse::parse_lines(&[b"say 'hello'"])
/// })?
/// .expect("a program without an error");
/// assert_eq!(program.main.instructions.len(), 1);
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn with_parser_stack<T: Send>(work: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    thread::scope(|scope| {
        let thread = thread::Builder::new()
            .stack_size(PARSER_STACK_BYTES)
            .spawn_scoped(scope, work)?;
        match thread.join() {
            Ok(answer) => Ok(answer),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// A program that was read.
#[derive(Debug)]
pub struct Program {
    pub source: ProgramSource,
    /// The code before the first directive.
    pub main: CodeBody,
    /// The directives in the order of the text, each with its body.
    pub directives: Vec<Directive>,
    /// The names of all symbols, which the nodes hold as a [`SymbolId`](crate::SymbolId).
    pub symbols: SymbolTable,
    /// The experimental features that the program was read with: those that it enables
    /// itself, and those of its source.
    pub features: Features,
}

impl Program {
    /// Checks the arena of every body and every `::CONSTANT` expression
    /// against the roots its instructions name and against the source text
    /// and symbol table its nodes index.
    ///
    /// # Errors
    ///
    /// The first invariant found broken, as [`Exprs::check`](crate::Exprs::check) reports it.
    pub fn check(&self) -> Result<(), Inconsistent> {
        let bounds = Bounds {
            text: self.source.parts().0.len(),
            symbols: self.symbols.len(),
        };
        self.main.check(bounds)?;
        for directive in &self.directives {
            let body = match &directive.kind {
                DirectiveKind::Method(method) => method.body.as_ref(),
                DirectiveKind::Attribute(attribute) => attribute.body.as_ref(),
                DirectiveKind::Routine(routine) => routine.body.as_ref(),
                DirectiveKind::Constant(constant) => {
                    constant.value.check(bounds)?;
                    None
                }
                DirectiveKind::Annotate(_)
                | DirectiveKind::Class(_)
                | DirectiveKind::Options(_)
                | DirectiveKind::Requires(_)
                | DirectiveKind::Resource(_) => None,
            };
            if let Some(body) = body {
                body.check(bounds)?;
            }
        }
        Ok(())
    }
}

/// The text of an INTERPRET that was read.
#[derive(Debug)]
pub struct Fragment {
    pub source: ProgramSource,
    pub body: CodeBody,
    pub symbols: SymbolTable,
}

/// A text that has an error.
#[derive(Debug)]
pub struct Rejected {
    pub error: ParseError,
    pub source: ProgramSource,
    /// The directives with an EXTERNAL whose library would have been looked for before the
    /// error was found, in the order of the text. When one of them can't be found, that is
    /// the error that is reported, in place of `error`.
    pub binds: Vec<Directive>,
}

/// Reads the program `text`.
///
/// # Errors
///
/// The first error in it.
pub fn parse_program(text: Vec<u8>) -> Result<Program, ParseError> {
    program_from(ProgramSource::new(text, SourceKind::Program)).map_err(into_error)
}

/// Reads the program `text`, of which the caller knows that it has no error, such as the
/// interpreter's own classes. Nothing is checked that compares a directive with the ones
/// before it, so that no table of their names is made. Other errors are still raised.
///
/// # Errors
///
/// The first error that was looked for.
pub fn parse_known_program(text: Vec<u8>) -> Result<Program, ParseError> {
    let source = ProgramSource::new(text, SourceKind::Program);
    let (program, _) = read_program(source, Earlier::unchecked(), false).map_err(into_error)?;
    Ok(program)
}

/// Reads a program that is given as its lines.
///
/// # Errors
///
/// The first error in it.
pub fn parse_lines(lines: &[&[u8]]) -> Result<Program, ParseError> {
    program_from(ProgramSource::from_lines(lines)).map_err(into_error)
}

/// Reads the text of an INTERPRET.
///
/// # Errors
///
/// The first error in it.
pub fn parse_interpret(text: Vec<u8>) -> Result<Fragment, ParseError> {
    fragment_from(ProgramSource::new(text, SourceKind::Interpret)).map_err(into_error)
}

/// Reads the program in `source`.
///
/// # Errors
///
/// The first error in it, together with the source.
pub fn program_from(source: ProgramSource) -> Result<Program, Rejected> {
    let (program, _) = read_program(source, Earlier::checked(), false)?;
    Ok(program)
}

/// Reads the program in `source` and finds out which level of the language it needs
/// (env.invocation.rexxc.required-level).
///
/// # Errors
///
/// The first error in it, together with the source.
pub fn program_from_with_language_level(
    source: ProgramSource,
) -> Result<(Program, LanguageLevel), Rejected> {
    read_program(source, Earlier::checked(), true)
}

/// Reads the text of an INTERPRET in `source`, with the features of the source.
///
/// # Errors
///
/// The first error in it, together with the source.
pub fn fragment_from(source: ProgramSource) -> Result<Fragment, Rejected> {
    let mut symbols = keywords::symbols();
    match read_fragment(&source, &mut symbols) {
        Ok(body) => {
            let bounds = Bounds {
                text: source.parts().0.len(),
                symbols: symbols.len(),
            };
            debug_assert_eq!(body.check(bounds), Ok(()), "what the parser built");
            Ok(Fragment {
                source,
                body,
                symbols,
            })
        }
        Err(error) => Err(Rejected {
            error,
            source,
            binds: Vec::new(),
        }),
    }
}

fn into_error(rejected: Rejected) -> ParseError {
    rejected.error
}

/// Reads the program in `source`. `earlier` says whether names are compared, and
/// `with_level` whether the level of the language is collected. Without that the level is
/// the lowest one.
fn read_program(
    source: ProgramSource,
    earlier: Earlier,
    with_level: bool,
) -> Result<(Program, LanguageLevel), Rejected> {
    let mut symbols = keywords::symbols();
    let mut directives = Vec::new();
    match read_parts(&source, &mut symbols, earlier, with_level, &mut directives) {
        Ok((main, features, level)) => {
            let program = Program {
                source,
                main,
                directives,
                symbols,
                features,
            };
            debug_assert_eq!(program.check(), Ok(()), "what the parser built");
            Ok((program, level))
        }
        Err(error) => {
            directives.retain(|directive| has_external(&directive.kind));
            Err(Rejected {
                error,
                source,
                binds: directives,
            })
        }
    }
}

/// Reads the main body of a program and adds its directives to `directives`. After an error
/// those before it are there.
fn read_parts(
    source: &ProgramSource,
    symbols: &mut SymbolTable,
    mut earlier: Earlier,
    with_level: bool,
    directives: &mut Vec<Directive>,
) -> Result<(CodeBody, Features, LanguageLevel), ParseError> {
    let mut tokens = Tokens::scan(source, symbols);
    // exp.index.scope
    let mut features = source.features();
    if NIGHTLY {
        features = features.union(experimental_features(&tokens, symbols));
    }
    apply(features, &mut tokens, symbols);

    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(symbols);
    if with_level {
        parser = parser.requiring_level();
    }
    // dir.index.prolog
    let main = read_body(&mut reader, &mut parser)?;
    while let Some(clause) = reader.next_clause()? {
        if !starts_directive(&clause) {
            // dir.index.section
            let shown = shown_clause(&reader);
            return Err(ParseError::raise(errors::E99_916, shown.start, []).echoing(shown));
        }
        let kind = read_directive(&mut reader, &mut parser, &mut earlier)?;
        directives.push(Directive {
            kind,
            clause_span: clause.range(),
        });
    }
    let level = parser
        .required_level()
        .map_or(LanguageLevel::V6_05, |required| required.level());
    Ok((main, features, level))
}

/// Reads the one body that the text of an INTERPRET is.
fn read_fragment(
    source: &ProgramSource,
    symbols: &mut SymbolTable,
) -> Result<CodeBody, ParseError> {
    let mut tokens = Tokens::scan(source, symbols);
    apply(source.features(), &mut tokens, symbols);
    let mut reader = tokens.reader();
    let body = read_body(&mut reader, &mut ExprParser::new(symbols))?;
    if reader.next_clause()?.is_some() {
        // instr.interpret.labels
        let shown = shown_clause(&reader);
        return Err(ParseError::raise(errors::E99_914, shown.start, []).echoing(shown));
    }
    Ok(body)
}

/// Changes `tokens` as `features` ask for it.
fn apply(features: Features, tokens: &mut Tokens<'_>, symbols: &mut SymbolTable) {
    if features.contains(Feature::UnicodeLiterals) {
        codepoints::replace(tokens, symbols);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source that a caller reads with the feature for codepoint strings.
    fn source(text: &str, kind: SourceKind) -> ProgramSource {
        let mut features = Features::default();
        features.insert(Feature::UnicodeLiterals);
        ProgramSource::new(text.into(), kind).with_features(features)
    }

    #[test]
    fn a_caller_enables_a_feature_in_every_build() {
        // exp.index.scope
        let wrong = "say \"4G\"U";
        let error = fragment_from(source(wrong, SourceKind::Interpret)).expect_err(wrong);
        assert_eq!((error.error.code(), error.error.sub()), (15, 3));
        assert_eq!(error.error.clause(), 0..wrong.len());

        let program = program_from(source("::resource \"41\"U", SourceKind::Program));
        let error = program.expect_err("a resource without an end");
        assert_eq!(error.error.inserts(), [b"::END".to_vec(), b"A".to_vec()]);

        let program = program_from(source("nop", SourceKind::Program)).expect("a program");
        assert!(program.features.contains(Feature::UnicodeLiterals));
    }

    #[test]
    fn a_comment_or_a_longer_symbol_makes_no_codepoint_string() {
        // exp.unicode-literals.suffix
        for text in [
            "say \"G\"/**/U",
            "say \"G\" U",
            "say \"G\"Ux",
            "say \"G\"u.",
        ] {
            assert!(
                fragment_from(source(text, SourceKind::Interpret)).is_ok(),
                "{text}"
            );
        }
    }

    #[test]
    fn the_text_of_an_interpret_enables_nothing_itself() {
        let text = "say \"4G\"U; ::options experimental unicode_literals";
        let error = parse_interpret(text.into()).expect_err("a directive");
        assert_eq!((error.code(), error.sub()), (99, 914));
    }
}
