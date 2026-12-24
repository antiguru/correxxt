//! Reads a body of code: the instructions of a program, of a directive or of an INTERPRET.
//!
//! [`BodyReader`] goes through the clauses. The first tokens of a clause decide what it is
//! (lex.clauses.kinds), and one function for each instruction reads the rest of it. The
//! modules below hold these functions. What is read goes to [`Blocks`], which knows where
//! each instruction may stand and what belongs together.

mod blocks;
mod conditions;
mod instructions;
mod loops;
mod names;
mod options;
mod report;
mod template;

use std::collections::BTreeMap;

use correxxt_inventory::errors::{self, Msg};

use crate::ast::{CodeBody, Instruction, InstructionKind};
use crate::error::ParseError;
use crate::expression::ExprParser;
use crate::keywords;
use crate::level::LanguageLevel;
use crate::operator::Operator;
use crate::reader::Reader;
use crate::source::SourceKind;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, Token, TokenKind};
use crate::tokens::Clause;

use blocks::{Blocks, Place};
use names::Exposed;

pub use report::shown_clause;

/// Reads one body of code: its instructions with their expressions, how the blocks and
/// branches among them belong together, and its labels.
///
/// The body starts with the clause that [`Reader::next_clause`] would answer next. It ends
/// at the end of the text, or before a clause that starts with `::`
/// (dir.index.directive). `reader` then stands so that `next_clause` answers that clause,
/// or `None` at the end of the text. A body may hold no instruction.
///
/// `parser` has read no expression since it was made or since the last body. The body gets
/// its expressions, and when the parser collects the level of the language, everything in
/// the body that counts for it is noted.
///
/// The text is that of an INTERPRET when the [`kind`](crate::ProgramSource::kind) of its
/// source says so, and then the rules for INTERPRET hold (instr.interpret.labels,
/// instr.interpret.loop). A clause that starts with `::` ends the body there too, and the
/// caller refuses it. A `::` after a label in the same clause starts no directive, and is an
/// error here.
///
/// Blocks may be nested as deep as the text has room for. Neither the reading nor anything
/// that is done with the [`CodeBody`] needs more stack for it.
///
/// # Errors
///
/// The first fault that the reading meets, one that the scanner found included. It has the
/// part of the text that its report shows. After an error `reader` and `parser` are of no
/// further use for this text.
pub fn read_body(
    reader: &mut Reader<'_>,
    parser: &mut ExprParser<'_>,
) -> Result<CodeBody, ParseError> {
    let source = reader.tokens().source();
    let body = BodyReader {
        is_interpret: source.kind() == SourceKind::Interpret,
        blocks: Blocks::new(source),
        reader,
        parser,
        labels: BTreeMap::new(),
        exposed: Exposed::None,
        clause: 0,
    };
    body.read()
}

/// The reading of one body.
struct BodyReader<'r, 't, 'p, 's> {
    reader: &'r mut Reader<'t>,
    parser: &'p mut ExprParser<'s>,
    blocks: Blocks<'t>,
    labels: BTreeMap<Box<[u8]>, usize>,
    /// The variables of the object that the body works on.
    exposed: Exposed,
    /// Whether the text is that of an INTERPRET.
    is_interpret: bool,
    /// Where the clause starts that is read, or that was read last.
    clause: usize,
}

