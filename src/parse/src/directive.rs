//! The directive grammar: one `::` clause in, one directive out.

use interrexx_inventory::errors::{
    E19_901, E19_902, E19_903, E19_904, E19_905, E19_906, E19_907, E19_908, E19_913, E19_914,
    E19_915, E19_916, E19_917, E19_918, E19_919, E19_920, E19_921, E19_923, E19_924, E19_925,
    E20_916, E20_919, E20_920, E20_921, E20_924, E20_925, E20_926, E20_929, E20_935, E21_913,
    E21_914, E24_1, E25_901, E25_902, E25_903, E25_904, E25_924, E25_925, E25_926, E25_927,
    E25_928, E25_935, E25_936, E25_937, E25_938, E26_5, E26_6, E33_1, E35_936, E36_901, E99_901,
    E99_902, E99_903, E99_905, E99_906, E99_916, E99_917, E99_925, E99_931, E99_932, E99_933,
    E99_934, E99_935, E99_936, E99_937, E99_938, E99_939, E99_940, E99_942, E99_943, E99_944,
    E99_945, E99_946, E99_947, Msg,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::Body;
use crate::ast::{
    Access, Annotate, Annotation, AnnotationTarget, AttributeDirective, AttributeStyle,
    ClassDirective, ClassRef, ConditionOption, ConstantDirective, ConstantValue, Directive,
    DirectiveKind, ExternalSpec, GuardOption, MethodDirective, OptionsForm, PackageOption,
    Protection, Requires, Resource, RoutineDirective,
};
use crate::clause::{Clause, ClauseCursor};
use crate::convert::{ARGUMENT_DIGITS, check_trace_setting, is_number, whole_number};
use crate::expr::{Terminators, display_value, parse_expr};
use crate::exprs::{Bounds, ExprId};
use crate::feature::{CHANNEL, Channel, Feature};
use crate::scanner::{MAX_SYMBOL_LENGTH, is_symbol_char};
use crate::token::{
    Operator, ParseCtx, ParseError, SymbolClass, SymbolId, Tag, Token, TokenCursor, TokenKind,
};

// Positions in the `DIRECTIVES` table, which `KeywordSet::index_of` returns.
// An entry's position is its meaning, so these are indices and not spellings,
// and `tests::directive_indices_still_name_their_own_spellings` pins every one
// against the table.
const DIR_ANNOTATE: usize = 0;
const DIR_ATTRIBUTE: usize = 1;
const DIR_CLASS: usize = 2;
const DIR_CONSTANT: usize = 3;
const DIR_METHOD: usize = 4;
pub(crate) const DIR_OPTIONS: usize = 5;
const DIR_REQUIRES: usize = 6;
const DIR_RESOURCE: usize = 7;
const DIR_ROUTINE: usize = 8;

// Positions in the `SUB_DIRECTIVES` table, pinned the same way. Every row is
// named, and `tests::every_sub_directive_is_reachable` pairs each with a
// directive that accepts it.
/// The option slots one directive has filled: the slot, the sub-directive
/// that filled it and its spelling, for [`Parser::fill`].
#[derive(Default)]
struct Slots(Vec<(u8, usize, Vec<u8>)>);

/// The option slot a sub-directive of `::METHOD` or `::ATTRIBUTE` fills:
/// the access, protection and guard keywords one slot each, EXTERNAL,
/// ABSTRACT and DELEGATE one slot between them, CLASS and ATTRIBUTE their
/// own. `None` for a keyword these directives do not take.
fn member_slot(sub: usize) -> Option<u8> {
    match sub {
        SUBDIR_PRIVATE | SUBDIR_PACKAGE | SUBDIR_PUBLIC => Some(0),
        SUBDIR_PROTECTED | SUBDIR_UNPROTECTED => Some(1),
        SUBDIR_GUARDED | SUBDIR_UNGUARDED => Some(2),
        SUBDIR_EXTERNAL | SUBDIR_ABSTRACT | SUBDIR_DELEGATE => Some(3),
        SUBDIR_CLASS => Some(4),
        SUBDIR_ATTRIBUTE => Some(5),
        _ => None,
    }
}

/// `::ATTRIBUTE`'s slot for GET and SET, apart from [`member_slot`]'s.
const STYLE_SLOT: u8 = 6;

const SUBDIR_ABSTRACT: usize = 0;
const SUBDIR_ALL: usize = 1;
const SUBDIR_ATTRIBUTE: usize = 2;
const SUBDIR_CLASS: usize = 3;
const SUBDIR_CONDITION: usize = 4;
const SUBDIR_CONSTANT: usize = 5;
const SUBDIR_DELEGATE: usize = 6;
const SUBDIR_DIGITS: usize = 7;
const SUBDIR_END: usize = 8;
const SUBDIR_ERROR: usize = 9;
pub(crate) const SUBDIR_EXPERIMENTAL: usize = 10;
const SUBDIR_EXTERNAL: usize = 11;
const SUBDIR_FAILURE: usize = 12;
const SUBDIR_FORM: usize = 13;
const SUBDIR_FUZZ: usize = 14;
const SUBDIR_GET: usize = 15;
const SUBDIR_GUARDED: usize = 16;
const SUBDIR_INHERIT: usize = 17;
const SUBDIR_LIBRARY: usize = 18;
const SUBDIR_LOSTDIGITS: usize = 19;
const SUBDIR_METACLASS: usize = 20;
const SUBDIR_METHOD: usize = 21;
const SUBDIR_MIXINCLASS: usize = 22;
const SUBDIR_NAMESPACE: usize = 23;
const SUBDIR_NOPROLOG: usize = 24;
const SUBDIR_NOSTRING: usize = 25;
const SUBDIR_NOTREADY: usize = 26;
const SUBDIR_NOVALUE: usize = 27;
const SUBDIR_NUMERIC: usize = 28;
const SUBDIR_PACKAGE: usize = 29;
const SUBDIR_PRIVATE: usize = 30;
const SUBDIR_PROLOG: usize = 31;
const SUBDIR_PROTECTED: usize = 32;
const SUBDIR_PUBLIC: usize = 33;
const SUBDIR_ROUTINE: usize = 34;
const SUBDIR_SET: usize = 35;
const SUBDIR_SUBCLASS: usize = 36;
const SUBDIR_SYNTAX: usize = 37;
const SUBDIR_TRACE: usize = 38;
const SUBDIR_UNGUARDED: usize = 39;
const SUBDIR_UNPROTECTED: usize = 40;

/// Whether the `::OPTIONS` keyword at `sub_directive` takes the token after it
/// as its value, as `Dir::options` reads it. A word that is no option keyword
/// takes none. `feature::collect` reads the clause with this ahead of the
/// parse, so a value spelled `EXPERIMENTAL` enables nothing.
pub(crate) fn option_takes_value(sub_directive: usize) -> bool {
    matches!(
        sub_directive,
        SUBDIR_DIGITS
            | SUBDIR_FORM
            | SUBDIR_FUZZ
            | SUBDIR_TRACE
            | SUBDIR_NUMERIC
            | SUBDIR_ALL
            | SUBDIR_ERROR
            | SUBDIR_FAILURE
            | SUBDIR_LOSTDIGITS
            | SUBDIR_NOSTRING
            | SUBDIR_NOTREADY
            | SUBDIR_NOVALUE
            | SUBDIR_EXPERIMENTAL
    )
}

// Positions in the `SUB_KEYWORDS` table, for the two option arguments that
// resolve against it. `INHERIT` is a row of BOTH tables, at 22 here and at 17
// in `SUB_DIRECTIVES`, which is exactly why an index is never shared between
// them.
const SUBKEY_ENGINEERING: usize = 12;
const SUBKEY_INHERIT: usize = 22;
const SUBKEY_NOINHERIT: usize = 29;
const SUBKEY_SCIENTIFIC: usize = 37;

/// The marker that ends a `::RESOURCE` body when the directive names none.
const DEFAULT_RESOURCE_END: &[u8] = b"::END";

/// What the directives parsed so far declare, which a later directive is
/// checked against while it is parsed: the active class, the class dependencies,
/// `routines`, `resources`, the member tables and the package's numeric
/// settings.
pub(crate) struct Declared<'a> {
    /// Whether a `::CLASS` directive came before.
    in_class: bool,
    /// Made at the first name declared.
    tables: Option<Box<Tables<'a>>>,
    digits: usize,
    fuzz: usize,
    /// Whether the checks against the declarations run, which a source known
    /// to translate does without.
    checked: bool,
    /// Whether the directive just parsed reached the point where its `EXTERNAL`
    /// is resolved.
    pub(crate) bound: bool,
}

