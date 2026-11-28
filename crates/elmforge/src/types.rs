//! The types this slice can produce. The interned `TypeId`s of ADR 0008 replace this once the
//! System Catalog lands.

/// The System namespace every built-in type name lives in.
pub(crate) const SYSTEM_URI: &str = "urn:hl7-org:elm-types:r1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Type {
    /// The type of `null`.
    Any,
    Boolean,
    Integer,
    Decimal,
    String,
    /// A failed expression. Diagnostics about operands of this type are suppressed (ADR 0007).
    Error,
}

impl Type {
    /// The System type name, or `None` for the error type.
    pub(crate) fn system_name(self) -> Option<&'static str> {
        match self {
            Self::Any => Some("Any"),
            Self::Boolean => Some("Boolean"),
            Self::Integer => Some("Integer"),
            Self::Decimal => Some("Decimal"),
            Self::String => Some("String"),
            Self::Error => None,
        }
    }
}
