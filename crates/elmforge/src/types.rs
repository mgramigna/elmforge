//! Types (ADR 0008). Every type is a [`TypeId`]. The System Catalog's named types take the first
//! ids, in catalog order, so they are the same in every compile; composite types are interned
//! after them once Elmforge compiles lists, intervals, tuples, and choices.

use crate::catalog::SYSTEM;

/// The System namespace every built-in type name lives in.
pub(crate) const SYSTEM_URI: &str = "urn:hl7-org:elm-types:r1";

/// An interned type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TypeId(u32);

impl TypeId {
    /// A failed expression. Diagnostics about operands of this type are suppressed (ADR 0007).
    pub(crate) const ERROR: Self = Self(u32::MAX);

    /// The System Catalog's named type at `index`.
    pub(crate) const fn named(index: u32) -> Self {
        Self(index)
    }

    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }

    /// The System type name, or `None` for the error type.
    pub(crate) fn system_name(self) -> Option<&'static str> {
        SYSTEM.named(self).map(|named| named.name)
    }

    /// The name to show in Diagnostics.
    pub(crate) fn display(self) -> &'static str {
        self.system_name().unwrap_or("<error>")
    }
}
