//! The front end: lexer, parser, and the spanned syntax tree (ADR 0002).

pub(crate) mod ast;
mod lexer;
mod parser;

pub(crate) use parser::parse;
