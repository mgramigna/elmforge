//! Diagnostic output: human-readable snippets or one stable JSON document.

use std::path::PathBuf;

use annotate_snippets::{AnnotationKind, Group, Level, Patch, Renderer, Snippet};
use elmforge::{Diagnostic, Severity, SourceId, Span};
use serde::Serialize;

/// Bumped whenever the JSON shape changes incompatibly.
const JSON_FORMAT: u32 = 1;

/// What happened to one input file.
#[derive(Debug)]
pub(crate) struct Outcome {
    /// The input path as given on the command line.
    pub(crate) input: String,
    /// The compiled Library's name and version, when it compiled.
    pub(crate) library: Option<(String, Option<String>)>,
    /// The ELM JSON file written, if any.
    pub(crate) output: Option<PathBuf>,
    /// The ELM JSON files written for the Libraries it includes.
    pub(crate) included: Vec<PathBuf>,
    /// The compiler's Diagnostics.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// Failures of the CLI itself, such as an unreadable file.
    pub(crate) failures: Vec<Failure>,
}

impl Outcome {
    pub(crate) fn new(input: String) -> Self {
        Self {
            input,
            library: None,
            output: None,
            included: Vec::new(),
            diagnostics: Vec::new(),
            failures: Vec::new(),
        }
    }

    pub(crate) fn failed(&self) -> bool {
        !self.failures.is_empty() || self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// An error from the CLI rather than the compiler; it has no location in any source.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

/// Looks up the text of a source a Diagnostic may point into.
pub(crate) type Texts<'a> = dyn Fn(&SourceId) -> Option<String> + 'a;

/// Renders every Diagnostic and failure as annotated source snippets.
pub(crate) fn human(outcomes: &[Outcome], texts: &Texts<'_>, color: bool) -> String {
    let renderer = if color {
        Renderer::styled()
    } else {
        Renderer::plain()
    };
    let mut out = String::new();
    for outcome in outcomes {
        for failure in &outcome.failures {
            let report = [Group::with_title(
                Level::ERROR
                    .primary_title(failure.message.as_str())
                    .id(failure.code),
            )];
            out.push_str(&renderer.render(&report));
            out.push_str("\n\n");
        }
        for diagnostic in &outcome.diagnostics {
            out.push_str(&renderer.render(&human_report(diagnostic, texts)));
            out.push_str("\n\n");
        }
    }
    out
}

fn human_report<'a>(diagnostic: &'a Diagnostic, texts: &Texts<'_>) -> Vec<Group<'a>> {
    let level = match diagnostic.severity {
        Severity::Error => Level::ERROR,
        Severity::Warning => Level::WARNING,
    };
    let primary = &diagnostic.span;
    let snippet = |span: &Span| {
        let text = texts(&span.source).unwrap_or_default();
        let range = clamp(&text, span);
        (Snippet::source(text).path(span.source.to_string()), range)
    };

    let (mut main, range) = snippet(primary);
    main = main.annotation(AnnotationKind::Primary.span(range));
    let mut others = Vec::new();
    for label in &diagnostic.labels {
        if label.span.source == primary.source {
            let range = clamp(&texts(&label.span.source).unwrap_or_default(), &label.span);
            main = main.annotation(
                AnnotationKind::Context
                    .span(range)
                    .label(label.message.as_str()),
            );
        } else {
            let (other, range) = snippet(&label.span);
            others.push(
                other.annotation(
                    AnnotationKind::Context
                        .span(range)
                        .label(label.message.as_str()),
                ),
            );
        }
    }

    let mut group = level
        .primary_title(diagnostic.message.as_str())
        .id(diagnostic.code.as_str())
        .element(main)
        .elements(others);
    for note in &diagnostic.notes {
        group = group.element(Level::NOTE.message(note.as_str()));
    }
    let mut report = vec![group];
    if !diagnostic.suggestions.is_empty() {
        let mut help = Group::with_title(Level::HELP.secondary_title("try this"));
        for suggestion in &diagnostic.suggestions {
            let span = &suggestion.span;
            let text = texts(&span.source).unwrap_or_default();
            let range = clamp(&text, span);
            help = help.element(
                Snippet::source(text)
                    .path(span.source.to_string())
                    .patch(Patch::new(range, suggestion.replacement.as_str())),
            );
        }
        report.push(help);
    }
    report
}

/// The span's byte range, cut back to fit `text` so a stale span cannot break rendering.
fn clamp(text: &str, span: &Span) -> std::ops::Range<usize> {
    let end = span.range().end.min(text.len());
    span.range().start.min(end)..end
}

/// Writes every outcome as one JSON document with a stable shape.
pub(crate) fn json(outcomes: &[Outcome], texts: &Texts<'_>) -> String {
    let document = JsonDocument {
        format: JSON_FORMAT,
        success: !outcomes.iter().any(Outcome::failed),
        libraries: outcomes
            .iter()
            .map(|outcome| JsonOutcome {
                input: &outcome.input,
                library: outcome.library.as_ref().map(|(name, version)| JsonLibrary {
                    name,
                    version: version.as_deref(),
                }),
                output: outcome
                    .output
                    .as_ref()
                    .map(|path| path.display().to_string()),
                included: outcome
                    .included
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect(),
                success: !outcome.failed(),
                diagnostics: outcome
                    .failures
                    .iter()
                    .map(|failure| JsonDiagnostic {
                        code: failure.code,
                        severity: "error",
                        message: &failure.message,
                        span: None,
                        labels: Vec::new(),
                        notes: Vec::new(),
                        suggestions: Vec::new(),
                    })
                    .chain(
                        outcome
                            .diagnostics
                            .iter()
                            .map(|diagnostic| json_diagnostic(diagnostic, texts)),
                    )
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&document).unwrap_or_default()
}

fn json_diagnostic<'a>(diagnostic: &'a Diagnostic, texts: &Texts<'_>) -> JsonDiagnostic<'a> {
    JsonDiagnostic {
        code: diagnostic.code.as_str(),
        severity: match diagnostic.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        },
        message: &diagnostic.message,
        span: Some(json_span(&diagnostic.span, texts)),
        labels: diagnostic
            .labels
            .iter()
            .map(|label| JsonLabel {
                span: json_span(&label.span, texts),
                message: &label.message,
            })
            .collect(),
        notes: diagnostic.notes.iter().map(String::as_str).collect(),
        suggestions: diagnostic
            .suggestions
            .iter()
            .map(|suggestion| JsonSuggestion {
                span: json_span(&suggestion.span, texts),
                replacement: &suggestion.replacement,
            })
            .collect(),
    }
}

fn json_span<'a>(span: &'a Span, texts: &Texts<'_>) -> JsonSpan<'a> {
    let text = texts(&span.source);
    let position = |offset: u32| text.as_deref().map(|text| line_column(text, offset));
    JsonSpan {
        source: span.source.as_str(),
        start: span.start,
        end: span.end,
        start_position: position(span.start),
        end_position: position(span.end),
    }
}

/// The 1-based line and 1-based column (in Unicode scalar values) of a byte offset.
fn line_column(text: &str, offset: u32) -> JsonPosition {
    let offset = usize::try_from(offset)
        .unwrap_or(usize::MAX)
        .min(text.len());
    let before = text.get(..offset).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    JsonPosition {
        line: before.matches('\n').count() + 1,
        column: before.get(line_start..).unwrap_or_default().chars().count() + 1,
    }
}

#[derive(Serialize)]
struct JsonDocument<'a> {
    format: u32,
    success: bool,
    libraries: Vec<JsonOutcome<'a>>,
}

#[derive(Serialize)]
struct JsonOutcome<'a> {
    input: &'a str,
    library: Option<JsonLibrary<'a>>,
    output: Option<String>,
    /// Left out when empty, which it is unless the ELM of an included Library depends on a
    /// CQL 2.0 directive of one that includes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    included: Vec<String>,
    success: bool,
    diagnostics: Vec<JsonDiagnostic<'a>>,
}

#[derive(Serialize)]
struct JsonLibrary<'a> {
    name: &'a str,
    version: Option<&'a str>,
}

