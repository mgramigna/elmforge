use std::fmt;

use crate::LanguageVersion;
use crate::source::Span;

/// An error or warning about a Library, located in its source (ADR 0007).
///
/// Diagnostics are returned beside the ELM and never written into it. The [`Code`] and the
/// primary [`span`](Self::span) are the stable contract; the message wording may change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// What went wrong, as a stable code.
    pub code: Code,
    /// Whether this blocks ELM output.
    pub severity: Severity,
    /// A one-line description.
    pub message: String,
    /// Where it went wrong.
    pub span: Span,
    /// Other locations that explain it, possibly in other sources.
    pub labels: Vec<Label>,
    /// Extra notes and help text.
    pub notes: Vec<String>,
    /// Edits that would fix it.
    pub suggestions: Vec<Suggestion>,
}

impl Diagnostic {
    /// A construct that needs a later Language Version (ADR 0010).
    pub(crate) fn version_required(
        span: Span,
        feature: &str,
        current: LanguageVersion,
        required: LanguageVersion,
    ) -> Self {
        Self::error(
            Code::LanguageVersionRequired,
            span,
            format!("{feature} requires CQL {required} and this compilation uses CQL {current}"),
        )
        .with_note(format!(
            "set `Options::language_version` to {required} or pass \
             `--language-version {required}` on the command line"
        ))
    }

    /// An error with no labels, notes, or suggestions.
    pub(crate) fn error(code: Code, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            message: message.into(),
            span,
            labels: Vec::new(),
            notes: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    /// A warning with no labels, notes, or suggestions.
    pub(crate) fn warning(code: Code, span: Span, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            ..Self::error(code, span, message)
        }
    }

    /// Adds a secondary location.
    pub(crate) fn with_label(mut self, span: Span, message: impl Into<String>) -> Self {
        self.labels.push(Label {
            span,
            message: message.into(),
        });
        self
    }

    /// Adds a note.
    pub(crate) fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Whether this is an error.
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// How serious a [`Diagnostic`] is. There is no `info` level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// The Library is not valid, so no ELM is produced.
    Error,
    /// Worth knowing, but ELM is still produced.
    Warning,
}

/// A secondary location attached to a [`Diagnostic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    /// Where.
    pub span: Span,
    /// What it shows.
    pub message: String,
}

/// A structured fix: replace the text at `span` with `replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The text to replace.
    pub span: Span,
    /// What to put there.
    pub replacement: String,
}

