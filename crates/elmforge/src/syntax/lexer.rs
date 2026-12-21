//! Splits CQL text into tokens, trivia included, exactly as the 1.5.3 ANTLR lexer does
//! (ADR 0002).
//!
//! ANTLR takes the longest match at each position, and on a tie a keyword beats `IDENTIFIER`.
//! So `define` is a keyword and `defineX` an identifier; a multi-word keyword needs exactly one
//! space and no word boundary after it, so `or onset` is `or on` then `set`; and a date or time
//! literal backs off to its longest valid prefix, so `@2020-1-1` is `@2020` then `-1-1`. The
//! word list depends on the Language Version (ADR 0010).
//!
//! Beyond ANTLR: a leading byte order mark is accepted as trivia, and Unicode whitespace other
//! than space, tab, CR, and LF gets a targeted Diagnostic.

use super::keywords::Keyword;
use crate::LanguageVersion;
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};

/// Punctuation and operator tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Punct {
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Ampersand,
    Pipe,
    Percent,
    Tilde,
    Equal,
    NotEqual,
    NotEquivalent,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Arrow,
    This,
    Index,
    Total,
    /// `~in`, 2.0 only.
    TildeIn,
    /// `~contains`, 2.0 only.
    TildeContains,
    /// `#`, which starts a directive: 2.0 only, except before the first declaration, where a 1.5
    /// Library gets a version Diagnostic for it (ADR 0010).
    Hash,
}

/// Every punctuation spelling, longest first so the first match is the longest.
const PUNCTUATION: &[(&str, Punct, LanguageVersion)] = &[
    ("~contains", Punct::TildeContains, LanguageVersion::V2_0),
    ("$index", Punct::Index, LanguageVersion::V1_5),
    ("$total", Punct::Total, LanguageVersion::V1_5),
    ("$this", Punct::This, LanguageVersion::V1_5),
    ("~in", Punct::TildeIn, LanguageVersion::V2_0),
    ("!=", Punct::NotEqual, LanguageVersion::V1_5),
    ("!~", Punct::NotEquivalent, LanguageVersion::V1_5),
    ("<=", Punct::LessEqual, LanguageVersion::V1_5),
    (">=", Punct::GreaterEqual, LanguageVersion::V1_5),
    ("->", Punct::Arrow, LanguageVersion::V1_5),
    ("(", Punct::LParen, LanguageVersion::V1_5),
    (")", Punct::RParen, LanguageVersion::V1_5),
    ("[", Punct::LBracket, LanguageVersion::V1_5),
    ("]", Punct::RBracket, LanguageVersion::V1_5),
    ("{", Punct::LBrace, LanguageVersion::V1_5),
    ("}", Punct::RBrace, LanguageVersion::V1_5),
    (",", Punct::Comma, LanguageVersion::V1_5),
    (":", Punct::Colon, LanguageVersion::V1_5),
    (".", Punct::Dot, LanguageVersion::V1_5),
    ("+", Punct::Plus, LanguageVersion::V1_5),
    ("-", Punct::Minus, LanguageVersion::V1_5),
    ("*", Punct::Star, LanguageVersion::V1_5),
    ("/", Punct::Slash, LanguageVersion::V1_5),
    ("^", Punct::Caret, LanguageVersion::V1_5),
    ("&", Punct::Ampersand, LanguageVersion::V1_5),
    ("|", Punct::Pipe, LanguageVersion::V1_5),
    ("%", Punct::Percent, LanguageVersion::V1_5),
    ("~", Punct::Tilde, LanguageVersion::V1_5),
    ("=", Punct::Equal, LanguageVersion::V1_5),
    ("<", Punct::Less, LanguageVersion::V1_5),
    (">", Punct::Greater, LanguageVersion::V1_5),
    ("#", Punct::Hash, LanguageVersion::V2_0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// `IDENTIFIER` that is not a keyword under the compile's Language Version.
    Identifier,
    Keyword(Keyword),
    /// `"…"`.
    QuotedIdentifier,
    /// `` `…` ``.
    DelimitedIdentifier,
    /// `'…'`.
    String,
    /// `[0-9]+('.'[0-9]+)?`.
    Number,
    /// `[0-9]+'L'`.
    LongNumber,
    /// `@` then a date.
    Date,
    /// `@` then a date, `T`, and optionally a time and offset.
    DateTime,
    /// `@T` then a time.
    Time,
    Punct(Punct),
    /// A character that starts no token, already reported.
    Unknown,
    /// `[ \t\r\n]+`.
    Whitespace,
    LineComment,
    BlockComment,
    /// A byte order mark at the very start of the source.
    ByteOrderMark,
}

impl TokenKind {
    pub(crate) fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Whitespace | Self::LineComment | Self::BlockComment | Self::ByteOrderMark
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) range: TextRange,
}

