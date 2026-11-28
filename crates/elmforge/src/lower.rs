//! Lowering: the only code that builds ELM (ADR 0005). It emits every metadata field; the strip
//! pass drops the ones the options turn off.

use elmforge_elm::{Library, LibraryUsings, UsingDef, VersionedIdentifier};

use crate::check::CheckedLibrary;

/// The URI of the System model, which every Library uses implicitly.
const SYSTEM_URI: &str = "urn:hl7-org:elm-types:r1";

/// Numbers ELM nodes in the order lowering creates them.
#[derive(Debug, Default)]
struct LocalIds(u32);

impl LocalIds {
    fn next(&mut self) -> String {
        let id = self.0;
        self.0 += 1;
        id.to_string()
    }
}

pub(crate) fn lower(library: &CheckedLibrary) -> Library {
    let mut ids = LocalIds::default();
    let local_id = Some(ids.next());
    let system = UsingDef {
        local_id: Some(ids.next()),
        locator: None,
        result_type_name: None,
        local_identifier: "System".to_owned(),
        uri: SYSTEM_URI.to_owned(),
        name: None,
        version: None,
        annotation: Vec::new(),
        result_type_specifier: None,
    };
    Library {
        local_id,
        locator: None,
        result_type_name: None,
        annotation: Vec::new(),
        result_type_specifier: None,
        identifier: VersionedIdentifier {
            id: Some(library.name.clone()),
            system: None,
            version: library.version.clone(),
        },
        schema_identifier: VersionedIdentifier {
            id: Some("urn:hl7-org:elm".to_owned()),
            system: None,
            version: Some("r1".to_owned()),
        },
        directives: None,
        usings: Some(LibraryUsings { def: vec![system] }),
        includes: None,
        parameters: None,
        code_systems: None,
        value_sets: None,
        codes: None,
        concepts: None,
        contexts: None,
        statements: None,
        info_defs: None,
    }
}
