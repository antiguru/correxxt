//! Lists of variables, as DROP, EXPOSE, PROCEDURE EXPOSE and USE LOCAL have them, and which
//! variables a body shares with its object.

use correxxt_inventory::errors::{self, Msg};
use rustc_hash::FxHashSet;

use super::{BodyReader, id_of};
use crate::ast::Tail;
use crate::ast::{InstructionKind, Use, VariableRef, compound_parts};
use crate::error::ParseError;
use crate::exprs::{ExprId, NodeKind};
use crate::keywords;
use crate::symbols::{SymbolId, SymbolTable};
use crate::token::{SymbolKind, Token, TokenKind};

// Keep a SymbolId key in ordinary builds. Test builds use the same key
// operations, with a counter for each hash or equality check (not each
// set method call). A linear-scan regression must count each comparison.
#[derive(Clone, Copy)]
#[cfg_attr(not(test), derive(PartialEq, Eq, Hash))]
pub(super) struct GuardName(SymbolId);

#[cfg(test)]
thread_local! {
    static GUARD_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
impl PartialEq for GuardName {
    fn eq(&self, other: &Self) -> bool {
        GUARD_PROBES.with(|p| p.set(p.get() + 1));
        self.0 == other.0
    }
}

#[cfg(test)]
impl Eq for GuardName {}

#[cfg(test)]
impl std::hash::Hash for GuardName {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        GUARD_PROBES.with(|p| p.set(p.get() + 1));
        self.0.hash(state);
    }
}

/// The variables of a body that belong to its object.
pub(super) enum Exposed {
    /// None: the body starts with neither EXPOSE nor USE LOCAL.
    None,
    /// The simple variables and stems that an EXPOSE lists.
    Listed(FxHashSet<GuardName>),
    /// All but those that a USE LOCAL lists and [`ALWAYS_LOCAL`] (instr.use.local).
    AllBut(FxHashSet<GuardName>),
}

/// The variables that USE LOCAL leaves to the method.
const ALWAYS_LOCAL: [&str; 5] = ["RC", "RESULT", "SIGL", "SELF", "SUPER"];

impl Exposed {
    /// The variables that `variables` lists outside of parentheses.
    fn listed(variables: &[VariableRef]) -> FxHashSet<GuardName> {
        let direct = variables.iter().filter_map(|variable| match *variable {
            VariableRef::Direct(id) => Some(GuardName(id)),
            VariableRef::Indirect(_) => None,
        });
        direct.collect()
    }

    /// Whether `name`, a simple variable or a stem, belongs to the object.
    fn contains(&self, name: SymbolId, symbols: &SymbolTable) -> bool {
        match self {
            Exposed::None => false,
            Exposed::Listed(names) => names.contains(&GuardName(name)),
            Exposed::AllBut(names) => {
                !names.contains(&GuardName(name)) && !ALWAYS_LOCAL.contains(&symbols.name(name))
            }
        }
    }
}

impl BodyReader<'_, '_, '_, '_> {
    /// Reads DROP and its list (instr.drop.syntax).
    pub(super) fn drop(&mut self) -> Result<(), ParseError> {
        let variables = self.variable_list(errors::E20_901)?;
        self.add(InstructionKind::Drop { variables })
    }

    /// Reads EXPOSE and its list (instr.expose.syntax, instr.expose.first).
    pub(super) fn expose(&mut self) -> Result<(), ParseError> {
        self.check_first(errors::E99_908, errors::E99_907)?;
        let variables = self.variable_list(errors::E20_902)?;
        self.exposed = Exposed::Listed(Exposed::listed(&variables));
        self.add(InstructionKind::Expose { variables })
    }

    /// Reads PROCEDURE, with a list where EXPOSE follows (instr.procedure.syntax).
    pub(super) fn procedure(&mut self) -> Result<(), ParseError> {
        let variables = if self.reader.peek().is_none() {
            Vec::new()
        } else if self.pass(keywords::EXPOSE) {
            self.variable_list(errors::E20_902)?
        } else {
            return Err(self.unexpected(errors::E25_17));
        };
        self.add(InstructionKind::Procedure { variables })
    }

    /// Reads USE LOCAL after its keywords, with the names of simple variables and stems
    /// (instr.use.local, instr.use.local.place).
    pub(super) fn use_local(&mut self) -> Result<(), ParseError> {
        self.check_first(errors::E99_915, errors::E99_910)?;
        let mut variables = Vec::new();
        while self.reader.peek().is_some() {
            let token = self.symbol(errors::E20_927)?;
            if token.kind() == TokenKind::Symbol(SymbolKind::Compound) {
                let name = self.name(id_of(token)).into();
                return Err(self.error(errors::E99_948, [name]));
            }
            variables.push(self.listed_variable(token)?);
        }
        self.exposed = Exposed::AllBut(Exposed::listed(&variables));
        self.add(InstructionKind::Use(Box::new(Use::Local { variables })))
    }

    /// Checks that the instruction is the first one of its body, and that this isn't the
    /// text of an INTERPRET.
    fn check_first(&self, in_interpret: Msg<0>, not_first: Msg<0>) -> Result<(), ParseError> {
        if self.is_interpret {
            Err(self.error(in_interpret, []))
        } else if !self.blocks.instructions.is_empty() {
            Err(self.error(not_first, []))
        } else {
            Ok(())
        }
    }

