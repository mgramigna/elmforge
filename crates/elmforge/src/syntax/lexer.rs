//! Splits CQL text into tokens, trivia included.
//!
//! This is the tracer's lexer: it covers whitespace, comments, identifiers in all three
//! spellings, strings, numbers, and single-character symbols. Multi-word keywords, date and time
//! literals, multi-character operators, and the per-version keyword tables arrive with the
//! complete ANTLR-exact lexer.

use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// `[A-Za-z_][A-Za-z0-9_]*`, keyword or not; the parser decides.
    Identifier,
    /// `"…"`.
    QuotedIdentifier,
    /// `` `…` ``.
    DelimitedIdentifier,
    /// `'…'`.
    String,
    /// `[0-9]+('.'[0-9]+)?`.
    Number,
    /// One ASCII punctuation character.
    Symbol,
    /// A character that starts no token.
    Unknown,
    /// `[ \t\r\n]+`.
    Whitespace,
    LineComment,
    BlockComment,
}

impl TokenKind {
    pub(crate) fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Whitespace | Self::LineComment | Self::BlockComment
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) range: TextRange,
}

/// Tokenizes `text`, which must be at most `u32::MAX` bytes long.
pub(crate) fn lex(text: &str, source: &SourceId) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lexer = Lexer {
        text,
        bytes: text.as_bytes(),
        pos: 0,
        source,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
    };
    lexer.run();
    (lexer.tokens, lexer.diagnostics)
}

struct Lexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    source: &'a SourceId,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
}

impl Lexer<'_> {
    fn run(&mut self) {
        while let Some(&byte) = self.bytes.get(self.pos) {
            let start = self.pos;
            let kind = match byte {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    self.eat_while(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'));
                    TokenKind::Whitespace
                }
                b'/' if self.peek(1) == Some(b'/') => {
                    self.eat_while(|b| b != b'\r' && b != b'\n');
                    TokenKind::LineComment
                }
                b'/' if self.peek(1) == Some(b'*') => self.block_comment(start),
                b'A'..=b'Z' | b'a'..=b'z' | b'_' => {
                    self.eat_while(|b| b.is_ascii_alphanumeric() || b == b'_');
                    TokenKind::Identifier
                }
                b'0'..=b'9' => {
                    self.eat_while(|b| b.is_ascii_digit());
                    if self.peek(0) == Some(b'.')
                        && self.peek(1).is_some_and(|b| b.is_ascii_digit())
                    {
                        self.pos += 1;
                        self.eat_while(|b| b.is_ascii_digit());
                    }
                    TokenKind::Number
                }
                b'\'' => self.quoted(start, b'\'', TokenKind::String),
                b'"' => self.quoted(start, b'"', TokenKind::QuotedIdentifier),
                b'`' => self.quoted(start, b'`', TokenKind::DelimitedIdentifier),
                _ if byte.is_ascii_punctuation() => {
                    self.pos += 1;
                    TokenKind::Symbol
                }
                _ => {
                    let width = self.text[start..].chars().next().map_or(1, char::len_utf8);
                    self.pos += width;
                    let range = self.range(start);
                    self.diagnostics.push(Diagnostic::error(
                        Code::InvalidCharacter,
                        range.in_source(self.source),
                        format!("unexpected character `{}`", range.slice(self.text)),
                    ));
                    TokenKind::Unknown
                }
            };
            let range = self.range(start);
            self.tokens.push(Token { kind, range });
        }
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.pos + ahead).copied()
    }

    fn eat_while(&mut self, keep: impl Fn(u8) -> bool) {
        while self.peek(0).is_some_and(&keep) {
            self.pos += 1;
        }
    }

    fn range(&self, start: usize) -> TextRange {
        // `lex` is only called on text that fits in u32.
        let offset = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
        TextRange::new(offset(start), offset(self.pos))
    }

    fn block_comment(&mut self, start: usize) -> TokenKind {
        self.pos += 2;
        if let Some(end) = self.text[self.pos..].find("*/") {
            self.pos += end + 2;
        } else {
            self.pos = self.bytes.len();
            self.diagnostics.push(Diagnostic::error(
                Code::UnterminatedComment,
                self.range(start).in_source(self.source),
                "this comment has no closing `*/`",
            ));
        }
        TokenKind::BlockComment
    }

    /// A quoted token. A backslash always escapes the next character.
    fn quoted(&mut self, start: usize, quote: u8, kind: TokenKind) -> TokenKind {
        self.pos += 1;
        loop {
            match self.peek(0) {
                None => {
                    let what = match kind {
                        TokenKind::String => "string",
                        TokenKind::QuotedIdentifier => "quoted identifier",
                        _ => "delimited identifier",
                    };
                    self.diagnostics.push(Diagnostic::error(
                        Code::UnterminatedLiteral,
                        self.range(start).in_source(self.source),
                        format!("this {what} has no closing `{}`", char::from(quote)),
                    ));
                    return kind;
                }
                Some(b'\\') => self.pos = (self.pos + 2).min(self.bytes.len()),
                Some(byte) => {
                    self.pos += 1;
                    if byte == quote {
                        return kind;
                    }
                }
            }
        }
    }
}

