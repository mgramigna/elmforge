use crate::LanguageVersion;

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
/// those options. It is safe to share between threads.
#[derive(Debug)]
pub struct Cache {
    options: Options,
}

impl Cache {
    /// An empty cache for compiles under `options`.
    pub fn new(options: Options) -> Self {
        Self { options }
    }

    /// The options this cache is bound to.
    pub fn options(&self) -> &Options {
        &self.options
    }
}

impl Default for Cache {
    fn default() -> Self {
        Self::new(Options::default())
    }
}
