//! The front end: lexer, parser, and the spanned syntax tree (ADR 0002).

pub(crate) mod ast;
mod keywords;
mod lexer;
mod locate;
mod parser;
mod tags;

pub(crate) use locate::Locator;
pub(crate) use parser::{NESTING_LIMIT, Parse, parse, tag_path};
pub(crate) use tags::{Tag, header_comments};