/// Tokenizes `text`, which must be at most `u32::MAX` bytes long.
pub(crate) fn lex(
    text: &str,
    source: &SourceId,
    version: LanguageVersion,
) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lexer = Lexer {
        text,
        bytes: text.as_bytes(),
        pos: 0,
        source,
        version,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
        declared: false,
    };
    lexer.run();
    (lexer.tokens, lexer.diagnostics)
}

const BYTE_ORDER_MARK: &str = "\u{feff}";

struct Lexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    source: &'a SourceId,
    version: LanguageVersion,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
    /// Whether a keyword that starts a declaration has been read.
    declared: bool,
}

impl Lexer<'_> {
    fn run(&mut self) {
        if self.text.starts_with(BYTE_ORDER_MARK) {
            self.pos = BYTE_ORDER_MARK.len();
            self.push(0, TokenKind::ByteOrderMark);
        }
        while let Some(&byte) = self.bytes.get(self.pos) {
            let start = self.pos;
            let kind = self.token(byte, start);
            self.push(start, kind);
        }
    }

    fn push(&mut self, start: usize, kind: TokenKind) {
        let range = self.range(start);
        self.declared |= matches!(kind, TokenKind::Keyword(keyword) if keyword.is_declaration());
        self.tokens.push(Token { kind, range });
    }

    fn token(&mut self, byte: u8, start: usize) -> TokenKind {
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => {
                self.eat_while(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'));
                TokenKind::Whitespace
            }
            b'/' if self.peek(1) == Some(b'/') => {
                self.eat_while(|b| b != b'\r' && b != b'\n');
                TokenKind::LineComment
            }
            b'/' if self.peek(1) == Some(b'*') => self.block_comment(start),
            b'A'..=b'Z' | b'a'..=b'z' | b'_' => self.word(),
            b'0'..=b'9' => self.number(),
            b'@' => self.temporal(start),
            b'\'' => self.quoted(start, b'\'', TokenKind::String),
            b'"' => self.quoted(start, b'"', TokenKind::QuotedIdentifier),
            b'`' => self.quoted(start, b'`', TokenKind::DelimitedIdentifier),
            _ => {
                if let Some(punct) = self.punct() {
                    return TokenKind::Punct(punct);
                }
                self.invalid(start)
            }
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

    fn rest(&self) -> &str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn range(&self, start: usize) -> TextRange {
        // `lex` is only called on text that fits in u32.
        let offset = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
        TextRange::new(offset(start), offset(self.pos))
    }

    fn is_word_byte(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || byte == b'_'
    }

    /// An identifier, a keyword, or a multi-word keyword.
    fn word(&mut self) -> TokenKind {
        let start = self.pos;
        self.eat_while(Self::is_word_byte);
        let word = &self.text[start..self.pos];
        // A phrase is longer than its first word, so it wins whenever it matches.
        for (keyword, second) in Keyword::phrases_starting(word, self.version) {
            let after_space = self.rest().strip_prefix(' ');
            if after_space.is_some_and(|rest| rest.starts_with(second)) {
                self.pos += 1 + second.len();
                return TokenKind::Keyword(keyword);
            }
        }
        Keyword::word(word, self.version).map_or(TokenKind::Identifier, TokenKind::Keyword)
    }

    fn number(&mut self) -> TokenKind {
        self.eat_while(|b| b.is_ascii_digit());
        if self.peek(0) == Some(b'L') {
            self.pos += 1;
            return TokenKind::LongNumber;
        }
        if self.peek(0) == Some(b'.') && self.peek(1).is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
            self.eat_while(|b| b.is_ascii_digit());
        }
        TokenKind::Number
    }

    /// `DATE`, `DATETIME`, or `TIME`, each backed off to its longest valid prefix.
    fn temporal(&mut self, start: usize) -> TokenKind {
        let rest = &self.bytes[start + 1..];
        let mut scan = Scan { bytes: rest, at: 0 };
        let kind = if scan.byte(b'T') {
            if scan.time() {
                Some(TokenKind::Time)
            } else {
                None
            }
        } else if scan.date() {
            if scan.byte(b'T') {
                scan.time();
                scan.offset();
                Some(TokenKind::DateTime)
            } else {
                Some(TokenKind::Date)
            }
        } else {
            None
        };
        match kind {
            Some(kind) => {
                self.pos = start + 1 + scan.at;
                kind
            }
            None => self.invalid(start),
        }
    }

    /// The punctuation here, longest first. `~in` and `~contains` must end their word, so
    /// `~inValue` and `~containsX` stay `~` and a name under both Language Versions.
    fn punct(&mut self) -> Option<Punct> {
        let rest = self.rest();
        let directive = !self.declared && Self::starts_directive(rest);
        let &(text, punct, _) = PUNCTUATION.iter().find(|(text, punct, since)| {
            (*since <= self.version || (*punct == Punct::Hash && directive))
                && rest.starts_with(text)
                && !(matches!(punct, Punct::TildeIn | Punct::TildeContains)
                    && rest
                        .as_bytes()
                        .get(text.len())
                        .is_some_and(|&byte| Self::is_word_byte(byte)))
        })?;
        self.pos += text.len();
        Some(punct)
    }

    /// Whether `rest` is a `#` and then something that could be a directive's name.
    fn starts_directive(rest: &str) -> bool {
        rest.strip_prefix('#').is_some_and(|name| {
            name.trim_start_matches([' ', '\t', '\r', '\n'])
                .starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '"' | '`'))
        })
    }

    fn invalid(&mut self, start: usize) -> TokenKind {
        let c = self.text[start..].chars().next().unwrap_or('\u{fffd}');
        self.pos = start + c.len_utf8();
        let span = self.range(start).in_source(self.source);
        let diagnostic = if c.is_whitespace() {
            Diagnostic::error(
                Code::InvalidCharacter,
                span,
                format!("U+{:04X} is not CQL whitespace", u32::from(c)),
            )
            .with_note("CQL allows only spaces, tabs, carriage returns, and line feeds")
        } else if c == '\u{feff}' {
            Diagnostic::error(
                Code::InvalidCharacter,
                span,
                "a byte order mark is allowed only at the start of a Library",
            )
        } else {
            Diagnostic::error(
                Code::InvalidCharacter,
                span,
                format!("unexpected character `{c}`"),
            )
        };
        self.diagnostics.push(diagnostic);
        TokenKind::Unknown
    }

    fn block_comment(&mut self, start: usize) -> TokenKind {
        self.pos += 2;
        if let Some(end) = self.rest().find("*/") {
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

    /// A quoted token. A backslash always takes the next character with it, which is how
    /// ANTLR's `(ESC | .)*?` ends the token too.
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
                Some(b'\\') => {
                    let escaped = self.text[self.pos + 1..]
                        .chars()
                        .next()
                        .map_or(0, char::len_utf8);
                    self.pos += 1 + escaped;
                }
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

/// A cursor over the bytes after `@`. Each method consumes its part only if all of it matches.
struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    fn byte(&mut self, expected: u8) -> bool {
        let matched = self.bytes.get(self.at) == Some(&expected);
        if matched {
            self.at += 1;
        }
        matched
    }

    fn digits(&mut self, count: usize) -> bool {
        let matched = self
            .bytes
            .get(self.at..self.at + count)
            .is_some_and(|digits| digits.iter().all(u8::is_ascii_digit));
        if matched {
            self.at += count;
        }
        matched
    }

    /// `sep [0-9]{count}` as one all-or-nothing group.
    fn group(&mut self, sep: u8, count: usize) -> bool {
        let saved = self.at;
        if self.byte(sep) && self.digits(count) {
            return true;
        }
        self.at = saved;
        false
    }

    /// `[0-9]{4} ('-' [0-9]{2} ('-' [0-9]{2})?)?`
    fn date(&mut self) -> bool {
        if !self.digits(4) {
            return false;
        }
        if self.group(b'-', 2) {
            self.group(b'-', 2);
        }
        true
    }

    /// `[0-9]{2} (':' [0-9]{2} (':' [0-9]{2} ('.' [0-9]+)?)?)?`
    fn time(&mut self) -> bool {
        if !self.digits(2) {
            return false;
        }
        if self.group(b':', 2) && self.group(b':', 2) && self.group(b'.', 1) {
            while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
            }
        }
        true
    }

    /// `'Z' | ('+' | '-') [0-9]{2} ':' [0-9]{2}`
    fn offset(&mut self) {
        if self.byte(b'Z') {
            return;
        }
        let saved = self.at;
        if (self.byte(b'+') || self.byte(b'-')) && self.digits(2) && self.group(b':', 2) {
            return;
        }
        self.at = saved;
    }
}

