//! ELM locators, in the Reference Translator's `L:C-L:C` convention (ADR 0004).
//!
//! The translator takes the start from the node's first token and the end from its last token:
//! the end line is the line that token *starts* on, and the end column is that token's start
//! column plus its length. Lines are counted by `\n` alone, as ANTLR counts them. Columns are
//! 1-based and count Unicode scalar values, but a token's length counts UTF-16 code units, as a
//! Kotlin `String` does. A locator whose start and end are equal is written `L:C`.

use super::lexer::Token;
use crate::source::TextRange;

#[derive(Debug)]
pub(crate) struct Locator<'a> {
    text: &'a str,
    /// The byte offset each line starts at.
    lines: Vec<usize>,
    /// The significant tokens, in source order.
    tokens: &'a [Token],
}

impl<'a> Locator<'a> {
    pub(crate) fn new(text: &'a str, tokens: &'a [Token]) -> Self {
        // A leading byte order mark is not part of the first line.
        let first = if text.starts_with('\u{feff}') { 3 } else { 0 };
        let lines = std::iter::once(first)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self {
            text,
            lines,
            tokens,
        }
    }

    /// 1-based line and 0-based column of a byte offset.
    fn position(&self, offset: usize) -> (usize, usize) {
        let line = self.lines.partition_point(|&start| start <= offset).max(1);
        let start = self.lines[line - 1].min(offset);
        let column = self
            .text
            .get(start..offset)
            .map_or(0, |s| s.chars().count());
        (line, column)
    }

    /// The locator of a node spanning `range`, which must end where a token ends.
    pub(crate) fn locate(&self, range: TextRange) -> String {
        let (start_line, start_column) = self.position(range.start as usize);
        let index = self.tokens.partition_point(|t| t.range.end < range.end);
        let (end_line, end_column) = match self.tokens.get(index) {
            Some(last) if last.range.end == range.end => {
                let (line, column) = self.position(last.range.start as usize);
                let length = last.range.slice(self.text).encode_utf16().count();
                (line, column + length)
            }
            _ => self.position(range.end as usize),
        };
        let start_column = start_column + 1;
        if (start_line, start_column) == (end_line, end_column) {
            format!("{start_line}:{start_column}")
        } else {
            format!("{start_line}:{start_column}-{end_line}:{end_column}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Locator;
    use crate::LanguageVersion;
    use crate::source::{SourceId, TextRange};
    use crate::syntax::lexer::lex;

    fn locate(text: &str, start: u32, end: u32) -> String {
        let (tokens, _) = lex(text, &SourceId::new("t"), LanguageVersion::V1_5);
        let tokens: Vec<_> = tokens.into_iter().filter(|t| !t.kind.is_trivia()).collect();
        Locator::new(text, &tokens).locate(TextRange::new(start, end))
    }

    #[test]
    fn single_character_tokens_collapse() {
        assert_eq!(locate("define X: 1", 10, 11), "1:11");
        assert_eq!(locate("define X: 1", 0, 11), "1:1-1:11");
    }

    #[test]
    fn columns_count_scalars_but_lengths_count_utf16() {
        let text = "define \"E😀\": 'y😀'";
        let string_start = u32::try_from(text.find('\'').unwrap()).unwrap();
        let end = u32::try_from(text.len()).unwrap();
        assert_eq!(locate(text, string_start, end), "1:14-1:18");
    }

    #[test]
    fn multi_line_tokens_end_on_their_first_line() {
        assert_eq!(locate("x\ndefine G: 'a\nbc'", 2, 18), "2:1-2:16");
    }

    #[test]
    fn carriage_returns_do_not_start_lines() {
        assert_eq!(locate("library P\rdefine X: 1", 10, 21), "1:11-1:21");
    }
}
