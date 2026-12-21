use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, PoisonError, RwLock};

use crate::check::PrecisionUse;
use crate::diagnostic::Diagnostic;
use crate::interface::Interface;
use crate::model::Model;
use crate::source::{Source, Span, TextRange};
use crate::syntax::ast::Precision;
use crate::types::{TypeId, Types};
use crate::{LanguageVersion, elm};

/// The option set a [`Cache`] is bound to.
///
/// The semantic profile is fixed (ADR 0004); these options only pick the Language Version and
/// which informational metadata to keep in the output. Every metadata field, source narrative
/// included, is on by default.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag keeps one independent metadata field (ADR 0004)"
)]
pub struct Options {
    /// The edition of CQL every Library in the compilation is read as (ADR 0010).
    pub language_version: LanguageVersion,
    /// Keep `resultTypeName` and `resultTypeSpecifier`.
    pub result_types: bool,
    /// Keep `locator`.
    pub locators: bool,
    /// Keep `localId`.
    pub local_ids: bool,
    /// Keep `signature` on invocations.
    pub signatures: bool,
    /// Build source narrative (`Annotation.s`) on every declaration with source text. Unlike
    /// the other fields, narrative is not built at all when this is off. Without `local_ids`,
    /// its chunks keep their text and drop their `r`.
    pub narrative: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            language_version: LanguageVersion::V1_5,
            result_types: true,
            locators: true,
            local_ids: true,
            signatures: true,
            narrative: true,
        }
    }
}

/// State shared by every compile that uses the same [`Options`].
///
/// A cache is bound to its option set when it is created, so everything it holds was built under
/// those options. It holds the interned types, every Model built so far, and every included Library checked so
/// far, with its Diagnostics, so a batch that includes one Library many times checks it once
/// (ADR 0009). None of that depends on what includes the Library. The ELM of an included Library
/// under a default comparison precision policy does, so there is one for each effective
/// precision. The cache only grows, and it is safe to share between threads.
///
/// Share a cache only between compiles whose [`Resolver`](crate::Resolver) gives the same source
/// for the same request. An entry is found by its request and never checked against the source
/// again, so a compile does not see a source that changed since: when a Library or Model Info
/// source changes, create a new cache. A root Library's own source is not cached and may change.
#[derive(Debug)]
pub struct Cache {
    options: Options,
    types: Types,
    libraries: RwLock<HashMap<LibraryKey, Arc<CachedLibrary>>>,
    models: RwLock<HashMap<ModelKey, Arc<Model>>>,
    declared: RwLock<HashMap<DeclaredKey, Arc<Model>>>,
    included: RwLock<HashMap<IncludedKey, Arc<elm::Library>>>,
}

/// An included Library and the default comparison precision a policy gives it: all that its ELM
/// depends on under one option set.
pub(crate) type IncludedKey = (LibraryKey, Option<Precision>);

/// An `include`'s request: the Library name and the version asked for, if any. An unversioned
/// request is its own key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct LibraryKey {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
}

/// A request for a Model, or a Model's own identity: an unversioned request is its own key, and so
/// is each namespace a `using` qualifies the name with. An identity has the URL its Model Info
/// declares and no namespace name, so requests that find the same Model share it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ModelKey {
    pub(crate) name: String,
    /// The namespace name a CQL 2.0 `using` qualifies the model with.
    pub(crate) namespace: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) version: Option<String>,
}

/// Everything the types and contexts a Library declares (CQL 2.0) are resolved from. Checking the
/// Library again finds the same Model, so its types keep their ids and the type table does not grow.
///
/// A Model outlives the compile that resolved it, so whatever a type name in a declaration may
/// find, or fail to find, has to be here. A context relationship may find the contexts of other
/// Models, but only the ELM of its own Library has it, so the Model does not.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct DeclaredKey {
    pub(crate) library: String,
    pub(crate) version: Option<String>,
    pub(crate) types: Vec<DeclaredTypeKey>,
    /// The source of each context declaration.
    pub(crate) contexts: Vec<String>,
    /// The tags on the Library that describe the model.
    pub(crate) tags: ModelTags,
    /// The names of the declarations with a syntax error, which references to them fail for.
    pub(crate) failed: BTreeSet<String>,
    /// The local name of each `using` in effect, and what it loaded.
    pub(crate) usings: Vec<(String, UsedTypes)>,
    /// The local name of each `include` in effect whose Library declares types, with those types.
    /// The key of their Model has their access levels, and which of them failed.
    pub(crate) includes: Vec<(String, IncludedModel)>,
}