/// The value of a quoted token: the text between its quotes with escapes applied, as the
/// translator's `unescapeCql` does.
///
/// An unknown escape such as `\q` is kept as written, backslash included. `\uXXXX` is a UTF-16
/// code unit, so a surrogate pair decodes to one character; a lone surrogate is kept as written.
/// A missing closing quote is tolerated, since the lexer has already reported it.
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
    let mut rest = inner;
    while let Some(backslash) = rest.find('\\') {
        value.push_str(&rest[..backslash]);
        rest = &rest[backslash..];
        let after = &rest[1..];
        let simple = match after.chars().next() {
            Some('"') => Some('"'),
            Some('\'') => Some('\''),
            Some('`') => Some('`'),
            Some('\\') => Some('\\'),
            Some('/') => Some('/'),
            Some('f') => Some('\u{c}'),
            Some('n') => Some('\n'),
            Some('r') => Some('\r'),
            Some('t') => Some('\t'),
            _ => None,
        };
        if let Some(c) = simple {
            value.push(c);
            rest = &rest[2..];
        } else if let Some((decoded, used)) = unicode_escape(rest) {
            value.push(decoded);
            rest = &rest[used..];
        } else {
            value.push('\\');
            rest = after;
        }
    }
    value.push_str(rest);
    value
}