/// The stable identity of a kind of [`Diagnostic`].
///
/// Each code belongs to a category, which is the prefix of its [`as_str`](Self::as_str) text.
/// Codes are never reused for a different meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Code {
    /// A token that the grammar does not allow here.
    UnexpectedToken,
    /// A string, quoted identifier, or delimited identifier with no closing quote.
    UnterminatedLiteral,
    /// A `/*` comment with no closing `*/`.
    UnterminatedComment,
    /// A character that starts no CQL token.
    InvalidCharacter,
    /// A source larger than 4 GiB, which spans cannot address.
    SourceTooLarge,
    /// Expressions nested deeper than the compiler-wide limit of 256 levels.
    NestingTooDeep,
    /// An expression whose compiled form would be too large, such as deeply nested `between`.
    ExpressionTooLarge,
    /// Two Library-level declarations with the same name, or, under CQL 2.0, two types or two
    /// contexts a Library declares, two elements of a type, two of a context's key, or two values
    /// for one element of an instance.
    DuplicateName,
    /// A literal whose value its type cannot represent, such as an Integer above 2147483647.
    LiteralOutOfRange,
    /// A warning on a literal beyond the range the spec requires every implementation to
    /// support, such as a Decimal with more than 8 digits of scale. It compiles unchanged, but
    /// some engines may not hold its value.
    LiteralBeyondRequiredRange,
    /// A warning on a literal written more precisely than its type holds, such as a `DateTime`
    /// with more than three fractional-second digits. It compiles with the extra digits cut.
    LiteralPrecisionTruncated,
    /// A unit that is neither valid UCUM, in its case-sensitive form, nor a calendar-duration
    /// keyword.
    UnitInvalid,
    /// A warning on a Quantity literal whose unit is, or contains, a UCUM arbitrary unit such
    /// as `[IU]`, which is not comparable across measurement procedures.
    UnitArbitrary,
    /// A name that refers to nothing in scope.
    UnresolvedName,
    /// A definition that refers to itself, also by a conversion it needs, or a declared type that
    /// extends itself, directly or through others.
    CircularReference,
    /// A call that no overload accepts, even with implicit conversions.
    NoMatchingOverload,
    /// A call that several overloads accept equally well.
    AmbiguousCall,
    /// An expression whose type cannot be used where it appears, such as a non-Boolean
    /// condition.
    TypeMismatch,
    /// An included Library used as a value, as in `define X: L`.
    LibraryAsValue,
    /// A reference to a private declaration of an included Library.
    PrivateAccess,
    /// An `include` the Resolver has no source for.
    LibraryNotFound,
    /// An included Library whose `library` declaration names a different Library.
    LibraryNameMismatch,
    /// An included Library whose version differs from the one the `include` asks for, or that
    /// declares none.
    LibraryVersionMismatch,
    /// An `include` that leads back to a Library that includes it.
    IncludeCycle,
    /// A `using`, or a Model Info a `using` needs, that the Resolver has no source for.
    ModelNotFound,
    /// A Model Info that declares a different model than was asked for.
    ModelNameMismatch,
    /// A Model Info whose version differs from the one asked for, or that declares none.
    ModelVersionMismatch,
    /// Two conversions between the same types by different functions: of two models used, or of a CQL
    /// 2.0 declaration in the Library or one it includes and any other, System's included. Or a value
    /// that declared conversions convert to several alternatives of a Choice equally well.
    AmbiguousConversion,
    /// An implicit conversion whose function is not available: its Library is not included, or has
    /// no such function.
    ConversionUnavailable,
    /// A CQL 2.0 conversion declaration from a type to itself, a supertype, or another type that its
    /// values are cast to, or that a used model converts a supertype of it to, which would never
    /// apply.
    ConversionRedundant,
    /// A warning: a conditional whose branches have no common type, so its result is a Choice.
    ConditionalChoice,
    /// A second version of a model the compilation already uses.
    ModelVersionConflict,
    /// A Model Info that is not well-formed XML, or not a valid Model Info.
    ModelInfoMalformed,
    /// A Model Info that requires itself, directly or through others.
    ModelInfoCycle,
    /// A warning: an element whose type its Model Info does not declare, read as `System.Any`.
    ModelElementUnresolved,
    /// A type or context name that several declared models have, a Library's own types and contexts
    /// (CQL 2.0) being one.
    AmbiguousTypeName,
    /// Two overloads of one function with the same operand types.
    DuplicateSignature,
    /// A dot-syntax call to a function not declared `fluent`.
    NotFluent,
    /// A warning: a function operand hides a Library-level declaration of the same name.
    HidesName,
    /// A warning: an unqualified call resolved to the Library's own function although a System
    /// operator matches it with fewer conversions.
    ShadowsSystem,
    /// A declaration that needs a type it does not have, such as a parameter with neither a type
    /// nor a default.
    MissingType,
    /// A parameter default that refers to something not computable at compile time, such as an
    /// expression or another parameter.
    NonConstantDefault,
    /// A value in an include's `bind` clause that uses something other than the including
    /// Library's parameters, such as an expression, a function, an included Library, or a
    /// retrieve.
    BindOutOfScope,
    /// A CQL 2.0 parameter constraint whose tags are not valid: a `@constraint` that is neither
    /// `error` nor `warning`, that is repeated, or that is not on an expression definition; a
    /// `@message` with no text; or a `@constraintScope` other than `parameter`.
    ConstraintInvalid,
    /// A CQL 2.0 parameter constraint that uses something other than its Library's parameters,
    /// such as an expression, a function, a terminology declaration, an included Library, or a
    /// retrieve.
    ConstraintOutOfScope,
    /// A warning: a `@message` or `@constraintScope` tag on a declaration with no `@constraint`
    /// under CQL 2.0. It stays an ordinary tag.
    ConstraintTagIgnored,
    /// A `#DefaultComparisonPrecision` directive with no precision or one that dates and times
    /// cannot be compared at, or a second one in the same Library.
    DirectiveInvalid,
    /// A warning: a CQL 2.0 directive Elmforge does not know. It stays in the ELM and has no
    /// effect.
    DirectiveIgnored,
    /// An included Library whose default comparison precision a `check included libraries` policy
    /// does not allow, or one that the policies on different paths to it give different defaults.
    DirectivePrecisionConflict,
    /// An element that a CQL 2.0 type declaration declares again although its base type, or a base
    /// type of that, already has it.
    ElementRedeclared,
    /// Metadata of a CQL 2.0 type declaration, such as its label or primary code path, given more
    /// than once, by a clause and a tag or by two tags, or a tag for it with no value or one of the
    /// wrong form; or a `@prohibited` of an element that is repeated, or neither `true` nor
    /// `false`; or an element's tag after the last element; or such a tag of the model on the
    /// Library.
    TypeMetadataInvalid,
    /// A CQL 2.0 context whose type another context, of the same Library or an included one, already
    /// has.
    DuplicateContextType,
    /// A context relationship of a CQL 2.0 type declaration that has more or fewer elements than
    /// the key of the context.
    RelationshipInvalid,
    /// `$this`, `$index`, or `$total` where nothing defines it.
    AccessorOutOfScope,
    /// An access to an element that a tuple or class type does not have.
    UnknownElement,
    /// An access to an element that the Model Info marks as prohibited.
    ProhibitedElement,
    /// A sort clause on a query that returns a single value.
    SortNotAllowed,
    /// A reference from an expression in one specific context to an expression in another.
    ContextMismatch,
    /// An age function where the context's subject has no birth date.
    BirthDateUnavailable,
    /// A retrieve of a type that its Model Info does not make retrievable.
    NotRetrievable,
    /// A retrieve filtered by terminology that names no code path, of a type with no primary one.
    CodePathMissing,
    /// A retrieve whose terminology has no comparison with its code path: an error when the Model
    /// Info asks for strict retrieve typing, else a warning.
    TerminologyMismatch,
    /// A related-context retrieve whose context is not one value that a Model Info knows the context
    /// of.
    InvalidRelatedContext,
    /// A construct that a later Language Version has but the selected one does not, such as a call
    /// that only a CQL 2.0 System function matches in a 1.5 compilation (ADR 0010).
    LanguageVersionRequired,
    /// Valid CQL that Elmforge does not compile yet.
    Unsupported,
    /// A broken invariant inside Elmforge. Please report it.
    Internal,
}

