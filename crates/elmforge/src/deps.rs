use crate::LanguageVersion;
use crate::source::SourceId;
use crate::syntax::{self, ast};

/// The `using` and `include` declarations of one Library, as written (ADR 0003).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dependencies {
    /// Each `using`, in source order. The implicit System model is not listed.
    pub usings: Vec<ModelDependency>,
    /// Each `include`, in source order.
    pub includes: Vec<LibraryDependency>,
}

/// One `using` declaration: the model it asks the host for, whatever local name the Library gives
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelDependency {
    /// The namespace name as written, such as `hl7.fhir.us.core` in
    /// `using hl7.fhir.us.core.USCore`. Only CQL 2.0 allows one.
    ///
    /// This is a name, not a URI. Mapping it to a namespace URI is up to the host.
    pub namespace: Option<String>,
    /// The model's own name, such as `USCore`, never its `called` alias.
    pub name: String,
    /// The declared version, if any.
    pub version: Option<String>,
}

/// One `include` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDependency {
    /// The namespace name as written, such as `Common` in `include Common.Helpers`.
    ///
    /// This is a name, not a URI. Mapping it to a namespace URI is up to the host.
    pub namespace: Option<String>,
    /// The Library name.
    pub name: String,
    /// The declared version, if any.
    pub version: Option<String>,
}

/// Lists the dependencies a Library declares, so an async host can prefetch them.
///
/// This reads only declarations and reports no Diagnostics: a declaration with a syntax error is
/// left out, and `compile` reports it. The scan uses the CQL 1.5 keyword set to keep older
/// identifiers valid. It also reads model namespaces and aliases regardless of Language Version.
pub fn scan_dependencies(source: &str) -> Dependencies {
    if u32::try_from(source.len()).is_err() {
        return Dependencies::default();
    }
    let library = syntax::parse(source, &SourceId::new(""), LanguageVersion::V1_5).library;
    let text = |text: &ast::Text| text.value.clone();
    Dependencies {
        usings: library
            .usings
            .iter()
            .map(|using| ModelDependency {
                namespace: using.namespace.clone(),
                name: text(&using.model),
                version: using.version.as_ref().map(text),
            })
            .collect(),
        includes: library
            .includes
            .iter()
            .map(|include| LibraryDependency {
                namespace: include.library.namespace(),
                name: text(&include.library.name),
                version: include.version.as_ref().map(text),
            })
            .collect(),
    }
}
