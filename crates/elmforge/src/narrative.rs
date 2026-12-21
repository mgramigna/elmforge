//! Source narrative (`Annotation.s`, ADR 0004): each carrier declaration's source text, split
//! into chunks at the spans lowering recorded, each chunk naming the `localId` of the node it
//! renders.
//!
//! Narrative runs from a declaration's header comment to its last token, and holds only the
//! spans of nodes lowered from that declaration. Spans nest by source containment. Spans that
//! share a range nest outermost first, by their depth in the ELM, as an implicit conversion does
//! around the node it converts. A span that partly overlaps an earlier one keeps its text in the
//! enclosing chunk and gets no chunk of its own, so building narrative never fails.

use std::cmp::Reverse;
use std::collections::HashMap;

use elmforge_elm::{
    Annotation, AnyExpressionDef, AnyInfoDef, CqlToElmBase, Library, Narrative, NarrativeContent,
};

use crate::source::TextRange;

/// The source span of a node lowering numbered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpanRecord {
    pub(crate) range: TextRange,
    pub(crate) local_id: String,
    /// The node's depth in its declaration's ELM, which orders spans that share a range.
    pub(crate) depth: u32,
}

/// A declaration lowering numbered from source, which carries narrative, with the spans of the
/// nodes lowered from it, its own first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub(crate) local_id: String,
    pub(crate) range: TextRange,
    pub(crate) spans: Vec<SpanRecord>,
}

/// What narrative is built from: the source, the declarations lowering recorded, and where each
/// declaration's header comment starts.
pub(crate) struct Sources<'a> {
    pub(crate) text: &'a str,
    /// Each declaration's range and spans, by its `localId`; its spans by start, longest first,
    /// then outermost first.
    declarations: HashMap<String, (TextRange, Vec<SpanRecord>)>,
    /// Where a declaration's narrative starts, by where the declaration starts, when it has a
    /// header comment.
    header_comments: &'a HashMap<u32, u32>,
    /// Whether chunks keep their `r`; off when `localId`s are.
    keep_ids: bool,
}

impl<'a> Sources<'a> {
    pub(crate) fn new(
        text: &'a str,
        declarations: Vec<Declaration>,
        header_comments: &'a HashMap<u32, u32>,
        keep_ids: bool,
    ) -> Self {
        let declarations = declarations
            .into_iter()
            .map(|mut declaration| {
                sort(&mut declaration.spans);
                (declaration.local_id, (declaration.range, declaration.spans))
            })
            .collect();
        Self {
            text,
            declarations,
            header_comments,
            keep_ids,
        }
    }

    /// Adds narrative to every carrier in `library` that has source text: the header (at
    /// `header`) and every declaration lowering numbered from source.
    pub(crate) fn attach(&self, library: &mut Library, header: TextRange) {
        self.annotate(&mut library.annotation, header, &[]);
        macro_rules! section {
            ($section:ident) => {
                for def in library
                    .$section
                    .iter_mut()
                    .flat_map(|section| &mut section.def)
                {
                    self.annotate_declaration(def.local_id.as_deref(), &mut def.annotation);
                }
            };
        }
        section!(directives);
        section!(usings);
        section!(includes);
        section!(parameters);
        section!(code_systems);
        section!(value_sets);
        section!(codes);
        section!(concepts);
        section!(contexts);
        for def in library.info_defs.iter_mut().flat_map(|defs| &mut defs.def) {
            let (local_id, annotation) = match def {
                AnyInfoDef::ClassInfoDef(def) => (&def.local_id, &mut def.annotation),
                AnyInfoDef::ContextInfoDef(def) => (&def.local_id, &mut def.annotation),
                AnyInfoDef::ConversionInfoDef(def) => (&def.local_id, &mut def.annotation),
                _ => continue,
            };
            self.annotate_declaration(local_id.as_deref(), annotation);
        }
        for statement in library
            .statements
            .iter_mut()
            .flat_map(|statements| &mut statements.def)
        {
            let (local_id, annotation) = match statement {
                AnyExpressionDef::ExpressionDef(def) => (&def.local_id, &mut def.annotation),
                AnyExpressionDef::FunctionDef(def) => (&def.local_id, &mut def.annotation),
            };
            self.annotate_declaration(local_id.as_deref(), annotation);
        }
    }