#[derive(Serialize)]
struct JsonDiagnostic<'a> {
    code: &'a str,
    severity: &'a str,
    message: &'a str,
    span: Option<JsonSpan<'a>>,
    labels: Vec<JsonLabel<'a>>,
    notes: Vec<&'a str>,
    suggestions: Vec<JsonSuggestion<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonSpan<'a> {
    source: &'a str,
    start: u32,
    end: u32,
    start_position: Option<JsonPosition>,
    end_position: Option<JsonPosition>,
}

#[derive(Serialize)]
struct JsonPosition {
    line: usize,
    column: usize,
}

#[derive(Serialize)]
struct JsonLabel<'a> {
    span: JsonSpan<'a>,
    message: &'a str,
}

#[derive(Serialize)]
struct JsonSuggestion<'a> {
    span: JsonSpan<'a>,
    replacement: &'a str,
}

#[cfg(test)]
mod tests {
    use super::line_column;

    #[test]
    fn line_column_counts_from_one_in_scalar_values() {
        let text = "ab\ncé\nx";
        let at = |offset| {
            let position = line_column(text, offset);
            (position.line, position.column)
        };
        assert_eq!(at(0), (1, 1));
        assert_eq!(at(3), (2, 1));
        assert_eq!(at(6), (2, 3));
        assert_eq!(at(7), (3, 1));
        assert_eq!(at(99), (3, 2));
    }
}
