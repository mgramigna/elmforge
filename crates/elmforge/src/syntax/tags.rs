//! Comment tags (03-developersguide#tags): `@name` or `@name: value` in the comments before a
//! declaration.
//!
//! The text is read as the translator reads it, `//` comments included, so that tags match the
//! Oracles and a Library has the same tags under either Language Version. That reading cuts a
//! value at a quotation mark and runs one past a `*/` that closes a comment on the line it opens.
//!
//! CQL 2.0 gives the tags of a parameter constraint meaning
//! (03-developersguide#parameter-constraints), so under 2.0 a declaration with a `@constraint`
//! has its tags read as the publication has them instead: a value is whatever follows the tag,
//! to the next tag or the end of the comment. So has a class type declaration, and each of its
//! elements, whose tags may be model metadata (03-developersguide#defining-class-types), and the
//! header of a Library that declares types, contexts, or conversions
//! (03-developersguide#model-metadata). The tags of an element are in the comments between it and the element, or the `{`, before it.

use std::collections::HashMap;

use super::ast::{DefinitionKind, Library};
use crate::LanguageVersion;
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
pub(super) fn read(
    library: &Library,
    text: &str,
    version: LanguageVersion,
) -> HashMap<u32, Vec<Tag>> {
    if !text.contains("/*") && !text.contains("//") {
        return HashMap::new();
    }
    let mut tags = HashMap::new();
    let declarations = gaps(library, text)
        .into_iter()
        .map(|(range, before)| (range, before, is_model_part(library, range)));
    let elements = element_gaps(library, text).map(|(range, before)| (range, before, true));
    for (range, before, is_type) in declarations.chain(elements) {
        if before.contains('@') {
            let constraint = (version >= LanguageVersion::V2_0)
                .then(|| published_tags_of(&published_comments(before)))
                .filter(|tags| is_type || tags.iter().any(|tag| tag.name == "constraint"));
            let published = constraint.is_some();
            let mut found = constraint.unwrap_or_else(|| tags_of(&comments(before)));
            locate(
                &mut found,
                before,
                range.start as usize - before.len(),
                published,
            );
            if !found.is_empty() {
                tags.insert(range.start, found);
            }
        }
    }
    tags
}

/// Whether the declaration at `range` is a class type, or the header of a Library that declares a
/// model, whose tags may be model metadata.
fn is_model_part(library: &Library, range: TextRange) -> bool {
    let is_header = library.header.as_ref().is_some_and(|h| h.range == range);
    library.types.iter().any(|ty| ty.range == range)
        || is_header
            && !(library.types.is_empty()
                && library.context_defs.is_empty()
                && library.conversions.is_empty())
}

