use crate::source::Source;

/// The host's lookup for the sources a compilation needs (ADR 0003).
///
/// Both methods return raw source text, which Elmforge parses itself, or `None` when the host has
/// no such source. Version policy belongs to the host: a request with a version wants exactly that
/// version, and a request without one accepts whatever the host returns. The System Model Info is
/// built in and never requested.
///
/// The same request must give the same source for as long as a [`Cache`](crate::Cache) is in use:
/// what a compile built from it is reused without asking again. When a source changes, create a new
/// `Cache`.
pub trait Resolver {
    /// The Model Info XML for a `using` declaration.
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source>;

    /// The CQL source of an included Library.
    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source>;
}

/// A request for a Model Info.
///
/// A `using` names the model by its actual name, with the namespace name that qualifies it in
/// CQL 2.0, never by the local alias a `called` clause gives it. A `requiredModelInfo` names the
/// model and, if it gives one, the model's namespace URL instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModelInfoRequest<'a> {
    /// The model name, such as `USCore` in `using hl7.fhir.us.core.USCore called USC`.
    pub name: &'a str,
    /// The namespace name that qualifies the model in a CQL 2.0 `using`, such as
    /// `hl7.fhir.us.core`. Mapping it to a namespace URL is host policy, as it is for a Library's.
    pub namespace: Option<&'a str>,
    /// The model's namespace URL, when a `requiredModelInfo` gives one.
    pub url: Option<&'a str>,
    /// The exact version wanted, if any.
    pub version: Option<&'a str>,
}

/// A request for an included Library's source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LibraryRequest<'a> {
    /// The Library's namespace URI, if it has one.
    pub namespace: Option<&'a str>,
    /// The Library name.
    pub name: &'a str,
    /// The exact version wanted, if any.
    pub version: Option<&'a str>,
}

/// A [`Resolver`] that finds nothing, for Libraries that need only the System model.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmptyResolver;

impl Resolver for EmptyResolver {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, _request: &LibraryRequest<'_>) -> Option<Source> {
        None
    }
}
