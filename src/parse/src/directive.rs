//! Reads the directives of a program (dir.index.directive).

mod member;
mod names;
mod option;

use correxxt_inventory::errors::{self, Msg};

use crate::ast::{
    Access, Annotate, Annotation, AnnotationTarget, Body, ClassDirective, ClassRef,
    ConstantDirective, ConstantValue, DirectiveKind, Requires, Resource, RoutineDirective,
};
use crate::body::{read_body, shown_clause};
use crate::convert::is_number;
use crate::error::ParseError;
use crate::expression::ExprParser;
use crate::keywords;
use crate::operator::Operator;
use crate::reader::Reader;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, Token, TokenKind};
use crate::tokens::Clause;
use names::{Member, Names};
use option::Digits;

pub(crate) use option::experimental_features;

/// Whether `clause` is a directive: its first token is `::`.
pub(crate) fn starts_directive(clause: &Clause<'_>) -> bool {
    let first = clause.tokens().first();
    first.is_some_and(|first| first.kind() == TokenKind::DoubleColon)
}

/// Whether the directive names a library with EXTERNAL.
pub(crate) fn has_external(directive: &DirectiveKind) -> bool {
    match directive {
        DirectiveKind::Attribute(attribute) => attribute.external.is_some(),
        DirectiveKind::Method(method) => method.external.is_some(),
        DirectiveKind::Routine(routine) => routine.external.is_some(),
        _ => false,
    }
}

/// What the directives read so far mean for the ones that follow.
pub(crate) struct Earlier {
    names: Names,
    /// Whether there was a `::CLASS`.
    has_class: bool,
    digits: Digits,
}

impl Earlier {
    /// Before the first directive of a program.
    pub(crate) fn checked() -> Self {
        Earlier {
            names: Names::checked(),
            has_class: false,
            digits: Digits::default(),
        }
    }

    /// The same for a program that is known to be right. No name is kept or compared.
    pub(crate) fn unchecked() -> Self {
        Earlier {
            names: Names::unchecked(),
            ..Earlier::checked()
        }
    }
}

/// Reads the directive whose clause `reader` is in, and the body of code after it if the
/// directive takes one. `reader` then stands before the next clause that belongs to neither.
///
/// `parser` has read no expression since the last body.
///
/// # Errors
///
/// The first one in the directive, in its body or, for a directive that refuses code, in the
/// clause after it. It has the part of the text that its report shows.
pub(crate) fn read_directive<'t>(
    reader: &mut Reader<'t>,
    parser: &mut ExprParser<'_>,
    earlier: &mut Earlier,
) -> Result<DirectiveKind, ParseError> {
    reader.next_token();
    let word = reader.next_token().and_then(Token::symbol);
    let read = match word {
        Some(word) => Reading {
            word,
            reader,
            parser,
            earlier,
        }
        .read(),
        None => {
            let start = reader.clause().range().start;
            Err(ParseError::raise(errors::E20_916, start, []))
        }
    };
    // An error in a body or in a later clause has its part of the text already.
    read.map_err(|error| error.echoing(shown_clause(reader)))
}

/// The keyword that a directive has given of a group. It gives at most one
/// (dir.index.options).
type Group = Option<SymbolId>;

/// The reading of one directive. The methods that take something from the clause take it
/// from where the reader stands.
struct Reading<'r, 't, 's> {
    /// The word after the `::`.
    word: SymbolId,
    reader: &'r mut Reader<'t>,
    parser: &'r mut ExprParser<'s>,
    earlier: &'r mut Earlier,
}

