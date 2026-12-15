//! The instruction grammar: one clause in, one instruction out.

use std::ops::Range;

use correxxt_inventory::errors::{
    E8_1, E9_1, E18_1, E18_2, E19_2, E19_3, E19_4, E20_901, E20_902, E20_905, E20_906, E20_907,
    E20_908, E20_909, E20_911, E20_912, E20_914, E20_915, E20_918, E20_922, E20_927, E20_931,
    E20_936, E20_937, E21_901, E21_903, E21_904, E21_905, E21_906, E21_907, E21_908, E21_909,
    E21_911, E24_1, E25_1, E25_2, E25_3, E25_4, E25_11, E25_15, E25_17, E25_905, E25_906, E25_907,
    E25_908, E25_909, E25_911, E25_912, E25_913, E25_914, E25_915, E25_916, E25_917, E25_918,
    E25_919, E25_921, E25_922, E25_923, E25_929, E25_939, E25_940, E25_941, E26_7, E31_2, E31_3,
    E35_1, E35_912, E35_913, E35_915, E35_916, E35_917, E35_918, E35_922, E35_923, E35_924,
    E35_925, E35_926, E35_927, E35_928, E35_929, E35_930, E35_932, E35_933, E35_937, E35_938,
    E35_939, E46_1, E46_901, E46_902, E46_903, E47_1, E49_2, E89_1, E99_907, E99_908, E99_910,
    E99_912, E99_913, E99_915, E99_923, E99_924, E99_930, E99_948, E99_950, Msg,
};

use crate::RequiredLanguageLevel;
use crate::ast::{
    Call, Catch, CatchCode, CatchCondition, ConditionTrap, Forward, Guard, Instruction,
    InstructionKind, NumericSetting, ParseSource, Raise, RaiseResult, Signal, Tail, Trace, Use,
    UseTarget, VariableRef, compound_parts,
};
use crate::block::{Block, EnclosingSelect};
use crate::clause::{Clause, ClauseCursor, PendingThen, Remainder};
use crate::convert::{check_trace_setting, whole_number};
use crate::expr::{
    Terminators, display_value, need_variable, parse_arg_list, parse_case_when_list,
    parse_constant_expression, parse_expr, parse_expression, parse_logical, parse_message_term,
    parse_paren_expression, parse_variable_or_message_term, push_binary, symbol_kind,
};
use crate::exprs::{ExprId, NodeKind};
use crate::source::SourceKind;
use crate::token::{
    Operator, ParseCtx, ParseError, SymbolClass, SymbolId, Tag, Token, TokenCursor, TokenKind,
};

mod address;
mod loops;
mod parse;

// Positions in the `INSTRUCTIONS` table, which `KeywordSet::index_of`
// returns. An entry's position is its meaning, so these are indices and not
// spellings, and `tests::keyword_indices_still_name_their_own_spellings` pins
// every one against the table.
const KW_ADDRESS: usize = 0;
const KW_ARG: usize = 1;
const KW_CALL: usize = 2;
const KW_DO: usize = 3;
const KW_DROP: usize = 4;
const KW_ELSE: usize = 5;
const KW_END: usize = 6;
const KW_EXIT: usize = 7;
const KW_EXPOSE: usize = 8;
const KW_FORWARD: usize = 9;
const KW_GUARD: usize = 10;
const KW_IF: usize = 11;
const KW_INTERPRET: usize = 12;
const KW_ITERATE: usize = 13;
const KW_LEAVE: usize = 14;
const KW_LOOP: usize = 15;
const KW_NOP: usize = 16;
const KW_NUMERIC: usize = 17;
const KW_OPTIONS: usize = 18;
const KW_OTHERWISE: usize = 19;
const KW_PARSE: usize = 20;
const KW_PROCEDURE: usize = 21;
const KW_PULL: usize = 22;
const KW_PUSH: usize = 23;
const KW_QUEUE: usize = 24;
const KW_RAISE: usize = 25;
const KW_REPLY: usize = 26;
const KW_RETURN: usize = 27;
const KW_SAY: usize = 28;
const KW_SELECT: usize = 29;
const KW_SIGNAL: usize = 30;
const KW_THEN: usize = 31;
const KW_TRACE: usize = 32;
const KW_USE: usize = 33;
const KW_WHEN: usize = 34;
const KW_CATCH: usize = 35;
const KW_FINALLY: usize = 36;
const KW_THROW: usize = 37;

// Positions in the `CONDITIONS` table. `CALL ON` accepts a strict subset of
// what `SIGNAL ON` does, so both lists are spelled out at their use sites.
const COND_ANY: usize = 0;
const COND_ERROR: usize = 1;
const COND_FAILURE: usize = 2;
const COND_HALT: usize = 3;
const COND_LOSTDIGITS: usize = 4;
const COND_NOMETHOD: usize = 5;
const COND_NOSTRING: usize = 6;
const COND_NOTREADY: usize = 7;
const COND_NOVALUE: usize = 8;
const COND_PROPAGATE: usize = 9;
const COND_SYNTAX: usize = 10;
const COND_USER: usize = 11;

// Positions in the `PARSE_OPTIONS` table. `VALUE`, `ARG` and `PULL` appear in
// `SUB_KEYWORDS` as well, at different indices and meaning different things,
// which is why the two tables are separate and never conflated.
const POPT_ARG: usize = 0;
const POPT_CASELESS: usize = 1;
const POPT_LINEIN: usize = 2;
const POPT_LOWER: usize = 3;
const POPT_PULL: usize = 4;
const POPT_SOURCE: usize = 5;
const POPT_UPPER: usize = 6;
const POPT_VALUE: usize = 7;
const POPT_VAR: usize = 8;
const POPT_VERSION: usize = 9;

/// The errors in which RAISE and THROW differ while their operands parse.
struct RaiseCodes {
    no_condition: Msg<0>,
    unknown_condition: Msg<1>,
    unknown_option: Msg<1>,
    no_description: Msg<0>,
    no_additional: Msg<0>,
    /// Whether RETURN and EXIT are options.
    result: bool,
}

const RAISE_CODES: RaiseCodes = RaiseCodes {
    no_condition: E20_914,
    unknown_condition: E25_906,
    unknown_option: E25_907,
    no_description: E35_922,
    no_additional: E35_923,
    result: true,
};

const THROW_CODES: RaiseCodes = RaiseCodes {
    no_condition: E20_937,
    unknown_condition: E25_940,
    unknown_option: E25_941,
    no_description: E35_938,
    no_additional: E35_939,
    result: false,
};

// Positions in the `SUB_KEYWORDS` table, pinned the same way by
// `tests::keyword_indices_still_name_their_own_spellings`.
const SUB_ADDITIONAL: usize = 0;
const SUB_APPEND: usize = 1;
const SUB_ARG: usize = 2;
const SUB_ARGUMENTS: usize = 3;
const SUB_ARRAY: usize = 4;
const SUB_BY: usize = 5;
const SUB_CASE: usize = 6;
const SUB_CLASS: usize = 7;
const SUB_CONTINUE: usize = 8;
const SUB_COUNTER: usize = 9;
const SUB_DESCRIPTION: usize = 10;
const SUB_DIGITS: usize = 11;
const SUB_ENGINEERING: usize = 12;
const SUB_ERROR: usize = 13;
const SUB_EXIT: usize = 14;
const SUB_EXPOSE: usize = 15;
const SUB_FOR: usize = 17;
const SUB_FOREVER: usize = 18;
const SUB_FORM: usize = 19;
const SUB_FUZZ: usize = 20;
const SUB_INDEX: usize = 21;
const SUB_INPUT: usize = 23;
const SUB_ITEM: usize = 24;
const SUB_LABEL: usize = 25;
const SUB_LOCAL: usize = 26;
const SUB_MESSAGE: usize = 27;
const SUB_NAME: usize = 28;
const SUB_NORMAL: usize = 30;
const SUB_OFF: usize = 31;
const SUB_ON: usize = 32;
const SUB_OUTPUT: usize = 33;
const SUB_OVER: usize = 34;
const SUB_REPLACE: usize = 35;
const SUB_RETURN: usize = 36;
const SUB_SCIENTIFIC: usize = 37;
const SUB_STEM: usize = 38;
const SUB_STREAM: usize = 39;
const SUB_STRICT: usize = 40;
const SUB_TO: usize = 42;
const SUB_UNTIL: usize = 44;
const SUB_USING: usize = 45;
const SUB_VALUE: usize = 46;
const SUB_WHEN: usize = 47;
const SUB_WHILE: usize = 48;
const SUB_WITH: usize = 49;

/// The missing-`THEN` error, which names the instruction that wanted it:
/// 18.1 for an `IF` and 18.2 for a `WHEN`.
pub(crate) fn missing_then(which: PendingThen) -> Msg<1> {
    match which {
        PendingThen::If => E18_1,
        PendingThen::When => E18_2,
    }
}

