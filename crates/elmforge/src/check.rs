//! Bind and check: turns the syntax tree into the resolved form that lowering maps onto ELM.
//!
//! For now a Library is only its header, so binding has no names to collect and checking has
//! nothing to type. Everything the tracer cannot compile yet is reported as
//! [`Code::Unsupported`], so a Library is never silently half-compiled.

use crate::diagnostic::{Code, Diagnostic};
use crate::source::SourceId;
use crate::syntax::ast;

/// A checked Library: everything lowering needs, with every decision made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedLibrary {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
}

/// Checks `library`. Returns `None` when it has errors, which are added to `diagnostics`.
pub(crate) fn check(
    library: &ast::Library,
    source: &SourceId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<CheckedLibrary> {
    let errors_before = diagnostics.iter().filter(|d| d.is_error()).count();
    let unsupported = |range: crate::source::TextRange, what: &str| {
        Diagnostic::error(
            Code::Unsupported,
            range.in_source(source),
            format!("Elmforge cannot compile {what} yet"),
        )
    };
    for using in &library.usings {
        diagnostics.push(unsupported(using.range, "`using` declarations"));
    }
    for include in &library.includes {
        diagnostics.push(unsupported(include.range, "`include` declarations"));
    }
    let checked = match &library.header {
        Some(header) if header.name.qualifiers.is_empty() => Some(CheckedLibrary {
            name: header.name.name.value.clone(),
            version: header.version.as_ref().map(|v| v.value.clone()),
        }),
        Some(header) => {
            diagnostics.push(unsupported(
                header.name.range,
                "namespace-qualified Library names",
            ));
            None
        }
        // A header with a syntax error has already been reported.
        None if errors_before > 0 => None,
        None => {
            let start = crate::source::TextRange::default();
            diagnostics.push(unsupported(
                start,
                "a Library without a `library` declaration",
            ));
            None
        }
    };
    let errors_after = diagnostics.iter().filter(|d| d.is_error()).count();
    checked.filter(|_| errors_after == errors_before)
}
