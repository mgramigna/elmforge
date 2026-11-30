//! Types (ADR 0008). Every type is a [`TypeId`]. The System Catalog's named types take the first
//! ids, in catalog order, so they are the same in every compile. Composite types are interned
//! in a [`Types`] table, above [`COMPOSITE_BASE`], so a named id never needs the table to be
//! read. The table lives in the [`Cache`](crate::Cache), append-only, so a composite id means
//! the same in every compile that shares it, and an included Library's cached interface can
//! keep its ids (ADR 0009).

use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use crate::catalog::{Catalog, Kind};

/// The System namespace every built-in type name lives in.
pub(crate) const SYSTEM_URI: &str = "urn:hl7-org:elm-types:r1";

/// The first composite type id.
const COMPOSITE_BASE: u32 = 1 << 31;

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

    /// The catalog index of a named type, or `None` for a composite or the error type.
    pub(crate) fn named_index(self) -> Option<usize> {
        (self.0 < COMPOSITE_BASE).then_some(self.0 as usize)
    }
}

/// What a [`TypeId`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Shape {
    /// A named type, such as `System.Integer`.
    Named(TypeId),
    /// `List<element>`.
    List(TypeId),
    /// `Interval<point>`.
    Interval(TypeId),
}

/// The composite types of every compile sharing one cache. Interning makes equal types equal
/// ids. The table only grows, so an id, once handed out, never changes meaning.
#[derive(Debug, Default)]
pub(crate) struct Types {
    composites: RwLock<Composites>,
}

#[derive(Debug, Default)]
struct Composites {
    /// Each composite type's shape, by composite index.
    shapes: Vec<Shape>,
    /// Each shape's id.
    ids: HashMap<Shape, TypeId>,
}

impl Types {
    /// `List<element>`. A list of the error type is the error type.
    pub(crate) fn list(&self, element: TypeId) -> TypeId {
        self.intern(element, Shape::List(element))
    }

    /// `Interval<point>`. An interval of the error type is the error type.
    pub(crate) fn interval(&self, point: TypeId) -> TypeId {
        self.intern(point, Shape::Interval(point))
    }

    fn intern(&self, inner: TypeId, shape: Shape) -> TypeId {
        if inner == TypeId::ERROR {
            return TypeId::ERROR;
        }
        if let Some(&id) = self
            .composites
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .ids
            .get(&shape)
        {
            return id;
        }
        let mut composites = self
            .composites
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(&id) = composites.ids.get(&shape) {
            return id;
        }
        let index = u32::try_from(composites.shapes.len()).unwrap_or(u32::MAX - COMPOSITE_BASE - 1);
        let id = TypeId(COMPOSITE_BASE + index);
        composites.shapes.push(shape);
        composites.ids.insert(shape, id);
        id
    }

    /// The shape of `ty`, or `None` for the error type.
    pub(crate) fn shape(&self, ty: TypeId) -> Option<Shape> {
        if ty == TypeId::ERROR {
            return None;
        }
        match ty.named_index() {
            Some(_) => Some(Shape::Named(ty)),
            None => self
                .composites
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .shapes
                .get((ty.0 - COMPOSITE_BASE) as usize)
                .copied(),
        }
    }

    /// The element type, if `ty` is a list.
    pub(crate) fn element(&self, ty: TypeId) -> Option<TypeId> {
        match self.shape(ty) {
            Some(Shape::List(element)) => Some(element),
            _ => None,
        }
    }

    /// The point type, if `ty` is an interval.
    pub(crate) fn point(&self, ty: TypeId) -> Option<TypeId> {
        match self.shape(ty) {
            Some(Shape::Interval(point)) => Some(point),
            _ => None,
        }
    }

    /// Whether `sub` is `sup` or one of its subtypes. Every type is a subtype of `Any`, and
    /// lists and intervals are covariant.
    pub(crate) fn is_subtype(&self, catalog: &Catalog, sub: TypeId, sup: TypeId) -> bool {
        if sub == TypeId::ERROR || sup == TypeId::ERROR {
            return false;
        }
        if sub == sup || sup == TypeId::ANY {
            return true;
        }
        match (self.shape(sub), self.shape(sup)) {
            (Some(Shape::Named(_)), Some(Shape::Named(_))) => catalog.is_subtype(sub, sup),
            (Some(Shape::List(sub)), Some(Shape::List(sup)))
            | (Some(Shape::Interval(sub)), Some(Shape::Interval(sup))) => {
                self.is_subtype(catalog, sub, sup)
            }
            _ => false,
        }
    }

    /// The translator's type-precedence score, used to break ties between overloads.
    pub(crate) fn precedence(&self, catalog: &Catalog, ty: TypeId) -> u32 {
        match self.shape(ty) {
            Some(Shape::Named(named)) => catalog.precedence(named),
            Some(Shape::List(_)) => Kind::LIST_PRECEDENCE,
            Some(Shape::Interval(_)) => Kind::INTERVAL_PRECEDENCE,
            None => Kind::OTHER_PRECEDENCE,
        }
    }

    /// The type as CQL writes it, for Diagnostics.
    pub(crate) fn display(&self, catalog: &Catalog, ty: TypeId) -> String {
        match self.shape(ty) {
            Some(Shape::Named(named)) => catalog
                .named(named)
                .map_or_else(|| "<error>".to_owned(), |named| named.name.to_owned()),
            Some(Shape::List(element)) => format!("List<{}>", self.display(catalog, element)),
            Some(Shape::Interval(point)) => {
                format!("Interval<{}>", self.display(catalog, point))
            }
            None => "<error>".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Shape, TypeId, Types};
    use crate::catalog::SYSTEM;

    #[test]
    fn lists_are_interned_and_covariant() {
        let types = Types::default();
        let strings = types.list(TypeId::STRING);
        assert_eq!(types.list(TypeId::STRING), strings);
        let anys = types.list(TypeId::ANY);
        assert_ne!(anys, strings);
        assert_eq!(types.shape(strings), Some(Shape::List(TypeId::STRING)));
        assert!(types.is_subtype(&SYSTEM, strings, anys));
        assert!(!types.is_subtype(&SYSTEM, anys, strings));
        assert!(types.is_subtype(&SYSTEM, strings, TypeId::ANY));
        assert_eq!(types.list(TypeId::ERROR), TypeId::ERROR);
        let nested = types.list(strings);
        assert_eq!(types.display(&SYSTEM, nested), "List<List<String>>");
    }

    #[test]
    fn intervals_are_interned_apart_from_lists_and_covariant() {
        let types = Types::default();
        let integers = types.interval(TypeId::INTEGER);
        assert_eq!(types.interval(TypeId::INTEGER), integers);
        assert_ne!(types.list(TypeId::INTEGER), integers);
        assert_eq!(
            types.shape(integers),
            Some(Shape::Interval(TypeId::INTEGER))
        );
        assert_eq!(types.point(integers), Some(TypeId::INTEGER));
        assert_eq!(types.element(integers), None);
        assert!(types.is_subtype(&SYSTEM, integers, types.interval(TypeId::ANY)));
        assert!(!types.is_subtype(&SYSTEM, integers, types.list(TypeId::INTEGER)));
        assert_eq!(types.interval(TypeId::ERROR), TypeId::ERROR);
        let nested = types.list(integers);
        assert_eq!(types.display(&SYSTEM, nested), "List<Interval<Integer>>");
    }
}
