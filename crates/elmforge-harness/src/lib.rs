//! Elmforge's dev-only verification harness. Never published.
//!
//! Differential Tests compile each corpus Library, normalize Elmforge's ELM JSON and the
//! committed Oracle the same way, and compare them (ADR 0006). The ratchet records which cases
//! pass. Conformance Suite cases also check that the suite, the translator, and Elmforge agree
//! on acceptance, unless a Deviation records why not. Only committed files are read, so
//! `cargo test` needs no Node and no network.

pub mod case_file;
pub mod corpus;
pub mod deviations;
pub mod json;
pub mod narrative;
pub mod normalize;
pub mod ratchet;

use std::path::PathBuf;

/// The workspace root, which holds `tests/corpus/` and the ratchet.
pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
