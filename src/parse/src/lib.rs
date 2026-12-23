//! Reads the text of a Rexx program: its lines, the clauses and tokens that they hold,
//! the expressions in the clauses, the instructions and the directives.
//!
//! [`parse_program`] reads a whole program.
//!
//! [`Tokens::scan`] reads a [`ProgramSource`], and a [`Reader`] goes through what it
//! found. [`keywords`] has the table of symbols to start from.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

mod ast;
mod body;
mod character;
mod codepoints;
mod convert;
mod directive;
mod error;
mod expression;
mod exprs;
mod feature;
mod image;
pub mod keywords;
mod level;
mod literal;
mod operator;
mod program;
mod reader;
mod scan;
mod selector;
mod source;
mod symbols;
mod token;
mod tokens;

pub use ast::{
    Access, Address, AddressIo, Annotate, Annotation, AnnotationTarget, AttributeDirective,
    AttributeStyle, Body, Call, Catch, CatchCode, CatchCondition, ClassDirective, ClassRef,
    CodeBody, ConditionOption, ConditionTrap, ConstantDirective, ConstantValue, Controlled,
    Directive, DirectiveKind, ExternalSpec, Forward, Guard, GuardOption, Handlers, Instruction,
    InstructionKind, Loop, LoopConditional, LoopKind, MethodDirective, NumericSetting, OptionsForm,
    OutputOption, PackageOption, Parse, ParseSource, ParseTrigger, PrefixOp, Protection, Raise,
    RaiseResult, Redirection, Requires, Resource, RoutineDirective, Signal, Tail, Trace,
    TriggerPlace, Use, UseTarget, VariableRef, compound_parts,
};
pub use body::{read_body, shown_clause};
pub use convert::syntax_code;
pub use error::ParseError;
pub use expression::{ExprParser, MAX_EXPR_DEPTH};
pub use exprs::{
    Args, Bounds, Branches, BytesRange, CallTarget, EdgeRange, ExprId, ExprRef, ExprView, Exprs,
    Inconsistent, Node, NodeKind, Target,
};
pub use feature::{Feature, Features, NIGHTLY};
pub use image::{
    checked_program_image, program_from_image, program_from_static_image, program_image,
};
pub use level::{LanguageLevel, RequiredLevel};
pub use operator::Operator;
pub use program::{
    Fragment, PARSER_STACK_BYTES, Program, Rejected, fragment_from, parse_interpret,
    parse_known_program, parse_lines, parse_program, program_from,
    program_from_with_language_level, with_parser_stack,
};
pub use reader::{Position, Reader};
pub use selector::Selector;
pub use source::{ProgramSource, SourceKind};
pub use symbols::{SymbolId, SymbolTable};
pub use token::{SymbolKind, Token, TokenKind};
pub use tokens::{Clause, Tokens};