/// One type that a Library declares: its source, and what tags outside of that can give.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct DeclaredTypeKey {
    pub(crate) text: String,
    pub(crate) label: Option<String>,
    pub(crate) identifier: Option<String>,
    pub(crate) retrievable: bool,
    /// The path as written, in the declaration or in a tag.
    pub(crate) code_path: Option<String>,
}

/// The attributes of its model that a Library gives as tags (03-developersguide#model-metadata), as
/// written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct ModelTags {
    /// `@strictRetrieveTyping`.
    pub(crate) strict_retrieves: bool,
    /// `@patientClassName`.
    pub(crate) patient_class: Option<String>,
    /// `@patientBirthDatePropertyName`.
    pub(crate) birth_date: Option<String>,
}

/// The types an included Library declares: its Model's, if it has one, from its first to before its
/// end, and the names of the declarations with a syntax error.
pub(crate) type IncludedModel = (Option<(TypeId, TypeId)>, BTreeSet<String>);

/// The types that a `using` brings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum UsedTypes {
    System,
    /// A Model's, from its first to before its end. A Model without types has the first of the next
    /// one, so the first alone does not tell them apart.
    Model(TypeId, TypeId),
    Failed,
}

/// A model and the declaration that brought it into the compilation. Keep the namespace
/// across cache hits so version checks see the same qualified name on every compile.
#[derive(Debug, Clone)]
pub(crate) struct ModelUse {
    pub(crate) model: Arc<Model>,
    pub(crate) namespace: Option<String>,
    pub(crate) span: Span,
}

/// A checked included Library: what includers see, and what to report on every compile that
/// uses it.
#[derive(Debug)]
pub(crate) struct CachedLibrary {
    pub(crate) source: Arc<Source>,
    /// The version it declares, which an `include` may leave out.
    pub(crate) version: Option<String>,
    pub(crate) interface: Arc<Interface>,
    pub(crate) precision: PrecisionUse,
    /// Its own Diagnostics, in its own source.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// Each of its `include`s, in source order, with the Library it finds, also in the cache.
    pub(crate) includes: Vec<(TextRange, LibraryKey)>,
    /// The Models it and the Libraries it includes use, each with a `using` that loaded it.
    pub(crate) models: Vec<ModelUse>,
    /// The Model of the types that it, and each Library it includes, directly or not, declares.
    pub(crate) declared: Vec<Arc<Model>>,
}

impl Cache {
    /// An empty cache for compiles under `options`.
    pub fn new(options: Options) -> Self {
        Self {
            options,
            types: Types::default(),
            libraries: RwLock::default(),
            models: RwLock::default(),
            declared: RwLock::default(),
            included: RwLock::default(),
        }
    }

    /// The options this cache is bound to.
    pub fn options(&self) -> &Options {
        &self.options
    }

    pub(crate) fn types(&self) -> &Types {
        &self.types
    }

    pub(crate) fn library(&self, key: &LibraryKey) -> Option<Arc<CachedLibrary>> {
        self.libraries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    pub(crate) fn model(&self, key: &ModelKey) -> Option<Arc<Model>> {
        self.models
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    /// Adds a Model, unless another compile already has, and returns the one kept.
    pub(crate) fn insert_model(&self, key: ModelKey, model: Arc<Model>) -> Arc<Model> {
        self.models
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_insert(model)
            .clone()
    }

    /// The Model of a Library's own types for `key`, made by `build` unless there is one already.
    pub(crate) fn declared_model(
        &self,
        key: DeclaredKey,
        build: impl FnOnce(TypeId) -> Model,
    ) -> Arc<Model> {
        let mut declared = self
            .declared
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        declared
            .entry(key)
            .or_insert_with(|| self.types.add_declared_model(build))
            .clone()
    }

    pub(crate) fn included(&self, key: &IncludedKey) -> Option<Arc<elm::Library>> {
        self.included
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    /// Adds the ELM of an included Library under a policy, unless another compile already has.
    pub(crate) fn insert_included(&self, key: IncludedKey, library: elm::Library) {
        self.included
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_insert_with(|| Arc::new(library));
    }

    /// Adds a checked Library, unless another compile already has.
    pub(crate) fn insert(&self, key: LibraryKey, library: CachedLibrary) {
        self.libraries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_insert_with(|| Arc::new(library));
    }
}

impl Default for Cache {
    fn default() -> Self {
        Self::new(Options::default())
    }
}
