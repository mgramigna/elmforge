//! The spanned syntax tree (ADR 0002). It covers only the Library header so far.

use crate::source::TextRange;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Library {
    pub(crate) header: Option<LibraryHeader>,
    pub(crate) usings: Vec<Using>,
    pub(crate) includes: Vec<Include>,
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
