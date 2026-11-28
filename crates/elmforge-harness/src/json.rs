//! A JSON reader for comparing ELM, built for two needs `serde_json::Value` misses.
//!
//! - **Numbers keep their text.** Rule 5 compares numbers by digit text, so `1.50` and `1.5`
//!   differ. `serde_json` gives that only with `arbitrary_precision`, which would leak into the
//!   ELM crate's build through feature unification.
//! - **No recursion while reading.** Real ELM nests deeper than `serde_json`'s default limit.
//!   This reader keeps its own stack, so input depth costs heap, not call stack.

use std::fmt::{self, Write as _};

/// A parsed JSON value. Object keys keep their source order until [`Json::sort_keys`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Json {
    Null,
    Bool(bool),
    /// The number exactly as written.
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The value at `key`, if this is an object that has it.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The mutable value at `key`, if this is an object that has it.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        match self {
            Self::Object(fields) => fields.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The text, if this is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// Sorts every object's keys, at every depth.
    pub fn sort_keys(&mut self) {
        let mut stack = vec![self];
        while let Some(value) = stack.pop() {
            match value {
                Self::Array(items) => stack.extend(items.iter_mut()),
                Self::Object(fields) => {
                    fields.sort_by(|(a, _), (b, _)| a.cmp(b));
                    stack.extend(fields.iter_mut().map(|(_, v)| v));
                }
                _ => {}
            }
        }
    }

    /// Compact JSON text, cut short after about `limit` bytes with `…`.
    pub fn render(&self, limit: usize) -> String {
        let mut out = String::new();
        render_into(self, &mut out, limit);
        if out.len() > limit {
            let mut cut = limit;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            out.push('…');
        }
        out
    }
}

/// Writes `value` compactly, stopping once `out` passes `limit`. Depth is bounded by the limit:
/// every level writes at least one byte before descending.
fn render_into(value: &Json, out: &mut String, limit: usize) {
    if out.len() > limit {
        return;
    }
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(text) => out.push_str(text),
        Json::String(text) => write_string(text, out),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                render_into(item, out, limit);
                if out.len() > limit {
                    return;
                }
            }
            out.push(']');
        }
        Json::Object(fields) => {
            out.push('{');
            for (i, (key, item)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                render_into(item, out, limit);
                if out.len() > limit {
                    return;
                }
            }
            out.push('}');
        }
    }
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Why a JSON text could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The byte offset where reading stopped.
    pub offset: usize,
    /// What was wrong there.
    pub message: &'static str,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid JSON at byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Reads one JSON document.
pub fn parse(text: &str) -> Result<Json, ParseError> {
    Reader {
        bytes: text.as_bytes(),
        text,
        pos: 0,
    }
    .document()
}

enum Frame {
    Array(Vec<Json>),
    Object(Vec<(String, Json)>, String),
}

struct Reader<'a> {
    bytes: &'a [u8],
    text: &'a str,
    pos: usize,
}