/// The names [`Declared`] has seen.
#[derive(Default)]
struct Tables<'a> {
    classes: FxHashSet<Name<'a>>,
    routines: FxHashSet<Name<'a>>,
    resources: FxHashSet<Name<'a>>,
    /// The active class's methods by side (`true` for the class side), the
    /// upcased name and whether it is the `=` setter of that name, or before
    /// any `::CLASS` the file's unattached methods.
    members: FxHashMap<(bool, Name<'a>, bool), Member>,
}

/// An upcased name, borrowed from the source where it needs no upcasing.
type Name<'a> = std::borrow::Cow<'a, [u8]>;

/// The member table's key for `name` on a side, `setter` naming its `=`
/// accessor: a name spelled with the `=` itself files as that accessor, so
/// `::METHOD "p="` and `::ATTRIBUTE p` meet.
fn member_key(class_side: bool, name: Name<'_>, setter: bool) -> (bool, Name<'_>, bool) {
    match name.split_last() {
        Some((b'=', stem)) if !setter => {
            let stem = match name {
                Name::Borrowed(bytes) => Name::Borrowed(&bytes[..bytes.len() - 1]),
                Name::Owned(_) => Name::Owned(stem.to_vec()),
            };
            (class_side, stem, true)
        }
        _ => (class_side, name, setter),
    }
}

/// What `::ANNOTATE` asks of a method it names: whether it is a constant and
/// whether it is an attribute.
#[derive(Copy, Clone)]
struct Member {
    constant: bool,
    attribute: bool,
}

impl Default for Declared<'_> {
    fn default() -> Self {
        Declared {
            in_class: false,
            tables: None,
            // The default digits and a fuzz of zero.
            digits: 9,
            fuzz: 0,
            checked: true,
            bound: false,
        }
    }
}

impl<'a> Declared<'a> {
    /// The tables, made where none is yet.
    fn tables_mut(&mut self) -> &mut Tables<'a> {
        self.tables.get_or_insert_with(Box::default)
    }

    /// The state for a source known to translate, which checks nothing
    /// against the declarations.
    pub(crate) fn unchecked() -> Self {
        Declared {
            checked: false,
            ..Declared::default()
        }
    }
}

/// Parses the `::` clause the cursor is sitting on, advancing it past that
/// clause, and records what it declares in `declared`.
pub(crate) fn parse_directive<'a>(
    ctx: &'a ParseCtx<'a>,
    cursor: &mut ClauseCursor,
    declared: &mut Declared<'a>,
) -> Result<Directive, ParseError> {
    parse_directive_on(ctx, cursor, declared, CHANNEL)
}

/// [`parse_directive`] on `channel`, which only a test passes other than this
/// build's own.
pub(crate) fn parse_directive_on<'a>(
    ctx: &'a ParseCtx<'a>,
    cursor: &mut ClauseCursor,
    declared: &mut Declared<'a>,
    channel: Channel,
) -> Result<Directive, ParseError> {
    let clause = cursor
        .next_clause()
        .expect("parse_directive on an exhausted cursor");
    let mut parser = Dir::new(ctx, clause, declared, channel);
    let kind = parser.dispatch(cursor)?;
    // A body check that read past the last clause has met a scanner error there
    // first, if there is one, before anything is resolved.
    let bound = parser.bound && !cursor.read_past_end();
    let clause_span = parser.clause.span.clone();
    declared.bound = bound;
    Ok(Directive { kind, clause_span })
}

/// One directive clause's parse in progress.
struct Dir<'a, 'd> {
    ctx: &'a ParseCtx<'a>,
    /// Position inside `clause.tokens`.
    cursor: TokenCursor,
    clause: Clause,
    /// The byte offset every error is reported against: the start of the
    /// clause, not of the offending token.
    clause_byte: usize,
    declared: &'d mut Declared<'a>,
    /// The channel `::OPTIONS EXPERIMENTAL` is checked against.
    channel: Channel,
    /// Whether the parse reached the point where this directive's `EXTERNAL` is
    /// resolved.
    bound: bool,
}

impl<'a, 'd> Dir<'a, 'd> {
    fn new(
        ctx: &'a ParseCtx<'a>,
        clause: Clause,
        declared: &'d mut Declared<'a>,
        channel: Channel,
    ) -> Self {
        let clause_byte = ctx
            .tokens
            .get(clause.tokens.start)
            .map_or(clause.span.start, |token| token.span.start);
        Dir {
            ctx,
            cursor: TokenCursor::new(clause.tokens.clone()),
            clause,
            clause_byte,
            declared,
            channel,
            bound: false,
        }
    }

    /// The CLASS-keyword half of the duplicate-method check: a class method
    /// needs a `::CLASS` above it.
    fn require_class(&self, class_method: bool) -> Result<(), ParseError> {
        if class_method && !self.declared.in_class {
            return Err(self.error(E99_905, []));
        }
        Ok(())
    }

