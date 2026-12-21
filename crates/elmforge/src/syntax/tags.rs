//! Comment tags (03-developersguide#tags): `@name` or `@name: value` in the comments before a
//! declaration. The text is read as the translator reads it, `//` comments included.

use std::collections::HashMap;

use super::ast::{DefinitionKind, Library};
use crate::source::TextRange;

/// One tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tag {
    pub(crate) name: String,
    pub(crate) value: Option<String>,
    /// Its `@name` in the source, for Diagnostics; `None` when the tag is not found as written,
    /// such as a name on the line after its `@`.
    pub(crate) range: Option<TextRange>,
}

/// Each declaration's tags, by where it starts; only for declarations that have any.
pub(super) fn read(library: &Library, text: &str) -> HashMap<u32, Vec<Tag>> {
    if !text.contains("/*") && !text.contains("//") {
        return HashMap::new();
    }
    let mut tags = HashMap::new();
    for (range, before) in gaps(library, text) {
        if before.contains('@') {
            let mut found = tags_of(&comments(before));
            locate(&mut found, before, range.start as usize - before.len());
            if !found.is_empty() {
                tags.insert(range.start, found);
            }
        }
    }
    tags
}

/// Finds each tag's `@name` in `before`, the source that starts at `offset`. Tags are in source
/// order, so each search starts after the tag before.
fn locate(tags: &mut [Tag], before: &str, offset: usize) {
    let mut from = 0;
    for tag in tags {
        let mut search = from;
        while let Some(at) = before[search..].find('@').map(|at| search + at) {
            search = at + 1;
            let name = before[search..].trim_start_matches([' ', '\t']);
            let Some(after) = name.strip_prefix(tag.name.as_str()) else {
                continue;
            };
            if after.starts_with(|c: char| c == '_' || c.is_alphanumeric()) {
                continue;
            }
            let end = before.len() - after.len();
            if let (Ok(start), Ok(end)) = (u32::try_from(offset + at), u32::try_from(offset + end))
            {
                tag.range = Some(TextRange::new(start, end));
            }
            from = end;
            break;
        }
    }
}

/// Where each declaration's header comment starts, by where the declaration starts; only for
/// declarations that have one. The header comment is read by the same rule as tags: it starts at
/// the first comment between the declaration and the one before it (ADR 0004).
pub(crate) fn header_comments(library: &Library, text: &str) -> HashMap<u32, u32> {
    if !text.contains("/*") && !text.contains("//") {
        return HashMap::new();
    }
    let mut starts = HashMap::new();
    for (range, before) in gaps(library, text) {
        let trimmed = before.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if trimmed.starts_with("//") || trimmed.starts_with("/*") {
            let length = u32::try_from(trimmed.len()).unwrap_or(0);
            starts.insert(range.start, range.start.saturating_sub(length));
        }
    }
    starts
}

/// Each declaration, in source order, with the source between it and the one before it.
fn gaps<'a>(library: &Library, text: &'a str) -> Vec<(TextRange, &'a str)> {
    let header = library.header.iter().map(|header| header.range);
    let usings = library.usings.iter().map(|using| using.range);
    let includes = library.includes.iter().map(|include| include.range);
    let contexts = library.contexts.iter().map(|context| context.range);
    let definitions = library
        .definitions
        .iter()
        .filter(|definition| !matches!(definition.kind, DefinitionKind::Context(..)))
        .map(|definition| definition.kind.range());
    let mut declarations: Vec<TextRange> = header
        .chain(usings)
        .chain(includes)
        .chain(contexts)
        .chain(definitions)
        .filter(|range| range.end > range.start)
        .collect();
    declarations.sort_by_key(|range| range.start);
    let mut end = 0;
    declarations
        .into_iter()
        .map(|range| {
            let before = text.get(end..range.start as usize).unwrap_or_default();
            end = range.end as usize;
            (range, before)
        })
        .collect()
}

/// The text of the comments in `before`, the source between two declarations.
fn comments(before: &str) -> String {
    let before = before.replace("\r\n", "\n");
    let mut lines = Vec::new();
    let mut in_block = false;
    for line in before.split('\n') {
        if in_block {
            match line.find("*/") {
                Some(end) => {
                    in_block = false;
                    if end > 0 {
                        lines.push(&line[..end]);
                    }
                }
                None => lines.push(line),
            }
        } else if let Some(start) = line.find("/*") {
            let rest = &line[start + 2..];
            lines.push(rest.strip_suffix("*/").unwrap_or(rest));
            // The translator looks for the end only on later lines.
            in_block = true;
        } else if let Some(start) = line.find("//") {
            lines.push(&line[start + 2..]);
        }
    }
    lines.join("\n")
}