impl Code {
    /// The code as text, `<category>/<name>` or just the category.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnexpectedToken => "syntax/unexpected-token",
            Self::UnterminatedLiteral => "syntax/unterminated-literal",
            Self::UnterminatedComment => "syntax/unterminated-comment",
            Self::InvalidCharacter => "syntax/invalid-character",
            Self::SourceTooLarge => "limit/source-too-large",
            Self::NestingTooDeep => "limit/nesting-depth",
            Self::ExpressionTooLarge => "limit/expression-size",
            Self::DuplicateName => "name/duplicate",
            Self::LiteralOutOfRange => "literal/out-of-range",
            Self::LiteralBeyondRequiredRange => "literal/beyond-required-range",
            Self::LiteralPrecisionTruncated => "literal/precision-truncated",
            Self::UnitInvalid => "unit/invalid",
            Self::UnitArbitrary => "unit/arbitrary",
            Self::UnresolvedName => "name/unresolved",
            Self::CircularReference => "name/circular-reference",
            Self::NoMatchingOverload => "type/no-matching-overload",
            Self::AmbiguousCall => "type/ambiguous-call",
            Self::TypeMismatch => "type/mismatch",
            Self::LibraryAsValue => "name/library-as-value",
            Self::PrivateAccess => "name/private",
            Self::LibraryNotFound => "library/not-found",
            Self::LibraryNameMismatch => "library/name-mismatch",
            Self::LibraryVersionMismatch => "library/version-mismatch",
            Self::IncludeCycle => "library/include-cycle",
            Self::ModelNotFound => "model/not-found",
            Self::ModelNameMismatch => "model/name-mismatch",
            Self::ModelVersionMismatch => "model/version-mismatch",
            Self::AmbiguousConversion => "model/ambiguous-conversion",
            Self::ConversionUnavailable => "type/conversion-unavailable",
            Self::ConversionRedundant => "type/conversion-redundant",
            Self::ConditionalChoice => "type/conditional-choice",
            Self::ModelVersionConflict => "model/version-conflict",
            Self::ModelInfoMalformed => "model/malformed",
            Self::ModelInfoCycle => "model/cycle",
            Self::ModelElementUnresolved => "model/element-unresolved",
            Self::AmbiguousTypeName => "name/ambiguous-type",
            Self::DuplicateSignature => "name/duplicate-signature",
            Self::NotFluent => "name/not-fluent",
            Self::HidesName => "name/hides",
            Self::ShadowsSystem => "name/shadows-system",
            Self::MissingType => "type/missing",
            Self::NonConstantDefault => "parameter/non-constant-default",
            Self::BindOutOfScope => "parameter/bind-out-of-scope",
            Self::ConstraintInvalid => "constraint/invalid",
            Self::ConstraintOutOfScope => "constraint/out-of-scope",
            Self::ConstraintTagIgnored => "constraint/tag-ignored",
            Self::DirectiveInvalid => "directive/invalid",
            Self::DirectiveIgnored => "directive/ignored",
            Self::DirectivePrecisionConflict => "directive/precision-conflict",
            Self::ElementRedeclared => "type/element-redeclared",
            Self::TypeMetadataInvalid => "type/metadata-invalid",
            Self::DuplicateContextType => "context/duplicate-type",
            Self::RelationshipInvalid => "context/relationship-invalid",
            Self::AccessorOutOfScope => "name/accessor-out-of-scope",
            Self::UnknownElement => "type/unknown-element",
            Self::ProhibitedElement => "type/prohibited-element",
            Self::SortNotAllowed => "query/sort-not-allowed",
            Self::ContextMismatch => "context/mismatch",
            Self::BirthDateUnavailable => "context/birth-date-unavailable",
            Self::NotRetrievable => "retrieve/not-retrievable",
            Self::CodePathMissing => "retrieve/code-path-missing",
            Self::TerminologyMismatch => "retrieve/terminology-mismatch",
            Self::InvalidRelatedContext => "retrieve/invalid-context",
            Self::LanguageVersionRequired => "version/required",
            Self::Unsupported => "unsupported",
            Self::Internal => "internal",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
