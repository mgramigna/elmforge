//! Recursive descent over the token stream.
//!
//! The tracer parses the Library header, `using`, and `include` declarations (1.5.3 `library`,
//! `libraryDefinition`, `usingDefinition`, `includeDefinition`). Any other top-level declaration
//! is reported as [`Code::Unsupported`] until its syntax lands.

use super::ast::{Include, Library, LibraryHeader, QualifiedName, Text, Using};
use super::lexer::{Token, TokenKind, lex, unquote};
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};

/// The parser's output: the syntax tree, every token with trivia, and syntax Diagnostics.
#[derive(Debug)]
pub(crate) struct Parse {
    pub(crate) library: Library,
    #[expect(
        dead_code,
        reason = "kept for locators and narrative, which arrive with definitions"
    )]
    pub(crate) tokens: Vec<Token>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Every single-word keyword of the CQL 1.5.3 grammar. None of them is an `identifier`.
const KEYWORDS: &[&str] = &[
    "Choice",
    "Code",
    "Concept",
    "Interval",
    "List",
    "Tuple",
    "after",
    "aggregate",
    "all",
    "and",
    "as",
    "asc",
    "ascending",
    "before",
    "between",
    "by",
    "called",
    "case",
    "cast",
    "code",
    "codesystem",
    "codesystems",
    "collapse",
    "concept",
    "contains",
    "context",
    "convert",
    "date",
    "day",
    "days",
    "default",
    "define",
    "desc",
    "descending",
    "difference",
    "display",
    "distinct",
    "div",
    "duration",
    "during",
    "else",
    "end",
    "ends",
    "except",
    "exists",
    "expand",
    "external",
    "false",
    "flatten",
    "fluent",
    "from",
    "function",
    "hour",
    "hours",
    "if",
    "implies",
    "in",
    "include",
    "includes",
    "intersect",
    "is",
    "let",
    "library",
    "maximum",
    "meets",
    "millisecond",
    "milliseconds",
    "minimum",
    "minute",
    "minutes",
    "mod",
    "month",
    "months",
    "not",
    "null",
    "occurs",
    "of",
    "or",
    "overlaps",
    "parameter",
    "per",
    "point",
    "predecessor",
    "private",
    "properly",
    "public",
    "return",
    "returns",
    "same",
    "second",
    "seconds",
    "singleton",
    "sort",
    "start",
    "starting",
    "starts",
    "successor",
    "then",
    "time",
    "timezoneoffset",
    "to",
    "true",
    "union",
    "using",
    "valueset",
    "version",
    "week",
    "weeks",
    "when",
    "where",
    "width",
    "with",
    "within",
    "without",
    "xor",
    "year",
    "years",
];

/// Keywords that start a top-level declaration the tracer does not parse yet.
const UNSUPPORTED_DECLARATIONS: &[&str] = &[
    "codesystem",
    "valueset",
    "code",
    "concept",
    "parameter",
    "define",
    "context",
    "private",
    "public",
];

/// Parses `text`, which must be at most `u32::MAX` bytes long.
pub(crate) fn parse(text: &str, source: &SourceId) -> Parse {
    let (tokens, diagnostics) = lex(text, source);
    let significant = tokens
        .iter()
        .copied()
        .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::Unknown)
        .collect();
    let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
    let mut parser = Parser {
        text,
        source,
        tokens: significant,
        pos: 0,
        eof: TextRange::new(end, end),
        diagnostics,
    };
    let library = parser.library();
    let mut diagnostics = parser.diagnostics;
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    Parse {
        library,
        tokens,
        diagnostics,
    }
}

/// A syntax error has been reported; the caller should resynchronize.
struct Reported;

struct Parser<'a> {
    text: &'a str,
    source: &'a SourceId,
    tokens: Vec<Token>,
    pos: usize,
    eof: TextRange,
    diagnostics: Vec<Diagnostic>,
}