/// The tags in the text of a comment.
fn tags_of(comment: &str) -> Vec<Tag> {
    let text = unstarred(trim(comment));
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some((name, after)) = tag_name(&text, from) {
        from = after;
        if !is_identifier(&name) {
            continue;
        }
        let mut value = None;
        if let Some((found, after)) = tag_value(&text, from)
            && !found.is_empty()
        {
            value = Some(found);
            from = after;
        }
        tags.push(Tag {
            name,
            value,
            range: None,
        });
    }
    tags
}

/// `text` without the `*` that each line of a block comment may start with.
fn unstarred(text: &str) -> String {
    let mut lines = text.split('\n');
    let mut out = lines.next().unwrap_or_default().to_owned();
    for line in lines {
        out.push('\n');
        let stripped = line.trim_start_matches([' ', '\t']);
        out.push_str(match stripped.strip_prefix('*') {
            Some(rest) => rest.trim_start_matches([' ', '\t', '*']),
            None => line,
        });
    }
    out
}

/// The name after the next `@` from `from`, up to its `:`, or to the next `@` or the end; and where
/// to go on.
fn tag_name(text: &str, from: usize) -> Option<(String, usize)> {
    let start = from + text.get(from..)?.find('@')? + 1;
    let next = text[start..].find('@').map(|at| start + at);
    let colon = text[start..].find(':').map(|at| start + at);
    let (end, after) = match (next, colon) {
        (None, None) => (text.len(), text.len()),
        (Some(next), colon) if colon.is_none_or(|colon| colon > next) => (next, next),
        (_, Some(colon)) => (colon, colon + 1),
        (Some(next), None) => (next, next),
    };
    Some((trim(&text[start..end]).to_owned(), after))
}

/// The value of a tag whose name ends at `from`, and where to go on. A value may have a quoted name,
/// to the end of its line, and may be a date that starts with `@`.
fn tag_value(text: &str, from: usize) -> Option<(String, usize)> {
    let rest = text.get(from..).filter(|rest| !rest.is_empty())?;
    let next = rest.find('@').map(|at| from + at);
    let quote = rest.find('"').map(|at| from + at).filter(|&at| at > 0);
    if let Some(quote) = quote
        && next.is_none_or(|next| next > quote)
        && quote + 1 < text.len()
    {
        let closed = text[quote + 1..].contains('"');
        let end = text[quote + 1..]
            .find('\n')
            .filter(|_| closed)
            .map_or(text.len(), |at| quote + 1 + at);
        return Some((text[quote..end].to_owned(), end));
    }
    let Some(next) = next.filter(|&next| next > 0) else {
        return Some((trim(rest).to_owned(), text.len()));
    };
    let is_date = text[next + 1..].starts_with(|c: char| c.is_ascii_digit());
    if next == from && !is_date {
        return Some((String::new(), from));
    }
    let interim = trim(&text[from..next]);
    if is_date && (interim.is_empty() || interim == ":") {
        let end = text[next..]
            .find([' ', '\n'])
            .map_or(text.len(), |at| next + at);
        return Some((text[next..end].to_owned(), end));
    }
    Some((interim.to_owned(), next))
}

/// Kotlin's `trim { it <= ' ' }`.
fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c <= ' ')
}

fn is_identifier(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .enumerate()
            .all(|(index, c)| c == '_' || c.is_alphabetic() || (index > 0 && c.is_numeric()))
}

#[cfg(test)]
mod tests {
    use super::{comments, tags_of};

    fn tags(before: &str) -> Vec<(String, Option<String>)> {
        tags_of(&comments(before))
            .into_iter()
            .map(|tag| (tag.name, tag.value))
            .collect()
    }

    fn tag(name: &str, value: Option<&str>) -> (String, Option<String>) {
        (name.to_owned(), value.map(str::to_owned))
    }

    #[test]
    fn reads_names_and_values() {
        assert_eq!(
            tags("/*\n@inclusion\n@author: Frederic Chopin\n * @note: one\n * two\n*/\n"),
            [
                tag("inclusion", None),
                tag("author", Some("Frederic Chopin")),
                tag("note", Some("one\ntwo")),
            ]
        );
        assert_eq!(
            tags("// @a: 1\n// text @b: 2\n"),
            [tag("a", Some("1\n text")), tag("b", Some("2"))]
        );
        assert_eq!(tags("/*@a: b*/\n"), [tag("a", Some("b"))]);
        assert_eq!(tags("/* me@example.com */"), []);
    }

    #[test]
    fn reads_dates_and_quoted_names() {
        assert_eq!(
            tags("/* @on: @2020-01-01 */"),
            [tag("on", Some("@2020-01-01"))]
        );
        assert_eq!(
            tags("/*\n@parameter: \"Period\" [@2019, @2020]\n@next: é\n*/"),
            [
                tag("parameter", Some("\"Period\" [@2019, @2020]")),
                tag("next", Some("é"))
            ]
        );
        assert_eq!(tags("/* @a: \" */"), [tag("a", Some("\""))]);
        assert_eq!(tags("no comment @a"), []);
    }
}