    /// The duplicate half of the duplicate-method check: `msg` if the active
    /// class, or the unattached table, already holds `name` on that side, which
    /// `name` then claims.
    fn claim(
        &mut self,
        name: Name<'a>,
        setter: bool,
        class_side: bool,
        member: Member,
        msg: Msg<0>,
    ) -> Result<(), ParseError> {
        if !self.declared.checked {
            return Ok(());
        }
        match self
            .declared
            .tables_mut()
            .members
            .entry(member_key(class_side, name, setter))
        {
            std::collections::hash_map::Entry::Occupied(_) => Err(self.error(msg, [])),
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(member);
                Ok(())
            }
        }
    }

    /// The active class's instance method `name`, else its class method.
    fn find_member(&self, name: &[u8]) -> Option<Member> {
        let tables = self.declared.tables.as_deref()?;
        [false, true].into_iter().find_map(|side| {
            tables
                .members
                .get(&member_key(side, Name::Borrowed(name), false))
                .copied()
        })
    }

    /// `token`'s value upcased, borrowed where it needs no upcasing: a
    /// symbol's, which the scanner has already upcased, or an upper-case
    /// literal's. Empty where the declarations go unchecked.
    fn name_key(&self, token: &'a Token) -> Name<'a> {
        if !self.declared.checked {
            return Name::Borrowed(&[]);
        }
        match &token.kind {
            TokenKind::Symbol { id, .. } => Name::Borrowed(self.ctx.symbols.name(*id).as_bytes()),
            TokenKind::Literal { value } if !value.iter().any(u8::is_ascii_lowercase) => {
                Name::Borrowed(value)
            }
            _ => Name::Owned(self.upper_value_of(token).into_vec()),
        }
    }

    /// A required name as [`Dir::require_name`] reads it, with its key.
    fn require_name_key(&mut self, msg: Msg<1>) -> Result<(Box<[u8]>, Name<'a>), ParseError> {
        match self.next_name() {
            Ok(token) => Ok((self.value_of(token), self.name_key(token))),
            Err(found) => Err(self.found(msg, found)),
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

    /// 36.901 for the `(` `opener` with no `)`: the inserts are its 1-based
    /// offset in its line, then the line.
    #[cold]
    #[inline(never)]
    fn unmatched_paren(&self, opener: &Token) -> ParseError {
        let source = self.ctx.source;
        let line = source.line_of(opener.span.start);
        let line_start = source.line_span(line).map_or(0, |span| span.start);
        let position = opener.span.start - line_start + 1;
        self.error(
            E36_901,
            [
                position.to_string().into_bytes(),
                source.message_line(line).to_string().into_bytes(),
            ],
        )
    }

    /// 24.1 for a `TRACE` value `check_trace_setting` refused, naming its first
    /// byte that is not `?` (the rejected-option position).
    #[cold]
    #[inline(never)]
    fn bad_trace_setting(&self, value: &[u8]) -> ParseError {
        let bad = value.iter().copied().find(|&byte| byte != b'?');
        self.error(E24_1, [bad.into_iter().collect()])
    }

    /// [`Self::next_real`] without consuming.
    fn peek_real(&self) -> Option<&'a Token> {
        self.cursor
            .peek_real(self.ctx.tokens)
            .map(|i| &self.ctx.tokens[i])
    }

    /// The next token that is not a blank, consumed.
    fn next_real(&mut self) -> Option<&'a Token> {
        self.cursor
            .advance_real(self.ctx.tokens)
            .map(|i| &self.ctx.tokens[i])
    }

    /// Whether the next real token ends the clause.
    fn at_end(&self) -> bool {
        self.peek_real().is_none()
    }

    /// Nothing may follow, and `msg` names what does.
    fn required_end(&self, msg: Msg<1>) -> Result<(), ParseError> {
        match self.peek_real() {
            None => Ok(()),
            token => Err(self.found(msg, token)),
        }
    }

    /// The `SUB_DIRECTIVES` index of `token`, or `None` when it is not a symbol
    /// or not in that table.
    fn sub_directive(&self, token: &Token) -> Option<usize> {
        match &token.kind {
            TokenKind::Symbol { id, .. } => self.ctx.keywords.sub_directives.index_of(*id),
            _ => None,
        }
    }

    /// Fills the option `slot` of `directive` with the sub-directive `sub`
    /// that `token` spells. A slot already filled is 25.936 when `sub` is the
    /// keyword that filled it and 25.937 when it is another
    /// (`r[dir.index.options]`).
    fn fill(
        &self,
        slots: &mut Slots,
        directive: &[u8],
        slot: u8,
        sub: usize,
        token: &Token,
    ) -> Result<(), ParseError> {
        let keyword = display_value(self.ctx, Some(token));
        match slots.0.iter().find(|(filled, ..)| *filled == slot) {
            Some((_, previous, _)) if *previous == sub => {
                Err(self.error(E25_936, [directive.to_vec(), keyword]))
            }
            Some((_, _, spelling)) => {
                Err(self.error(E25_937, [keyword, directive.to_vec(), spelling.clone()]))
            }
            None => {
                slots.0.push((slot, sub, keyword));
                Ok(())
            }
        }
    }

    /// The `SUB_KEYWORDS` index of `token`, for the two option arguments that
    /// resolve against that table instead.
    fn sub_keyword(&self, token: &Token) -> Option<usize> {
        match &token.kind {
            TokenKind::Symbol { id, .. } => self.ctx.keywords.sub_keywords.index_of(*id),
            _ => None,
        }
    }

    /// The upcased spelling of a symbol, or a literal's bytes verbatim.
    fn value_of(&self, token: &Token) -> Box<[u8]> {
        match &token.kind {
            TokenKind::Symbol { id, .. } => Box::from(self.ctx.symbols.name(*id).as_bytes()),
            TokenKind::Literal { value } => value.clone(),
            other => panic!("value_of on {other:?}"),
        }
    }

    /// Like `value_of`, but a literal is upcased too.
    fn upper_value_of(&self, token: &Token) -> Box<[u8]> {
        let mut value = self.value_of(token).into_vec();
        value.make_ascii_uppercase();
        value.into_boxed_slice()
    }

    /// The next real token when it is a symbol or a literal, or the token
    /// found instead.
    fn next_name(&mut self) -> Result<&'a Token, Option<&'a Token>> {
        match self.next_real() {
            Some(token) if matches!(token.kind.tag(), Tag::Symbol | Tag::Literal) => Ok(token),
            found => Err(found),
        }
    }

    /// A required symbol or literal name, taken as written, `msg` naming the
    /// token found instead.
    fn require_name(&mut self, msg: Msg<1>) -> Result<Box<[u8]>, ParseError> {
        match self.next_name() {
            Ok(token) => Ok(self.value_of(token)),
            Err(found) => Err(self.found(msg, found)),
        }
    }

    /// The next real token's interned id when it is a symbol, or the token
    /// found instead.
    fn next_symbol(&mut self) -> Result<SymbolId, Option<&'a Token>> {
        match self.next_real() {
            Some(Token {
                kind: TokenKind::Symbol { id, .. },
                ..
            }) => Ok(*id),
            found => Err(found),
        }
    }

    /// A required literal token, yielding its decoded bytes, `msg` naming the
    /// token found instead.
    fn require_literal(&mut self, msg: Msg<1>) -> Result<Box<[u8]>, ParseError> {
        match self.next_real() {
            Some(Token {
                kind: TokenKind::Literal { value },
                ..
            }) => Ok(value.clone()),
            found => Err(self.found(msg, found)),
        }
    }

    /// A name that an attribute method will read and write must be a variable
    /// name.
    fn require_variable_name(&self, name: &[u8]) -> Result<(), ParseError> {
        if is_variable_name(name) {
            return Ok(());
        }
        Err(self.error(E99_925, [name.to_vec()]))
    }

    // ---- what follows the directive ----

    /// If a clause follows, it must be a directive.
    fn check_directive(&self, cursor: &ClauseCursor, msg: Msg<0>) -> Result<(), ParseError> {
        let Some(next) = cursor.peek() else {
            return Ok(());
        };
        if self.ctx.tokens[next.tokens.start].kind.tag() == Tag::DColon {
            return Ok(());
        }
        Err(ParseError::raise(msg, next.span.start, []))
    }

    /// Whether a non-directive clause follows.
    fn has_body(&self, cursor: &ClauseCursor) -> bool {
        cursor
            .peek()
            .is_some_and(|next| self.ctx.tokens[next.tokens.start].kind.tag() != Tag::DColon)
    }

    // ---- dispatch ----

    fn dispatch(&mut self, cursor: &ClauseCursor) -> Result<DirectiveKind, ParseError> {
        // Measured on the other side of this gate too: a lone `:` is not a
        // directive at all but an expression, and `:junk` is 35.1.
        match self.next_real() {
            Some(token) if token.kind.tag() == Tag::DColon => {}
            _ => return Err(self.error(E99_916, [])),
        }
        // Measured: `::` alone and `:: "x"` are both 20.916.
        let Some(token) = self.next_real() else {
            return Err(self.error(E20_916, []));
        };
        let TokenKind::Symbol { id, .. } = token.kind else {
            return Err(self.error(E20_916, []));
        };
        // A symbol that is not a directive keyword is 99.916 and not 20.916:
        // measured, `::junk` and `:: 5` both report `Unrecognized directive
        // instruction`.
        let Some(index) = self.ctx.keywords.directives.index_of(id) else {
            return Err(self.error(E99_916, []));
        };
        match index {
            DIR_ANNOTATE => self.annotate(),
            DIR_ATTRIBUTE => self.attribute(cursor),
            DIR_CLASS => self.class(),
            DIR_CONSTANT => self.constant(cursor),
            DIR_METHOD => self.method(cursor),
            DIR_OPTIONS => self.options(),
            DIR_REQUIRES => self.requires(),
            DIR_RESOURCE => self.resource(),
            DIR_ROUTINE => self.routine(cursor),
            other => panic!("directive index {other} has no arm"),
        }
    }

    // ---- ::CLASS ----

    fn class(&mut self) -> Result<DirectiveKind, ParseError> {
        // Raised with no insert.
        let (name, key) = match self.next_name() {
            Ok(token) => (self.value_of(token), self.name_key(token)),
            Err(_) => return Err(self.error(E19_901, [])),
        };
        // The duplicate-class check on the upcased name, then the new active
        // class with empty method tables.
        if self.declared.checked && !self.declared.tables_mut().classes.insert(key) {
            return Err(self.error(E99_901, []));
        }
        self.declared.in_class = true;
        if let Some(tables) = self.declared.tables.as_deref_mut() {
            tables.members.clear();
        }
        let mut class = ClassDirective {
            name,
            access: Access::Default,
            abstract_: false,
            subclass: None,
            mixin: false,
            metaclass: None,
            inherit: Vec::new(),
        };
        let mut slots = Slots::default();
        while let Some(token) = self.next_real() {
            // A token that is not a sub-directive of ::CLASS is 25.901; one
            // whose slot is filled is [`Parser::fill`]'s error.
            let sub = self.sub_directive(token);
            // `SUBCLASS` and `MIXINCLASS` fill one slot, because setting the
            // mixin class sets the subclass too.
            let slot = match sub {
                Some(SUBDIR_METACLASS) => Some(0),
                Some(SUBDIR_PUBLIC | SUBDIR_PRIVATE) => Some(1),
                Some(SUBDIR_SUBCLASS | SUBDIR_MIXINCLASS) => Some(2),
                Some(SUBDIR_ABSTRACT) => Some(3),
                _ => None,
            };
            if let (Some(slot), Some(sub)) = (slot, sub) {
                self.fill(&mut slots, b"CLASS", slot, sub, token)?;
            }
            match sub {
                Some(SUBDIR_METACLASS) => {
                    class.metaclass = Some(self.class_reference(E19_906)?);
                }
                Some(SUBDIR_PUBLIC) => class.access = Access::Public,
                Some(SUBDIR_PRIVATE) => class.access = Access::Private,
                Some(SUBDIR_SUBCLASS) => {
                    class.subclass = Some(self.class_reference(E19_907)?);
                }
                Some(SUBDIR_MIXINCLASS) => {
                    class.subclass = Some(self.class_reference(E19_913)?);
                    class.mixin = true;
                }
                Some(SUBDIR_INHERIT) => {
                    // `INHERIT` consumes every remaining token of the clause,
                    // and requires at least one: measured, `::class c inherit`
                    // is 19.908.
                    if self.at_end() {
                        return Err(self.found(E19_908, None));
                    }
                    while !self.at_end() {
                        class.inherit.push(self.class_reference(E19_908)?);
                    }
                }
                Some(SUBDIR_ABSTRACT) => class.abstract_ = true,
                _ => return Err(self.found(E25_901, Some(token))),
            }
        }
        Ok(DirectiveKind::Class(Box::new(class)))
    }

    fn class_reference(&mut self, msg: Msg<1>) -> Result<ClassRef, ParseError> {
        let Some(token) = self.next_real() else {
            return Err(self.found(msg, None));
        };
        match &token.kind {
            // A literal is the whole reference: no colon is looked for, so
            // `"rexx:object"` is one name and not a qualified one.
            TokenKind::Literal { .. } => Ok(ClassRef {
                namespace: None,
                name: self.upper_value_of(token),
            }),
            TokenKind::Symbol { id, .. } => {
                let first = *id;
                let name = self.upper_value_of(token);
                // A `:` here makes this `ns:name`. Peeked rather than consumed,
                // because the token is put back when it is not a colon.
                if self.peek_real().map(|next| next.kind.tag()) != Some(Tag::Colon) {
                    return Ok(ClassRef {
                        namespace: None,
                        name,
                    });
                }
                self.next_real();
                // Measured: `::class c subclass rexx:` is 20.921.
                let qualified = self.next_symbol().map_err(|_| self.error(E20_921, []))?;
                Ok(ClassRef {
                    namespace: Some(first),
                    name: Box::from(self.ctx.symbols.name(qualified).as_bytes()),
                })
            }
            _ => Err(self.found(msg, Some(token))),
        }
    }

    // ---- ::METHOD and ::ATTRIBUTE ----

    fn method(&mut self, cursor: &ClauseCursor) -> Result<DirectiveKind, ParseError> {
        let (name, upper) = self.require_name_key(E19_902)?;
        let mut method = MethodDirective {
            name,
            class_method: false,
            attribute: false,
            abstract_: false,
            access: Access::Default,
            protection: Protection::Default,
            guard: GuardOption::Default,
            external: None,
            delegate: None,
            body: None,
        };
        // The EXTERNAL string is kept undecoded until the shape is known,
        // because the shapes decode it at different points and the error order
        // is observable. Measured: `::method m external "junk"` with a body is
        // 99.917 on line 1, while the same with ATTRIBUTE added is 99.934 on
        // line 2, so the attribute shape checks the body FIRST and the plain
        // external shape decodes first.
        let mut external: Option<Box<[u8]>> = None;
        let mut slots = Slots::default();
        while let Some(token) = self.next_real() {
            let sub = self.sub_directive(token);
            if let Some((slot, sub)) = sub.and_then(|sub| member_slot(sub).map(|slot| (slot, sub)))
            {
                self.fill(&mut slots, b"METHOD", slot, sub, token)?;
            }
            match sub {
                Some(SUBDIR_CLASS) => method.class_method = true,
                Some(SUBDIR_EXTERNAL) => {
                    // And a symbol is not enough: measured, `::method m external
                    // nostring` is
                    // 19.905.
                    external = Some(self.require_literal(E19_905)?);
                }
                Some(SUBDIR_PRIVATE) => method.access = Access::Private,
                Some(SUBDIR_PACKAGE) => method.access = Access::Package,
                Some(SUBDIR_PUBLIC) => method.access = Access::Public,
                Some(SUBDIR_PROTECTED) => method.protection = Protection::Protected,
                Some(SUBDIR_UNPROTECTED) => method.protection = Protection::Unprotected,
                Some(SUBDIR_UNGUARDED) => method.guard = GuardOption::Unguarded,
                Some(SUBDIR_GUARDED) => method.guard = GuardOption::Guarded,
                Some(SUBDIR_ATTRIBUTE) => method.attribute = true,
                Some(SUBDIR_ABSTRACT) => method.abstract_ = true,
                Some(SUBDIR_DELEGATE) => {
                    // Measured: `::method m delegate "p"` is 20.926.
                    method.delegate = Some(
                        self.next_symbol()
                            .map_err(|found| self.found(E20_926, found))?,
                    );
                }
                _ => return Err(self.found(E25_902, Some(token))),
            }
        }

        // The duplicate-method check runs ahead of every shape. Measured:
        // `::method m class` with a body holding a syntax error and no `::CLASS`
        // above it is 99.905.
        self.require_class(method.class_method)?;
        let member = Member {
            constant: false,
            attribute: method.attribute,
        };
        let side = method.class_method;
        self.claim(upper.clone(), false, side, member, E99_902)?;

        // The shapes, in order, because they are not disjoint: ATTRIBUTE
        // combines with each of EXTERNAL and ABSTRACT, and DELEGATE combines
        // with ATTRIBUTE. `::method m delegate p attribute` and `::method m
        // attribute abstract` are both rc 0.
        if let Some(delegate) = method.delegate {
            // The delegate-name check runs BEFORE `check_directive` here.
            // Measured: `::method m delegate 5` with a body is 99.925 on line 1,
            // not
            // 99.946 on line 2.
            self.require_variable_name(self.ctx.symbols.name(delegate).as_bytes())?;
            self.check_directive(cursor, E99_946)?;
            if method.attribute {
                self.claim(upper, true, side, member, E99_902)?;
            }
        } else if method.attribute {
            // The setter's duplicate check comes before the body check here.
            self.claim(upper, true, side, member, E99_902)?;
            self.check_directive(cursor, E99_934)?;
            method.external = self.decode_external(external.as_deref(), false)?;
            self.bound = method.external.is_some();
            // And here it runs AFTER, and only in the sub-branch that generates
            // the accessor pair. Measured: `::method 3 attribute` with a body is
            // 99.934 on line 2, while `::method 3 attribute abstract` and
            // `::method 3 attribute external "LIBRARY x"` never reach the check
            // at all and are rc 0 and 98.903.
            if external.is_none() && !method.abstract_ {
                self.require_variable_name(&method.name)?;
            }
        } else if method.abstract_ {
            self.check_directive(cursor, E99_933)?;
        } else if external.is_none() {
            method.body = Some(Body::default());
        } else {
            method.external = self.decode_external(external.as_deref(), false)?;
            self.check_directive(cursor, E99_936)?;
            self.bound = true;
        }
        Ok(DirectiveKind::Method(Box::new(method)))
    }

    fn attribute(&mut self, cursor: &ClauseCursor) -> Result<DirectiveKind, ParseError> {
        let (name, upper) = self.require_name_key(E19_914)?;
        let mut attribute = AttributeDirective {
            name,
            style: AttributeStyle::Both,
            class_method: false,
            abstract_: false,
            access: Access::Default,
            protection: Protection::Default,
            guard: GuardOption::Default,
            external: None,
            delegate: None,
            body: None,
        };
        let mut external: Option<Box<[u8]>> = None;
        let mut slots = Slots::default();
        while let Some(token) = self.next_real() {
            let sub = self.sub_directive(token);
            // GET and SET share one slot of their own.
            let slot = match sub {
                Some(SUBDIR_GET | SUBDIR_SET) => Some(STYLE_SLOT),
                Some(sub) => member_slot(sub).filter(|_| sub != SUBDIR_ATTRIBUTE),
                None => None,
            };
            if let (Some(slot), Some(sub)) = (slot, sub) {
                self.fill(&mut slots, b"ATTRIBUTE", slot, sub, token)?;
            }
            match sub {
                Some(SUBDIR_GET) => attribute.style = AttributeStyle::Get,
                Some(SUBDIR_SET) => attribute.style = AttributeStyle::Set,
                Some(SUBDIR_CLASS) => attribute.class_method = true,
                Some(SUBDIR_PRIVATE) => attribute.access = Access::Private,
                Some(SUBDIR_PUBLIC) => attribute.access = Access::Public,
                Some(SUBDIR_PACKAGE) => attribute.access = Access::Package,
                Some(SUBDIR_PROTECTED) => attribute.protection = Protection::Protected,
                Some(SUBDIR_UNPROTECTED) => attribute.protection = Protection::Unprotected,
                Some(SUBDIR_UNGUARDED) => attribute.guard = GuardOption::Unguarded,
                Some(SUBDIR_GUARDED) => attribute.guard = GuardOption::Guarded,
                Some(SUBDIR_EXTERNAL) => {
                    external = Some(self.require_literal(E19_905)?);
                }
                Some(SUBDIR_ABSTRACT) => attribute.abstract_ = true,
                Some(SUBDIR_DELEGATE) => {
                    attribute.delegate = Some(
                        self.next_symbol()
                            .map_err(|found| self.found(E20_926, found))?,
                    );
                }
                _ => return Err(self.found(E25_925, Some(token))),
            }
        }

        // The name check runs before the style switch and so before every body
        // check; it runs first deliberately, so that errors are diagnosed on the
        // correct line: `::attribute 3` with a body is 99.925 on line 1, not
        // 99.937 on line 2, and `::attribute 3 external "LIBRARY x"` is 99.925
        // too.
        self.require_variable_name(&attribute.name)?;
        // Each style's duplicate-method check comes next, ahead of its body
        // check. Measured: `::attribute 'foo' class` with a body and no
        // `::CLASS` above it is
        // 99.905, not 99.937.
        self.require_class(attribute.class_method)?;
        let member = Member {
            constant: false,
            attribute: true,
        };
        let side = attribute.class_method;
        match attribute.style {
            AttributeStyle::Both => {
                self.claim(upper.clone(), false, side, member, E99_931)?;
                self.claim(upper, true, side, member, E99_931)?;
            }
            AttributeStyle::Get => self.claim(upper, false, side, member, E99_931)?,
            AttributeStyle::Set => self.claim(upper, true, side, member, E99_931)?,
        }

        // Every shape here checks the body BEFORE decoding the external
        // string, unlike `::METHOD`'s plain external shape. Measured:
        // `::attribute a get external "junk"` with a body is 99.935 on line 2,
        // where the same on `::method` is 99.917 on line 1.
        match attribute.style {
            // Both methods are generated, so a body can never belong here.
            AttributeStyle::Both => {
                self.check_directive(cursor, E99_937)?;
                // The delegate's own name check, which for this style comes
                // AFTER the body check where for GET/SET it comes before.
                // Measured: `::attribute a delegate 5` with a body is 99.937 on
                // line 2, and `::attribute a get delegate 5` with a body is
                // 99.925 on line 1.
                if let Some(delegate) = attribute.delegate {
                    self.require_variable_name(self.ctx.symbols.name(delegate).as_bytes())?;
                }
            }
            AttributeStyle::Get | AttributeStyle::Set => {
                if external.is_some() {
                    self.check_directive(cursor, E99_935)?;
                } else if attribute.abstract_ {
                    self.check_directive(cursor, E99_940)?;
                } else if let Some(delegate) = attribute.delegate {
                    self.require_variable_name(self.ctx.symbols.name(delegate).as_bytes())?;
                    self.check_directive(cursor, E99_947)?;
                } else {
                    attribute.body = self.has_body(cursor).then(Body::default);
                }
            }
        }
        attribute.external = self.decode_external(external.as_deref(), false)?;
        self.bound = attribute.external.is_some();
        Ok(DirectiveKind::Attribute(Box::new(attribute)))
    }

    /// The `EXTERNAL` decoding shared by the method and routine forms.
    fn decode_external(
        &self,
        spec: Option<&[u8]>,
        registered: bool,
    ) -> Result<Option<ExternalSpec>, ParseError> {
        let Some(spec) = spec else {
            return Ok(None);
        };
        // `words()` splits on blanks and upcases the FIRST word only, which is
        // why the library name keeps its case. A blank is a space or a tab and
        // nothing else: so tabs do separate words, and `" library x "` resolves
        // the library `x`.
        let words: Vec<&[u8]> = spec
            .split(|&byte| byte == b' ' || byte == b'\t')
            .filter(|word| !word.is_empty())
            .collect();
        // Measured for the empty string, for one word, for four words and for a
        // first word that is neither keyword.
        let bad = || self.error(E99_917, [spec.to_vec()]);
        let Some((&keyword, rest)) = words.split_first() else {
            return Err(bad());
        };
        let mut keyword = keyword.to_vec();
        keyword.make_ascii_uppercase();
        let is_registered = registered && keyword == b"REGISTERED";
        if keyword != b"LIBRARY" && !is_registered {
            return Err(bad());
        }
        let (library, entry) = match rest {
            [library] => (*library, None),
            [library, entry] => (*library, Some(Box::from(*entry))),
            _ => return Err(bad()),
        };
        Ok(Some(ExternalSpec {
            registered: is_registered,
            library: Box::from(library),
            entry,
        }))
    }

    // ---- ::CONSTANT ----

    fn constant(&mut self, cursor: &ClauseCursor) -> Result<DirectiveKind, ParseError> {
        let (name, upper) = self.require_name_key(E19_915)?;
        let value = match self.peek_real() {
            // No value at all, whose value is the name as written. Measured:
            // `::constant c` is rc 0.
            None => ConstantValue::Name,
            Some(token) if token.kind.tag() == Tag::LeftParen => {
                self.next_real();
                let root = self.constant_expression(token)?;
                // The one expression outside any code body takes the arena
                // its parse built, as a body does.
                let value = ConstantValue::Expression {
                    exprs: self.ctx.take_exprs(),
                    root,
                };
                debug_assert_eq!(
                    value.check(Bounds {
                        text: self.ctx.source.parts().0.len(),
                        symbols: self.ctx.symbols.len(),
                    }),
                    Ok(()),
                    "a ::CONSTANT arena is consistent"
                );
                value
            }
            Some(token) if matches!(token.kind.tag(), Tag::Symbol | Tag::Literal) => {
                self.next_real();
                ConstantValue::Text(self.value_of(token))
            }
            Some(_) => ConstantValue::Text(
                self.signed_constant()
                    .map_err(|refused| self.error(E19_916, [refused.token]))?,
            ),
        };
        // Measured: `::constant c 5 6` is
        // 21.913.
        self.required_end(E21_913)?;
        // Measured: 99.938 on line 2.
        self.check_directive(cursor, E99_938)?;
        // The duplicate checks, the class side only under a `::CLASS`, then
        // the constant getter's 99.906.
        let member = Member {
            constant: true,
            attribute: false,
        };
        self.claim(upper.clone(), false, false, member, E99_932)?;
        if self.declared.in_class {
            self.claim(upper, false, true, member, E99_932)?;
        } else if matches!(value, ConstantValue::Expression { .. }) {
            return Err(self.error(E99_906, [name.to_ascii_uppercase()]));
        }
        Ok(DirectiveKind::Constant(Box::new(ConstantDirective {
            name,
            value,
        })))
    }

    /// The constant expression parse, entered with the `(` `opener` already
    /// consumed.
    fn constant_expression(&mut self, opener: &Token) -> Result<ExprId, ParseError> {
        // Measured: `::constant c ()` is 35.936.
        let expr = parse_expr(self.ctx, &mut self.cursor, Terminators::RIGHT, E35_936)?;
        // Measured: `::constant c (1+2` is 36.901. No blank can sit before a
        // `)`, so the next-token read and next-real read agree here.
        match self.next_real() {
            Some(token) if token.kind.tag() == Tag::RightParen => Ok(expr),
            _ => Err(self.unmatched_paren(opener)),
        }
    }

    /// The signed-number value form that `::CONSTANT` and `::ANNOTATE` share.
    fn signed_constant(&mut self) -> Result<Box<[u8]>, NotSigned> {
        let token = self.next_real();
        let sign: &[u8] = match token.map(|token| &token.kind) {
            Some(TokenKind::Operator(Operator::Plus)) => b"+",
            Some(TokenKind::Operator(Operator::Subtract)) => b"-",
            _ => {
                return Err(NotSigned {
                    token: display_value(self.ctx, token),
                    value: None,
                });
            }
        };
        let refused = |value| NotSigned {
            token: sign.to_vec(),
            value,
        };
        let second = match self.next_real() {
            Some(second)
                if matches!(
                    second.kind,
                    TokenKind::Symbol {
                        class: SymbolClass::Constant,
                        ..
                    }
                ) =>
            {
                second
            }
            _ => return Err(refused(None)),
        };
        let mut value = sign.to_vec();
        value.extend_from_slice(&self.value_of(second));
        if !is_number(&value) {
            return Err(refused(Some(value)));
        }
        Ok(value.into_boxed_slice())
    }

    // ---- ::ANNOTATE ----

    fn annotate(&mut self) -> Result<DirectiveKind, ParseError> {
        // And a literal is not enough: measured, `::annotate "package"` is
        // 20.924.
        let Some(token) = self.next_real() else {
            return Err(self.found(E20_924, None));
        };
        // One error for every named target, naming the directive and the target.
        // Measured: `::annotate class` is 19.925.
        let target = match self.sub_directive(token) {
            Some(SUBDIR_PACKAGE) => AnnotationTarget::Package,
            Some(SUBDIR_CLASS) => AnnotationTarget::Class(self.annotated_name(b"CLASS")?),
            Some(SUBDIR_ROUTINE) => AnnotationTarget::Routine(self.annotated_name(b"ROUTINE")?),
            Some(SUBDIR_METHOD) => AnnotationTarget::Method(self.annotated_name(b"METHOD")?),
            Some(SUBDIR_ATTRIBUTE) => {
                AnnotationTarget::Attribute(self.annotated_name(b"ATTRIBUTE")?)
            }
            Some(SUBDIR_CONSTANT) => AnnotationTarget::Constant(self.annotated_name(b"CONSTANT")?),
            // A non-symbol reaches 20.924 above, so this is a symbol that is
            // not one of the six. Measured: `::annotate junk k 1` is 25.928.
            _ => {
                if token.kind.tag() != Tag::Symbol {
                    return Err(self.found(E20_924, Some(token)));
                }
                return Err(self.found(E25_928, Some(token)));
            }
        };
        if self.declared.checked {
            self.require_annotation_target(&target)?;
        }
        let mut annotations = Vec::new();
        while !self.at_end() {
            annotations.push(self.annotation()?);
        }
        Ok(DirectiveKind::Annotate(Box::new(Annotate {
            target,
            annotations,
        })))
    }

    /// 99.945 for a target the directives so far do not declare, which
    /// the `::ANNOTATE` parse checks before reading any pair.
    fn require_annotation_target(&self, target: &AnnotationTarget) -> Result<(), ParseError> {
        let attribute = |name: &[u8], side: bool| {
            let tables = self.declared.tables.as_deref();
            [false, true].into_iter().any(|setter| {
                tables
                    .and_then(|tables| {
                        tables
                            .members
                            .get(&member_key(side, Name::Borrowed(name), setter))
                    })
                    .is_some_and(|member| member.attribute)
            })
        };
        let (kind, name): (&[u8], &[u8]) = match target {
            AnnotationTarget::Package => return Ok(()),
            AnnotationTarget::Class(name)
                if self
                    .declared
                    .tables
                    .as_deref()
                    .is_some_and(|tables| tables.classes.contains(&name[..])) =>
            {
                return Ok(());
            }
            AnnotationTarget::Class(name) => (b"class", name),
            AnnotationTarget::Routine(name)
                if self
                    .declared
                    .tables
                    .as_deref()
                    .is_some_and(|tables| tables.routines.contains(&name[..])) =>
            {
                return Ok(());
            }
            AnnotationTarget::Routine(name) => (b"routine", name),
            AnnotationTarget::Method(name) if self.find_member(name).is_some() => return Ok(()),
            AnnotationTarget::Method(name) => (b"method", name),
            AnnotationTarget::Constant(name)
                if self.find_member(name).is_some_and(|member| member.constant) =>
            {
                return Ok(());
            }
            AnnotationTarget::Constant(name) => (b"constant", name),
            AnnotationTarget::Attribute(name)
                if attribute(name, false) || attribute(name, true) =>
            {
                return Ok(());
            }
            AnnotationTarget::Attribute(name) => (b"attribute", name),
        };
        Err(self.error(E99_945, [kind.to_vec(), name.to_vec()]))
    }

    /// The upcased name an `::ANNOTATE` of the `target` kind requires.
    fn annotated_name(&mut self, target: &'static [u8]) -> Result<Box<[u8]>, ParseError> {
        match self.next_name() {
            Ok(token) => Ok(self.upper_value_of(token)),
            Err(_) => Err(self.error(E19_925, [b"::ANNOTATE".to_vec(), target.to_vec()])),
        }
    }

    /// One `name value` pair.
    fn annotation(&mut self) -> Result<Annotation, ParseError> {
        // Measured: `::annotate package "a" 1` is 20.919.
        let name = self
            .next_symbol()
            .map_err(|found| self.found(E20_919, found))?;
        let value = match self.peek_real() {
            // A DIFFERENT number from the bad-value one. Measured: `::annotate
            // package a` is 19.924 and `::annotate package a *` is 19.923.
            None => return Err(self.error(E19_924, [])),
            Some(token) if matches!(token.kind.tag(), Tag::Symbol | Tag::Literal) => {
                self.next_real();
                self.value_of(token)
            }
            // No parenthesised form here, unlike `::CONSTANT`.
            Some(_) => self
                .signed_constant()
                .map_err(|refused| self.error(E19_923, [refused.value.unwrap_or(refused.token)]))?,
        };
        Ok(Annotation { name, value })
    }

    // ---- ::OPTIONS ----

    fn options(&mut self) -> Result<DirectiveKind, ParseError> {
        let mut options = Vec::new();
        while let Some(token) = self.next_real() {
            // Measured: `::options junk` and `::options "digits" 9` are both
            // 25.924.
            match self.sub_directive(token) {
                Some(SUBDIR_DIGITS) => {
                    // Then Measured: `::options digits -1` is 19.917 because a `-`
                    // is neither a symbol nor a literal, and `::options digits 0`
                    // is 26.5 because the value must exceed zero.
                    let value = self.require_name(E19_917)?;
                    let digits = whole_number(&value, ARGUMENT_DIGITS)
                        .filter(|&digits| digits >= 1)
                        .and_then(|digits| usize::try_from(digits).ok())
                        .ok_or_else(|| self.error(E26_5, [value.to_vec()]))?;
                    if digits <= self.declared.fuzz {
                        return Err(self.numeric_conflict(digits, self.declared.fuzz));
                    }
                    self.declared.digits = digits;
                    options.push(PackageOption::Digits(digits));
                }
                Some(SUBDIR_FORM) => {
                    // Then This argument resolves against `subKeywords[]`:
                    // measured, `::options form value` is 25.938 where `VALUE` is a
                    // row of that table, and `::options form "scientific"` is
                    // 20.925.
                    let token = match self.next_real() {
                        Some(token) if token.kind.tag() == Tag::Symbol => token,
                        found => return Err(self.found(E20_925, found)),
                    };
                    let form = match self.sub_keyword(token) {
                        Some(SUBKEY_SCIENTIFIC) => OptionsForm::Scientific,
                        Some(SUBKEY_ENGINEERING) => OptionsForm::Engineering,
                        _ => return Err(self.found(E25_938, Some(token))),
                    };
                    options.push(PackageOption::Form(form));
                }
                Some(SUBDIR_FUZZ) => {
                    // Then Zero is legal here where it is not for DIGITS:
                    // measured, `::options fuzz 0` is rc 0 and `::options fuzz
                    // "-1"` is 26.6.
                    let value = self.require_name(E19_918)?;
                    // `try_from` also rejects a negative, which is what an
                    // unsigned-number request does and is why FUZZ has no
                    // lower-bound filter of its own.
                    let fuzz = whole_number(&value, ARGUMENT_DIGITS)
                        .and_then(|fuzz| usize::try_from(fuzz).ok())
                        .ok_or_else(|| self.error(E26_6, [value.to_vec()]))?;
                    if fuzz >= self.declared.digits {
                        return Err(self.numeric_conflict(self.declared.digits, fuzz));
                    }
                    self.declared.fuzz = fuzz;
                    options.push(PackageOption::Fuzz(fuzz));
                }
                Some(SUBDIR_TRACE) => {
                    // Then Measured: `::options trace zzz` is 24.1 and `::options
                    // trace r` is rc 0.
                    let value = self.require_name(E19_919)?;
                    check_trace_setting(&value).map_err(|()| self.bad_trace_setting(&value))?;
                    options.push(PackageOption::Trace(value));
                }
                // The seven condition options, each taking SYNTAX or CONDITION.
                // NOVALUE additionally accepts ERROR, which is kept for
                // backwards compatibility, and nothing else accepts it:
                // `::options novalue error` is rc 0 while `::options error
                // error` and `::options all error` are 25.927.
                Some(SUBDIR_ALL) => options.push(self.condition_option(ConditionOption::All)?),
                Some(SUBDIR_ERROR) => options.push(self.condition_option(ConditionOption::Error)?),
                Some(SUBDIR_FAILURE) => {
                    options.push(self.condition_option(ConditionOption::Failure)?);
                }
                Some(SUBDIR_LOSTDIGITS) => {
                    options.push(self.condition_option(ConditionOption::LostDigits)?);
                }
                Some(SUBDIR_NOSTRING) => {
                    options.push(self.condition_option(ConditionOption::NoString)?);
                }
                Some(SUBDIR_NOTREADY) => {
                    options.push(self.condition_option(ConditionOption::NotReady)?);
                }
                Some(SUBDIR_NOVALUE) => {
                    options.push(self.condition_option(ConditionOption::NoValue)?);
                }
                Some(SUBDIR_NOPROLOG) => options.push(PackageOption::Prolog(false)),
                Some(SUBDIR_PROLOG) => options.push(PackageOption::Prolog(true)),
                Some(SUBDIR_NUMERIC) => {
                    // The second argument that resolves against
                    // `subKeywords[]`. Measured: `::options numeric noinherit`
                    // is rc 0 even though NOINHERIT is not a sub-directive at
                    // all, and `::options numeric syntax` is 25.935 even
                    // though SYNTAX is.
                    let token = match self.next_real() {
                        Some(token) if token.kind.tag() == Tag::Symbol => token,
                        found => return Err(self.found(E20_935, found)),
                    };
                    let inherit = match self.sub_keyword(token) {
                        Some(SUBKEY_INHERIT) => true,
                        Some(SUBKEY_NOINHERIT) => false,
                        _ => return Err(self.found(E25_935, Some(token))),
                    };
                    options.push(PackageOption::NumericInherit(inherit));
                }
                // Enables a feature for the whole package, which the
                // pre-pass `feature::collect` has already read, so there is
                // nothing to record here.
                Some(SUBDIR_EXPERIMENTAL) => {
                    self.experimental_option(token, self.channel)?;
                }
                _ => return Err(self.found(E25_924, Some(token))),
            }
        }
        Ok(DirectiveKind::Options(options))
    }

    /// The name that follows the `EXPERIMENTAL` keyword `token`. Every fault is
    /// 25.924, the unknown-keyword error (`r[exp.index.fault]`): on the stable channel the keyword
    /// itself is the unknown one, whatever follows it, and on nightly it is
    /// the name that is not a feature, or the keyword when no symbol follows
    /// (`r[exp.index.stable]`).
    fn experimental_option(
        &mut self,
        token: &Token,
        channel: Channel,
    ) -> Result<Feature, ParseError> {
        if channel == Channel::Stable {
            return Err(self.found(E25_924, Some(token)));
        }
        let name = match self.next_real() {
            Some(name) if name.kind.tag() == Tag::Symbol => name,
            _ => return Err(self.found(E25_924, Some(token))),
        };
        Feature::from_name(&self.value_of(name)).ok_or_else(|| self.found(E25_924, Some(name)))
    }

    /// 33.1 for a package `digits` that does not exceed its `fuzz`.
    #[cold]
    #[inline(never)]
    fn numeric_conflict(&self, digits: usize, fuzz: usize) -> ParseError {
        self.error(
            E33_1,
            [
                digits.to_string().into_bytes(),
                fuzz.to_string().into_bytes(),
            ],
        )
    }

    /// One of the seven condition options and its `SYNTAX`/`CONDITION`
    /// argument.
    fn condition_option(&mut self, which: ConditionOption) -> Result<PackageOption, ParseError> {
        // The same number for all seven. Measured: `::options novalue` with
        // nothing after it and `::options novalue "syntax"` are both 20.929.
        let name = || condition_option_name(which).to_vec();
        let Some(token) = self.next_real() else {
            return Err(self.error(E20_929, [name()]));
        };
        if token.kind.tag() != Tag::Symbol {
            return Err(self.error(E20_929, [name()]));
        }
        let syntax = match self.sub_directive(token) {
            Some(SUBDIR_SYNTAX) => true,
            Some(SUBDIR_CONDITION) => false,
            // `SUBDIRECTIVE_ERROR` falls through to the SYNTAX arm for NOVALUE
            // alone.
            Some(SUBDIR_ERROR) if which == ConditionOption::NoValue => true,
            _ => return Err(self.error(E25_927, [name(), self.value_of(token).into_vec()])),
        };
        Ok(PackageOption::Condition { which, syntax })
    }

    // ---- ::REQUIRES ----

    fn requires(&mut self) -> Result<DirectiveKind, ParseError> {
        let name = self.require_name(E19_904)?;
        let mut requires = Requires {
            name,
            library: false,
            namespace: None,
        };
        let mut slots = Slots::default();
        while let Some(token) = self.next_real() {
            // LIBRARY and NAMESPACE fill one slot.
            let sub = self.sub_directive(token);
            if let Some(sub @ (SUBDIR_NAMESPACE | SUBDIR_LIBRARY)) = sub {
                self.fill(&mut slots, b"REQUIRES", 0, sub, token)?;
            }
            match sub {
                Some(SUBDIR_NAMESPACE) => {
                    // Measured: `::requires "x" namespace "ns"` is 20.920.
                    let namespace = self.next_symbol().map_err(|_| self.error(E20_920, []))?;
                    // The symbol is already upcased, so this catches every
                    // spelling of REXX.
                    if self.ctx.symbols.name(namespace) == "REXX" {
                        return Err(self.error(E99_944, []));
                    }
                    requires.namespace = Some(namespace);
                }
                Some(SUBDIR_LIBRARY) => requires.library = true,
                _ => return Err(self.found(E25_904, Some(token))),
            }
        }
        Ok(DirectiveKind::Requires(Box::new(requires)))
    }

    // ---- ::RESOURCE ----

    fn resource(&mut self) -> Result<DirectiveKind, ParseError> {
        let (name, key) = self.require_name_key(E19_920)?;
        let mut end_marker: Box<[u8]> = Box::from(DEFAULT_RESOURCE_END);
        if !self.at_end() {
            // For a non-symbol and for any sub-directive but END. Measured:
            // `::resource data junk` is
            // 25.926.
            let token = self.next_real().expect("at_end was false");
            if self.sub_directive(token) != Some(SUBDIR_END) {
                return Err(self.found(E25_926, Some(token)));
            }
            // And the marker is UPCASED when it comes from a symbol because that
            // is the value it has: `::resource data end stop` is closed by
            // `STOP` and not by `stop`.
            end_marker = self.require_name(E19_921)?;
            // Measured: `::resource data end "x" extra` is 21.914.
            self.required_end(E21_914)?;
        }
        // Before the body is read.
        if self.declared.checked && !self.declared.tables_mut().resources.insert(key) {
            return Err(self.error(E99_942, []));
        }

        // `scan_resource_if_directive` copies a body for exactly the clause
        // shape enforced above, so a missing one means the marker never came.
        let Some(body) = self
            .ctx
            .resources
            .iter()
            .find(|body| body.directive == self.clause.tokens.start)
        else {
            return Err(self.error(E99_943, [end_marker.into_vec(), name.into_vec()]));
        };
        Ok(DirectiveKind::Resource(Box::new(Resource {
            name,
            end_marker,
            lines: body.lines.clone(),
        })))
    }

    // ---- ::ROUTINE ----

    fn routine(&mut self, cursor: &ClauseCursor) -> Result<DirectiveKind, ParseError> {
        let (name, key) = self.require_name_key(E19_903)?;
        // The duplicate-routine check, ahead of the options.
        if self.declared.checked && !self.declared.tables_mut().routines.insert(key) {
            return Err(self.error(E99_903, []));
        }
        let mut routine = RoutineDirective {
            name,
            access: Access::Default,
            external: None,
            body: None,
        };
        let mut external: Option<Box<[u8]>> = None;
        let mut slots = Slots::default();
        while let Some(token) = self.next_real() {
            let sub = self.sub_directive(token);
            let slot = match sub {
                Some(SUBDIR_EXTERNAL) => Some(0),
                Some(SUBDIR_PUBLIC | SUBDIR_PRIVATE) => Some(1),
                _ => None,
            };
            if let (Some(slot), Some(sub)) = (slot, sub) {
                self.fill(&mut slots, b"ROUTINE", slot, sub, token)?;
            }
            match sub {
                Some(SUBDIR_EXTERNAL) => {
                    external = Some(self.require_literal(E19_905)?);
                }
                Some(SUBDIR_PUBLIC) => routine.access = Access::Public,
                Some(SUBDIR_PRIVATE) => routine.access = Access::Private,
                _ => return Err(self.found(E25_903, Some(token))),
            }
        }
        match external {
            // `REGISTERED` is accepted here and nowhere else.
            Some(spec) => {
                routine.external = self.decode_external(Some(&spec), true)?;
                self.check_directive(cursor, E99_939)?;
                self.bound = true;
            }
            None => routine.body = Some(Body::default()),
        }
        Ok(DirectiveKind::Routine(Box::new(routine)))
    }
}

