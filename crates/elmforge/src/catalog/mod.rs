//! The System Catalog (ADR 0008): built-in types, operator overloads, and implicit conversions.
//!
//! The tables in `generated.rs` come from `catalog/system.catalog` by
//! `tools/catalog-gen/generate.ts`. This module only reads them; overload resolution lives in
//! [`crate::resolve`].

mod generated;

pub(crate) use generated::OperatorName;

use crate::types::TypeId;

/// The translator's type-precedence category, used to break ties between equally scored
/// overloads. Lower is preferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Simple,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no System class type is in the catalog yet")
    )]
    Class,
}

impl Kind {
    pub(crate) fn precedence(self) -> u32 {
        match self {
            Self::Simple => 1,
            Self::Class => 3,
        }
    }
}

#[derive(Debug)]
pub(crate) struct NamedType {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    /// The direct supertype; `None` only for `Any`.
    pub(crate) base: Option<TypeId>,
}

/// An operand or result type in a signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Param {
    Type(TypeId),
    /// The operator's type parameter.
    T,
}

/// One overload.
#[derive(Debug)]
pub(crate) struct Operator {
    pub(crate) name: OperatorName,
    pub(crate) generic: bool,
    pub(crate) params: &'static [Param],
    pub(crate) result: Param,
}

/// An implicit conversion, applied by invoking `operator`.
#[derive(Debug)]
pub(crate) struct Conversion {
    pub(crate) operator: OperatorName,
    pub(crate) from: TypeId,
    pub(crate) to: TypeId,
}

/// A set of types, overloads, and conversions that calls resolve against.
#[derive(Debug)]
pub(crate) struct Catalog {
    pub(crate) types: &'static [NamedType],
    pub(crate) operators: &'static [Operator],
    pub(crate) conversions: &'static [Conversion],
}

/// The System Catalog.
pub(crate) static SYSTEM: Catalog = Catalog {
    types: &generated::NAMED_TYPES,
    operators: &generated::OPERATORS,
    conversions: &generated::CONVERSIONS,
};

impl Catalog {
    pub(crate) fn named(&self, ty: TypeId) -> Option<&NamedType> {
        self.types.get(ty.index())
    }

    /// Every overload of `name`.
    pub(crate) fn overloads(&self, name: OperatorName) -> impl Iterator<Item = &Operator> {
        self.operators.iter().filter(move |op| op.name == name)
    }

    /// Whether `sub` is `sup` or one of its subtypes.
    pub(crate) fn is_subtype(&self, sub: TypeId, sup: TypeId) -> bool {
        let mut current = Some(sub);
        while let Some(ty) = current {
            if ty == sup {
                return true;
            }
            current = self.named(ty).and_then(|named| named.base);
        }
        false
    }

    /// The implicit conversion from exactly `from` to exactly `to`.
    pub(crate) fn conversion(&self, from: TypeId, to: TypeId) -> Option<&Conversion> {
        self.conversions
            .iter()
            .find(|conversion| conversion.from == from && conversion.to == to)
    }

    /// Every type `from` converts to implicitly.
    pub(crate) fn conversion_targets(&self, from: TypeId) -> impl Iterator<Item = TypeId> {
        self.conversions
            .iter()
            .filter(move |conversion| conversion.from == from)
            .map(|conversion| conversion.to)
    }

    /// The translator's type-precedence score for `ty`.
    pub(crate) fn precedence(&self, ty: TypeId) -> u32 {
        self.named(ty)
            .map_or(u32::MAX, |named| named.kind.precedence())
    }
}

#[cfg(test)]
mod tests {
    use super::SYSTEM;
    use crate::types::TypeId;

    #[test]
    fn every_type_but_any_has_a_base() {
        assert!(SYSTEM.types[0].base.is_none());
        assert!(SYSTEM.types[1..].iter().all(|named| named.base.is_some()));
        assert_eq!(TypeId::ANY.system_name(), Some("Any"));
        assert_eq!(TypeId::ERROR.system_name(), None);
    }

    #[test]
    fn subtyping_walks_the_base_chain() {
        assert!(SYSTEM.is_subtype(TypeId::BOOLEAN, TypeId::ANY));
        assert!(SYSTEM.is_subtype(TypeId::BOOLEAN, TypeId::BOOLEAN));
        assert!(!SYSTEM.is_subtype(TypeId::ANY, TypeId::BOOLEAN));
        assert!(!SYSTEM.is_subtype(TypeId::INTEGER, TypeId::DECIMAL));
    }
}