impl<'t> BodyReader<'_, 't, '_, '_> {
    fn read(mut self) -> Result<CodeBody, ParseError> {
        loop {
            let before = self.reader.clone();
            let Some(clause) = self.reader.next_clause()? else {
                self.finish(None)?;
                break;
            };
            if self.is_directive(&clause)? {
                self.finish(Some(clause.range().start))?;
                *self.reader = before;
                break;
            }
            self.clause = clause.range().start;
            self.clause(clause).map_err(|error| {
                error.echoing(report::shown_at(self.reader.tokens(), self.clause))
            })?;
        }
        let labels = self.labels;
        Ok(CodeBody {
            instructions: self.blocks.instructions,
            exprs: self.parser.end_body(|name| labels.contains_key(name)),
            labels,
        })
    }

    /// Whether `clause` is a directive, which ends the body: it starts with `::`, and no
    /// label stands before that in the clause (dir.index.directive). After a keyword that
    /// ends its own clause a directive may come, too (lex.clauses.implied).
    fn is_directive(&self, clause: &Clause<'_>) -> Result<bool, ParseError> {
        if clause.tokens()[0].kind() != TokenKind::DoubleColon {
            return Ok(false);
        }
        let start = clause.range().start;
        let tokens = self.reader.tokens();
        match report::label_in_front(tokens, start) {
            Some(label) => Err(ParseError::raise(errors::E35_1, label, [b"::".to_vec()])
                .echoing(report::shown_at(tokens, label))),
            None => Ok(true),
        }
    }

    /// Ends the body at the end of the text or before the directive at `next`.
    fn finish(&mut self, next: Option<usize>) -> Result<(), ParseError> {
        let Err((error, place)) = self.blocks.finish(self.clause, next) else {
            return Ok(());
        };
        let tokens = self.reader.tokens();
        let shown = match (place, next) {
            (Place::Next, Some(next)) => report::shown_at(tokens, next),
            // An INTERPRET has no line after its last one.
            (Place::Next, None) if !self.is_interpret => {
                let end = tokens.source().parts().text.len();
                end..end
            }
            (Place::Clause, None) => report::shown_at(tokens, self.clause),
            // Before a directive a THEN or an ELSE is the last clause by itself.
            _ => match self.blocks.instructions.last() {
                Some(last) if stands_alone(&last.kind) => last.clause_span.clone(),
                _ => report::shown_alone(tokens, self.clause),
            },
        };
        Err(error.echoing(shown))
    }

    /// Reads one clause, by the first tokens of it. The reader stands before the first one.
    fn clause(&mut self, clause: Clause<'t>) -> Result<(), ParseError> {
        let first = &clause.tokens()[0];
        // instr.if.then
        if self.blocks.awaits_then() {
            if first.is_symbol(keywords::THEN) && clause.label().is_none() {
                return self.then();
            }
            let error = self.blocks.missing_then(self.clause);
            return Err(error.expect("a THEN is due"));
        }
        if let Some(name) = clause.label() {
            return self.label(name);
        }
        if let (Some(id), Some(second)) = (first.symbol(), self.reader.peek_nth(1)) {
            match second.kind() {
                TokenKind::Operator(Operator::Equal) => return self.assignment(first, id, None),
                TokenKind::Assignment(op) => return self.assignment(first, id, Some(op)),
                // lex.clauses.kinds
                TokenKind::Operator(Operator::StrictEqual) => {
                    return Err(self.error(errors::E35_1, [b"==".to_vec()]));
                }
                _ => {}
            }
        }
        if self.message()? {
            return Ok(());
        }
        // A keyword holds no period, and its id is one of the table's.
        match first.symbol() {
            Some(id) if id.index() < self.parser.symbols().base_len() => self.keyword(id),
            _ => self.command(),
        }
    }

    /// Reads the instruction that starts with the symbol `id`, or a command when it is no
    /// keyword of one (instr.index.keywords, instr.index.parts).
    fn keyword(&mut self, id: SymbolId) -> Result<(), ParseError> {
        let read = match id {
            keywords::ADDRESS => Self::address,
            keywords::ARG => Self::arg,
            keywords::CALL => Self::call,
            keywords::CATCH => Self::catch,
            keywords::DO => Self::do_,
            keywords::DROP => Self::drop,
            keywords::ELSE => return self.else_(),
            keywords::END => Self::end,
            keywords::EXIT => Self::exit,
            keywords::EXPOSE => Self::expose,
            keywords::FINALLY => return self.finally(),
            keywords::FORWARD => Self::forward,
            keywords::GUARD => Self::guard,
            keywords::IF => Self::if_,
            keywords::INTERPRET => Self::interpret,
            keywords::ITERATE => Self::iterate,
            keywords::LEAVE => Self::leave,
            keywords::LOOP => Self::loop_,
            keywords::NOP => Self::nop,
            keywords::NUMERIC => Self::numeric,
            keywords::OPTIONS => Self::options,
            keywords::OTHERWISE => return self.otherwise(),
            keywords::PARSE => Self::parse,
            keywords::PROCEDURE => Self::procedure,
            keywords::PULL => Self::pull,
            keywords::PUSH => Self::push,
            keywords::QUEUE => Self::queue,
            keywords::RAISE => Self::raise,
            keywords::REPLY => Self::reply,
            keywords::RETURN => Self::return_,
            keywords::SAY => Self::say,
            keywords::SELECT => Self::select,
            keywords::SIGNAL => Self::signal,
            keywords::THEN => return self.then(),
            keywords::THROW => Self::throw,
            keywords::TRACE => Self::trace,
            keywords::USE => Self::use_,
            keywords::WHEN => Self::when,
            _ => return self.command(),
        };
        self.reader.next_token();
        read(self)
    }

    // What the functions for the instructions share.

    /// The error `message` in the clause that is read.
    fn error<const N: usize>(&self, message: Msg<N>, values: [Vec<u8>; N]) -> ParseError {
        ParseError::raise(message, self.clause, values)
    }

    /// The error `message`, which shows the token that comes next, or `;` at the end of the
    /// clause.
    fn unexpected(&self, message: Msg<1>) -> ParseError {
        let found = self.parser.shown(self.reader, self.reader.peek());
        self.error(message, [found])
    }

    /// Checks that the clause ends here, with `message` for a token that comes next.
    fn end_of_clause(&self, message: Msg<1>) -> Result<(), ParseError> {
        match self.reader.peek() {
            None => Ok(()),
            Some(_) => Err(self.unexpected(message)),
        }
    }

    /// The symbol that comes next, or `None` when something else does.
    fn next_symbol(&self) -> Option<SymbolId> {
        self.reader.peek().and_then(Token::symbol)
    }

    /// Passes the next token when it is the symbol `keyword`, and answers whether it was.
    fn pass(&mut self, keyword: SymbolId) -> bool {
        let is_next = self.next_is(keyword);
        if is_next {
            self.reader.next_token();
        }
        is_next
    }

    fn next_is(&self, keyword: SymbolId) -> bool {
        self.reader
            .peek()
            .is_some_and(|next| next.is_symbol(keyword))
    }

    /// The kind of the token that comes next.
    fn next_kind(&self) -> Option<TokenKind> {
        self.reader.peek().map(Token::kind)
    }

    /// Passes a symbol, or fails with `missing` when something else comes next.
    fn symbol(&mut self, missing: Msg<0>) -> Result<&'t Token, ParseError> {
        match self.reader.peek() {
            Some(token) if token.symbol().is_some() => {
                self.reader.next_token();
                Ok(token)
            }
            _ => Err(self.error(missing, [])),
        }
    }

    /// Passes a symbol that names a variable, with the errors of
    /// [`ExprParser::check_variable`] for one that doesn't.
    fn variable(&mut self, missing: Msg<0>) -> Result<SymbolId, ParseError> {
        let token = self.symbol(missing)?;
        self.parser.check_variable(self.reader, token)?;
        Ok(id_of(token))
    }

    /// Whether `token` is a constant symbol other than a period: a number, or a word that
    /// starts like one, such as `1x` and `.1e`.
    fn is_like_number(&self, token: &Token) -> bool {
        token.kind() == TokenKind::Symbol(SymbolKind::Constant)
            && token
                .symbol()
                .is_some_and(|id| self.parser.symbols().name(id) != ".")
    }

    /// The bytes of a symbol in upper case, as the tree holds a name.
    fn name(&self, id: SymbolId) -> Box<[u8]> {
        self.parser.symbols().name(id).as_bytes().into()
    }

    /// The characters of a name: those of a symbol in upper case, and those of a string as
    /// they are.
    fn name_of(&self, token: &Token) -> Box<[u8]> {
        match (token.symbol(), self.reader.value(token)) {
            (Some(id), _) => self.name(id),
            (None, Some(value)) => value.into(),
            (None, None) => unreachable!("a name is a symbol or a string"),
        }
    }

    /// An instruction that is the whole clause.
    fn whole(&self, kind: InstructionKind) -> Instruction {
        Instruction {
            kind,
            clause_span: self.reader.clause().range(),
        }
    }

    /// Adds an instruction that is the whole clause and no part of another one.
    fn add(&mut self, kind: InstructionKind) -> Result<(), ParseError> {
        let instruction = self.whole(kind);
        self.blocks.instruction(instruction).map(|_| ())
    }

    /// Notes that the body needs `level` of the language, when that is collected.
    fn needs(&mut self, level: LanguageLevel) {
        if let Some(required) = self.parser.required_level() {
            required.raise(level);
        }
    }

    /// Passes the keyword that the clause starts with and ends the clause there, so that
    /// what follows is a clause of its own (lex.clauses.implied).
    fn keyword_alone(&mut self, kind: InstructionKind) -> Instruction {
        let keyword = self.reader.next_token().expect("the keyword is next");
        self.reader
            .end_clause(self.reader.position(), keyword.end());
        Instruction {
            kind,
            clause_span: keyword.range(),
        }
    }
}

/// Whether an instruction of this kind is a keyword that ends its own clause
/// (lex.clauses.implied).
fn stands_alone(kind: &InstructionKind) -> bool {
    matches!(
        kind,
        InstructionKind::Then
            | InstructionKind::Else { .. }
            | InstructionKind::Otherwise
            | InstructionKind::Finally { .. }
    )
}

/// The id of a token that is a symbol.
fn id_of(token: &Token) -> SymbolId {
    token.symbol().expect("the token is a symbol")
}