    /// Narrates the declaration numbered `local_id`, if lowering numbered it from source.
    fn annotate_declaration(&self, local_id: Option<&str>, annotation: &mut Vec<CqlToElmBase>) {
        if let Some((range, spans)) = local_id.and_then(|id| self.declarations.get(id))
            && range.end > range.start
        {
            self.annotate(annotation, *range, spans);
        }
    }

    /// Puts the narrative of the declaration at `range`, with `spans`, in the one `Annotation`
    /// of `annotation`, first, next to any tags.
    fn annotate(&self, annotation: &mut Vec<CqlToElmBase>, range: TextRange, spans: &[SpanRecord]) {
        let start = self
            .header_comments
            .get(&range.start)
            .copied()
            .unwrap_or(range.start);
        let narrative = self.build(TextRange::new(start, range.end), spans);
        match annotation.first_mut() {
            Some(CqlToElmBase::Annotation(first)) => first.s = Some(narrative),
            _ => annotation.insert(
                0,
                CqlToElmBase::Annotation(Annotation {
                    t: Vec::new(),
                    s: Some(narrative),
                    locator: None,
                }),
            ),
        }
    }

    /// The narrative of the source in `extent`, chunked at `spans`, sorted as [`sort`] leaves
    /// them.
    fn build(&self, extent: TextRange, spans: &[SpanRecord]) -> Narrative {
        let first = spans.partition_point(|span| span.range.start < extent.start);
        let mut builder = Builder {
            text: self.text,
            cursor: extent.start,
            open: vec![(extent.end, Narrative::default())],
        };
        for span in spans[first..]
            .iter()
            .take_while(|span| span.range.start < extent.end)
        {
            if span.range.end <= span.range.start || span.range.end > extent.end {
                continue;
            }
            builder.open(span.range, self.keep_ids.then(|| span.local_id.clone()));
        }
        let mut narrative = builder.finish();
        // A chunk that is all of the extent is the narrative itself.
        if let [NarrativeContent::Span(only)] = narrative.content.as_mut_slice() {
            narrative = std::mem::take(only);
        }
        narrative
    }
}

/// Sorts spans for nesting: by start, longest first, then outermost first, each `localId` once.
fn sort(spans: &mut Vec<SpanRecord>) {
    spans.sort_by_cached_key(|span| {
        (
            span.range.start,
            Reverse(span.range.end),
            span.depth,
            span.local_id.parse::<u64>().unwrap_or(u64::MAX),
        )
    });
    spans.dedup_by(|a, b| a.local_id == b.local_id);
}

/// Builds one narrative from spans fed in source order.
struct Builder<'a> {
    text: &'a str,
    /// Where the text not yet in a chunk starts.
    cursor: u32,
    /// The chunks still open, outermost first, each with where it ends.
    open: Vec<(u32, Narrative)>,
}