/// Parses the clause the cursor is sitting on, advancing it.
pub(crate) fn parse_instruction(
    ctx: &ParseCtx,
    cursor: &mut ClauseCursor,
    block: &mut Block,
) -> Result<Instruction, ParseError> {
    let clause = cursor
        .peek()
        .expect("parse_instruction on an exhausted cursor")
        .clone();
    let mut parser = Inst::new(ctx, clause);

    // Block translation looks for the THEN itself, before instruction parsing
    // sees the clause at all, so this test comes ahead of the label and
    // assignment tests rather than inside the keyword dispatch: measured, `if 1
    // = 1` followed by `then = 7` is an error rather than an assignment.
    if let Some((which, byte)) = cursor.take_expected_then() {
        // A label clause is excluded, which is the one place this differs from
        // a plain reading of the clause. There the label is still one clause
        // with whatever follows the colon, so a label spelled THEN becomes the
        // THEN and the leftover `:` then fails with 35.1. The colon is already
        // split off here, leaving nothing that can fail, so the missing-THEN
        // error fires instead. Both reject `if 1 = 1` followed by `then: nop`,
        // with 35.1 for both the IF and the WHEN spelling, and only the number
        // differs.
        if parser.clause.label.is_some() || parser.first_keyword() != Some(KW_THEN) {
            // Reported against THIS clause, the offending one, naming the IF's
            // line: measured, `nop` / `if 1 = 1` / blank / blank / `nop`
            // reports 18.1 at line 5, naming line 2 as the IF's.
            return Err(parser.then_expected(which, byte));
        }
        let end_at = parser.keyword_end();
        parser.next_real();
        return Ok(parser.finish_split(
            cursor,
            InstructionKind::Then,
            end_at,
            Remainder::Instruction,
        ));
    }

    parser.dispatch(cursor, block)
}

/// One clause's parse in progress.
struct Inst<'a> {
    ctx: &'a ParseCtx<'a>,
    /// Position inside `clause.tokens`.
    cursor: TokenCursor,
    clause: Clause,
    /// The byte offset every error is reported against.
    clause_byte: usize,
}

impl<'a> Inst<'a> {
    fn new(ctx: &'a ParseCtx<'a>, clause: Clause) -> Self {
        let clause_byte = ctx
            .tokens
            .get(clause.tokens.start)
            .map_or(clause.span.start, |token| token.span.start);
        Inst {
            ctx,
            cursor: TokenCursor::new(clause.tokens.clone()),
            clause,
            clause_byte,
        }
    }

    /// `msg` reported against this clause, with `inserts` for its `&1`,
    /// `&2`, ...
    #[cold]
    #[inline(never)]
    fn error<const N: usize>(&self, msg: Msg<N>, inserts: [Vec<u8>; N]) -> ParseError {
        ParseError::raise(msg, self.clause_byte, inserts)
    }

    /// `msg` naming `token` as it is displayed, `None` being the end of the
    /// clause.
    #[cold]
    #[inline(never)]
    fn found(&self, msg: Msg<1>, token: Option<&Token>) -> ParseError {
        self.error(msg, [display_value(self.ctx, token)])
    }

    /// The missing-`THEN` error for the `IF` or `WHEN` whose clause starts at
    /// `byte`, naming its line.
    #[cold]
    #[inline(never)]
    fn then_expected(&self, which: PendingThen, byte: usize) -> ParseError {
        let line = self.ctx.source.message_line(self.ctx.source.line_of(byte));
        self.error(missing_then(which), [line.to_string().into_bytes()])
    }

    /// For a `switch` over `what` with no case left for `token`.
    #[cold]
    #[inline(never)]
    fn unreachable_switch(&self, what: &str, token: Option<&Token>) -> ParseError {
        self.error(
            E49_2,
            [what.as_bytes().to_vec(), display_value(self.ctx, token)],
        )
    }

    /// 24.1 for a `TRACE` setting `check_trace_setting` refused, naming its
    /// first letter that is not `?` (the rejected-option position).
    #[cold]
    #[inline(never)]
    fn bad_trace_setting(&self, value: &[u8]) -> ParseError {
        let bad = value.iter().copied().find(|&byte| byte != b'?');
        self.error(E24_1, [bad.into_iter().collect()])
    }

    /// Index of the next token that is not a blank, without consuming.
    fn peek_real_index(&self) -> Option<usize> {
        self.cursor.peek_real(self.ctx.tokens)
    }