/// `\uXXXX`, or a surrogate pair `\uXXXX\uXXXX`, at the start of `text`.
fn unicode_escape(text: &str) -> Option<(char, usize)> {
    let unit = |text: &str| -> Option<u16> {
        let hex = text.strip_prefix("\\u")?.get(..4)?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u16::from_str_radix(hex, 16).ok()
    };
    let first = unit(text)?;
    if let Some(Ok(c)) = char::decode_utf16([first]).next() {
        return Some((c, 6));
    }
    let second = unit(text.get(6..)?)?;
    match char::decode_utf16([first, second]).next() {
        Some(Ok(c)) => Some((c, 12)),
        _ => None,
    }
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
    use super::{Punct, TokenKind, lex, unquote};
    use crate::LanguageVersion;
    use crate::source::SourceId;
    use crate::syntax::keywords::Keyword;

    fn tokens(text: &str, version: LanguageVersion) -> Vec<(TokenKind, &str)> {
        let (tokens, diagnostics) = lex(text, &SourceId::new("test"), version);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        tokens
            .into_iter()
            .filter(|t| !t.kind.is_trivia())
            .map(|t| (t.kind, t.range.slice(text)))
            .collect()
    }

    fn significant(text: &str) -> Vec<(TokenKind, &str)> {
        tokens(text, LanguageVersion::V1_5)
    }

    #[test]
    fn keeps_trivia_tokens() {
        use TokenKind::{BlockComment, Identifier, Keyword as K, LineComment, String, Whitespace};
        let text = "library /* c */ Foo version '1' // end";
        let (tokens, _) = lex(text, &SourceId::new("t"), LanguageVersion::V1_5);
        let kinds: Vec<_> = tokens.iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            [
                K(Keyword::Library),
                Whitespace,
                BlockComment,
                Whitespace,
                Identifier,
                Whitespace,
                K(Keyword::Version),
                Whitespace,
                String,
                Whitespace,
                LineComment,
            ]
        );
    }

    #[test]
    fn keywords_win_ties_but_not_longer_identifiers() {
        assert_eq!(
            significant("define defineX _x"),
            [
                (TokenKind::Keyword(Keyword::Define), "define"),
                (TokenKind::Identifier, "defineX"),
                (TokenKind::Identifier, "_x"),
            ]
        );
        assert_eq!(significant("Define"), [(TokenKind::Identifier, "Define")]);
    }

    #[test]
    fn multi_word_keywords_need_exactly_one_space() {
        assert_eq!(
            significant("or onset"),
            [
                (TokenKind::Keyword(Keyword::OrOn), "or on"),
                (TokenKind::Identifier, "set"),
            ]
        );
        assert_eq!(
            significant("such  that"),
            [
                (TokenKind::Identifier, "such"),
                (TokenKind::Identifier, "that"),
            ]
        );
        assert_eq!(
            significant("or\tbefore included in"),
            [
                (TokenKind::Keyword(Keyword::Or), "or"),
                (TokenKind::Keyword(Keyword::Before), "before"),
                (TokenKind::Keyword(Keyword::IncludedIn), "included in"),
            ]
        );
    }

    #[test]
    fn numbers() {
        assert_eq!(
            significant("007 1.50 2L 1.5L 3."),
            [
                (TokenKind::Number, "007"),
                (TokenKind::Number, "1.50"),
                (TokenKind::LongNumber, "2L"),
                (TokenKind::Number, "1.5"),
                (TokenKind::Identifier, "L"),
                (TokenKind::Number, "3"),
                (TokenKind::Punct(Punct::Dot), "."),
            ]
        );
    }

    #[test]
    fn temporal_literals_back_off() {
        assert_eq!(
            significant("@2020-1-1"),
            [
                (TokenKind::Date, "@2020"),
                (TokenKind::Punct(Punct::Minus), "-"),
                (TokenKind::Number, "1"),
                (TokenKind::Punct(Punct::Minus), "-"),
                (TokenKind::Number, "1"),
            ]
        );
        assert_eq!(significant("@2014TZ"), [(TokenKind::DateTime, "@2014TZ")]);
        assert_eq!(
            significant("@2024-02-29T13:45:00.000+05:30 @T08:30 @T12:00:00."),
            [
                (TokenKind::DateTime, "@2024-02-29T13:45:00.000+05:30"),
                (TokenKind::Time, "@T08:30"),
                (TokenKind::Time, "@T12:00:00"),
                (TokenKind::Punct(Punct::Dot), "."),
            ]
        );
        assert_eq!(
            significant("@2020-01T1"),
            [(TokenKind::DateTime, "@2020-01T"), (TokenKind::Number, "1")]
        );
    }

    #[test]
    fn punctuation_takes_the_longest_spelling() {
        assert_eq!(
            significant("<= != !~ -> $this ~"),
            [
                (TokenKind::Punct(Punct::LessEqual), "<="),
                (TokenKind::Punct(Punct::NotEqual), "!="),
                (TokenKind::Punct(Punct::NotEquivalent), "!~"),
                (TokenKind::Punct(Punct::Arrow), "->"),
                (TokenKind::Punct(Punct::This), "$this"),
                (TokenKind::Punct(Punct::Tilde), "~"),
            ]
        );
    }

    #[test]
    fn language_version_picks_the_word_list_and_tokens() {
        assert_eq!(
            tokens("type ~in", LanguageVersion::V1_5),
            [
                (TokenKind::Identifier, "type"),
                (TokenKind::Punct(Punct::Tilde), "~"),
                (TokenKind::Keyword(Keyword::In), "in"),
            ]
        );
        assert_eq!(
            tokens("type ~in #", LanguageVersion::V2_0),
            [
                (TokenKind::Keyword(Keyword::Type), "type"),
                (TokenKind::Punct(Punct::TildeIn), "~in"),
                (TokenKind::Punct(Punct::Hash), "#"),
            ]
        );
        let (_, diagnostics) = lex("#", &SourceId::new("t"), LanguageVersion::V1_5);
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn strings_span_lines_and_escapes_end_nothing() {
        assert_eq!(
            significant("'a\nb' 'it\\'s' \"q\\\"\""),
            [
                (TokenKind::String, "'a\nb'"),
                (TokenKind::String, "'it\\'s'"),
                (TokenKind::QuotedIdentifier, "\"q\\\"\""),
            ]
        );
    }

    #[test]
    fn byte_order_mark_is_trivia_only_at_the_start() {
        let (tokens, diagnostics) = lex("\u{feff}x", &SourceId::new("t"), LanguageVersion::V1_5);
        assert!(diagnostics.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::ByteOrderMark);
        let (_, diagnostics) = lex("x\u{feff}", &SourceId::new("t"), LanguageVersion::V1_5);
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn unicode_whitespace_is_rejected() {
        let (tokens, diagnostics) = lex("a\u{a0}b", &SourceId::new("t"), LanguageVersion::V1_5);
        assert_eq!(tokens.len(), 3);
        assert_eq!((diagnostics[0].span.start, diagnostics[0].span.end), (1, 3));
        assert!(diagnostics[0].message.contains("U+00A0"));
    }

    #[test]
    fn unquotes_like_the_translator() {
        assert_eq!(unquote(r"'it\'s'"), "it's");
        assert_eq!(unquote(r#""a\"b""#), "a\"b");
        assert_eq!(unquote(r"'A\n\t\/\\'"), "A\n\t/\\");
        assert_eq!(unquote(r"'a\qb'"), r"a\qb");
        assert_eq!(unquote(r"'éé'"), "éé");
        assert_eq!(unquote(r"'😀'"), "😀");
        assert_eq!(unquote(r"'\uD83D'"), r"\uD83D");
        assert_eq!(unquote(r"'\u12'"), r"\u12");
        assert_eq!(unquote(r"'unterminated"), "unterminated");
    }

    #[test]
    fn reports_unterminated_string() {
        let (tokens, diagnostics) = lex("'abc", &SourceId::new("test"), LanguageVersion::V1_5);
        assert_eq!(tokens.len(), 1);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!((diagnostics[0].span.start, diagnostics[0].span.end), (0, 4));
    }
}