impl Builder<'_> {
    /// Opens a chunk for `range`, unless it partly overlaps a chunk still open.
    fn open(&mut self, range: TextRange, r: Option<String>) {
        while self.open.len() > 1 && self.open.last().is_some_and(|(end, _)| *end <= range.start) {
            self.close();
        }
        if self.open.last().is_some_and(|(end, _)| range.end > *end) {
            return;
        }
        self.text_to(range.start);
        self.open.push((
            range.end,
            Narrative {
                r,
                content: Vec::new(),
            },
        ));
    }

    /// Closes the innermost open chunk, with the text up to its end.
    fn close(&mut self) {
        let Some(&(end, _)) = self.open.last() else {
            return;
        };
        self.text_to(end);
        if let Some((_, chunk)) = self.open.pop()
            && let Some((_, parent)) = self.open.last_mut()
        {
            parent.content.push(NarrativeContent::Span(chunk));
        }
    }

    /// Adds the text from the cursor to `end` to the innermost open chunk.
    fn text_to(&mut self, end: u32) {
        if end <= self.cursor {
            return;
        }
        let text = self
            .text
            .get(self.cursor as usize..end as usize)
            .unwrap_or_default();
        self.cursor = end;
        let Some((_, chunk)) = self.open.last_mut() else {
            return;
        };
        match chunk.content.last_mut() {
            Some(NarrativeContent::Text(run)) => run.push_str(text),
            _ if !text.is_empty() => chunk.content.push(NarrativeContent::Text(text.to_owned())),
            _ => {}
        }
    }

    fn finish(mut self) -> Narrative {
        while self.open.len() > 1 {
            self.close();
        }
        let end = self.open.last().map_or(self.cursor, |(end, _)| *end);
        self.text_to(end);
        self.open.pop().map(|(_, root)| root).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use elmforge_elm::{Narrative, NarrativeContent};

    use super::{Sources, SpanRecord, sort};
    use crate::source::TextRange;

    fn span(start: u32, end: u32, id: &str) -> SpanRecord {
        at_depth(start, end, id, 0)
    }

    fn at_depth(start: u32, end: u32, id: &str, depth: u32) -> SpanRecord {
        SpanRecord {
            range: TextRange::new(start, end),
            local_id: id.to_owned(),
            depth,
        }
    }

    fn json(narrative: &Narrative) -> String {
        serde_json::to_string(narrative).unwrap()
    }

    fn build(text: &str, mut spans: Vec<SpanRecord>, keep_ids: bool) -> Narrative {
        let comments = HashMap::new();
        let end = u32::try_from(text.len()).unwrap();
        sort(&mut spans);
        Sources::new(text, Vec::new(), &comments, keep_ids).build(TextRange::new(0, end), &spans)
    }

    #[test]
    fn nests_spans_with_text_between() {
        // define X: 1 + 2
        let text = "define X: 1 + 2";
        let narrative = build(
            text,
            vec![span(10, 11, "2"), span(0, 15, "0"), span(10, 15, "1")],
            true,
        );
        assert_eq!(
            json(&narrative),
            r#"{"r":"0","value":["define X: ",{"r":"1","value":[{"r":"2","value":["1"]}," + 2"]}]}"#
        );
    }

    #[test]
    fn shared_spans_nest_outermost_first_with_text_innermost() {
        // A conversion numbered after the node it converts still nests outside it.
        let narrative = build(
            "x",
            vec![at_depth(0, 1, "3", 4), at_depth(0, 1, "4", 2)],
            true,
        );
        assert_eq!(
            json(&narrative),
            r#"{"r":"4","s":[{"r":"3","value":["x"]}]}"#
        );
        // At the same depth, they nest in numbering order.
        let narrative = build("x", vec![span(0, 1, "4"), span(0, 1, "3")], true);
        assert_eq!(
            json(&narrative),
            r#"{"r":"3","s":[{"r":"4","value":["x"]}]}"#
        );
    }

    #[test]
    fn a_partly_overlapping_span_keeps_its_text_and_loses_its_chunk() {
        let narrative = build("abcd", vec![span(0, 2, "1"), span(1, 3, "2")], true);
        assert_eq!(
            json(&narrative),
            r#"{"value":[{"r":"1","value":["ab"]},"cd"]}"#
        );
    }

    #[test]
    fn without_ids_chunks_keep_their_text_and_drop_r() {
        let narrative = build("ab", vec![span(0, 1, "1")], false);
        assert_eq!(json(&narrative), r#"{"value":[{"value":["a"]},"b"]}"#);
        let text: Vec<_> = narrative.content.iter().collect();
        assert!(matches!(text[1], NarrativeContent::Text(t) if t == "b"));
    }

    #[test]
    fn empty_and_outside_spans_are_ignored() {
        let narrative = build("ab", vec![span(1, 1, "1"), span(1, 9, "2")], true);
        assert_eq!(json(&narrative), r#"{"value":["ab"]}"#);
    }
}