/// What `signed_constant` names when it refuses: `token`, the token found there
/// (the one found where a sign was wanted, otherwise the sign), and `value`,
/// the signed value when only the number test failed.
struct NotSigned {
    token: Vec<u8>,
    value: Option<Vec<u8>>,
}

/// The keyword a condition option is spelled with, as 20.929 and 25.927 name it.
fn condition_option_name(which: ConditionOption) -> &'static [u8] {
    match which {
        ConditionOption::All => b"ALL",
        ConditionOption::Error => b"ERROR",
        ConditionOption::Failure => b"FAILURE",
        ConditionOption::LostDigits => b"LOSTDIGITS",
        ConditionOption::NoString => b"NOSTRING",
        ConditionOption::NotReady => b"NOTREADY",
        ConditionOption::NoValue => b"NOVALUE",
    }
}

/// Whether `name` spells a variable: a simple name, a stem, or a compound,
/// made of symbol characters alone and starting with neither a period nor a
/// digit (`r[dir.attribute.name]`). An exponent's sign belongs to a number,
/// which a name starting with a letter is not.
fn is_variable_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() <= MAX_SYMBOL_LENGTH
        && name.iter().all(|byte| is_symbol_char(*byte))
        && !(name[0] == b'.' || name[0].is_ascii_digit())
}

#[cfg(test)]
mod tests;