impl<'t> Reading<'_, 't, '_> {
    fn read(mut self) -> Result<DirectiveKind, ParseError> {
        Ok(match self.word {
            keywords::ANNOTATE => DirectiveKind::Annotate(Box::new(self.annotate()?)),
            keywords::ATTRIBUTE => DirectiveKind::Attribute(Box::new(self.attribute()?)),
            keywords::CLASS => DirectiveKind::Class(Box::new(self.class()?)),
            keywords::CONSTANT => DirectiveKind::Constant(Box::new(self.constant()?)),
            keywords::METHOD => DirectiveKind::Method(Box::new(self.method()?)),
            keywords::OPTIONS => DirectiveKind::Options(self.options()?),
            keywords::REQUIRES => DirectiveKind::Requires(Box::new(self.requires()?)),
            keywords::RESOURCE => DirectiveKind::Resource(Box::new(self.resource()?)),
            keywords::ROUTINE => DirectiveKind::Routine(Box::new(self.routine()?)),
            _ => return Err(self.error(errors::E99_916, [])),
        })
    }

    // The directives.

    /// dir.class.options
    fn class(&mut self) -> Result<ClassDirective, ParseError> {
        let Some(name) = self.name() else {
            return Err(self.error(errors::E19_901, []));
        };
        // dir.class.duplicate
        if !self.earlier.names.add_class(&name) {
            return Err(self.error(errors::E99_901, []));
        }
        self.earlier.has_class = true;

        let (mut access, mut abstract_, mut parent) = (Group::None, Group::None, Group::None);
        let mut meta = Group::None;
        let (mut subclass, mut metaclass, mut inherit) = (None, None, Vec::new());
        while let Some(token) = self.reader.next_token() {
            match token.symbol() {
                Some(word @ (keywords::PUBLIC | keywords::PRIVATE)) => {
                    self.choose(&mut access, word)?;
                }
                Some(word @ keywords::ABSTRACT) => self.choose(&mut abstract_, word)?,
                Some(word @ keywords::METACLASS) => {
                    self.choose(&mut meta, word)?;
                    metaclass = Some(self.class_ref(errors::E19_906)?);
                }
                Some(word @ keywords::SUBCLASS) => {
                    self.choose(&mut parent, word)?;
                    subclass = Some(self.class_ref(errors::E19_907)?);
                }
                Some(word @ keywords::MIXINCLASS) => {
                    self.choose(&mut parent, word)?;
                    subclass = Some(self.class_ref(errors::E19_913)?);
                }
                Some(keywords::INHERIT) => {
                    // It takes all that is left, and at least one name.
                    inherit.push(self.class_ref(errors::E19_908)?);
                    while self.reader.peek().is_some() {
                        inherit.push(self.class_ref(errors::E19_908)?);
                    }
                }
                _ => return Err(self.unexpected(errors::E25_901, token)),
            }
        }
        Ok(ClassDirective {
            name,
            access: access_of(access),
            abstract_: abstract_.is_some(),
            subclass,
            mixin: parent == Some(keywords::MIXINCLASS),
            metaclass,
            inherit,
        })
    }

    /// Reads the body of code that the directive has.
    fn code(&mut self) -> Result<Body, ParseError> {
        let code = read_body(self.reader, self.parser)?;
        Ok(Body::new(code))
    }

    /// Reads the name of a class, which may have a namespace. `missing` is the error when
    /// there is none.
    fn class_ref(&mut self, missing: Msg<1>) -> Result<ClassRef, ParseError> {
        let first = self.reader.peek().and_then(Token::symbol);
        let mut name = self.required_name(missing)?;
        if let Some(namespace) = first
            && self.next_is(TokenKind::Colon)
        {
            self.reader.next_token();
            let Some(class) = self.symbol() else {
                return Err(self.error(errors::E20_921, []));
            };
            return Ok(ClassRef {
                namespace: Some(namespace),
                name: self.spelling(class),
            });
        }
        name.make_ascii_uppercase();
        Ok(ClassRef {
            namespace: None,
            name,
        })
    }

