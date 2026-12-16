//! Lexical and syntactic front end for the Astra language.

pub mod ast;
pub mod formatter;
pub mod lexer;
pub mod parser;

pub use ast::{
    Argument, BinaryOperator, Block, Constant, Expr, Function, GenericParameter, Item, MatchArm,
    Module, Parameter, Pattern, Statement, StringPart, TestDecl, TypeKind, TypeSyntax,
};
pub use astra_diagnostics::{Diagnostic, SourceFile, Span};
pub use formatter::format_source;
pub use lexer::{Keyword, LexResult, Lexer, Punct, StringKind, Token, TokenKind, TriviaKind, lex};
pub use parser::{ParseResult, parse, parse_expression_fragment};
