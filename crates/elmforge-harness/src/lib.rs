//! Elmforge's dev-only verification harness. Never published.
//!
//! Differential Tests compile each corpus Library, normalize Elmforge's ELM JSON and the
//! committed Oracle the same way, and compare them (ADR 0006). The ratchet records which cases
//! pass. Only committed files are read, so `cargo test` needs no Node and no network.

pub mod corpus;
pub mod json;
pub mod normalize;
pub mod ratchet;

use std::path::PathBuf;

/// The workspace root, which holds `tests/corpus/` and the ratchet.
pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