    /// dir.constant.value, dir.constant.name
    fn constant(&mut self) -> Result<ConstantDirective, ParseError> {
        let name = self.required_name(errors::E19_915)?;
        let value = self.constant_value()?;
        if self.reader.peek().is_some() {
            return Err(self.error(errors::E21_913, [self.found()]));
        }
        self.refuse_code(errors::E99_938)?;
        let has_class = self.earlier.has_class;
        if !self.earlier.names.add_constant(&name, has_class) {
            return Err(self.error(errors::E99_932, []));
        }
        // dir.constant.floating
        if matches!(value, ConstantValue::Expression { .. }) && !has_class {
            return Err(self.error(errors::E99_906, [name.to_ascii_uppercase()]));
        }
        Ok(ConstantDirective { name, value })
    }

    fn constant_value(&mut self) -> Result<ConstantValue, ParseError> {
        let Some(&token) = self.reader.peek() else {
            return Ok(ConstantValue::Name);
        };
        if token.kind() == TokenKind::LeftParenthesis {
            return self.constant_expression();
        }
        if let Some(text) = self.name() {
            return Ok(ConstantValue::Text(text));
        }
        match self.signed_number() {
            Some(Ok(text)) => Ok(ConstantValue::Text(text)),
            _ => Err(self.unexpected(errors::E19_916, &token)),
        }
    }

    /// Reads a value in parentheses (dir.constant.expression).
    fn constant_expression(&mut self) -> Result<ConstantValue, ParseError> {
        // A `(` that ends the clause has no expression, rather than no `)`.
        let root = match self.reader.peek_nth(1) {
            Some(_) => self.parser.constant_expression(self.reader)?,
            None => None,
        };
        let Some(root) = root else {
            return Err(self.error(errors::E35_936, []));
        };
        // dir.constant.expression.labels
        let exprs = self.parser.end_body(|_| false);
        Ok(ConstantValue::Expression { exprs, root })
    }

    /// dir.requires.create, dir.requires.namespace
    fn requires(&mut self) -> Result<Requires, ParseError> {
        let name = self.required_name(errors::E19_904)?;
        let (mut kind, mut namespace) = (Group::None, None);
        while let Some(token) = self.reader.next_token() {
            match token.symbol() {
                Some(word @ keywords::LIBRARY) => self.choose(&mut kind, word)?,
                Some(word @ keywords::NAMESPACE) => {
                    self.choose(&mut kind, word)?;
                    let Some(id) = self.symbol() else {
                        return Err(self.error(errors::E20_920, []));
                    };
                    if self.parser.symbols().name(id) == "REXX" {
                        return Err(self.error(errors::E99_944, []));
                    }
                    namespace = Some(id);
                }
                _ => return Err(self.unexpected(errors::E25_904, token)),
            }
        }
        Ok(Requires {
            name,
            library: kind == Some(keywords::LIBRARY),
            namespace,
        })
    }

    /// dir.resource.create, dir.resource.delimiter
    fn resource(&mut self) -> Result<Resource, ParseError> {
        let name = self.required_name(errors::E19_920)?;
        let end_marker = match self.reader.next_token() {
            None => b"::END".as_slice().into(),
            Some(end) if end.is_symbol(keywords::END) => self.required_name(errors::E19_921)?,
            Some(token) => return Err(self.unexpected(errors::E25_926, token)),
        };
        if self.reader.peek().is_some() {
            return Err(self.error(errors::E21_914, [self.found()]));
        }
        // dir.resource.name
        if !self.earlier.names.add_resource(&name) {
            return Err(self.error(errors::E99_942, []));
        }
        let Some(lines) = self.reader.clause().data_lines() else {
            let values = [end_marker.into_vec(), name.into_vec()];
            return Err(self.error(errors::E99_943, values));
        };
        let source = self.reader.tokens().source();
        Ok(Resource {
            name,
            end_marker,
            lines: lines.filter_map(|line| source.line_span(line)).collect(),
        })
    }

