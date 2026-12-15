//! The System Catalog (ADR 0008): built-in types, operator overloads, and implicit conversions.
//!
//! The tables in `generated.rs` come from `catalog/system.catalog` by
//! `tools/catalog-gen/generate.ts`. This module only reads them; overload resolution lives in
//! [`crate::resolve`].

mod generated;

pub(crate) use generated::OperatorName;

use crate::LanguageVersion;
use crate::types::TypeId;

/// The translator's type-precedence category, used to break ties between equally scored
/// overloads. Lower is preferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Simple,
    Class,
}

impl Kind {
    /// The translator's precedence for tuple types.
    pub(crate) const TUPLE_PRECEDENCE: u32 = 2;
    /// The translator's precedence for interval types.
    pub(crate) const INTERVAL_PRECEDENCE: u32 = 4;
    /// The translator's precedence for list types.
    pub(crate) const LIST_PRECEDENCE: u32 = 5;
    /// The translator's precedence for choice types.
    pub(crate) const CHOICE_PRECEDENCE: u32 = 6;
    /// The translator's precedence for anything without a category.
    pub(crate) const OTHER_PRECEDENCE: u32 = 7;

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
    /// A list of the inner parameter.
    List(&'static Param),
    /// An interval of the inner parameter.
    Interval(&'static Param),
}

impl Param {
    /// Whether the parameter mentions `T`.
    pub(crate) fn mentions_t(self) -> bool {
        match self {
            Self::Type(_) => false,
            Self::T => true,
            Self::List(inner) | Self::Interval(inner) => inner.mentions_t(),
        }
    }
}

/// How a generic overload binds its type parameter `T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Generic {
    /// Not generic.
    No,
    /// From every operand at once, independent of operand order (ADR 0008).
    Symmetric,
    /// From the first operand alone, where the spec says so (`Coalesce`).
    FirstOperand,
    /// Symmetrically, as [`Generic::Symmetric`], but only to a tuple type (`Equal` and
    /// `Equivalent` of tuples).
    Tuple,
    /// Symmetrically, but only to a class type.
    Class,
    /// To the flattened union of the operands' types, which must all be choices.
    Choice,
}

/// One overload.
#[derive(Debug)]
pub(crate) struct Operator {
    pub(crate) name: OperatorName,
    pub(crate) generic: Generic,
    pub(crate) params: &'static [Param],
    pub(crate) result: Param,
    /// The Language Version that introduced it. Under an older one, overload resolution never
    /// sees it (ADR 0010).
    pub(crate) since: LanguageVersion,
}

/// A conversion, applied by invoking `operator`: implicit, or only for `convert … to <type>`.
#[derive(Debug)]
pub(crate) struct Conversion {
    pub(crate) operator: OperatorName,
    pub(crate) implicit: bool,
    pub(crate) from: TypeId,
    pub(crate) to: TypeId,
}

/// A set of types, overloads, and conversions that calls resolve against.
#[derive(Debug)]
pub(crate) struct Catalog {
    pub(crate) types: &'static [NamedType],
    /// Grouped by name.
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
        self.types.get(ty.named_index()?)
    }

    /// Every overload of `name`. A catalog's operators are grouped by name.
    pub(crate) fn overloads(&self, name: OperatorName) -> impl Iterator<Item = &Operator> {
        self.operators
            .iter()
            .skip_while(move |op| op.name != name)
            .take_while(move |op| op.name == name)
    }

    /// Every overload of `name` that `version` has.
    pub(crate) fn overloads_in(
        &self,
        name: OperatorName,
        version: LanguageVersion,
    ) -> impl Iterator<Item = &Operator> {
        self.overloads(name).filter(move |op| op.since <= version)
    }

    /// The implicit conversion from exactly `from` to exactly `to`.
    pub(crate) fn conversion(&self, from: TypeId, to: TypeId) -> Option<&Conversion> {
        self.explicit_conversion(from, to)
            .filter(|conversion| conversion.implicit)
    }

    /// The conversion, implicit or explicit, from exactly `from` to exactly `to`, which
    /// `convert … to <type>` applies.
    pub(crate) fn explicit_conversion(&self, from: TypeId, to: TypeId) -> Option<&Conversion> {
        self.conversions
            .iter()
            .find(|conversion| conversion.from == from && conversion.to == to)
    }

    /// Every type `from` converts to implicitly.
    pub(crate) fn conversion_targets(&self, from: TypeId) -> impl Iterator<Item = TypeId> {
        self.conversions
            .iter()
            .filter(move |conversion| conversion.implicit && conversion.from == from)
            .map(|conversion| conversion.to)
    }

    /// The System type name of named type `ty`.
    pub(crate) fn type_name(&self, ty: TypeId) -> Option<&'static str> {
        self.named(ty).map(|named| named.name)
    }

    /// The named type called `name`.
    pub(crate) fn type_named(&self, name: &str) -> Option<TypeId> {
        let index = self.types.iter().position(|named| named.name == name)?;
        Some(TypeId::named(u32::try_from(index).ok()?))
    }

    /// Whether any overload is called `name`, and which operator that is.
    pub(crate) fn operator_named(&self, name: &str) -> Option<OperatorName> {
        self.operators
            .iter()
            .map(|op| op.name)
            .find(|op| op.as_str() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::{OperatorName, SYSTEM};
    use crate::LanguageVersion;
    use crate::types::TypeId;

    #[test]
    fn every_type_but_any_has_a_base() {
        assert!(SYSTEM.types[0].base.is_none());
        assert!(SYSTEM.types[1..].iter().all(|named| named.base.is_some()));
        assert_eq!(SYSTEM.type_name(TypeId::ANY), Some("Any"));
        assert_eq!(SYSTEM.type_name(TypeId::ERROR), None);
        assert_eq!(SYSTEM.type_named("Time"), Some(TypeId::TIME));
        assert_eq!(
            SYSTEM.operator_named("Coalesce"),
            Some(OperatorName::Coalesce)
        );
    }

    #[test]
    fn overloads_carry_the_version_that_introduced_them() {
        let count = |name, version| SYSTEM.overloads_in(name, version).count();
        assert_eq!(count(OperatorName::Slice, LanguageVersion::V1_5), 0);
        assert_eq!(count(OperatorName::Slice, LanguageVersion::V2_0), 3);
        assert_eq!(count(OperatorName::Skip, LanguageVersion::V1_5), 1);
        assert_eq!(count(OperatorName::Skip, LanguageVersion::V2_0), 1);
        assert_eq!(count(OperatorName::Comparable, LanguageVersion::V1_5), 0);
        assert_eq!(count(OperatorName::Comparable, LanguageVersion::V2_0), 1);
        assert_eq!(count(OperatorName::Round, LanguageVersion::V1_5), 2);
        assert_eq!(count(OperatorName::Round, LanguageVersion::V2_0), 4);
        for op in [
            OperatorName::ValueSetContains,
            OperatorName::ValueSetContainsAny,
            OperatorName::CodeSystemContains,
            OperatorName::CodeSystemContainsAny,
        ] {
            assert_eq!(count(op, LanguageVersion::V1_5), 0);
            assert_eq!(count(op, LanguageVersion::V2_0), 3);
        }
    }
}