/// Finds each tag's `@name` in `before`, the source that starts at `offset`. Tags are in source
/// order, so each search starts after the tag before. A `published` tag starts a word, or follows
/// the punctuation of its comment.
fn locate(tags: &mut [Tag], before: &str, offset: usize, published: bool) {
    let mut from = 0;
    for tag in tags {
        let mut search = from;
        while let Some(at) = before[search..].find('@').map(|at| search + at) {
            search = at + 1;
            let starts_word = before[..at]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || c == '*' || c == '/');
            if published && !starts_word {
                continue;
            }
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
    let directives = library.directives.iter().map(|directive| directive.range);
    let usings = library.usings.iter().map(|using| using.range);
    let includes = library.includes.iter().map(|include| include.range);
    let contexts = library.contexts.iter().map(|context| context.range);
    let definitions = library
        .definitions
        .iter()
        .filter(|definition| !matches!(definition.kind, DefinitionKind::Context(..)))
        .map(|definition| definition.kind.range());
    let types = library.types.iter().map(|ty| ty.range);
    let context_defs = library.context_defs.iter().map(|context| context.range);
    let conversions = library
        .conversions
        .iter()
        .map(|conversion| conversion.range);
    let mut declarations: Vec<TextRange> = header
        .chain(directives)
        .chain(usings)
        .chain(includes)
        .chain(contexts)
        .chain(definitions)
        .chain(types)
        .chain(context_defs)
        .chain(conversions)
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

/// The name of each element of a class type, and the `}` after them, with the source between it and
/// the element or the `{` before it.
fn element_gaps<'a>(
    library: &Library,
    text: &'a str,
) -> impl Iterator<Item = (TextRange, &'a str)> {
    let braced = library.types.iter().filter_map(|ty| Some((ty, ty.braces?)));
    braced.flat_map(move |(ty, (open, close))| {
        let elements = ty.elements.iter();
        let starts = elements.clone().map(|(name, _)| name.range).chain([close]);
        let ends = [open]
            .into_iter()
            .chain(elements.map(|(_, spec)| spec.range()));
        starts.zip(ends).map(move |(range, before)| {
            let before = text.get(before.end as usize..range.start as usize);
            (range, before.unwrap_or_default())
        })
    })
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

/// The text of the comments in `before`, each ending where it closes.
fn published_comments(before: &str) -> String {
    let before = before.replace("\r\n", "\n");
    let mut parts = Vec::new();
    let mut rest = before.as_str();
    while let Some(start) = rest.find('/') {
        let after = &rest[start + 1..];
        let (part, end) = if let Some(block) = after.strip_prefix('*') {
            let end = block.find("*/");
            (
                &block[..end.unwrap_or(block.len())],
                end.map_or(block.len(), |end| end + 2),
            )
        } else if let Some(line) = after.strip_prefix('/') {
            let end = line.find('\n').unwrap_or(line.len());
            (&line[..end], end)
        } else {
            rest = after;
            continue;
        };
        parts.push(part);
        rest = &after[1 + end..];
    }
    parts.join("\n")
}

/// The tags in the text of a comment, as the publication has them
/// (03-developersguide#tags): `@`, at the start of a word, and an identifier; then, after a `:`,
/// a value that runs to the next tag or the end.
fn published_tags_of(comment: &str) -> Vec<Tag> {
    let text = unstarred(trim(comment));
    let mut starts = Vec::new();
    let mut before = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let named = chars
            .peek()
            .is_some_and(|&(_, next)| next == '_' || next.is_alphabetic());
        if c == '@' && before.is_whitespace() && named {
            starts.push(at);
        }
        before = c;
    }
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    starts
        .iter()
        .zip(ends)
        .map(|(&start, end)| {
            let tag = &text[start + 1..end];
            let name_end = tag
                .find(|c: char| c != '_' && !c.is_alphanumeric())
                .unwrap_or(tag.len());
            let value = trim(&tag[name_end..])
                .strip_prefix(':')
                .map(trim)
                .filter(|value| !value.is_empty());
            Tag {
                name: tag[..name_end].to_owned(),
                value: value.map(str::to_owned),
                range: None,
            }
        })
        .collect()
}

/// The tags in the text of a comment, as the translator reads them.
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
    use super::{comments, published_comments, published_tags_of, tags_of};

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

    fn published(before: &str) -> Vec<(String, Option<String>)> {
        published_tags_of(&published_comments(before))
            .into_iter()
            .map(|tag| (tag.name, tag.value))
            .collect()
    }

    #[test]
    fn published_values_run_to_the_next_tag_or_the_end_of_the_comment() {
        assert_eq!(
            published("/*\n@inclusion\n@author: Frederic Chopin\n * @note: one\n * two\n*/\n"),
            [
                tag("inclusion", None),
                tag("author", Some("Frederic Chopin")),
                tag("note", Some("one\ntwo")),
            ]
        );
        assert_eq!(
            published("/* @a: The \"b\" c @d: me@example.com, @2020 */ x\n/*@e: f*/ // @g\n"),
            [
                tag("a", Some("The \"b\" c")),
                tag("d", Some("me@example.com, @2020")),
                tag("e", Some("f")),
                tag("g", None),
            ]
        );
        assert_eq!(
            published("/* @a text @b: */ @c: d\n1 / 2 // @e:f"),
            [tag("a", None), tag("b", None), tag("e", Some("f")),]
        );
        assert_eq!(published("/* @a: b"), [tag("a", Some("b"))]);
    }
}