    /// dir.routine.options
    fn routine(&mut self) -> Result<RoutineDirective, ParseError> {
        let name = self.required_name(errors::E19_903)?;
        // dir.routine.name
        if !self.earlier.names.add_routine(&name) {
            return Err(self.error(errors::E99_903, []));
        }
        let (mut access, mut kind, mut external) = (Group::None, Group::None, None);
        while let Some(token) = self.reader.next_token() {
            match token.symbol() {
                Some(word @ (keywords::PUBLIC | keywords::PRIVATE)) => {
                    self.choose(&mut access, word)?;
                }
                Some(word @ keywords::EXTERNAL) => {
                    self.choose(&mut kind, word)?;
                    external = Some(self.external_text()?);
                }
                _ => return Err(self.unexpected(errors::E25_903, token)),
            }
        }
        // dir.routine.external
        let (external, body) = match external {
            Some(text) => {
                let external = self.external(text)?;
                self.refuse_code(errors::E99_939)?;
                (Some(external), None)
            }
            None => (None, Some(self.code()?)),
        };
        Ok(RoutineDirective {
            name,
            access: access_of(access),
            external,
            body,
        })
    }

    /// dir.annotate.syntax, dir.annotate.value
    fn annotate(&mut self) -> Result<Annotate, ParseError> {
        let target = self.annotation_target()?;
        let mut annotations = Vec::new();
        while self.reader.peek().is_some() {
            let Some(name) = self.symbol() else {
                return Err(self.error(errors::E20_919, [self.found()]));
            };
            let value = self.annotation_value()?;
            annotations.push(Annotation { name, value });
        }
        Ok(Annotate {
            target,
            annotations,
        })
    }

    fn annotation_target(&mut self) -> Result<AnnotationTarget, ParseError> {
        /// Makes the target of a name in upper case.
        type Target = fn(Box<[u8]>) -> AnnotationTarget;

        let kind = self.reader.peek().and_then(Token::symbol);
        let (target, is_there): (Target, fn(&Names, &[u8]) -> bool) = match kind {
            None => return Err(self.error(errors::E20_924, [self.found()])),
            Some(keywords::PACKAGE) => {
                self.reader.next_token();
                return Ok(AnnotationTarget::Package);
            }
            // dir.annotate.kind
            Some(keywords::CLASS) => (AnnotationTarget::Class, Names::has_class),
            Some(keywords::ROUTINE) => (AnnotationTarget::Routine, Names::has_routine),
            Some(keywords::METHOD) => (AnnotationTarget::Method, Names::has_method),
            Some(keywords::ATTRIBUTE) => (AnnotationTarget::Attribute, Names::has_attribute),
            Some(keywords::CONSTANT) => (AnnotationTarget::Constant, Names::has_constant),
            Some(_) => return Err(self.error(errors::E25_928, [self.found()])),
        };
        let kind = self.found();
        self.reader.next_token();
        let Some(mut name) = self.name() else {
            return Err(self.error(errors::E19_925, [b"::ANNOTATE".into(), kind]));
        };
        // dir.annotate.target
        name.make_ascii_uppercase();
        if !is_there(&self.earlier.names, &name) {
            let values = [kind.to_ascii_lowercase(), name.into_vec()];
            return Err(self.error(errors::E99_945, values));
        }
        Ok(target(name))
    }

    fn annotation_value(&mut self) -> Result<Box<[u8]>, ParseError> {
        if self.reader.peek().is_none() {
            return Err(self.error(errors::E19_924, []));
        }
        if let Some(text) = self.name() {
            return Ok(text);
        }
        let found = self.found();
        match self.signed_number() {
            Some(Ok(text)) => Ok(text),
            Some(Err(text)) => Err(self.error(errors::E19_923, [text])),
            None => Err(self.error(errors::E19_923, [found])),
        }
    }

    // Parts of a clause.

    /// Reads a symbol of any kind. `None` when there is none, and then nothing is passed.
    fn symbol(&mut self) -> Option<SymbolId> {
        let symbol = self.reader.peek()?.symbol()?;
        self.reader.next_token();
        Some(symbol)
    }