    /// Reads variables and variables in parentheses, at least one, up to the end of the
    /// clause. `missing` is the error for anything else in their place.
    fn variable_list(&mut self, missing: Msg<0>) -> Result<Vec<VariableRef>, ParseError> {
        let mut variables = Vec::new();
        loop {
            variables.push(if self.next_kind() == Some(TokenKind::LeftParenthesis) {
                self.reader.next_token();
                VariableRef::Indirect(self.variable_in_parentheses()?)
            } else {
                let token = self.symbol(missing)?;
                self.listed_variable(token)?
            });
            if self.reader.peek().is_none() {
                return Ok(variables);
            }
        }
    }

    /// Reads the variable and the `)` of a name in parentheses.
    fn variable_in_parentheses(&mut self) -> Result<SymbolId, ParseError> {
        let id = self.variable(errors::E20_906)?;
        match self.next_kind() {
            Some(TokenKind::RightParenthesis) => {
                self.reader.next_token();
                Ok(id)
            }
            None => Err(self.error(errors::E46_901, [])),
            Some(_) => Err(self.unexpected(errors::E46_1)),
        }
    }

    /// The variable that `token`, a symbol, names in a list. A number raises 31.2 here also
    /// when it starts with a period.
    fn listed_variable(&self, token: &Token) -> Result<VariableRef, ParseError> {
        let id = id_of(token);
        let TokenKind::Symbol(SymbolKind::Constant | SymbolKind::Environment) = token.kind() else {
            return Ok(VariableRef::Direct(id));
        };
        let name = self.name(id);
        let message = if self.is_like_number(token) {
            errors::E31_2
        } else {
            errors::E31_3
        };
        Err(self.error(message, [name.into()]))
    }

    /// The variables of the object that `condition` names, each once, in the order of the
    /// text (instr.guard.when.exposed). A compound variable stands for its stem and for the
    /// variables of its tail.
    pub(super) fn watched(&mut self, condition: ExprId) -> Vec<Box<[u8]>> {
        let mut names = Vec::new();
        for node in self.parser.exprs().range(condition) {
            match *node.kind() {
                NodeKind::Variable(id)
                | NodeKind::Stem(id)
                | NodeKind::Compound(id)
                | NodeKind::VariableReference { symbol: id, .. } => names.push(id),
                _ => {}
            }
        }
        let mut seen = FxHashSet::default();
        let mut watched = Vec::new();
        for id in names {
            for part in self.parts(id) {
                if self.exposed.contains(part, self.parser.symbols())
                    && seen.insert(GuardName(part))
                {
                    watched.push(self.name(part));
                }
            }
        }
        watched
    }

    /// The variable `id` itself, or the stem and the variables of the tail of a compound
    /// one.
    fn parts(&mut self, id: SymbolId) -> Vec<SymbolId> {
        let name = self.parser.symbols().name(id);
        let is_compound = name.find('.').is_some_and(|dot| dot + 1 < name.len());
        if !is_compound {
            return vec![id];
        }
        let name = name.to_owned();
        let (stem, tail) = compound_parts(&name);
        let variables = tail.into_iter().filter_map(|piece| match piece {
            Tail::Variable(name) => Some(name),
            Tail::Constant(_) => None,
        });
        std::iter::once(stem)
            .chain(variables)
            .map(|name| self.parser.symbols_mut().intern(name))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::GUARD_PROBES;
    use crate::keywords;
    use crate::{
        Bounds, ExprParser, InstructionKind, ProgramSource, SourceKind, Tokens, read_body,
    };
    use std::fmt::Write;

    #[test]
    fn guard_many_exposed_or_local_names_use_linear_membership_work() {
        const N: usize = 256;
        for local in [false, true] {
            let mut text = if local { "use local" } else { "expose" }.to_owned();
            for i in 0..N {
                write!(text, " x{i}").unwrap();
            }
            text.push_str("\nguard on when f(");
            // Each name appears twice, in descending order. EXPOSE watches
            // x0..x(N-1); USE LOCAL watches just xN, since all others are local.
            for i in (0..=N).rev() {
                write!(text, "x{i},x{i},").unwrap();
            }
            text.push_str("1)");
            let len = text.len();
            let source = ProgramSource::new(text.into_bytes(), SourceKind::Program);
            let mut symbols = keywords::symbols();
            let tokens = Tokens::scan(&source, &mut symbols);
            GUARD_PROBES.with(|p| p.set(0));
            let body = read_body(&mut tokens.reader(), &mut ExprParser::new(&mut symbols))
                .expect("no error");
            assert_eq!(
                body.check(Bounds {
                    text: len,
                    symbols: symbols.len()
                }),
                Ok(())
            );
            let InstructionKind::Guard(guard) = &body.instructions[1].kind else {
                panic!("no GUARD");
            };
            let expected = if local {
                vec![format!("X{N}").into_bytes().into_boxed_slice()]
            } else {
                (0..N)
                    .rev()
                    .map(|i| format!("X{i}").into_bytes().into_boxed_slice())
                    .collect()
            };
            assert_eq!(guard.watched, expected);
            let probes = GUARD_PROBES.with(std::cell::Cell::get);
            assert!(
                probes <= 16 * (N + 1),
                "GUARD name work for local={local}: {probes} operations"
            );
        }
    }
}
