//! The sources the CLI ships, so `elmforge compile` needs no setup for FHIR 4.0.1 (ADR 0013).
//!
//! The files in `bundled/` are byte-identical to the pinned Reference Translator's;
//! `tools/bundle/fetch.ts` refetches and checks them.

use elmforge::{LibraryRequest, ModelInfoRequest, Resolver, Source};

/// One embedded file.
#[derive(Debug)]
struct Bundled {
    name: &'static str,
    version: &'static str,
    /// What Diagnostics call it, `<bundled>/<file>`.
    id: &'static str,
    text: &'static str,
}

const MODEL_INFOS: &[Bundled] = &[Bundled {
    name: "FHIR",
    version: "4.0.1",
    id: "<bundled>/FHIR-4.0.1.xml",
    text: include_str!("../bundled/FHIR-4.0.1.xml"),
}];

const LIBRARIES: &[Bundled] = &[Bundled {
    name: "FHIRHelpers",
    version: "4.0.1",
    id: "<bundled>/FHIRHelpers-4.0.1.cql",
    text: include_str!("../bundled/FHIRHelpers-4.0.1.cql"),
}];

/// A [`Resolver`] over the embedded files. A request with a version wants exactly that version.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BundledResolver;

impl BundledResolver {
    /// The text of the embedded source Diagnostics call `id`.
    pub(crate) fn text(id: &str) -> Option<&'static str> {
        MODEL_INFOS
            .iter()
            .chain(LIBRARIES)
            .find(|bundled| bundled.id == id)
            .map(|bundled| bundled.text)
    }
}

impl Resolver for BundledResolver {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        find(MODEL_INFOS, request.name, request.version)
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        find(LIBRARIES, request.name, request.version)
    }
}

fn find(table: &[Bundled], name: &str, version: Option<&str>) -> Option<Source> {
    table
        .iter()
        .find(|bundled| {
            bundled.name == name && version.is_none_or(|version| version == bundled.version)
        })
        .map(|bundled| Source::new(bundled.id, bundled.text))
}
