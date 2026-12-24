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

/// The variables of a body that belong to its object.
pub(super) enum Exposed {
    /// None: the body starts with neither EXPOSE nor USE LOCAL.
    None,
    /// The simple variables and stems that an EXPOSE lists.
    Listed(FxHashSet<SymbolId>),
    /// All but those that a USE LOCAL lists and [`ALWAYS_LOCAL`] (instr.use.local).
    AllBut(FxHashSet<SymbolId>),
}

/// The variables that USE LOCAL leaves to the method.
const ALWAYS_LOCAL: [&str; 5] = ["RC", "RESULT", "SIGL", "SELF", "SUPER"];

impl Exposed {
    /// The variables that `variables` lists outside of parentheses.
    fn listed(variables: &[VariableRef]) -> FxHashSet<SymbolId> {
        let direct = variables.iter().filter_map(|variable| match *variable {
            VariableRef::Direct(id) => Some(id),
            VariableRef::Indirect(_) => None,
        });
        direct.collect()
    }

    /// Whether `name`, a simple variable or a stem, belongs to the object.
    fn contains(&self, name: SymbolId, symbols: &SymbolTable) -> bool {
        match self {
            Exposed::None => false,
            Exposed::Listed(names) => names.contains(&name),
            Exposed::AllBut(names) => {
                !names.contains(&name) && !ALWAYS_LOCAL.contains(&symbols.name(name))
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
                if self.exposed.contains(part, self.parser.symbols()) && seen.insert(part) {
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