    /// [`Self::next_real`] without consuming.
    fn peek_real(&self) -> Option<&'a Token> {
        self.peek_real_index().map(|i| &self.ctx.tokens[i])
    }

    /// Index of the `n`th token that is not a blank, counting the next one as
    /// zero, without consuming.
    fn nth_real_index(&self, n: usize) -> Option<usize> {
        let mut i = self.cursor.peek()?;
        let mut seen = 0;
        loop {
            while i < self.clause.tokens.end && self.ctx.tokens[i].kind.tag() == Tag::Blank {
                i += 1;
            }
            if i >= self.clause.tokens.end {
                return None;
            }
            if seen == n {
                return Some(i);
            }
            seen += 1;
            i += 1;
        }
    }

    fn nth_real(&self, n: usize) -> Option<&'a Token> {
        self.nth_real_index(n).map(|i| &self.ctx.tokens[i])
    }

    /// The next token that is not a blank, consumed.
    fn next_real(&mut self) -> Option<&'a Token> {
        let i = self.cursor.advance_real(self.ctx.tokens)?;
        Some(&self.ctx.tokens[i])
    }

    /// The next-token read without consuming: the very next token, blank or
    /// not, and only if it is inside this clause.
    fn peek_token(&self, ahead: usize) -> Option<&'a Token> {
        let i = self.cursor.position() + ahead;
        (i < self.clause.tokens.end).then(|| &self.ctx.tokens[i])
    }

    /// Steps the cursor to token index `to`.
    fn seek(&mut self, to: usize) {
        while self.cursor.position() < to {
            self.cursor.advance();
        }
    }

    /// A second cursor over the same clause, at the same position.
    fn trial(&self) -> TokenCursor {
        self.trial_from(self.cursor.position())
    }

    /// A second cursor over the same clause, positioned at token `at`.
    fn trial_from(&self, at: usize) -> TokenCursor {
        let mut trial = TokenCursor::new(self.clause.tokens.clone());
        while trial.position() < at {
            trial.advance();
        }
        trial
    }

    fn at_end(&self) -> bool {
        self.peek_real_index().is_none()
    }

    /// Nothing may follow, and `msg` names what does.
    fn required_end(&self, msg: Msg<1>) -> Result<(), ParseError> {
        match self.peek_real() {
            None => Ok(()),
            Some(token) => Err(self.found(msg, Some(token))),
        }
    }

    /// The instruction-keyword index of the clause's next real token.
    fn first_keyword(&self) -> Option<usize> {
        match &self.peek_real()?.kind {
            TokenKind::Symbol { id, .. } => self.ctx.keywords.instructions.index_of(*id),
            _ => None,
        }
    }

    /// The end byte of the keyword token the cursor is sitting on.
    fn keyword_end(&self) -> usize {
        self.peek_real()
            .expect("a keyword token selected this arm")
            .span
            .end
    }

    // ---- expression grammar, on this clause's cursor ----

    fn expr(&mut self, term: Terminators, missing: Msg<0>) -> Result<ExprId, ParseError> {
        parse_expr(self.ctx, &mut self.cursor, term, missing)
    }

    fn opt_expr(&mut self, term: Terminators) -> Result<Option<ExprId>, ParseError> {
        parse_expression(self.ctx, &mut self.cursor, term)
    }

    fn logical(&mut self, term: Terminators, missing: Msg<0>) -> Result<ExprId, ParseError> {
        parse_logical(self.ctx, &mut self.cursor, term, missing)
    }

    // ---- finishing a clause ----

    /// The byte an `IF`'s or `WHEN`'s clause span ends at.
    fn condition_end(&self) -> usize {
        let terminator = self.peek_real_index().unwrap_or(self.clause.tokens.end);
        self.ctx
            .tokens
            .get(terminator)
            .map_or(self.clause.span.end, |token| token.span.start)
    }

    /// Consumes the clause whole and builds the instruction.
    fn finish(self, cursor: &mut ClauseCursor, kind: InstructionKind) -> Instruction {
        let clause = cursor.next_clause().expect("the clause being parsed");
        Instruction {
            kind,
            clause_span: clause.span,
        }
    }

    /// Consumes the clause with its span end moved to `end_at`, re-presenting
    /// whatever the cursor has not reached as the next clause.
    fn finish_split(
        self,
        cursor: &mut ClauseCursor,
        kind: InstructionKind,
        end_at: usize,
        remainder: Remainder,
    ) -> Instruction {
        let clause = match self.peek_real_index() {
            Some(at) => cursor.split_before(self.ctx, at, end_at, remainder),
            None => {
                let mut clause = cursor.next_clause().expect("the clause being parsed");
                clause.span.end = end_at;
                clause
            }
        };
        Instruction {
            kind,
            clause_span: clause.span,
        }
    }

    // ---- dispatch ----

    /// The order instruction parsing tries: label, assignment, message term,
    /// keyword, command.
    fn dispatch(
        mut self,
        cursor: &mut ClauseCursor,
        block: &mut Block,
    ) -> Result<Instruction, ParseError> {
        if let Some(label) = self.clause.label.clone() {
            let kind = self.label(label)?;
            return Ok(self.finish(cursor, kind));
        }
        if let Some(kind) = self.assignment()? {
            return Ok(self.finish(cursor, kind));
        }
        if let Some(kind) = self.message()? {
            return Ok(self.finish(cursor, kind));
        }
        match self.first_keyword() {
            Some(index) => self.keyword(cursor, index, block),
            // Not a keyword, so the whole clause is a command.
            None => self.command(cursor),
        }
    }

    fn label(&self, label: Range<usize>) -> Result<InstructionKind, ParseError> {
        if self.ctx.source.kind() == SourceKind::Interpret {
            return Err(self.found(E47_1, Some(&self.ctx.tokens[label.start])));
        }
        // A label may be a literal too, `"here": nop`. Both spellings reach
        // the label table through the token's value, which is why the name is
        // bytes rather than a `SymbolId`: a literal was never seen as a symbol,
        // so it is not in the read-only symbol table.
        let name = match &self.ctx.tokens[label.start].kind {
            TokenKind::Symbol { id, .. } => Box::from(self.ctx.symbols.name(*id).as_bytes()),
            TokenKind::Literal { value } => value.clone(),
            other => panic!("a label token is a symbol or a literal, not {other:?}"),
        };
        Ok(InstructionKind::Label { name })
    }

    /// The `symbol = expr` and `symbol (op)= expr` forms.
    fn assignment(&mut self) -> Result<Option<InstructionKind>, ParseError> {
        let Some(first) = self.peek_token(0) else {
            return Ok(None);
        };
        let TokenKind::Symbol { id, class } = first.kind else {
            return Ok(None);
        };
        let target_span = first.span.clone();
        let Some(second) = self.peek_token(1) else {
            return Ok(None);
        };
        let op = match &second.kind {
            // `symbol == expr` is not an assignment and not an expression
            // either: it is rejected outright.
            TokenKind::Operator(Operator::StrictEqual) => {
                return Err(self.found(E35_1, Some(second)));
            }
            TokenKind::Operator(Operator::Equal) => None,
            TokenKind::Assignment(op) => Some(*op),
            _ => return Ok(None),
        };
        need_variable(self.ctx, id, class, self.clause_byte)?;
        self.seek(self.cursor.position() + 2);
        // `a += b` is expanded into `a = a + b` at parse time, building the
        // binary node itself, so there is one instruction form and not two.
        // The target is a leaf of its own slot; the read of `a` is a second
        // leaf, pushed before the value because it is evaluated before it.
        let target = self.ctx.push(symbol_kind(id, class), target_span.clone());
        let read = op.map(|op| (op, self.ctx.push(symbol_kind(id, class), target_span)));
        let value = self.expr(Terminators::EOC, E35_918)?;
        let value = match read {
            None => value,
            Some((op, read)) => push_binary(self.ctx, op, read, value),
        };
        Ok(Some(InstructionKind::Assignment { target, value }))
    }

    /// The four message-term forms.
    fn message(&mut self) -> Result<Option<InstructionKind>, ParseError> {
        let mut trial = self.trial();
        // Taken before the trial, which adopts no node pushed before it.
        let mark = self.ctx.exprs.borrow().mark();
        let Some(term) = parse_message_term(self.ctx, &mut trial)? else {
            return Ok(None);
        };
        // A term came back, so the trial's position is the real one.
        self.cursor = trial;
        let second = self.peek_token(0);
        let op = match second.map(|token| &token.kind) {
            // The whole clause was the message send.
            None => {
                return Ok(Some(InstructionKind::Message { term, value: None }));
            }
            Some(TokenKind::Operator(Operator::StrictEqual)) => {
                return Err(self.found(E35_1, second));
            }
            Some(TokenKind::Operator(Operator::Equal)) => None,
            Some(TokenKind::Assignment(op)) => Some(*op),
            // Anything else means this was not a message instruction after all,
            // so the clause goes back to keyword processing with its position
            // reset, by falling through to the first token, and the term's
            // nodes are dropped with it.
            _ => {
                self.cursor = TokenCursor::new(self.clause.tokens.clone());
                self.ctx.exprs.borrow_mut().rewind(mark);
                return Ok(None);
            }
        };
        self.cursor.advance();
        // A copy of the message term is the left operand and the original is
        // turned into the assignment. The copy is pushed before the value,
        // because it is evaluated before it.
        let read = op.map(|op| (op, self.ctx.exprs.borrow_mut().copy(term)));
        // A missing value names the `=` or assignment operator.
        let Some(value) = self.opt_expr(Terminators::EOC)? else {
            return Err(self.found(E35_1, second));
        };
        let value = match read {
            None => value,
            Some((op, read)) => push_binary(self.ctx, op, read, value),
        };
        Ok(Some(InstructionKind::Message {
            term,
            value: Some(value),
        }))
    }

    /// The fallback, and not an exotic one. A bare `"echo hi"` clause is a
    /// command dispatched through the current `ADDRESS`.
    fn command(mut self, cursor: &mut ClauseCursor) -> Result<Instruction, ParseError> {
        let expression = self.opt_expr(Terminators::EOC)?;
        Ok(self.finish(cursor, InstructionKind::Command { expression }))
    }

    /// The keyword instructions.
    fn keyword(
        mut self,
        cursor: &mut ClauseCursor,
        index: usize,
        block: &mut Block,
    ) -> Result<Instruction, ParseError> {
        let keyword_end = self.keyword_end();
        match index {
            KW_NOP => {
                self.next_real();
                // Nothing may follow.
                self.required_end(E21_901)?;
                Ok(self.finish(cursor, InstructionKind::Nop))
            }
            KW_IF => {
                self.next_real();
                self.if_instruction(cursor, PendingThen::If, block)
            }
            KW_WHEN => {
                self.next_real();
                self.if_instruction(cursor, PendingThen::When, block)
            }
            // `ELSE`, `OTHERWISE` and `FINALLY` parse nothing at all. Each
            // takes its location from the keyword token and lets block
            // translation trim whatever shares the line.
            KW_ELSE => {
                self.next_real();
                Ok(self.finish_split(
                    cursor,
                    InstructionKind::Else { then_exit: None },
                    keyword_end,
                    Remainder::Instruction,
                ))
            }
            KW_OTHERWISE => {
                self.next_real();
                Ok(self.finish_split(
                    cursor,
                    InstructionKind::Otherwise,
                    keyword_end,
                    Remainder::Instruction,
                ))
            }
            KW_FINALLY => {
                self.next_real();
                self.ctx.note_level(RequiredLanguageLevel::V6_07);
                Ok(self.finish_split(
                    cursor,
                    InstructionKind::Finally { block: None },
                    keyword_end,
                    Remainder::Instruction,
                ))
            }
            KW_CATCH => {
                self.next_real();
                let catch = self.catch()?;
                self.ctx.note_level(RequiredLanguageLevel::V6_07);
                Ok(self.finish(cursor, InstructionKind::Catch(Box::new(catch))))
            }
            KW_END => {
                self.next_real();
                let name = self.end_name()?;
                Ok(self.finish(cursor, InstructionKind::End { name, closes: None }))
            }
            // `createLoop(false)` and `createLoop(true)`. Bare `DO` is a
            // block and bare `LOOP` is `LOOP FOREVER`, which is the only
            // difference between the two keywords.
            KW_DO => {
                self.next_real();
                let body = self.create_loop(false)?;
                Ok(self.finish(cursor, InstructionKind::Do(Box::new(body))))
            }
            KW_LOOP => {
                self.next_real();
                let body = self.create_loop(true)?;
                Ok(self.finish(cursor, InstructionKind::Loop(Box::new(body))))
            }
            // `SAY`, `PUSH` and `QUEUE` are the same two lines: an optional
            // expression to the end of the clause. PUSH and QUEUE share one
            // instruction class and differ only in the instruction type, which
            // is why they are separate variants here.
            KW_SAY => {
                self.next_real();
                let expression = self.opt_expr(Terminators::EOC)?;
                Ok(self.finish(cursor, InstructionKind::Say { expression }))
            }
            KW_PUSH => {
                self.next_real();
                let expression = self.opt_expr(Terminators::EOC)?;
                Ok(self.finish(cursor, InstructionKind::Push { expression }))
            }
            KW_QUEUE => {
                self.next_real();
                let expression = self.opt_expr(Terminators::EOC)?;
                Ok(self.finish(cursor, InstructionKind::Queue { expression }))
            }
            KW_DROP => {
                self.next_real();
                let variables = self.variable_list(E20_901)?;
                Ok(self.finish(cursor, InstructionKind::Drop { variables }))
            }
            KW_EXPOSE => {
                self.next_real();
                // This is rejected inside INTERPRET, which happens at run time,
                // because `rexxc` never parses the string: `interpret "expose
                // a"` is rc 157, Error 99.908.
                if self.ctx.source.kind() == SourceKind::Interpret {
                    return Err(self.error(E99_908, []));
                }
                // Nothing may precede an EXPOSE, not even a label, because a
                // label would give SIGNAL or CALL a target that skips it. Not
                // method-specific, which was measured rather than assumed: `nop`
                // / `expose a` in the MAIN program is
                // 99.907 too.
                if !block.at_body_start() {
                    return Err(self.error(E99_907, []));
                }
                let variables = self.variable_list(E20_902)?;
                for name in &variables {
                    // Only the direct spelling is exposed for the GUARD check.
                    // Measured: `expose (a)` / `guard on when a` is 99.913.
                    if let VariableRef::Direct(id) = name {
                        block.expose(Box::from(self.ctx.symbols.name(*id).as_bytes()));
                    }
                }
                Ok(self.finish(cursor, InstructionKind::Expose { variables }))
            }
            // `PARSE`, `ARG` and `PULL`. The short forms have no options and no
            // source keyword, and both imply UPPER.
            KW_PARSE => {
                self.next_real();
                let body = self.parse_instruction_body(None)?;
                Ok(self.finish(cursor, InstructionKind::Parse(Box::new(body))))
            }
            KW_ARG => {
                self.next_real();
                let body = self.parse_instruction_body(Some(ParseSource::Arg))?;
                Ok(self.finish(cursor, InstructionKind::Arg(Box::new(body))))
            }
            KW_PULL => {
                self.next_real();
                let body = self.parse_instruction_body(Some(ParseSource::Pull))?;
                Ok(self.finish(cursor, InstructionKind::Pull(Box::new(body))))
            }
            // The four instructions that are an optional expression and
            // nothing else, plus the two that require one.
            KW_RETURN => {
                self.next_real();
                let expression = self.opt_expr(Terminators::EOC)?;
                Ok(self.finish(cursor, InstructionKind::Return { expression }))
            }
            KW_EXIT => {
                self.next_real();
                let expression = self.opt_expr(Terminators::EOC)?;
                Ok(self.finish(cursor, InstructionKind::Exit { expression }))
            }
            KW_REPLY => {
                self.next_real();
                // Measured at run time: `interpret "reply 1"` is Error 99.924.
                if self.ctx.source.kind() == SourceKind::Interpret {
                    return Err(self.error(E99_924, []));
                }
                let expression = self.opt_expr(Terminators::EOC)?;
                Ok(self.finish(cursor, InstructionKind::Reply { expression }))
            }
            KW_INTERPRET => {
                self.next_real();
                // Measured as 35.912.
                let expression = self.expr(Terminators::EOC, E35_912)?;
                Ok(self.finish(cursor, InstructionKind::Interpret { expression }))
            }
            KW_OPTIONS => {
                self.next_real();
                // Measured as 35.913.
                let expression = self.expr(Terminators::EOC, E35_913)?;
                Ok(self.finish(cursor, InstructionKind::Options { expression }))
            }
            KW_PROCEDURE => {
                self.next_real();
                // Only `EXPOSE` may follow, and the same error covers a
                // non-symbol because both are 25.17. Measured: `procedure foo`
                // is rc 231, Error 25.17.
                let variables = match self.peek_real() {
                    None => Vec::new(),
                    Some(token) => {
                        if self.sub_keyword(token) != Some(SUB_EXPOSE) {
                            return Err(self.found(E25_17, Some(token)));
                        }
                        self.next_real();
                        self.variable_list(E20_902)?
                    }
                };
                Ok(self.finish(cursor, InstructionKind::Procedure { variables }))
            }
            KW_GUARD => {
                self.next_real();
                let guard = self.guard(block)?;
                Ok(self.finish(cursor, InstructionKind::Guard(Box::new(guard))))
            }
            KW_FORWARD => {
                self.next_real();
                let forward = self.forward()?;
                Ok(self.finish(cursor, InstructionKind::Forward(Box::new(forward))))
            }
            KW_RAISE => {
                self.next_real();
                let raise = self.raise(&RAISE_CODES, block)?;
                Ok(self.finish(cursor, InstructionKind::Raise(Box::new(raise))))
            }
            KW_THROW => {
                self.next_real();
                let throw = self.raise(&THROW_CODES, block)?;
                self.ctx.note_level(RequiredLanguageLevel::V6_07);
                Ok(self.finish(cursor, InstructionKind::Throw(Box::new(throw))))
            }
            KW_USE => {
                self.next_real();
                let use_ = self.use_instruction(block)?;
                Ok(self.finish(cursor, InstructionKind::Use(Box::new(use_))))
            }
            KW_ADDRESS => {
                self.next_real();
                let address = self.address()?;
                Ok(self.finish(cursor, InstructionKind::Address(Box::new(address))))
            }
            KW_NUMERIC => {
                self.next_real();
                let (setting, expression) = self.numeric()?;
                Ok(self.finish(
                    cursor,
                    InstructionKind::Numeric {
                        setting,
                        expression,
                    },
                ))
            }
            KW_TRACE => {
                self.next_real();
                let trace = self.trace()?;
                Ok(self.finish(cursor, InstructionKind::Trace(trace)))
            }
            KW_CALL => {
                self.next_real();
                let call = self.call()?;
                Ok(self.finish(cursor, InstructionKind::Call(Box::new(call))))
            }
            KW_SIGNAL => {
                self.next_real();
                let signal = self.signal()?;
                Ok(self.finish(cursor, InstructionKind::Signal(Box::new(signal))))
            }
            KW_SELECT => {
                self.next_real();
                let kind = self.select()?;
                Ok(self.finish(cursor, kind))
            }
            // Both are built, and both parse bare: `leave` alone is rc 0 under
            // `rexxc` and Error 28.1 only at run time, because the interpreter
            // raises it. A parser that rejected it would diverge on every
            // program holding an unreachable LEAVE.
            KW_LEAVE => {
                self.next_real();
                let name = self.block_name(E20_907, E21_907)?;
                Ok(self.finish(cursor, InstructionKind::Leave { name }))
            }
            KW_ITERATE => {
                self.next_real();
                let name = self.block_name(E20_908, E21_908)?;
                Ok(self.finish(cursor, InstructionKind::Iterate { name }))
            }
            // A THEN that reaches the keyword dispatch is always misplaced,
            // because a real one is consumed above.
            KW_THEN => Err(self.error(E8_1, [])),
            // Unreachable: `index` came from the keyword table and every entry has an arm
            // above, which `tests::keyword_indices_still_name_their_own_spellings` pins.
            _ => Err(self.unreachable_switch("keyword", self.peek_real())),
        }
    }

    /// An optional block name.
    fn end_name(&mut self) -> Result<Option<SymbolId>, ParseError> {
        let Some(token) = self.next_real() else {
            return Ok(None);
        };
        let TokenKind::Symbol { id, .. } = token.kind else {
            return Err(self.error(E20_909, []));
        };
        self.required_end(E21_909)?;
        Ok(Some(id))
    }

    fn numeric(&mut self) -> Result<(NumericSetting, Option<ExprId>), ParseError> {
        // Measured as 20.905 for a bare `numeric` and for `numeric "x"`.
        let Some(token) = self.next_real() else {
            return Err(self.found(E20_905, None));
        };
        if token.kind.tag() != Tag::Symbol {
            return Err(self.found(E20_905, Some(token)));
        }
        match self.sub_keyword(token) {
            Some(SUB_DIGITS) => Ok((NumericSetting::Digits, self.opt_expr(Terminators::EOC)?)),
            Some(SUB_FUZZ) => Ok((NumericSetting::Fuzz, self.opt_expr(Terminators::EOC)?)),
            Some(SUB_FORM) => {
                let Some(index) = self.peek_real_index() else {
                    // `NUMERIC FORM` alone resets to the package default.
                    return Ok((NumericSetting::FormDefault, None));
                };
                let token = &self.ctx.tokens[index];
                if token.kind.tag() != Tag::Symbol {
                    // An implicit `NUMERIC FORM VALUE`, with the token left in
                    // place. Measured: `numeric form (e)` is rc 0.
                    return Ok((NumericSetting::FormValue, self.opt_expr(Terminators::EOC)?));
                }
                self.seek(index + 1);
                match self.sub_keyword(token) {
                    // Measured as 21.911 for `numeric form scientific x`.
                    Some(SUB_SCIENTIFIC) => {
                        self.required_end(E21_911)?;
                        Ok((NumericSetting::FormScientific, None))
                    }
                    Some(SUB_ENGINEERING) => {
                        self.required_end(E21_911)?;
                        Ok((NumericSetting::FormEngineering, None))
                    }
                    // 35.917.
                    Some(SUB_VALUE) => Ok((
                        NumericSetting::FormValue,
                        Some(self.expr(Terminators::EOC, E35_917)?),
                    )),
                    // Measured as 25.11 for `numeric form foo`.
                    _ => Err(self.found(E25_11, Some(token))),
                }
            }
            // Measured as 25.15 for `numeric foo`.
            _ => Err(self.found(E25_15, Some(token))),
        }
    }

    /// `TRACE`, in its four forms.
    fn trace(&mut self) -> Result<Trace, ParseError> {
        let Some(index) = self.peek_real_index() else {
            return Ok(Trace::Default);
        };
        let token = &self.ctx.tokens[index];
        match &token.kind {
            TokenKind::Symbol { .. } | TokenKind::Literal { .. } => {
                // `TRACE VALUE expr` is the one symbol that is not a setting.
                if self.sub_keyword(token) == Some(SUB_VALUE) {
                    self.seek(index + 1);
                    // Measured as 35.916.
                    return Ok(Trace::Value(self.expr(Terminators::EOC, E35_916)?));
                }
                self.seek(index + 1);
                let value = self.value_of(token);
                // Measured as 21.906 for `trace 5 x` and for `trace r x`.
                self.required_end(E21_906)?;
                match whole_number(&value, TRACE_DIGITS) {
                    Some(skip) => Ok(Trace::Skip(skip)),
                    None => {
                        check_trace_setting(&value).map_err(|()| self.bad_trace_setting(&value))?;
                        Ok(Trace::Setting(value))
                    }
                }
            }
            // `TRACE -n` and `TRACE +n`, the skip forms with a sign.
            TokenKind::Operator(op @ (Operator::Subtract | Operator::Plus)) => {
                let negate = *op == Operator::Subtract;
                self.seek(index + 1);
                // Measured: `trace -a` is rc 230, Error 26.7, so the number
                // test happens after the end-of-clause test.
                let Some(number) = self.next_real() else {
                    return Err(self.found(E35_1, None));
                };
                if !matches!(number.kind.tag(), Tag::Symbol | Tag::Literal) {
                    return Err(self.found(E35_1, Some(number)));
                }
                let value = self.value_of(number);
                self.required_end(E21_906)?;
                // 26.7.
                let Some(skip) = whole_number(&value, TRACE_DIGITS) else {
                    return Err(self.error(E26_7, [value.into_vec()]));
                };
                Ok(Trace::Skip(if negate { -skip } else { skip }))
            }
            // An implicit `TRACE VALUE`, with the token left in place.
            // Measured: `trace (e)` is rc 0.
            _ => match self.opt_expr(Terminators::EOC)? {
                Some(expression) => Ok(Trace::Value(expression)),
                None => Ok(Trace::Default),
            },
        }
    }

    fn guard(&mut self, block: &Block) -> Result<Guard, ParseError> {
        // Measured at run time: `interpret "guard on"` is Error 99.912.
        if self.ctx.source.kind() == SourceKind::Interpret {
            return Err(self.error(E99_912, []));
        }
        // Measured as 25.913 for a bare `guard` and for `guard foo`.
        let Some(token) = self.next_real() else {
            return Err(self.found(E25_913, None));
        };
        let on = match self.sub_keyword(token) {
            Some(SUB_ON) => true,
            Some(SUB_OFF) => false,
            _ => return Err(self.found(E25_913, Some(token))),
        };
        let mut watched = Vec::new();
        let condition = match self.next_real() {
            None => None,
            Some(token) => {
                // Measured as 25.912 for `guard on foo` and for `guard on 1`.
                if self.sub_keyword(token) != Some(SUB_WHEN) {
                    return Err(self.found(E25_912, Some(token)));
                }
                // 35.921, and like every
                // other logical list the empty case is 35.929 first.
                let condition = self.logical(Terminators::EOC, E35_929)?;
                // A GUARD expression that names no exposed variable can never be
                // woken again, so it is rejected. The names could be collected
                // while the expression is evaluated, through guard-variable
                // capture on the simple-variable and stem paths, and then
                // counted. Walking the finished expression is equivalent because
                // capture is unconditional over the whole expression and those
                // two paths are reached for exactly the variable references in
                // it.
                self.guard_exposes(condition, block, &mut watched);
                if watched.is_empty() {
                    return Err(self.error(E99_913, []));
                }
                Some(condition)
            }
        };
        Ok(Guard {
            on,
            condition,
            watched,
        })
    }

    /// Six options in any order, each at most once.
    fn forward(&mut self) -> Result<Forward, ParseError> {
        // Measured at run time: `interpret "forward to 1"` is Error 99.923.
        if self.ctx.source.kind() == SourceKind::Interpret {
            return Err(self.error(E99_923, []));
        }
        let mut forward = Forward::default();
        while let Some(token) = self.next_real() {
            // Measured as 25.916.
            if token.kind.tag() != Tag::Symbol {
                return Err(self.found(E25_916, Some(token)));
            }
            match self.sub_keyword(token) {
                // 25.917 and
                // 35.925. Measured:
                // `forward to 1 to 2` is 25.917 and `forward to` is 35.925.
                Some(SUB_TO) => self.forward_option(&mut forward.to, E25_917, E35_925)?,
                Some(SUB_CLASS) => self.forward_option(&mut forward.class, E25_921, E35_928)?,
                Some(SUB_MESSAGE) => {
                    self.forward_option(&mut forward.message, E25_922, E35_927)?;
                }
                // ARGUMENTS and ARRAY exclude each other and share one error,
                // 25.918.
                Some(SUB_ARGUMENTS) => {
                    if forward.arguments.is_some() || forward.array.is_some() {
                        return Err(self.error(E25_918, []));
                    }
                    let Some(value) = parse_constant_expression(self.ctx, &mut self.cursor)? else {
                        return Err(self.error(E35_926, []));
                    };
                    forward.arguments = Some(value);
                }
                Some(SUB_ARRAY) => {
                    if forward.arguments.is_some() || forward.array.is_some() {
                        return Err(self.error(E25_918, []));
                    }
                    // Shared with RAISE ARRAY. Measured: `forward array 1` is
                    // 35.924.
                    let open = self
                        .next_real()
                        .filter(|token| token.kind.tag() == Tag::LeftParen);
                    if open.is_none() {
                        return Err(self.error(E35_924, []));
                    }
                    forward.array = Some(self.arg_list(Some(Tag::RightParen))?);
                }
                // Measured as 25.919.
                Some(SUB_CONTINUE) => {
                    if forward.continue_ {
                        return Err(self.error(E25_919, []));
                    }
                    forward.continue_ = true;
                }
                _ => return Err(self.found(E25_916, Some(token))),
            }
        }
        Ok(forward)
    }

    /// One `FORWARD` option that takes a constant expression.
    fn forward_option(
        &mut self,
        slot: &mut Option<ExprId>,
        duplicate: Msg<0>,
        missing: Msg<0>,
    ) -> Result<(), ParseError> {
        if slot.is_some() {
            return Err(self.error(duplicate, []));
        }
        match parse_constant_expression(self.ctx, &mut self.cursor)? {
            Some(value) => {
                *slot = Some(value);
                Ok(())
            }
            None => Err(self.error(missing, [])),
        }
    }

    /// A condition name, then the options: RAISE's five, or THROW's three,
    /// with `codes` naming the errors that differ between the two. `block`
    /// is the body the instruction stands in.
    fn raise(&mut self, codes: &RaiseCodes, block: &Block) -> Result<Raise, ParseError> {
        // Measured as 20.914 for a bare `raise`, 20.937 for a bare `throw`.
        let Some(token) = self.next_real() else {
            return Err(self.error(codes.no_condition, []));
        };
        let TokenKind::Symbol { id, .. } = token.kind else {
            return Err(self.error(codes.no_condition, []));
        };
        let which = self.ctx.keywords.conditions.index_of(id);
        let mut raise = Raise {
            condition: self.value_of(token),
            propagate: false,
            rc: None,
            description: None,
            additional: None,
            array: None,
            result: None,
        };
        match which {
            // These three take a value after the condition name. SYNTAX also
            // needs run-time work, which the flag records there and the node
            // shape records here.
            Some(COND_FAILURE | COND_ERROR | COND_SYNTAX) => {
                if which != Some(COND_SYNTAX)
                    && let Some(signed) = self.signed_code()?
                {
                    raise.rc = Some(signed);
                } else {
                    let Some(value) = parse_constant_expression(self.ctx, &mut self.cursor)? else {
                        // Measured: `raise syntax` with no value is 35.1,
                        // naming the end of the clause.
                        return Err(self.found(E35_1, None));
                    };
                    raise.rc = Some(value);
                }
            }
            Some(COND_USER) => {
                // Measured as 20.915.
                let Some(name) = self.next_real() else {
                    return Err(self.error(E20_915, []));
                };
                let TokenKind::Symbol { .. } = name.kind else {
                    return Err(self.error(E20_915, []));
                };
                let mut composed = b"USER ".to_vec();
                composed.extend_from_slice(&self.value_of(name));
                raise.condition = composed.into_boxed_slice();
            }
            Some(COND_PROPAGATE) => raise.propagate = true,
            Some(
                COND_HALT | COND_NOMETHOD | COND_NOSTRING | COND_NOTREADY | COND_NOVALUE
                | COND_LOSTDIGITS,
            ) => {}
            // ANY reaches here, because nothing can be raised for every
            // condition at once: measured, `raise any` is rc 231, Error 25.906,
            // as is `raise foo` (25.940 for THROW).
            _ => return Err(self.found(codes.unknown_condition, Some(token))),
        }

        while let Some(token) = self.next_real() {
            // Measured as 25.907 (25.941 for THROW).
            if token.kind.tag() != Tag::Symbol {
                return Err(self.found(codes.unknown_option, Some(token)));
            }
            match self.sub_keyword(token) {
                // 25.908, and 35.922 (35.938 for THROW).
                Some(SUB_DESCRIPTION) => {
                    self.forward_option(&mut raise.description, E25_908, codes.no_description)?;
                }
                // ADDITIONAL and ARRAY exclude each other and share 25.909.
                Some(SUB_ADDITIONAL) => {
                    if raise.additional.is_some() || raise.array.is_some() {
                        return Err(self.error(E25_909, []));
                    }
                    let Some(value) = parse_constant_expression(self.ctx, &mut self.cursor)? else {
                        return Err(self.error(codes.no_additional, []));
                    };
                    raise.additional = Some(value);
                }
                Some(SUB_ARRAY) => {
                    if raise.additional.is_some() || raise.array.is_some() {
                        return Err(self.error(E25_909, []));
                    }
                    let open = self
                        .next_real()
                        .filter(|token| token.kind.tag() == Tag::LeftParen);
                    if open.is_none() {
                        return Err(self.error(E35_924, []));
                    }
                    raise.array = Some(self.arg_list(Some(Tag::RightParen))?);
                }
                // RETURN and EXIT exclude each other, share
                // error 25.911, and both take an OPTIONAL value: measured,
                // `raise error 1 return` is rc 0. THROW takes neither
                // (measured, 25.941).
                Some(index @ (SUB_RETURN | SUB_EXIT)) if codes.result => {
                    if raise.result.is_some() {
                        return Err(self.error(E25_911, []));
                    }
                    block.raise_result_in_finally(self.clause_byte)?;
                    let value = parse_constant_expression(self.ctx, &mut self.cursor)?;
                    raise.result = Some(RaiseResult {
                        exit: index == SUB_EXIT,
                        value,
                    });
                }
                _ => return Err(self.found(codes.unknown_option, Some(token))),
            }
        }
        Ok(raise)
    }

    /// `USE` and `USE LOCAL`.
    fn use_instruction(&mut self, block: &mut Block) -> Result<Use, ParseError> {
        let first = self.peek_real();
        if first.and_then(|token| self.sub_keyword(token)) == Some(SUB_LOCAL) {
            self.next_real();
            return self.use_local(block);
        }
        let strict = first.and_then(|token| self.sub_keyword(token)) == Some(SUB_STRICT);
        if strict {
            self.next_real();
        }
        // 25.905 and `_use_strict` is
        // 25.929. Measured: `use foo` is 25.905 and `use strict foo` is 25.929.
        let arg = self.next_real();
        if arg.and_then(|token| self.sub_keyword(token)) != Some(SUB_ARG) {
            return Err(self.found(if strict { E25_929 } else { E25_905 }, arg));
        }
        let mut targets: Vec<Option<UseTarget>> = Vec::new();
        let mut allow_optionals = false;
        while let Some(index) = self.peek_real_index() {
            let token = &self.ctx.tokens[index];
            // A bare comma is an omitted position, which keeps the argument
            // numbering right.
            if token.kind.tag() == Tag::Comma {
                self.seek(index + 1);
                targets.push(None);
                continue;
            }
            // `...` ends the list and stops argument-count checking.
            // Measured as 99.930 for `use arg ..., a`.
            if token.kind.tag() == Tag::Symbol && &*self.value_of(token) == b"..." {
                self.seek(index + 1);
                allow_optionals = true;
                if !self.at_end() {
                    return Err(self.error(E99_930, []));
                }
                break;
            }
            // `>a` and `<a` alias the caller's variable instead of copying it.
            if matches!(
                token.kind,
                TokenKind::Operator(Operator::GreaterThan | Operator::LessThan)
            ) {
                self.seek(index + 1);
                // Measured as
                // 20.931 for `use arg >a.b`, because a compound cannot be
                // aliased.
                let Some(name) = self.next_real() else {
                    return Err(self.found(E20_931, None));
                };
                let TokenKind::Symbol { id, class } = name.kind else {
                    return Err(self.found(E20_931, Some(name)));
                };
                if !matches!(class, SymbolClass::Variable | SymbolClass::Stem) {
                    return Err(self.found(E20_931, Some(name)));
                }
                targets.push(Some(UseTarget {
                    target: self.ctx.push(symbol_kind(id, class), name.span.clone()),
                    default: None,
                    alias: true,
                }));
                match self.next_real() {
                    None => break,
                    Some(next) if next.kind.tag() == Tag::Comma => continue,
                    // Measured as 99.950 for `use arg >a = 1`.
                    Some(next) if matches!(next.kind, TokenKind::Operator(Operator::Equal)) => {
                        return Err(self.error(E99_950, []));
                    }
                    // Measured as 46.902.
                    Some(next) => return Err(self.found(E46_902, Some(next))),
                }
            }
            // A variable or a message term. Measured: `use arg q~x` is rc 0.
            let mut trial = self.trial_from(index);
            let target = match parse_variable_or_message_term(self.ctx, &mut trial)? {
                Some(target) => {
                    self.cursor = trial;
                    target
                }
                // 89.1.
                None => return Err(self.found(E89_1, Some(token))),
            };
            let mut default = None;
            match self.next_real() {
                None => {
                    targets.push(Some(UseTarget {
                        target,
                        default,
                        alias: false,
                    }));
                    break;
                }
                Some(next) if next.kind.tag() == Tag::Comma => {}
                Some(next) if matches!(next.kind, TokenKind::Operator(Operator::Equal)) => {
                    // Measured as
                    // 35.930 for `use arg a = `.
                    let Some(value) = parse_constant_expression(self.ctx, &mut self.cursor)? else {
                        return Err(self.error(E35_930, []));
                    };
                    default = Some(value);
                    match self.next_real() {
                        None => {
                            targets.push(Some(UseTarget {
                                target,
                                default,
                                alias: false,
                            }));
                            break;
                        }
                        Some(next) if next.kind.tag() == Tag::Comma => {}
                        Some(_) => return Err(self.error(E35_930, [])),
                    }
                }
                // `use arg a b` is not a two-variable list: after a target
                // that may take a default, `=` is expected too, which is
                // 46.903 (`r[instr.use.syntax]`).
                Some(next) => return Err(self.found(E46_903, Some(next))),
            }
            targets.push(Some(UseTarget {
                target,
                default,
                alias: false,
            }));
        }
        Ok(Use::Arg {
            strict,
            allow_optionals,
            targets,
        })
    }

    fn use_local(&mut self, block: &mut Block) -> Result<Use, ParseError> {
        // Measured at run time: `interpret "use local a"` is Error 99.915.
        if self.ctx.source.kind() == SourceKind::Interpret {
            return Err(self.error(E99_915, []));
        }
        // The same placement rule as EXPOSE and for the same reason.
        if !block.at_body_start() {
            return Err(self.error(E99_910, []));
        }
        // The five special names are made local before the list is read, so the
        // five special names are local even in a `USE LOCAL` with no names of
        // its own.
        block.auto_expose();
        let mut variables = Vec::new();
        while let Some(token) = self.next_real() {
            // 20.927.
            let TokenKind::Symbol { id, class } = token.kind else {
                return Err(self.error(E20_927, []));
            };
            self.need_variable_class(token, class)?;
            // Measured as 99.948 for `use local a.b`: only a simple variable or
            // a stem can be local.
            if class == SymbolClass::Compound {
                return Err(self.found(E99_948, Some(token)));
            }
            block.local_variable(Box::from(self.ctx.symbols.name(id).as_bytes()));
            variables.push(VariableRef::Direct(id));
        }
        Ok(Use::Local { variables })
    }

    /// `CALL` and the three constructors above it, which are four distinct
    /// instruction objects.
    fn call(&mut self) -> Result<Call, ParseError> {
        // Measured as 19.2 for a bare `call`.
        let Some(token) = self.next_real() else {
            return Err(self.error(E19_2, []));
        };
        match &token.kind {
            TokenKind::Symbol { id, .. } => {
                // `CALL ns:name`. The colon is looked for with the next-token
                // read, so no blank may sit before it, and none can: a blank is
                // only a token when a symbol, a literal, `(` or `[` follows it.
                if self.peek_token(0).map(|token| token.kind.tag()) == Some(Tag::Colon) {
                    self.cursor.advance();
                    // Measured as
                    // 20.922 for `call ns:`.
                    let Some(name) = self.next_real() else {
                        return Err(self.found(E20_922, None));
                    };
                    let TokenKind::Symbol { id: name, .. } = name.kind else {
                        return Err(self.found(E20_922, Some(name)));
                    };
                    let args = self.arg_list(None)?;
                    return Ok(Call::Qualified {
                        namespace: *id,
                        name,
                        args,
                    });
                }
                match self.ctx.keywords.sub_keywords.index_of(*id) {
                    Some(index @ (SUB_ON | SUB_OFF)) => {
                        Ok(Call::Trap(self.condition_trap(index == SUB_ON, true)?))
                    }
                    _ => {
                        let name = self.value_of(token);
                        let args = self.arg_list(None)?;
                        self.ctx.note_symbol_call(*id, args.len());
                        Ok(Call::Named {
                            name,
                            literal: false,
                            args,
                        })
                    }
                }
            }
            // `CALL "name"` never resolves to an internal label, which is what
            // the no-internal flag records.
            TokenKind::Literal { value } => {
                let name = value.clone();
                let args = self.arg_list(None)?;
                self.ctx.note_literal_call(&name, args.len());
                Ok(Call::Named {
                    name,
                    literal: true,
                    args,
                })
            }
            // `CALL (expr) args`, whose target is only known at run time.
            TokenKind::LeftParen => {
                let Some(target) = parse_paren_expression(self.ctx, &mut self.cursor)? else {
                    return Err(self.error(E35_932, []));
                };
                let args = self.arg_list(None)?;
                Ok(Call::Dynamic { target, args })
            }
            _ => Err(self.error(E19_2, [])),
        }
    }

    /// `SIGNAL` and the two constructors above it.
    fn signal(&mut self) -> Result<Signal, ParseError> {
        // Measured as 19.4 for a bare `signal`.
        let Some(index) = self.peek_real_index() else {
            return Err(self.error(E19_4, []));
        };
        let token = &self.ctx.tokens[index];
        match &token.kind {
            TokenKind::Symbol { id, .. } => {
                self.seek(index + 1);
                match self.ctx.keywords.sub_keywords.index_of(*id) {
                    Some(index @ (SUB_ON | SUB_OFF)) => {
                        Ok(Signal::Trap(self.condition_trap(index == SUB_ON, false)?))
                    }
                    // `SIGNAL VALUE expr`.
                    Some(SUB_VALUE) => self.dynamic_signal(),
                    _ => {
                        let name = self.value_of(token);
                        // Measured: `signal lab x` and `signal 1+1` are both rc 235,
                        // Error 21.905, because a number is a symbol and so a label
                        // name.
                        self.required_end(E21_905)?;
                        Ok(Signal::Label(name))
                    }
                }
            }
            TokenKind::Literal { value } => {
                let name = value.clone();
                self.seek(index + 1);
                self.required_end(E21_905)?;
                Ok(Signal::Label(name))
            }
            // Anything else is an implicit `SIGNAL VALUE`, with the token left
            // in place for the expression. Measured: `signal (e)` is rc 0.
            _ => self.dynamic_signal(),
        }
    }

    fn dynamic_signal(&mut self) -> Result<Signal, ParseError> {
        let target = self.expr(Terminators::EOC, E35_915)?;
        Ok(Signal::Value(target))
    }

    fn catch(&mut self) -> Result<Catch, ParseError> {
        let variable = match (self.peek_real(), self.nth_real(1)) {
            (Some(token), Some(equal))
                if matches!(equal.kind, TokenKind::Operator(Operator::Equal)) =>
            {
                let TokenKind::Symbol { id, class } = token.kind else {
                    return Err(self.error(E20_936, []));
                };
                need_variable(self.ctx, id, class, self.clause_byte)?;
                self.next_real();
                self.next_real();
                Some(self.ctx.push(symbol_kind(id, class), token.span.clone()))
            }
            _ => None,
        };

        let mut conditions = Vec::new();
        loop {
            let Some(token) = self.next_real() else {
                return Err(self.error(E20_936, []));
            };
            let TokenKind::Symbol { id, .. } = token.kind else {
                return Err(self.error(E20_936, []));
            };
            let Some(condition) = self.ctx.keywords.conditions.index_of(id) else {
                return Err(self.found(E25_939, Some(token)));
            };
            if condition == COND_PROPAGATE {
                return Err(self.found(E25_939, Some(token)));
            }
            let mut name = self.value_of(token);
            if condition == COND_USER {
                let Some(user) = self.next_real() else {
                    return Err(self.error(E20_915, []));
                };
                if user.kind.tag() != Tag::Symbol {
                    return Err(self.error(E20_915, []));
                }
                let mut qualified = b"USER ".to_vec();
                qualified.extend_from_slice(&self.value_of(user));
                name = qualified.into_boxed_slice();
            }
            let code = if matches!(condition, COND_SYNTAX | COND_ERROR | COND_FAILURE)
                && self
                    .peek_real()
                    .is_some_and(|token| token.kind.tag() != Tag::Comma)
            {
                Some(self.catch_code(condition == COND_SYNTAX)?)
            } else {
                None
            };
            conditions.push(CatchCondition { name, code });
            match self.next_real() {
                None => break,
                Some(separator) if separator.kind.tag() == Tag::Comma => {}
                token => return Err(self.found(E21_904, token)),
            }
        }
        Ok(Catch {
            variable,
            conditions,
            block: None,
        })
    }

    /// The code of `RAISE` or `THROW` `ERROR` or `FAILURE` written with a sign, as `CATCH`
    /// writes it: the sign, then a constant symbol that is a number, whose value is the code
    /// with a minus sign kept and a plus sign dropped. `None`, with nothing taken, where no
    /// sign comes next.
    fn signed_code(&mut self) -> Result<Option<ExprId>, ParseError> {
        let Some(sign) = self.peek_real() else {
            return Ok(None);
        };
        let TokenKind::Operator(op @ (Operator::Plus | Operator::Subtract)) = sign.kind else {
            return Ok(None);
        };
        self.next_real();
        let number = self.next_real();
        let Some(number) = number.filter(|t| {
            matches!(
                t.kind,
                TokenKind::Symbol {
                    class: SymbolClass::Constant,
                    ..
                }
            )
        }) else {
            return Err(self.found(E35_1, number));
        };
        let mut value = self.value_of(number).into_vec();
        if correxxt_num::Number::parse_bytes(&value).is_none() {
            return Err(self.found(E35_1, Some(number)));
        }
        if op == Operator::Subtract {
            value.insert(0, b'-');
        }
        let bytes = self.ctx.exprs.borrow_mut().push_bytes(&value);
        let span = sign.span.start..number.span.end;
        Ok(Some(self.ctx.push(NodeKind::Literal(bytes), span)))
    }

    fn catch_code(&mut self, syntax: bool) -> Result<CatchCode, ParseError> {
        let token = self.next_real().expect("the caller saw a code");
        let value = match token.kind {
            TokenKind::Symbol {
                id,
                class: SymbolClass::Variable,
            } => {
                return Ok(CatchCode::Variable(id));
            }
            TokenKind::Symbol {
                class: SymbolClass::Constant,
                ..
            }
            | TokenKind::Literal { .. } => self.value_of(token).into_vec(),
            TokenKind::Operator(op @ (Operator::Plus | Operator::Subtract)) if !syntax => {
                let next = self.next_real();
                let Some(next) = next.filter(|t| {
                    matches!(
                        t.kind,
                        TokenKind::Symbol {
                            class: SymbolClass::Constant,
                            ..
                        }
                    )
                }) else {
                    return Err(self.found(E35_1, next));
                };
                let mut value = self.value_of(next).into_vec();
                if correxxt_num::Number::parse_bytes(&value).is_none() {
                    return Err(self.found(E35_1, Some(next)));
                }
                if op == Operator::Subtract {
                    value.insert(0, b'-');
                }
                return Ok(CatchCode::Literal(value.into_boxed_slice()));
            }
            _ => return Err(self.found(E35_1, Some(token))),
        };
        if syntax && !crate::convert::valid_catch_syntax_number(&value) {
            return Err(self.error(E35_937, [value]));
        }
        if !syntax
            && token.kind.tag() == Tag::Symbol
            && correxxt_num::Number::parse_bytes(&value).is_none()
        {
            return Err(self.found(E35_1, Some(token)));
        }
        Ok(CatchCode::Literal(value.into_boxed_slice()))
    }

    /// `CALL ON` and `SIGNAL ON`, which differ only in which conditions they
    /// accept and in four error numbers.
    fn condition_trap(&mut self, on: bool, is_call: bool) -> Result<ConditionTrap, ParseError> {
        // Measured: `call on` is 20.911 and `call off` is 20.912.
        let missing = if on { E20_911 } else { E20_912 };
        let Some(token) = self.next_real() else {
            return Err(self.error(missing, []));
        };
        let TokenKind::Symbol { id, .. } = token.kind else {
            return Err(self.error(missing, []));
        };
        let condition = self.ctx.keywords.conditions.index_of(id);
        // 25.1 and `_calloff` 25.2;
        // `_signalon` is 25.3 and `_signaloff` 25.4.
        let bad = match (is_call, on) {
            (true, true) => E25_1,
            (true, false) => E25_2,
            (false, true) => E25_3,
            (false, false) => E25_4,
        };
        let rejected = match condition {
            None => true,
            Some(COND_PROPAGATE) => true,
            // ANY is accepted by both, which is easy to assume otherwise:
            // measured, `call on any` and `signal on any` are both rc 0.
            Some(COND_ANY) => false,
            // Measured: `call on syntax` and `call on novalue` are 25.1, where
            // `signal on syntax` is rc 0.
            Some(COND_SYNTAX | COND_NOVALUE | COND_LOSTDIGITS | COND_NOMETHOD | COND_NOSTRING) => {
                is_call
            }
            _ => false,
        };
        if rejected {
            return Err(self.found(bad, Some(token)));
        }
        let mut label;
        let condition_name;
        if condition == Some(COND_USER) {
            // Measured as 20.915 for `call on user`.
            let Some(name) = self.next_real() else {
                return Err(self.error(E20_915, []));
            };
            let TokenKind::Symbol { .. } = name.kind else {
                return Err(self.error(E20_915, []));
            };
            let name = self.value_of(name);
            // The condition's own name is `USER name`, built the way
            // `concatToCstring("USER ")` builds it.
            let mut composed = b"USER ".to_vec();
            composed.extend_from_slice(&name);
            condition_name = composed.into_boxed_slice();
            label = Some(name);
        } else {
            let name = self.value_of(token);
            condition_name = name.clone();
            label = Some(name);
        }

        if on {
            if let Some(token) = self.next_real() {
                // 25.914 and
                // `_signalonname` is 25.915.
                if self.sub_keyword(token) != Some(SUB_NAME) {
                    let msg = if is_call { E25_914 } else { E25_915 };
                    return Err(self.found(msg, Some(token)));
                }
                // Measured as 19.3 for `call on error name`.
                let Some(target) = self.next_real() else {
                    return Err(self.error(E19_3, []));
                };
                if !matches!(target.kind.tag(), Tag::Symbol | Tag::Literal) {
                    return Err(self.error(E19_3, []));
                }
                label = Some(self.value_of(target));
                // Measured as 21.903.
                self.required_end(E21_903)?;
            }
        } else {
            // The OFF form has no label at all, which is how the two are told
            // apart at run time.
            label = None;
            // Measured as 21.904 for `call off error x`.
            self.required_end(E21_904)?;
        }

        if on
            && is_call
            && let Some(label) = &label
        {
            self.ctx.note_trap_call(label);
        }
        Ok(ConditionTrap {
            on,
            condition: condition_name,
            label,
        })
    }

    /// An argument list with no bracket to match, which is the form every
    /// instruction uses.
    fn arg_list(&mut self, closer: Option<Tag>) -> Result<Vec<Option<ExprId>>, ParseError> {
        parse_arg_list(self.ctx, &mut self.cursor, closer)
    }

    /// The variable list, shared by `DROP`, `EXPOSE` and `PROCEDURE EXPOSE`.
    fn variable_list(&mut self, missing: Msg<0>) -> Result<Vec<VariableRef>, ParseError> {
        let mut out = Vec::new();
        while let Some(token) = self.next_real() {
            match &token.kind {
                TokenKind::Symbol { id, class } => {
                    // The CLASS test, not the spelling test. Measured, and the
                    // two disagree: `drop .5` is 31.2 from here while
                    // `drop (.5)` is 31.3 from the variable path's own check.
                    self.need_variable_class(token, *class)?;
                    out.push(VariableRef::Direct(*id));
                }
                // `(name)`, whose value names the variable. This path goes
                // through the variable path, so its error numbers come from the
                // spelling and not from the class.
                TokenKind::LeftParen => {
                    let Some(inner) = self.next_real() else {
                        return Err(self.error(E20_906, []));
                    };
                    let TokenKind::Symbol { id, class } = inner.kind else {
                        return Err(self.error(E20_906, []));
                    };
                    need_variable(self.ctx, id, class, self.clause_byte)?;
                    out.push(VariableRef::Indirect(id));
                    match self.next_real() {
                        // Measured as
                        // 46.901 for `drop (v`.
                        None => return Err(self.error(E46_901, [])),
                        Some(close) if close.kind.tag() == Tag::RightParen => {}
                        // 46.1 for
                        // `drop (v x`.
                        Some(other) => return Err(self.found(E46_1, Some(other))),
                    }
                }
                _ => return Err(self.error(missing, [])),
            }
        }
        if out.is_empty() {
            return Err(self.error(missing, []));
        }
        Ok(out)
    }

    /// `LEAVE`'s and `ITERATE`'s optional block name, `symbol` raised for a
    /// name that is not a symbol and `data` for anything after it.
    fn block_name(&mut self, symbol: Msg<0>, data: Msg<1>) -> Result<Option<SymbolId>, ParseError> {
        let Some(token) = self.next_real() else {
            return Ok(None);
        };
        let TokenKind::Symbol { id, .. } = token.kind else {
            return Err(self.error(symbol, []));
        };
        self.required_end(data)?;
        Ok(Some(id))
    }

    /// An optional `LABEL name`, then an optional `CASE expr`, which is a
    /// different instruction class and a different `WHEN` grammar under it.
    fn select(&mut self) -> Result<InstructionKind, ParseError> {
        let mut label = None;
        let mut case = None;
        if let Some(token) = self.peek_real() {
            // Anything that is not a symbol cannot be either keyword.
            if token.kind.tag() != Tag::Symbol {
                return Err(self.found(E25_923, Some(token)));
            }
            let mut token = token;
            if self.sub_keyword(token) == Some(SUB_LABEL) {
                self.next_real();
                let Some(name) = self.next_real() else {
                    return Err(self.error(E20_918, []));
                };
                let TokenKind::Symbol { id, .. } = name.kind else {
                    return Err(self.error(E20_918, []));
                };
                label = Some(id);
                match self.peek_real() {
                    Some(next) => token = next,
                    None => return Ok(select_node(label, case)),
                }
            }
            if token.kind.tag() == Tag::Symbol {
                if self.sub_keyword(token) != Some(SUB_CASE) {
                    return Err(self.found(E25_923, Some(token)));
                }
                self.next_real();
                case = Some(self.expr(Terminators::EOC, E35_933)?);
            }
            // Nothing else may follow either option.
            self.required_end(E25_923)?;
        }
        Ok(select_node(label, case))
    }

    /// Raises the error a non-variable symbol `token` of `class` gets in a
    /// `DROP`, `EXPOSE`, `PROCEDURE EXPOSE` or `USE LOCAL` list, naming it.
    fn need_variable_class(&self, token: &Token, class: SymbolClass) -> Result<(), ParseError> {
        match class {
            SymbolClass::Variable | SymbolClass::Stem | SymbolClass::Compound => Ok(()),
            SymbolClass::Constant => Err(self.found(E31_2, Some(token))),
            SymbolClass::Dummy | SymbolClass::DotSymbol => Err(self.found(E31_3, Some(token))),
        }
    }

    /// The upcased spelling of a symbol, or a literal's decoded bytes.
    fn value_of(&self, token: &Token) -> Box<[u8]> {
        match &token.kind {
            TokenKind::Symbol { id, .. } => Box::from(self.ctx.symbols.name(*id).as_bytes()),
            TokenKind::Literal { value } => value.clone(),
            other => panic!("value_of on {other:?}"),
        }
    }

    fn sub_keyword(&self, token: &Token) -> Option<usize> {
        match &token.kind {
            TokenKind::Symbol { id, .. } => self.ctx.keywords.sub_keywords.index_of(*id),
            _ => None,
        }
    }

    /// `IF` and the `SELECT` half of `WHEN`, which share one instruction class.
    fn if_instruction(
        mut self,
        cursor: &mut ClauseCursor,
        which: PendingThen,
        block: &Block,
    ) -> Result<Instruction, ParseError> {
        // 35.929 is the logical-list error, which the condition parser
        // raises before the required-expression check's own 35.902 or 35.903 can
        // be reached.
        let kind = match which {
            PendingThen::If => InstructionKind::If {
                condition: self.logical(Terminators::IF, E35_929)?,
                false_target: None,
            },
            // The control stack is asked which SELECT it is in, and the answer
            // decides three things: whether the clause is legal, which grammar
            // it follows, and which instruction class it becomes.
            PendingThen::When => match block.enclosing_select() {
                // Measured for a `WHEN` with nothing open at all and for one
                // inside a `DO` that is itself inside a `SELECT`, which is 9.1
                // too because the `DO` stops the search, and for one after an
                // `OTHERWISE`.
                EnclosingSelect::None => return Err(self.error(E9_1, [])),
                EnclosingSelect::Plain => InstructionKind::When {
                    condition: self.logical(Terminators::IF, E35_929)?,
                    false_target: None,
                    exit: None,
                },
                EnclosingSelect::Case => InstructionKind::WhenCase {
                    values: parse_case_when_list(self.ctx, &mut self.cursor, Terminators::IF)?,
                    false_target: None,
                    exit: None,
                },
            },
        };
        let end_at = self.condition_end();
        let byte = self.clause_byte;
        let instruction = self.finish_split(cursor, kind, end_at, Remainder::Then);
        cursor.expect_then(which, byte);
        Ok(instruction)
    }

    /// Adds to `watched` each variable exposed at this point that `condition`
    /// names, once: the variables `GUARD ... WHEN` watches, of which it
    /// requires at least one. A loop over the condition's nodes in index
    /// order, which meets the leaves left to right.
    fn guard_exposes(&self, condition: ExprId, block: &Block, watched: &mut Vec<Box<[u8]>>) {
        let mut watch = |name: &str| {
            if block.is_exposed(name.as_bytes())
                && !watched.iter().any(|seen| **seen == *name.as_bytes())
            {
                watched.push(name.as_bytes().into());
            }
        };
        let exprs = self.ctx.exprs.borrow();
        for node in exprs.range(condition) {
            match *node.kind() {
                NodeKind::Variable(id) | NodeKind::Stem(id) => watch(self.ctx.symbols.name(id)),
                // `>name` watches the variable it names, the same as reading
                // it (`r[instr.guard.when.exposed]`).
                NodeKind::VariableReference { symbol, .. } => watch(self.ctx.symbols.name(symbol)),
                // A compound contributes its stem and its variable tail
                // pieces, wherever else in the body it is referenced
                // (`r[instr.guard.when.exposed]`).
                NodeKind::Compound(id) => {
                    let (stem, tails) = compound_parts(self.ctx.symbols.name(id));
                    watch(stem);
                    for tail in tails {
                        if let Tail::Variable(piece) = tail {
                            watch(piece);
                        }
                    }
                }
                NodeKind::Literal(_)
                | NodeKind::Constant(_)
                | NodeKind::DotVariable(_)
                | NodeKind::ClassResolver { .. }
                | NodeKind::Omitted
                | NodeKind::Prefix { .. }
                | NodeKind::Binary { .. }
                | NodeKind::Call { .. }
                | NodeKind::QualifiedCall { .. }
                | NodeKind::Message { .. }
                | NodeKind::List(_)
                | NodeKind::Logical(_) => {}
            }
        }
    }
}

/// A `SELECT` with nothing wired to it yet.
fn select_node(label: Option<SymbolId>, case: Option<ExprId>) -> InstructionKind {
    InstructionKind::Select {
        label,
        case,
        whens: Vec::new(),
        otherwise: None,
        end: None,
        handlers: None,
    }
}

/// The number of digits a `TRACE` skip count is converted under.
const TRACE_DIGITS: usize = 9;

#[cfg(test)]
mod tests;