impl Reader<'_> {
    fn error<T>(&self, message: &'static str) -> Result<T, ParseError> {
        Err(ParseError {
            offset: self.pos,
            message,
        })
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, byte: u8, message: &'static str) -> Result<(), ParseError> {
        self.skip_whitespace();
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            self.error(message)
        }
    }

    fn document(mut self) -> Result<Json, ParseError> {
        let mut stack: Vec<Frame> = Vec::new();
        'value: loop {
            self.skip_whitespace();
            let mut value = match self.peek() {
                Some(b'[') => {
                    self.pos += 1;
                    self.skip_whitespace();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        Json::Array(Vec::new())
                    } else {
                        stack.push(Frame::Array(Vec::new()));
                        continue 'value;
                    }
                }
                Some(b'{') => {
                    self.pos += 1;
                    self.skip_whitespace();
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        Json::Object(Vec::new())
                    } else {
                        let key = self.key()?;
                        stack.push(Frame::Object(Vec::new(), key));
                        continue 'value;
                    }
                }
                _ => self.scalar()?,
            };
            // Attach the finished value to its container, closing containers as they end.
            loop {
                let Some(frame) = stack.last_mut() else {
                    self.skip_whitespace();
                    return if self.pos == self.bytes.len() {
                        Ok(value)
                    } else {
                        self.error("trailing characters")
                    };
                };
                self.skip_whitespace();
                let next = self.peek();
                self.pos += 1;
                match frame {
                    Frame::Array(items) => {
                        items.push(value);
                        match next {
                            Some(b',') => continue 'value,
                            Some(b']') => {}
                            _ => return self.error("expected `,` or `]`"),
                        }
                    }
                    Frame::Object(fields, key) => {
                        fields.push((std::mem::take(key), value));
                        match next {
                            Some(b',') => {
                                *key = self.key()?;
                                continue 'value;
                            }
                            Some(b'}') => {}
                            _ => return self.error("expected `,` or `}`"),
                        }
                    }
                }
                value = match stack.pop() {
                    Some(Frame::Array(items)) => Json::Array(items),
                    Some(Frame::Object(fields, _)) => Json::Object(fields),
                    None => return self.error("unbalanced container"),
                };
            }
        }
    }

    /// `"key" :`
    fn key(&mut self) -> Result<String, ParseError> {
        self.skip_whitespace();
        if self.peek() != Some(b'"') {
            return self.error("expected an object key");
        }
        let key = self.string()?;
        self.expect(b':', "expected `:`")?;
        Ok(key)
    }

    fn scalar(&mut self) -> Result<Json, ParseError> {
        let rest = &self.bytes[self.pos..];
        for (word, value) in [
            (&b"null"[..], Json::Null),
            (b"true", Json::Bool(true)),
            (b"false", Json::Bool(false)),
        ] {
            if rest.starts_with(word) {
                self.pos += word.len();
                return Ok(value);
            }
        }
        match self.peek() {
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => Ok(Json::Number(self.number()?)),
            _ => self.error("expected a value"),
        }
    }

    fn number(&mut self) -> Result<String, ParseError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits = |reader: &mut Self| {
            let from = reader.pos;
            while reader.peek().is_some_and(|b| b.is_ascii_digit()) {
                reader.pos += 1;
            }
            reader.pos > from
        };
        if !digits(self) {
            return self.error("expected digits");
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !digits(self) {
                return self.error("expected digits after `.`");
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !digits(self) {
                return self.error("expected exponent digits");
            }
        }
        Ok(self.text[start..self.pos].to_owned())
    }

    fn string(&mut self) -> Result<String, ParseError> {
        self.pos += 1;
        let mut value = String::new();
        loop {
            let run_start = self.pos;
            while self
                .peek()
                .is_some_and(|b| b != b'"' && b != b'\\' && b >= 0x20)
            {
                self.pos += 1;
            }
            value.push_str(&self.text[run_start..self.pos]);
            match self.peek() {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(value);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let escaped = self.peek();
                    self.pos += 1;
                    match escaped {
                        Some(b'"') => value.push('"'),
                        Some(b'\\') => value.push('\\'),
                        Some(b'/') => value.push('/'),
                        Some(b'b') => value.push('\u{8}'),
                        Some(b'f') => value.push('\u{c}'),
                        Some(b'n') => value.push('\n'),
                        Some(b'r') => value.push('\r'),
                        Some(b't') => value.push('\t'),
                        Some(b'u') => value.push(self.unicode_escape()?),
                        _ => return self.error("invalid escape"),
                    }
                }
                _ => return self.error("unterminated string"),
            }
        }
    }

    /// The `XXXX` after `\u`, plus a following low surrogate when the first is a high one.
    fn unicode_escape(&mut self) -> Result<char, ParseError> {
        let first = self.hex4()?;
        let code = if (0xD800..0xDC00).contains(&first) {
            if !self.bytes[self.pos..].starts_with(b"\\u") {
                return self.error("unpaired surrogate");
            }
            self.pos += 2;
            let second = self.hex4()?;
            if !(0xDC00..0xE000).contains(&second) {
                return self.error("unpaired surrogate");
            }
            0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
        } else {
            first
        };
        match char::from_u32(code) {
            Some(c) => Ok(c),
            None => self.error("invalid code point"),
        }
    }

    fn hex4(&mut self) -> Result<u32, ParseError> {
        let hex = self
            .text
            .get(self.pos..self.pos + 4)
            .and_then(|digits| u32::from_str_radix(digits, 16).ok());
        match hex {
            Some(value) => {
                self.pos += 4;
                Ok(value)
            }
            None => self.error("expected four hex digits"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Json, parse};

    #[test]
    fn keeps_number_text() {
        let value = parse(r#"{"a":[1.50,-0,2e3]}"#).unwrap();
        let numbers = Json::Array(vec![
            Json::Number("1.50".into()),
            Json::Number("-0".into()),
            Json::Number("2e3".into()),
        ]);
        assert_eq!(value, Json::Object(vec![("a".into(), numbers)]));
    }

    #[test]
    fn reads_escapes_and_literals() {
        let value = parse(r#" ["a\"bé😀", true, false, null, {}, []] "#).unwrap();
        let Json::Array(items) = value else {
            unreachable!("not an array")
        };
        assert_eq!(items[0], Json::String("a\"bé😀".into()));
        assert_eq!(items[3], Json::Null);
    }

    #[test]
    fn reads_deep_nesting_without_recursion() {
        let depth = 100_000;
        let text = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let mut value = parse(&text).unwrap();
        // Take it apart by hand too, since dropping it would recurse.
        let mut levels = 0;
        while let Json::Array(items) = &mut value {
            levels += 1;
            match items.pop() {
                Some(inner) => value = inner,
                None => break,
            }
        }
        assert_eq!(levels, depth);
    }

    #[test]
    fn rejects_malformed_input() {
        for bad in [
            "",
            "[1,]",
            "{\"a\" 1}",
            "[1] 2",
            "\"open",
            "01x",
            "{\"a\":}",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn renders_compact_and_truncated() {
        let value = parse(r#"{"b": [1, "x"], "a": null}"#).unwrap();
        assert_eq!(value.render(100), r#"{"b":[1,"x"],"a":null}"#);
        assert_eq!(value.render(5), "{\"b\":…");
    }
}
