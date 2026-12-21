//! The narrative checker: Elmforge's source narrative (`Annotation.s`) against the ADR 0004
//! contract, from the ELM JSON and the Library's source alone.
//!
//! Narrative is never Differential-Tested, because its chunk boundaries and `localId`s differ
//! from the translator's by design. This checks the contract instead:
//!
//! - each carrier's narrative joins back into its exact source, from its header comment to its
//!   last token;
//! - every `r` names a `localId` in the same Library;
//! - every ELM node with a source span (a `localId` and a `locator`) appears as an `r` exactly
//!   once, and its chunk covers exactly that span, so chunks nest by source containment, in
//!   source order;
//! - no chunk is empty, and each continuous run of text is one string;
//! - each carrier has one `Annotation`, first in `annotation`, holding `t` and a single `s`
//!   object.
//!
//! The source is read here with its own small scanner, not Elmforge's lexer, so a bug in one is
//! not hidden by the other. Nothing here recurses, since ELM nests deeper than the call stack
//! allows.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::json::Json;

/// A kind of declaration that carries narrative (ADR 0004).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CarrierKind {
    Header,
    Using,
    Include,
    Parameter,
    CodeSystem,
    ValueSet,
    Code,
    Concept,
    Context,
    /// A `define` or a function.
    Definition,
    /// A `define type`.
    Type,
    ContextType,
    Conversion,
}

/// The ELM sections that hold carriers, with the kind each holds.
const SECTIONS: [(&str, CarrierKind); 10] = [
    ("usings", CarrierKind::Using),
    ("includes", CarrierKind::Include),
    ("parameters", CarrierKind::Parameter),
    ("codeSystems", CarrierKind::CodeSystem),
    ("valueSets", CarrierKind::ValueSet),
    ("codes", CarrierKind::Code),
    ("concepts", CarrierKind::Concept),
    ("contexts", CarrierKind::Context),
    ("statements", CarrierKind::Definition),
    ("infoDefs", CarrierKind::Type),
];

/// One declaration that carries narrative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carrier {
    pub kind: CarrierKind,
    /// Its name, as the ELM writes it.
    pub name: String,
}

