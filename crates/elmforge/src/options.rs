use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use crate::LanguageVersion;
use crate::diagnostic::Diagnostic;
use crate::interface::Interface;
use crate::types::Types;

/// The option set a [`Cache`] is bound to.
///
/// The semantic profile is fixed (ADR 0004); these options only pick the Language Version and
/// which informational metadata to keep in the output. Every metadata field is on by default.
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
}

impl Default for Options {
    fn default() -> Self {
        Self {
            language_version: LanguageVersion::V1_5,
            result_types: true,
            locators: true,
            local_ids: true,
            signatures: true,
        }
    }
}

/// State shared by every compile that uses the same [`Options`].
///
/// A cache is bound to its option set when it is created, so everything it holds was built under
/// those options. It holds the interned composite types and every included Library checked so
/// far, with its Diagnostics, so a batch that includes one Library many times checks it once
/// (ADR 0009). It only grows, and it is safe to share between threads.
#[derive(Debug)]
pub struct Cache {
    options: Options,
    types: Types,
    libraries: RwLock<HashMap<LibraryKey, Arc<CachedLibrary>>>,
}

/// An `include`'s request: the Library name and the version asked for, if any. An unversioned
/// request is its own key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct LibraryKey {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
}

/// A checked included Library: what includers see, and what to report on every compile that
/// uses it.
#[derive(Debug)]
pub(crate) struct CachedLibrary {
    pub(crate) interface: Arc<Interface>,
    /// Its own Diagnostics, in its own source.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// The Libraries it includes, each also in the cache.
    pub(crate) includes: Vec<LibraryKey>,
}

impl Cache {
    /// An empty cache for compiles under `options`.
    pub fn new(options: Options) -> Self {
        Self {
            options,
            types: Types::default(),
            libraries: RwLock::default(),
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
