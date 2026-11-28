use std::fmt;
use std::ops::Range;
use std::sync::Arc;

/// The host's name for one source, such as a file path or a URL.
///
/// Elmforge never interprets it; it only hands it back in [`Span`]s so the host can tell which
/// source a Diagnostic points into.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(Arc<str>);

impl SourceId {
    /// A source identity with the given name.
    pub fn new(name: impl Into<Arc<str>>) -> Self {
        Self(name.into())
    }

    /// The name the host gave.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Source text together with its identity: CQL for a Library, XML for a Model Info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The host's name for this source.
    pub id: SourceId,
    /// The full text.
    pub text: String,
}

impl Source {
    /// Source text named `id`.
    pub fn new(id: impl Into<Arc<str>>, text: impl Into<String>) -> Self {
        Self {
            id: SourceId::new(id),
            text: text.into(),
        }
    }
}

/// A byte range in one source.
///
/// Offsets are UTF-8 byte offsets into [`Source::text`]. Line and column are left to whoever
/// renders the span.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    /// The source the range is in.
    pub source: SourceId,
    /// The first byte.
    pub start: u32,
    /// One past the last byte. Equal to `start` for a zero-width position.
    pub end: u32,
}

impl Span {
    /// The range as `usize` offsets, for slicing the source text.
    pub fn range(&self) -> Range<usize> {
        // u32 always fits in usize on every target Elmforge builds for (32 and 64 bit).
        self.start as usize..self.end as usize
    }
}

/// A byte range inside the source being compiled, before it is tied to a [`SourceId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct TextRange {
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl TextRange {
    pub(crate) fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    /// The smallest range covering both.
    pub(crate) fn cover(self, other: Self) -> Self {
        Self::new(self.start.min(other.start), self.end.max(other.end))
    }

    pub(crate) fn in_source(self, source: &SourceId) -> Span {
        Span {
            source: source.clone(),
            start: self.start,
            end: self.end,
        }
    }

    pub(crate) fn slice(self, text: &str) -> &str {
        text.get(self.start as usize..self.end as usize)
            .unwrap_or_default()
    }
}