impl fmt::Display for Carrier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keyword = match self.kind {
            CarrierKind::Header => return f.write_str("the library header"),
            CarrierKind::Using => "using",
            CarrierKind::Include => "include",
            CarrierKind::Parameter => "parameter",
            CarrierKind::CodeSystem => "codesystem",
            CarrierKind::ValueSet => "valueset",
            CarrierKind::Code => "code",
            CarrierKind::Concept => "concept",
            CarrierKind::Context => "context",
            CarrierKind::Definition => "define",
            CarrierKind::Type => "define type",
            CarrierKind::ContextType => "define context",
            CarrierKind::Conversion => "define conversion",
        };
        write!(f, "{keyword} {:?}", self.name)
    }
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The declaration it is in, if any.
    pub carrier: Option<Carrier>,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.carrier {
            Some(carrier) => write!(f, "{carrier}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// Checks the narrative in `document`, the ELM JSON Elmforge wrote for `source`. An empty list
/// means it keeps the contract.
pub fn check(source: &str, document: &Json) -> Vec<Problem> {
    let Some(library) = document.get("library") else {
        return vec![Problem {
            carrier: None,
            message: "the document has no `library`".to_owned(),
        }];
    };
    let text = Text::new(source);
    let mut checker = Checker {
        text: &text,
        ids: local_ids(library),
        nodes: HashMap::new(),
        counts: HashMap::new(),
        problems: Vec::new(),
    };
    let mut carriers: Vec<Placed<'_>> = Vec::new();
    if let Some(extent) = text.header_extent(library) {
        carriers.push((
            Carrier {
                kind: CarrierKind::Header,
                name: String::new(),
            },
            library,
            Some(extent),
        ));
    }
    for (section, kind) in SECTIONS {
        let defs = library.get(section).and_then(|section| section.get("def"));
        for def in array(defs) {
            // A declaration with no source text, such as the implicit System `using`, carries none.
            let Some(locator) = def.get("locator").and_then(Json::as_str) else {
                continue;
            };
            let name = ["localIdentifier", "name"]
                .iter()
                .find_map(|key| def.get(key).and_then(Json::as_str))
                .unwrap_or_default()
                .to_owned();
            // `infoDefs` has three kinds.
            let kind = match def.get("type").and_then(Json::as_str) {
                Some("ContextInfoDef") => CarrierKind::ContextType,
                Some("ConversionInfoDef") => CarrierKind::Conversion,
                _ => kind,
            };
            let carrier = Carrier { kind, name };
            let extent = text
                .span(locator)
                .map(|(start, end)| (text.lead(start), end));
            if extent.is_none() {
                checker.problem(&carrier, format!("cannot place locator {locator}"));
            }
            checker.collect_nodes(def, carriers.len());
            carriers.push((carrier, def, extent));
        }
    }
    let mut narrated = HashSet::new();
    for (index, (carrier, node, extent)) in carriers.iter().enumerate() {
        if checker.carrier(carrier, node, *extent) {
            narrated.insert(index);
        }
    }
    checker.finish(&carriers, &narrated);
    checker.problems
}

/// Every `localId` in `library`, narrative aside.
fn local_ids(library: &Json) -> HashSet<String> {
    let mut ids = HashSet::new();
    let mut stack = vec![library];
    while let Some(value) = stack.pop() {
        match value {
            Json::Array(items) => stack.extend(items),
            Json::Object(fields) => {
                for (key, field) in fields {
                    match key.as_str() {
                        "annotation" => {}
                        "localId" => {
                            if let Some(id) = field.as_str() {
                                ids.insert(id.to_owned());
                            }
                        }
                        _ => stack.push(field),
                    }
                }
            }
            _ => {}
        }
    }
    ids
}

fn array(value: Option<&Json>) -> &[Json] {
    match value {
        Some(Json::Array(items)) => items,
        _ => &[],
    }
}

/// A carrier, its ELM node, and its narrative extent, when its locator could be placed.
type Placed<'j> = (Carrier, &'j Json, Option<(usize, usize)>);

/// A node with a source span.
struct Node {
    locator: String,
    /// Its span, when its locator could be placed.
    span: Option<(usize, usize)>,
    /// The carrier it is in, by index.
    carrier: usize,
}

struct Checker<'a> {
    text: &'a Text<'a>,
    /// Every `localId` in the Library.
    ids: HashSet<String>,
    /// Every node with a source span, by `localId`.
    nodes: HashMap<String, Node>,
    /// How many chunks name each `localId`.
    counts: HashMap<String, usize>,
    problems: Vec<Problem>,
}

/// An open chunk while walking a narrative.
struct Frame<'j> {
    items: &'j [Json],
    next: usize,
    start: usize,
    r: Option<&'j str>,
}