    /// Reads a symbol or a string and answers its text: a symbol in upper case and a string
    /// as written (dir.index.names). `None` when neither comes, and then nothing is passed.
    fn name(&mut self) -> Option<Box<[u8]>> {
        let token = self.reader.peek()?;
        let text = match token.symbol() {
            Some(symbol) => self.spelling(symbol),
            None => self.reader.value(token)?.into(),
        };
        self.reader.next_token();
        Some(text)
    }

    /// Reads a [`name`](Self::name). `missing` is the error when there is none, and it shows
    /// what stands there.
    fn required_name(&mut self, missing: Msg<1>) -> Result<Box<[u8]>, ParseError> {
        match self.name() {
            Some(name) => Ok(name),
            None => Err(self.error(missing, [self.found()])),
        }
    }

    /// Reads a sign and the constant symbol after it, and joins them. `None` when no sign
    /// comes. When they are no number, the error is the text of both, or the sign alone when
    /// something else follows it.
    fn signed_number(&mut self) -> Option<Result<Box<[u8]>, Vec<u8>>> {
        let sign = match self.reader.peek()?.kind() {
            TokenKind::Operator(Operator::Plus) => b'+',
            TokenKind::Operator(Operator::Subtract) => b'-',
            _ => return None,
        };
        self.reader.next_token();
        let mut text = vec![sign];
        if self.next_is(TokenKind::Symbol(SymbolKind::Constant))
            && let Some(number) = self.symbol()
        {
            text.extend_from_slice(self.parser.symbols().name(number).as_bytes());
            if is_number(&text) {
                return Some(Ok(text.into()));
            }
        }
        Some(Err(text))
    }

    /// Takes `keyword` as the one that the directive gives of its group (dir.index.options).
    fn choose(&self, group: &mut Group, keyword: SymbolId) -> Result<(), ParseError> {
        let Some(earlier) = group.replace(keyword) else {
            return Ok(());
        };
        let [directive, keyword, before] =
            [self.word, keyword, earlier].map(|word| self.spelling(word).into_vec());
        Err(if keyword == before {
            self.error(errors::E25_936, [directive, keyword])
        } else {
            self.error(errors::E25_937, [keyword, directive, before])
        })
    }

    /// Checks that no code follows the directive, which `message` says otherwise
    /// (dir.index.section). The reader stays in the clause of the directive.
    fn refuse_code(&self, message: Msg<0>) -> Result<(), ParseError> {
        let mut ahead = self.reader.clone();
        match ahead.next_clause()? {
            Some(clause) if !starts_directive(&clause) => {
                let shown = shown_clause(&ahead);
                Err(ParseError::raise(message, shown.start, []).echoing(shown))
            }
            _ => Ok(()),
        }
    }

    fn next_is(&self, kind: TokenKind) -> bool {
        self.reader.peek().is_some_and(|next| next.kind() == kind)
    }

    /// The name of `symbol`, in upper case.
    fn spelling(&self, symbol: SymbolId) -> Box<[u8]> {
        self.parser.symbols().name(symbol).as_bytes().into()
    }

    // Errors.

    /// The error `message` in the clause of the directive.
    #[cold]
    fn error<const N: usize>(&self, message: Msg<N>, values: [Vec<u8>; N]) -> ParseError {
        ParseError::raise(message, self.reader.clause().range().start, values)
    }

    /// The error `message` that shows `token`.
    #[cold]
    fn unexpected(&self, message: Msg<1>, token: &Token) -> ParseError {
        self.error(message, [self.parser.shown(self.reader, Some(token))])
    }

    /// The value that a message shows for what comes next in the clause.
    fn found(&self) -> Vec<u8> {
        self.parser.shown(self.reader, self.reader.peek())
    }
}

fn access_of(access: Group) -> Access {
    match access {
        Some(keywords::PRIVATE) => Access::Private,
        Some(keywords::PUBLIC) => Access::Public,
        Some(keywords::PACKAGE) => Access::Package,
        _ => Access::Default,
    }
}
