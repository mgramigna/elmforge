//! Elmforge's pure compiler core: CQL text in, ELM out.
//!
//! The core has no filesystem or network access and builds for `wasm32-unknown-unknown`; hosts
//! supply sources through a [`Resolver`].
//!
//! ```
//! use elmforge::{Cache, EmptyResolver, Options, Source, compile, to_json};
//!
//! let cache = Cache::new(Options::default());
//! let compilation = compile(&Source::new("Foo.cql", "library Foo version '1'"), &EmptyResolver, &cache);
//! assert!(compilation.diagnostics.is_empty());
//! let json = to_json(&compilation.elm.unwrap());
//! assert!(json.contains(r#""identifier":{"id":"Foo","version":"1"}"#));
//! ```
//!
//! A [`Compilation`] carries ELM only when the Library has no errors. Every pass reports invalid
//! input as a [`Diagnostic`], never as a panic.

mod bind;
mod catalog;
mod check;
mod compile;
mod deps;
mod diagnostic;
mod interface;
mod lower;
mod options;
mod resolve;
mod resolver;
mod source;
mod strip;
mod syntax;
mod types;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Quantity literals start calling it in the next change"
    )
)]
mod unit;

/// The ELM wire types that [`Compilation::elm`] is built from.
pub use elmforge_elm as elm;
pub use elmforge_elm::LanguageVersion;
/// Writes an ELM Library as compact ELM JSON, in the Reference Translator's key order.
pub use elmforge_elm::to_json;

pub use compile::{Compilation, compile};
pub use deps::{Dependencies, LibraryDependency, ModelDependency, scan_dependencies};
pub use diagnostic::{Code, Diagnostic, Label, Severity, Suggestion};
pub use options::{Cache, Options};
pub use resolver::{EmptyResolver, LibraryRequest, ModelInfoRequest, Resolver};
pub use source::{Source, SourceId, Span};