impl Checker<'_> {
    fn problem(&mut self, carrier: &Carrier, message: String) {
        self.problems.push(Problem {
            carrier: Some(carrier.clone()),
            message,
        });
    }

    /// Records every node with a source span under `def`, the carrier at `carrier`.
    fn collect_nodes(&mut self, def: &Json, carrier: usize) {
        let mut stack = vec![def];
        while let Some(value) = stack.pop() {
            match value {
                Json::Array(items) => stack.extend(items),
                Json::Object(fields) => {
                    let id = value.get("localId").and_then(Json::as_str);
                    let locator = value.get("locator").and_then(Json::as_str);
                    if let (Some(id), Some(locator)) = (id, locator) {
                        self.nodes.insert(
                            id.to_owned(),
                            Node {
                                locator: locator.to_owned(),
                                span: self.text.span(locator),
                                carrier,
                            },
                        );
                    }
                    stack.extend(
                        fields
                            .iter()
                            .filter(|(key, _)| key != "annotation")
                            .map(|(_, field)| field),
                    );
                }
                _ => {}
            }
        }
    }

    /// Checks one carrier's annotation and narrative over `extent`. `false` when it has none.
    fn carrier(&mut self, carrier: &Carrier, node: &Json, extent: Option<(usize, usize)>) -> bool {
        let entries = array(node.get("annotation"));
        let annotations: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.get("type").and_then(Json::as_str) == Some("Annotation"))
            .map(|(index, _)| index)
            .collect();
        let Some(narrative) = annotations
            .iter()
            .find_map(|&index| entries[index].get("s"))
        else {
            self.problem(carrier, "has no narrative".to_owned());
            return false;
        };
        if annotations.len() > 1 {
            self.problem(
                carrier,
                format!("has {} Annotations; expected one", annotations.len()),
            );
        }
        if annotations.first() != Some(&0) {
            self.problem(
                carrier,
                "its Annotation is not first in `annotation`".to_owned(),
            );
        }
        if annotations
            .first()
            .and_then(|&index| entries[index].get("t"))
            .is_none_or(|t| !matches!(t, Json::Array(_)))
        {
            self.problem(carrier, "its Annotation has no `t` list".to_owned());
        }
        if !matches!(narrative, Json::Object(_)) {
            self.problem(carrier, "`s` is not a single Narrative object".to_owned());
            return true;
        }
        if let Some(extent) = extent {
            self.walk(carrier, narrative, extent);
        }
        true
    }

    /// Walks one narrative, matching its text against the source from the start of `extent`.
    fn walk(&mut self, carrier: &Carrier, narrative: &Json, (start, end): (usize, usize)) {
        let source = self.text.source;
        let mut cursor = start;
        let mut stack: Vec<Frame<'_>> = Vec::new();
        self.open(carrier, narrative, cursor, &mut stack);
        while let Some(frame) = stack.last_mut() {
            let Some(item) = frame.items.get(frame.next) else {
                let Some(frame) = stack.pop() else { break };
                self.close(carrier, &frame, cursor);
                continue;
            };
            let after_text =
                frame.next > 0 && matches!(frame.items[frame.next - 1], Json::String(_));
            frame.next += 1;
            match item {
                Json::String(run) => {
                    if run.is_empty() {
                        self.problem(
                            carrier,
                            format!("an empty chunk at {}", self.text.at(cursor)),
                        );
                    } else if after_text {
                        self.problem(
                            carrier,
                            format!("two adjacent text runs at {}", self.text.at(cursor)),
                        );
                    }
                    let rest = source.get(cursor..).unwrap_or_default();
                    if !rest.starts_with(run.as_str()) {
                        self.problem(
                            carrier,
                            format!(
                                "the narrative does not join back into the source at {}: \
                                 expected {:?}, found {:?}",
                                self.text.at(cursor),
                                prefix(rest, 40),
                                prefix(run, 40),
                            ),
                        );
                        return;
                    }
                    cursor += run.len();
                }
                Json::Object(_) => self.open(carrier, item, cursor, &mut stack),
                _ => self.problem(
                    carrier,
                    "a chunk holds something other than text or chunks".to_owned(),
                ),
            }
        }
        if cursor != end {
            self.problem(
                carrier,
                format!(
                    "the narrative does not join back into the source: it ends at {}, but the \
                     declaration ends at {}",
                    self.text.at(cursor),
                    self.text.at(end),
                ),
            );
        }
    }

    fn open<'j>(
        &mut self,
        carrier: &Carrier,
        chunk: &'j Json,
        at: usize,
        stack: &mut Vec<Frame<'j>>,
    ) {
        let items = array(chunk.get("value").or_else(|| chunk.get("s")));
        let r = chunk.get("r").and_then(Json::as_str);
        if let Some(r) = r {
            *self.counts.entry(r.to_owned()).or_default() += 1;
            if !self.ids.contains(r) {
                self.problem(
                    carrier,
                    format!("`r` {r:?} names no `localId` in the Library"),
                );
            } else if let Some(node) = self.nodes.get(r)
                && let Some((start, _)) = node.span
                && start != at
            {
                let message = format!(
                    "the chunk for node {r} is out of place: it starts at {}, but the node at {}",
                    self.text.at(at),
                    node.locator,
                );
                self.problem(carrier, message);
            }
        }
        stack.push(Frame {
            items,
            next: 0,
            start: at,
            r,
        });
    }

    fn close(&mut self, carrier: &Carrier, frame: &Frame<'_>, at: usize) {
        if at == frame.start {
            self.problem(carrier, format!("an empty chunk at {}", self.text.at(at)));
            return;
        }
        if let Some(r) = frame.r
            && let Some(node) = self.nodes.get(r)
            && let Some((start, end)) = node.span
            && start == frame.start
            && end != at
        {
            let message = format!(
                "the chunk for node {r} ends at {}, but the node at {}",
                self.text.at(at),
                node.locator,
            );
            self.problem(carrier, message);
        }
    }

    /// Checks that every node with a source span appears exactly once. A carrier with no
    /// narrative is already reported, so its nodes are not.
    fn finish(&mut self, carriers: &[Placed<'_>], narrated: &HashSet<usize>) {
        let mut nodes: Vec<(&String, &Node)> = self.nodes.iter().collect();
        nodes.sort_by_key(|(id, _)| id.parse::<u64>().unwrap_or(u64::MAX));
        let mut problems = Vec::new();
        for (id, node) in nodes {
            let count = self.counts.get(id).copied().unwrap_or_default();
            let message = match count {
                1 => continue,
                0 if !narrated.contains(&node.carrier) => continue,
                0 => format!("node {id} at {} has no chunk", node.locator),
                n => format!("node {id} at {} appears in {n} chunks", node.locator),
            };
            problems.push(Problem {
                carrier: carriers
                    .get(node.carrier)
                    .map(|(carrier, ..)| carrier.clone()),
                message,
            });
        }
        self.problems.extend(problems);
    }
}