/// The value of a quoted token: the text between its quotes with escapes applied.
///
/// Unknown escapes keep the escaped character. A missing closing quote is tolerated, since the
/// lexer has already reported it.
pub(crate) fn unquote(token_text: &str) -> String {
    let inner = token_text.get(1..).unwrap_or_default();
    let quote = token_text.chars().next();
    let inner = match inner.chars().last() {
        Some(last) if Some(last) == quote && !ends_in_escape(inner) => {
            &inner[..inner.len() - last.len_utf8()]
        }
        _ => inner,
    };
    let mut value = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            value.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => value.push('\n'),
            Some('r') => value.push('\r'),
            Some('t') => value.push('\t'),
            Some('f') => value.push('\u{c}'),
            Some('u') => {
                let hex: String = chars.clone().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(decoded) if hex.len() == 4 => {
                        value.push(decoded);
                        chars.nth(3);
                    }
                    _ => value.push('u'),
                }
            }
            Some(other) => value.push(other),
            None => value.push('\\'),
        }
    }
    value
}

/// Whether the closing character is itself escaped, as in `'abc\'`.
fn ends_in_escape(inner: &str) -> bool {
    let without_last = &inner.as_bytes()[..inner.len().saturating_sub(1)];
    without_last
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

#[cfg(test)]
mod tests {
    use super::{TokenKind, lex, unquote};
    use crate::source::SourceId;

    fn kinds(text: &str) -> Vec<TokenKind> {
        let (tokens, diagnostics) = lex(text, &SourceId::new("test"));
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        tokens.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn splits_header_with_trivia() {
        use TokenKind::{BlockComment, Identifier, LineComment, String, Whitespace};
        assert_eq!(
            kinds("library /* c */ Foo version '1' // end"),
            [
                Identifier,
                Whitespace,
                BlockComment,
                Whitespace,
                Identifier,
                Whitespace,
                Identifier,
                Whitespace,
                String,
                Whitespace,
                LineComment,
            ]
        );
    }

    #[test]
    fn unquotes_escapes() {
        assert_eq!(unquote(r"'it\'s'"), "it's");
        assert_eq!(unquote(r#""a\"b""#), "a\"b");
        assert_eq!(unquote(r"'A\n'"), "A\n");
        assert_eq!(unquote(r"'unterminated"), "unterminated");
    }

    #[test]
    fn reports_unterminated_string() {
        let (tokens, diagnostics) = lex("'abc", &SourceId::new("test"));
        assert_eq!(tokens.len(), 1);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!((diagnostics[0].span.start, diagnostics[0].span.end), (0, 4));
    }
}
