//! ELM wire types, generated from the reference translator's vendored ELM schemas.
//!
//! Consumers may use this crate on its own; nothing requires the compiler core.
//!
//! The types model ELM JSON exactly as the reference translator (v5.7.0) writes it, and nothing
//! more (ADR 0005). [`to_json`] reproduces the translator's shape: a `type` key first wherever a
//! node's class is a subtype of its slot's type, then attributes and then child elements, each
//! base-class first; every list written even when empty; optional and schema-defaulted fields
//! written only when set; and [`Decimal`] values as exact JSON numbers.
//!
//! One type set covers CQL 1.5 and 2.0. Types and fields that are new in 2.0 say so in their
//! docs. [`MinVersion`] reports which edition a node needs and [`Library::check_version`] checks a
//! whole Library on request.
//!
//! The `deserialize` feature adds `Deserialize` impls and `from_json` so tests can read
//! translator ELM back. It lifts `serde_json`'s recursion limit, so it is for trusted input only.

#[cfg(feature = "deserialize")]
mod de;
mod decimal;
mod generated;
mod narrative;
mod qname;
mod version;

pub use decimal::{Decimal, ParseDecimalError};
pub use generated::*;
pub use narrative::{Narrative, NarrativeContent};
pub use qname::QName;
pub use version::{LanguageVersion, MinVersion};

use serde::Serialize;

/// The ELM JSON document root, `{"library": …}`.
#[derive(Serialize)]
#[cfg_attr(feature = "deserialize", derive(serde::Deserialize))]
struct Document<L> {
    library: L,
}

/// Writes `library` as compact ELM JSON, in the reference translator's shape.
pub fn to_json(library: &Library) -> String {
    #[expect(
        clippy::expect_used,
        reason = "writing to a String fails only if a Serialize impl does, and none here can: \
                  Decimal holds valid JSON number text by construction"
    )]
    serde_json::to_string(&Document { library }).expect("ELM serialization is infallible")
}

/// Reads ELM JSON, as the translator writes it, with no recursion limit.
///
/// Only for tests and the Differential Test harness: deep input can exhaust the stack.
#[cfg(feature = "deserialize")]
pub fn from_json(json: &str) -> Result<Library, serde_json::Error> {
    de::from_str::<Document<Library>>(json).map(|document| document.library)
}