impl Parser<'_> {
    fn library(&mut self) -> Library {
        let mut library = Library::default();
        if self.at_keyword("library") {
            match self.header() {
                Ok(header) => library.header = Some(header),
                Err(Reported) => self.resync(),
            }
        }
        while let Some(token) = self.current() {
            let result = if self.at_keyword("using") {
                self.using().map(|using| library.usings.push(using))
            } else if self.at_keyword("include") {
                self.include().map(|include| library.includes.push(include))
            } else if let Some(keyword) = UNSUPPORTED_DECLARATIONS
                .iter()
                .find(|keyword| self.at_keyword(keyword))
            {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::Unsupported,
                        token.range.in_source(self.source),
                        format!("Elmforge cannot compile `{keyword}` declarations yet"),
                    )
                    .with_note("the rest of the Library was not read"),
                );
                return library;
            } else {
                let reported = self.unexpected("a declaration");
                self.pos += 1;
                Err(reported)
            };
            if result.is_err() {
                self.resync();
            }
        }
        library
    }

    fn header(&mut self) -> Result<LibraryHeader, Reported> {
        let start = self.bump_range();
        let name = self.qualified_name()?;
        let version = self.version()?;
        let end = version.as_ref().map_or(name.range, |v| v.range);
        Ok(LibraryHeader {
            name,
            version,
            range: start.cover(end),
        })
    }

    fn using(&mut self) -> Result<Using, Reported> {
        let start = self.bump_range();
        let model = self.identifier("a model name")?;
        let version = self.version()?;
        let end = version.as_ref().map_or(model.range, |v| v.range);
        Ok(Using {
            model,
            version,
            range: start.cover(end),
        })
    }

    fn include(&mut self) -> Result<Include, Reported> {
        let start = self.bump_range();
        let library = self.qualified_name()?;
        let version = self.version()?;
        let alias = if self.at_keyword("called") {
            self.bump_range();
            Some(self.identifier("a local name")?)
        } else {
            None
        };
        let end = alias
            .as_ref()
            .or(version.as_ref())
            .map_or(library.range, |text| text.range);
        Ok(Include {
            library,
            version,
            alias,
            range: start.cover(end),
        })
    }

    /// `('version' STRING)?`
    fn version(&mut self) -> Result<Option<Text>, Reported> {
        if !self.at_keyword("version") {
            return Ok(None);
        }
        self.bump_range();
        match self.current() {
            Some(token) if token.kind == TokenKind::String => {
                self.pos += 1;
                Ok(Some(self.text_of(token)))
            }
            _ => Err(self.unexpected("a version string")),
        }
    }

    fn qualified_name(&mut self) -> Result<QualifiedName, Reported> {
        let mut parts = vec![self.identifier("a name")?];
        while self.at_symbol('.') {
            self.pos += 1;
            parts.push(self.identifier("a name")?);
        }
        let range = parts[0].range.cover(parts[parts.len() - 1].range);
        let name = parts.pop().ok_or_else(|| self.internal())?;
        Ok(QualifiedName {
            qualifiers: parts,
            name,
            range,
        })
    }

    /// `IDENTIFIER | DELIMITEDIDENTIFIER | QUOTEDIDENTIFIER`, keywords excluded.
    fn identifier(&mut self, expected: &str) -> Result<Text, Reported> {
        match self.current() {
            Some(token)
                if matches!(
                    token.kind,
                    TokenKind::QuotedIdentifier | TokenKind::DelimitedIdentifier
                ) =>
            {
                self.pos += 1;
                Ok(self.text_of(token))
            }
            Some(token)
                if token.kind == TokenKind::Identifier
                    && !KEYWORDS.contains(&token.range.slice(self.text)) =>
            {
                self.pos += 1;
                Ok(Text {
                    value: token.range.slice(self.text).to_owned(),
                    range: token.range,
                })
            }
            _ => Err(self.unexpected(expected)),
        }
    }

    fn text_of(&self, token: Token) -> Text {
        Text {
            value: unquote(token.range.slice(self.text)),
            range: token.range,
        }
    }

    fn current(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        self.current().is_some_and(|token| {
            token.kind == TokenKind::Identifier && token.range.slice(self.text) == keyword
        })
    }

    fn at_symbol(&self, symbol: char) -> bool {
        self.current().is_some_and(|token| {
            token.kind == TokenKind::Symbol && token.range.slice(self.text).starts_with(symbol)
        })
    }

    /// Consumes the current token and returns its range.
    fn bump_range(&mut self) -> TextRange {
        let range = self.current().map_or(self.eof, |token| token.range);
        self.pos += 1;
        range
    }

    fn unexpected(&mut self, expected: &str) -> Reported {
        let (range, found) = match self.current() {
            Some(token) => (token.range, format!("`{}`", token.range.slice(self.text))),
            None => (self.eof, "the end of the Library".to_owned()),
        };
        self.diagnostics.push(Diagnostic::error(
            Code::UnexpectedToken,
            range.in_source(self.source),
            format!("expected {expected}, found {found}"),
        ));
        Reported
    }

    fn internal(&mut self) -> Reported {
        let range = self.current().map_or(self.eof, |token| token.range);
        self.diagnostics.push(Diagnostic::error(
            Code::Internal,
            range.in_source(self.source),
            "the parser lost track of a name; please report this",
        ));
        Reported
    }

    /// Skips to the next token that starts a top-level declaration.
    fn resync(&mut self) {
        while self.current().is_some()
            && !["using", "include"]
                .iter()
                .chain(UNSUPPORTED_DECLARATIONS)
                .any(|keyword| self.at_keyword(keyword))
        {
            self.pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::source::SourceId;

    #[test]
    fn reads_header_usings_and_includes() {
        let text = "library \"My Lib\" version '1.0'\nusing FHIR version '4.0.1'\n\
                    include Common.Helpers version '2' called H";
        let parsed = parse(text, &SourceId::new("t"));
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let header = parsed.library.header.unwrap();
        assert_eq!(header.name.name.value, "My Lib");
        assert_eq!(header.version.unwrap().value, "1.0");
        assert_eq!(parsed.library.usings[0].model.value, "FHIR");
        let include = &parsed.library.includes[0];
        assert_eq!(include.library.qualifiers[0].value, "Common");
        assert_eq!(include.library.name.value, "Helpers");
        assert_eq!(include.alias.as_ref().unwrap().value, "H");
    }

    #[test]
    fn keyword_is_not_a_name() {
        let parsed = parse("library where", &SourceId::new("t"));
        assert_eq!(parsed.diagnostics.len(), 1);
        assert_eq!(parsed.diagnostics[0].span.start, 8);
    }

    #[test]
    fn resyncs_at_next_declaration() {
        let parsed = parse(
            "library A version 1 using B version 2 using C",
            &SourceId::new("t"),
        );
        let starts: Vec<u32> = parsed.diagnostics.iter().map(|d| d.span.start).collect();
        assert_eq!(starts, [18, 36]);
        assert_eq!(parsed.library.usings.len(), 1);
    }
}
