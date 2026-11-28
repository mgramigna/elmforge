//! The spanned syntax tree (ADR 0002). It covers the Library header, `using` and `include`
//! declarations, and expression definitions over literals, references, parentheses, and the
//! logical operators.

use crate::source::TextRange;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Library {
    pub(crate) header: Option<LibraryHeader>,
    pub(crate) usings: Vec<Using>,
    pub(crate) includes: Vec<Include>,
    pub(crate) definitions: Vec<Definition>,
}

/// `library <name> [version '<version>']`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryHeader {
    pub(crate) name: QualifiedName,
    pub(crate) version: Option<Text>,
    pub(crate) range: TextRange,
}

/// `using <model> [version '<version>']`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Using {
    pub(crate) model: Text,
    pub(crate) version: Option<Text>,
    pub(crate) range: TextRange,
}

/// `include <library> [version '<version>'] [called <alias>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Include {
    pub(crate) library: QualifiedName,
    pub(crate) version: Option<Text>,
    pub(crate) alias: Option<Text>,
    pub(crate) range: TextRange,
}

/// A Library-level declaration whose name parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definition {
    pub(crate) name: Text,
    pub(crate) kind: DefinitionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DefinitionKind {
    /// `define [access] <name>: <expression>`.
    Expression(ExpressionDef),
    /// A declaration Elmforge registers by name but cannot compile yet, or one whose body
    /// failed. Either way it has already been reported, and references to it fail silently.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpressionDef {
    pub(crate) access: Access,
    pub(crate) body: Expr,
    /// From `define` to the end of the body.
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Public,
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    Literal(Literal),
    /// An unqualified name: an identifier in any spelling, or a keyword identifier.
    Name(Text),
    Paren(Box<Paren>),
    Unary(Box<Unary>),
    Binary(Box<Binary>),
}

impl Expr {
    pub(crate) fn range(&self) -> TextRange {
        match self {
            Self::Literal(literal) => literal.range,
            Self::Name(name) => name.range,
            Self::Paren(paren) => paren.range,
            Self::Unary(unary) => unary.range,
            Self::Binary(binary) => binary.range,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Literal {
    pub(crate) kind: LiteralKind,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LiteralKind {
    Boolean(bool),
    Null,
    /// The digits as written, leading zeros included.
    Integer(String),
    /// The digits as written.
    Decimal(String),
    /// The value, with escapes applied.
    String(String),
}

/// `( <expression> )`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Paren {
    pub(crate) inner: Expr,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Not,
}

/// `<op> <operand>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unary {
    pub(crate) op: UnaryOp,
    pub(crate) operand: Expr,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinaryOp {
    And,
    Or,
    Xor,
    Implies,
}

/// `<left> <op> <right>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Binary {
    pub(crate) op: BinaryOp,
    pub(crate) left: Expr,
    pub(crate) right: Expr,
    pub(crate) range: TextRange,
}

/// `(<qualifier> '.')* <name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QualifiedName {
    pub(crate) qualifiers: Vec<Text>,
    pub(crate) name: Text,
    pub(crate) range: TextRange,
}

/// An identifier or string, with quotes removed and escapes applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) value: String,
    pub(crate) range: TextRange,
}