fn prefix(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(at, _)| &text[..at])
}

/// A token of the checker's own scan of the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Space,
    Comment,
    /// A string or a quoted identifier.
    Quoted,
    /// Any other run of characters.
    Word,
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

impl Token {
    fn trivia(self) -> bool {
        matches!(self.kind, Kind::Space | Kind::Comment)
    }
}

/// The source, with its lines and tokens.
struct Text<'a> {
    source: &'a str,
    /// The byte offset each line starts at, as the translator counts lines.
    lines: Vec<usize>,
    tokens: Vec<Token>,
}

impl<'a> Text<'a> {
    fn new(source: &'a str) -> Self {
        let first = if source.starts_with('\u{feff}') { 3 } else { 0 };
        let lines = std::iter::once(first)
            .chain(source.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self {
            source,
            lines,
            tokens: scan(source),
        }
    }

    /// 1-based line and 0-based column, in characters, of `offset`.
    fn position(&self, offset: usize) -> (usize, usize) {
        let line = self.lines.partition_point(|&start| start <= offset).max(1);
        let start = self.lines[line - 1].min(offset);
        let column = self
            .source
            .get(start..offset)
            .map_or(0, |s| s.chars().count());
        (line, column)
    }

    /// `offset` as `line:column`, for messages.
    fn at(&self, offset: usize) -> String {
        let (line, column) = self.position(offset);
        format!("{line}:{}", column + 1)
    }

    /// The byte offset of a 1-based line and column.
    fn offset(&self, line: usize, column: usize) -> Option<usize> {
        let start = *self.lines.get(line.checked_sub(1)?)?;
        let rest = self.source.get(start..)?;
        let skip = column.checked_sub(1)?;
        match rest.char_indices().nth(skip) {
            Some((at, _)) => Some(start + at),
            None => (rest.chars().count() == skip).then_some(self.source.len()),
        }
    }

    /// The byte span of a node with `locator`, read in the translator's convention: the end is
    /// the line its last token starts on and that token's start column plus its length in UTF-16
    /// code units.
    fn span(&self, locator: &str) -> Option<(usize, usize)> {
        let (start, end) = locator.split_once('-').unwrap_or((locator, locator));
        let parse = |at: &str| -> Option<(usize, usize)> {
            let (line, column) = at.split_once(':')?;
            Some((line.parse().ok()?, column.parse().ok()?))
        };
        let (start_line, start_column) = parse(start)?;
        let (end_line, end_column) = parse(end)?;
        let start = self.offset(start_line, start_column)?;
        let first = self.tokens.partition_point(|token| token.end <= start);
        for token in &self.tokens[first..] {
            if token.trivia() {
                continue;
            }
            let from = token.start.max(start);
            let (line, column) = self.position(from);
            if line > end_line {
                return None;
            }
            if line < end_line {
                continue;
            }
            let text = self.source.get(from..token.end)?;
            let wanted = end_column.checked_sub(column)?;
            match token.kind {
                Kind::Quoted if text.encode_utf16().count() == wanted => {
                    return Some((start, token.end));
                }
                Kind::Word => {
                    let mut units = 0;
                    for (at, c) in text.char_indices() {
                        units += c.len_utf16();
                        if units == wanted {
                            return Some((start, from + at + c.len_utf8()));
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Where the narrative of a declaration starting at `start` starts: at the first comment
    /// between it and the code before it, or at `start` when there is none.
    fn lead(&self, start: usize) -> usize {
        let index = self.tokens.partition_point(|token| token.start < start);
        let mut first = index;
        while first > 0 && self.tokens[first - 1].trivia() {
            first -= 1;
        }
        self.tokens[first..index]
            .iter()
            .find(|token| token.kind == Kind::Comment)
            .map_or(start, |token| token.start)
    }

    /// The narrative extent of the library header: from its header comment to the end of its
    /// version, or of its name when it has none.
    fn header_extent(&self, library: &Json) -> Option<(usize, usize)> {
        let mut code = self.tokens.iter().filter(|token| !token.trivia());
        let keyword = code.next()?;
        if self.source.get(keyword.start..keyword.end) != Some("library") {
            return None;
        }
        let has_version = library
            .get("identifier")
            .and_then(|identifier| identifier.get("version"))
            .is_some();
        let last = if has_version {
            code.find(|token| {
                token.kind == Kind::Quoted && self.source[token.start..].starts_with('\'')
            })?
        } else {
            code.next()?
        };
        Some((self.lead(keyword.start), last.end))
    }
}

/// Splits `source` into whitespace, comments, quoted text, and other runs of characters.
fn scan(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    let is_space = |c: char| c.is_whitespace() || c == '\u{feff}';
    while let Some(c) = source.get(at..).and_then(|rest| rest.chars().next()) {
        let start = at;
        let rest = &source[at..];
        let kind = if is_space(c) {
            at += rest.find(|c: char| !is_space(c)).unwrap_or(rest.len());
            Kind::Space
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
            Kind::Comment
        } else if rest.starts_with("/*") {
            at += rest
                .strip_prefix("/*")
                .and_then(|body| body.find("*/"))
                .map_or(rest.len(), |end| end + 4);
            Kind::Comment
        } else if matches!(c, '\'' | '"' | '`') {
            let quote = bytes[at];
            at += 1;
            while at < bytes.len() && bytes[at] != quote {
                at += if bytes[at] == b'\\' { 2 } else { 1 };
            }
            at = (at + 1).min(bytes.len());
            Kind::Quoted
        } else {
            at += rest
                .char_indices()
                .find(|&(index, c)| {
                    index > 0
                        && (is_space(c)
                            || matches!(c, '\'' | '"' | '`')
                            || rest[index..].starts_with("//")
                            || rest[index..].starts_with("/*"))
                })
                .map_or(rest.len(), |(index, _)| index);
            Kind::Word
        };
        // A backslash at the very end can step past it.
        at = at.min(bytes.len());
        while !source.is_char_boundary(at) {
            at += 1;
        }
        tokens.push(Token {
            kind,
            start,
            end: at,
        });
    }
    tokens
}

#[cfg(test)]
mod tests {
    use elmforge::{
        Cache, LibraryRequest, ModelInfoRequest, Options, Resolver, Source, compile, to_json,
    };

    use super::{Problem, Text, check};
    use crate::json::{self, Json};

    struct LibResolver;

    impl Resolver for LibResolver {
        fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
            (request.name == "R").then(|| Source::new("R.xml", RETRIEVABLE))
        }

        fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
            (request.name == "Lib").then(|| Source::new("Lib.cql", "library Lib version '2'"))
        }
    }

    /// A Library whose every declaration has narrative already.
    const HEADERS: &str = "\
/* @author: Me */
library Foo version '1'

// the system model
using System

include Lib version '2' called L
";

    fn compiled(options: Options, text: &str) -> Json {
        let compilation = compile(
            &Source::new("Foo.cql", text),
            &LibResolver,
            &Cache::new(options),
        );
        assert!(
            compilation.diagnostics.is_empty(),
            "{:?}",
            compilation.diagnostics
        );
        json::parse(&to_json(compilation.elm.as_ref().unwrap())).unwrap()
    }

    fn messages(problems: &[Problem]) -> Vec<String> {
        problems.iter().map(ToString::to_string).collect()
    }

    /// The problems once `change` has broken the narrative of [`HEADERS`].
    fn broken(change: impl FnOnce(&mut Json)) -> Vec<String> {
        let mut document = compiled(Options::default(), HEADERS);
        assert_eq!(messages(&check(HEADERS, &document)), Vec::<String>::new());
        change(&mut document);
        messages(&check(HEADERS, &document))
    }

    fn list(value: &mut Json) -> Option<&mut Vec<Json>> {
        match value {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    fn fields(value: &mut Json) -> Option<&mut Vec<(String, Json)>> {
        match value {
            Json::Object(fields) => Some(fields),
            _ => None,
        }
    }

    fn def<'a>(document: &'a mut Json, section: &str) -> &'a mut Json {
        let library = document.get_mut("library").unwrap();
        &mut library
            .get_mut(section)
            .and_then(|section| section.get_mut("def"))
            .and_then(list)
            .unwrap()[0]
    }

    fn annotations(node: &mut Json) -> &mut Vec<Json> {
        node.get_mut("annotation").and_then(list).unwrap()
    }

    /// The narrative of a carrier.
    fn narrative(node: &mut Json) -> &mut Json {
        annotations(node)[0].get_mut("s").unwrap()
    }

    fn items(chunk: &mut Json) -> &mut Vec<Json> {
        chunk.get_mut("value").and_then(list).unwrap()
    }

    fn string(text: &str) -> Json {
        Json::String(text.to_owned())
    }

    fn assert_one(problems: &[String], expected: &str) {
        assert!(
            problems.iter().any(|problem| problem.contains(expected)),
            "expected {expected:?} in {problems:#?}"
        );
    }

    #[test]
    fn header_using_and_include_narrative_keeps_the_contract() {
        let document = compiled(Options::default(), HEADERS);
        assert_eq!(check(HEADERS, &document), []);
    }

    #[test]
    fn declared_type_narrative_keeps_the_contract() {
        let text = "library Foo\n// a dose\ndefine type Dose extends Base { a List<Integer>, b Code }\n\
                    define type Base label \"The Base\" identifier 'urn:base'\ndefine X: Dose { a: { 1 } }\n\
                    define type Given { who Dose, code Code } retrievable primary code path code\n  \
                    related to Doses by { who, code }\n\
                    // one dose\ndefine context Doses of type Dose with key { a, b }\n";
        let mut options = Options::default();
        options.language_version = elmforge::LanguageVersion::V2_0;
        let mut document = compiled(options, text);
        assert_eq!(check(text, &document), []);
        let infos = document.get_mut("library").unwrap().get_mut("infoDefs");
        let defs = infos.unwrap().get_mut("def").and_then(list).unwrap();
        items(narrative(defs.last_mut().unwrap())).pop();
        let problems = check(text, &document);
        let shown = problems.iter().map(ToString::to_string);
        assert_one(&shown.collect::<Vec<_>>(), "define context \"Doses\"");
    }

    #[test]
    fn text_that_does_not_join_back_fails() {
        let problems = broken(|document| {
            let include = narrative(def(document, "includes"));
            items(include)[0] = string("include Lib version '3' called L");
        });
        assert_one(
            &problems,
            "include \"L\": the narrative does not join back into the source at 7:1",
        );
        let problems = broken(|document| {
            items(narrative(def(document, "includes"))).pop();
        });
        assert_one(
            &problems,
            "it ends at 7:1, but the declaration ends at 7:33",
        );
    }

    #[test]
    fn a_dangling_r_fails() {
        let problems = broken(|document| {
            *narrative(def(document, "includes")).get_mut("r").unwrap() = string("99");
        });
        assert_one(&problems, r#"`r` "99" names no `localId` in the Library"#);
    }

    #[test]
    fn a_node_missing_or_repeated_fails() {
        let problems = broken(|document| {
            fields(narrative(def(document, "includes")))
                .unwrap()
                .retain(|(key, _)| key != "r");
        });
        assert_one(&problems, "include \"L\": node 2 at 7:1-7:32 has no chunk");
        let problems = broken(|document| {
            let using = &mut items(narrative(def(document, "usings")))[1];
            *using.get_mut("r").unwrap() = string("2");
        });
        assert_one(&problems, "node 2 at 7:1-7:32 appears in 2 chunks");
        assert_one(
            &problems,
            "using \"System\": node 1 at 5:1-5:12 has no chunk",
        );
    }

    #[test]
    fn chunks_out_of_order_fail() {
        let problems = broken(|document| {
            items(narrative(def(document, "usings"))).reverse();
        });
        assert_one(
            &problems,
            "using \"System\": the chunk for node 1 is out of place: it starts at 4:1, but the \
             node at 5:1-5:12",
        );
    }

    #[test]
    fn an_empty_chunk_fails() {
        let problems = broken(|document| {
            let include = narrative(def(document, "includes"));
            items(include).push(Json::Object(vec![(
                "value".to_owned(),
                Json::Array(vec![]),
            )]));
        });
        assert_one(&problems, "include \"L\": an empty chunk at 7:33");
        let problems = broken(|document| {
            items(narrative(def(document, "includes"))).push(string(""));
        });
        assert_one(&problems, "an empty chunk");
        let problems = broken(|document| {
            let include = items(narrative(def(document, "includes")));
            include[0] = string("include Lib ");
            include.push(string("version '2' called L"));
        });
        assert_one(&problems, "two adjacent text runs at 7:13");
    }

    #[test]
    fn a_misplaced_annotation_fails() {
        let info = || Json::Object(vec![("type".to_owned(), string("CqlToElmInfo"))]);
        let problems = broken(|document| {
            annotations(document.get_mut("library").unwrap()).insert(0, info());
        });
        assert_one(
            &problems,
            "the library header: its Annotation is not first in `annotation`",
        );
        let problems = broken(|document| {
            let entries = annotations(def(document, "usings"));
            let copy = entries[0].clone();
            entries.push(copy);
        });
        assert_one(
            &problems,
            "using \"System\": has 2 Annotations; expected one",
        );
        let problems = broken(|document| {
            let s = narrative(def(document, "includes"));
            *s = Json::Array(vec![s.clone()]);
        });
        assert_one(&problems, "`s` is not a single Narrative object");
        let problems = broken(|document| {
            fields(&mut annotations(def(document, "includes"))[0])
                .unwrap()
                .retain(|(key, _)| key != "t");
        });
        assert_one(&problems, "its Annotation has no `t` list");
        let problems = broken(|document| annotations(def(document, "includes")).clear());
        assert_one(&problems, "include \"L\": has no narrative");
    }

    /// A Library with every kind of declaration.
    const DECLARATIONS: &str = "\
library Foo version '1'
using System
codesystem \"LOINC\": 'http://loinc.org'
// a value set
valueset \"VS\": 'http://example.org/vs' codesystems { \"LOINC\" }
code \"C\": '1234-5' from \"LOINC\" display 'c'
concept \"K\": { \"C\" } display 'k'
/* a parameter */
parameter P Interval<Integer> default Interval[1, 2]
context Unfiltered
// X is
//   one
define X:
  1 + 2
define function F(a Integer, b List<String>) returns Integer:
  a + 1
";

    #[test]
    fn every_declaration_keeps_the_contract() {
        let document = compiled(Options::default(), DECLARATIONS);
        assert_eq!(check(DECLARATIONS, &document), []);
    }

    /// A Model Info with a retrievable class `E`, coded by `code`, with a `period`.
    const RETRIEVABLE: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
        xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"R\" version=\"1\" \
        url=\"urn:R\"><typeInfo xsi:type=\"ClassInfo\" name=\"E\" retrievable=\"true\" \
        primaryCodePath=\"code\"><element name=\"code\" elementType=\"System.Code\"/>\
        <element name=\"status\" elementType=\"System.String\"/><element name=\"period\">\
        <elementTypeSpecifier xsi:type=\"IntervalTypeSpecifier\" pointType=\"System.DateTime\"/>\
        </element></typeInfo></modelInfo>";

    /// The expression forms most likely to break narrative: queries, retrieves, timing phrases,
    /// selectors, conversions, desugared phrases, and fluent calls.
    const EXPRESSIONS: &str = "\
library N
using R
codesystem \"S\": 'urn:s'
valueset \"V\": 'urn:v'
code \"C\": '1' from \"S\"
context Unfiltered
define Retrieves: [E: \"V\"] union [E: code ~ \"C\"]
define Sources: from [E] A, [E] B
define Lets: [E] A let s: A.status return s
define Related: [E] A with [E] B such that A.status = B.status
  without [E: \"V\"] C such that true
  where A.status = 'x' return distinct A.status
define Sorted: ({ 3, 1 }) Y sort desc
define SortedBy: ({ Tuple { a: 1 } }) Y sort by a + 1 asc
define Aggregated: ({ 1, 2 }) Y aggregate R starting 0: R + Y
define Timing: [E] A where A.period starts 3 days or less before day of end of A.period
define Within: 3 within 2 of 4
define Overlaps: [E] A where A.period overlaps after Interval[@2020-01-01, @2021-01-01]
define Selectors: { Interval[1, 2), Interval(1.0, 3] }
define Between: (2 + 1) between 1 and 3
define NotEqual: 1 != 2
define Ratio: 1 'mg' : 2 'mg'
define Method: { 1, 2 }.where($this > 1)
define fluent function F(x Integer) returns Integer: x + 1
define function G(y Tuple { a Integer }): y.a
define Fluent: 4.F()
";

    #[test]
    fn expression_narrative_keeps_the_contract() {
        let document = compiled(Options::default(), EXPRESSIONS);
        assert_eq!(check(EXPRESSIONS, &document), []);
    }

    #[test]
    fn a_declaration_without_narrative_fails() {
        let mut document = compiled(Options::default(), DECLARATIONS);
        annotations(def(&mut document, "statements")).clear();
        assert_eq!(
            messages(&check(DECLARATIONS, &document)),
            ["define \"X\": has no narrative"]
        );
    }

    #[test]
    fn without_local_ids_narrative_still_joins_back() {
        let mut options = Options::default();
        options.local_ids = false;
        let document = compiled(options, HEADERS);
        assert!(!json_text(&document).contains(r#""r":"#));
        assert_eq!(check(HEADERS, &document), []);
    }

    fn json_text(document: &Json) -> String {
        document.render(usize::MAX)
    }

    #[test]
    fn locators_end_at_the_utf16_length_of_their_last_token() {
        let text = Text::new("define X: '😀'\ndefine Y: \"a\nb\" + 1");
        assert_eq!(text.span("1:1-1:14"), Some((0, 16)));
        assert_eq!(text.span("1:11-1:14"), Some((10, 16)));
        // A token over two lines ends on the line it starts on.
        assert_eq!(text.span("2:11-2:15"), Some((27, 32)));
        assert_eq!(text.span("2:11-3:6"), Some((27, 36)));
        assert_eq!(text.span("1:1-1:13"), None);
    }
}
