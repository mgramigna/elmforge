use crate::diagnostic::{Code, Diagnostic};
use crate::options::Cache;
use crate::resolver::Resolver;
use crate::source::{Source, Span};
use crate::{bind, check, elm, lower, strip, syntax};

/// The result of compiling one Library.
#[derive(Debug, Clone, PartialEq)]
pub struct Compilation {
    /// The ELM Library, present exactly when no Diagnostic is an error.
    pub elm: Option<elm::Library>,
    /// Every error and warning, in source order.
    pub diagnostics: Vec<Diagnostic>,
}

impl Compilation {
    /// Whether any Diagnostic is an error, so that no ELM was produced.
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// Compiles one root Library to ELM.
///
/// Runs parse, bind, and check, then, only when there are no errors, lower and strip. The
/// `resolver` supplies any Model Infos and included Libraries, and `cache` holds what can be
/// shared with other compiles under the same options. Invalid CQL is reported as Diagnostics,
/// never as a panic. Call [`to_json`](crate::to_json) to serialize the result.
pub fn compile(source: &Source, resolver: &dyn Resolver, cache: &Cache) -> Compilation {
    // Nothing in the tracer needs an included Library or a Model Info other than System.
    let _ = resolver;
    let mut diagnostics = Vec::new();
    if u32::try_from(source.text.len()).is_err() {
        let end = Span {
            source: source.id.clone(),
            start: 0,
            end: 0,
        };
        diagnostics.push(Diagnostic::error(
            Code::SourceTooLarge,
            end,
            "a Library source must be smaller than 4 GiB",
        ));
        return Compilation {
            elm: None,
            diagnostics,
        };
    }

    let options = cache.options();
    let parsed = syntax::parse(&source.text, &source.id, options.language_version);
    diagnostics.extend(parsed.diagnostics);
    let bound = bind::bind(&parsed.library, &source.id, &mut diagnostics);
    let checked = check::check(&parsed.library, &bound, &source.id, &mut diagnostics);

    let elm = match checked {
        Some(checked) if !diagnostics.iter().any(Diagnostic::is_error) => {
            let locator = syntax::Locator::new(&source.text, &parsed.tokens);
            match lower::lower(&checked, &locator, &source.id) {
                Ok(mut library) => match strip::strip(&mut library, options) {
                    Ok(()) => Some(library),
                    Err(kind) => {
                        diagnostics.push(Diagnostic::error(
                            Code::Internal,
                            Span {
                                source: source.id.clone(),
                                start: 0,
                                end: 0,
                            },
                            format!("the strip pass does not know {kind}; please report this"),
                        ));
                        None
                    }
                },
                Err(internal) => {
                    diagnostics.push(*internal);
                    None
                }
            }
        }
        _ => None,
    };
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    Compilation { elm, diagnostics }
}
