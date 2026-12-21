//! Types (ADR 0008). Every type is a [`TypeId`]. The System Catalog's named types take the first
//! ids, in catalog order, so they are the same in every compile. A Model's types take a run of
//! ids from [`MODEL_BASE`] up when it is loaded. Composite types are interned
//! in a [`Types`] table, above [`COMPOSITE_BASE`], so a System id never needs
//! the table to be read. The table lives in the [`Cache`](crate::Cache), append-only, so a composite id means
//! the same in every compile that shares it, and an included Library's cached interface can
//! keep its ids (ADR 0009).

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use crate::catalog::{Catalog, Kind};
use crate::model::{Model, ModelType};

/// The System namespace every built-in type name lives in.
pub(crate) const SYSTEM_URI: &str = "urn:hl7-org:elm-types:r1";

/// The first id of a Model's type.
const MODEL_BASE: u32 = 1 << 16;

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

    /// The catalog index of a System type, or `None` for any other type.
    pub(crate) fn named_index(self) -> Option<usize> {
        (self.0 < MODEL_BASE).then_some(self.0 as usize)
    }

    /// Whether this is a named type, of System or a Model.
    pub(crate) fn is_named(self) -> bool {
        self.0 < COMPOSITE_BASE
    }

    /// Whether this is a named type of a Model other than System.
    pub(crate) fn is_model(self) -> bool {
        (MODEL_BASE..COMPOSITE_BASE).contains(&self.0)
    }

    /// The Model type id `by` after this one.
    pub(crate) fn offset(self, by: usize) -> Self {
        let by = u32::try_from(by).unwrap_or(u32::MAX);
        Self(self.0.saturating_add(by).min(COMPOSITE_BASE))
    }

    /// How far after `first` this Model type id is.
    pub(crate) fn offset_from(self, first: Self) -> Option<usize> {
        if !self.is_model() {
            return None;
        }
        Some(self.0.checked_sub(first.0)? as usize)
    }
}

/// What a [`TypeId`] stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Shape {
    /// A named type, such as `System.Integer`.
    Named(TypeId),
    /// `List<element>`.
    List(TypeId),
    /// `Interval<point>`.
    Interval(TypeId),
    /// `Tuple { name type, … }`: each element's name and type, in declaration order.
    Tuple(Elements),
    /// `Choice<…>`: two or more alternatives, none of them a choice, without duplicates, in the
    /// order the translator writes them.
    Choice(Arc<[TypeId]>),
}

/// A tuple type's elements, in declaration order.
pub(crate) type Elements = Arc<[(String, TypeId)]>;

/// The composite types of every compile sharing one cache. Interning makes equal types equal
/// ids. The table only grows, so an id, once handed out, never changes meaning.
#[derive(Debug, Default)]
pub(crate) struct Types {
    composites: RwLock<Composites>,
    /// Every Model built, in the order of their ids.
    models: RwLock<Vec<Arc<Model>>>,
}

#[derive(Debug, Default)]
struct Composites {
    /// Each composite type's shape, by composite index.
    shapes: Vec<Shape>,
    /// Each shape's id.
    ids: HashMap<Shape, TypeId>,
}

impl Types {
    /// Keeps the Model that `build` makes; its types take the ids from the one passed in.
    pub(crate) fn add_model<E>(
        &self,
        build: impl FnOnce(TypeId) -> Result<Model, E>,
    ) -> Result<Arc<Model>, E> {
        let mut models = self.models.write().unwrap_or_else(PoisonError::into_inner);
        let first = models.last().map_or(TypeId(MODEL_BASE), |last| last.end());
        let model = Arc::new(build(first)?);
        models.push(model.clone());
        Ok(model)
    }

    /// Keeps the Model that `build` makes of a Library's own types, as [`Self::add_model`] does.
    pub(crate) fn add_declared_model(&self, build: impl FnOnce(TypeId) -> Model) -> Arc<Model> {
        let model: Result<_, std::convert::Infallible> = self.add_model(|first| Ok(build(first)));
        match model {
            Ok(model) => model,
            Err(never) => match never {},
        }
    }

    /// The Model that `ty` is a named type of; `None` for a System, composite, or error type.
    pub(crate) fn model(&self, ty: TypeId) -> Option<Arc<Model>> {
        if !ty.is_model() {
            return None;
        }
        let models = self.models.read().unwrap_or_else(PoisonError::into_inner);
        let after = models.partition_point(|model| model.end() <= ty);
        models.get(after).cloned()
    }

    /// The type-precedence category of a named type.
    pub(crate) fn kind(&self, catalog: &Catalog, ty: TypeId) -> Option<Kind> {
        if ty.is_model() {
            return self.model(ty)?.type_at(ty).map(|ty| ty.kind);
        }
        catalog.named(ty).map(|named| named.kind)
    }

    /// The direct supertype of a named type; `None` only for `Any`.
    pub(crate) fn base(&self, catalog: &Catalog, ty: TypeId) -> Option<TypeId> {
        if ty.is_model() {
            return self.model(ty)?.type_at(ty).map(ModelType::base);
        }
        catalog.named(ty).and_then(|named| named.base)
    }

    /// `List<element>`. A list of the error type is the error type.
    pub(crate) fn list(&self, element: TypeId) -> TypeId {
        if element == TypeId::ERROR {
            return TypeId::ERROR;
        }
        self.intern(Shape::List(element))
    }

    /// `Interval<point>`. An interval of the error type is the error type.
    pub(crate) fn interval(&self, point: TypeId) -> TypeId {
        if point == TypeId::ERROR {
            return TypeId::ERROR;
        }
        self.intern(Shape::Interval(point))
    }

    /// A tuple type with `elements`, in declaration order. A tuple with an element of the error
    /// type is the error type.
    pub(crate) fn tuple(&self, elements: Vec<(String, TypeId)>) -> TypeId {
        if elements.iter().any(|&(_, ty)| ty == TypeId::ERROR) {
            return TypeId::ERROR;
        }
        self.intern(Shape::Tuple(elements.into()))
    }

    /// The choice of `alternatives`, with choices among them flattened and duplicates dropped; of
    /// only one, that type itself. `None` of no alternatives. A choice with the error type among
    /// its alternatives is the error type.
    pub(crate) fn choice(
        &self,
        catalog: &Catalog,
        alternatives: impl IntoIterator<Item = TypeId>,
    ) -> Option<TypeId> {
        let mut flat: Vec<(String, TypeId)> = Vec::new();
        for ty in alternatives {
            if ty == TypeId::ERROR {
                return Some(TypeId::ERROR);
            }
            let members = self.alternatives(ty);
            for &member in members.as_deref().unwrap_or(&[ty]) {
                if !flat.iter().any(|&(_, other)| other == member) {
                    flat.push((self.sort_key(catalog, member), member));
                }
            }
        }
        if let [(_, only)] = flat.as_slice() {
            return Some(*only);
        }
        // Two models of one name are told apart by their namespaces, not by which came first.
        flat.sort_unstable_by(|a, b| {
            let namespaces = || self.namespaces(a.1).cmp(&self.namespaces(b.1));
            a.0.cmp(&b.0).then_with(namespaces).then(a.1.cmp(&b.1))
        });
        let members: Arc<[TypeId]> = flat.into_iter().map(|(_, ty)| ty).collect();
        (!members.is_empty()).then(|| self.intern(Shape::Choice(members)))
    }

    /// The namespace of each Model type in `ty`, in the order that [`Self::sort_key`] names them.
    fn namespaces(&self, ty: TypeId) -> Vec<String> {
        match self.shape(ty) {
            Some(Shape::Named(named)) => {
                let model = self.model(named);
                model.map(|model| model.url.clone()).into_iter().collect()
            }
            Some(Shape::List(inner) | Shape::Interval(inner)) => self.namespaces(inner),
            Some(Shape::Tuple(elements)) => {
                let types = elements.iter().map(|&(_, ty)| ty);
                types.flat_map(|ty| self.namespaces(ty)).collect()
            }
            Some(Shape::Choice(members)) => {
                let types = members.iter().copied();
                types.flat_map(|ty| self.namespaces(ty)).collect()
            }
            None => Vec::new(),
        }
    }

    /// The translator's spelling of a type, which it orders a choice's alternatives by.
    fn sort_key(&self, catalog: &Catalog, ty: TypeId) -> String {
        match self.shape(ty) {
            Some(Shape::Named(named)) if !named.is_model() => {
                format!("System.{}", self.display(catalog, ty))
            }
            Some(Shape::List(element)) => format!("list<{}>", self.sort_key(catalog, element)),
            Some(Shape::Interval(point)) => format!("interval<{}>", self.sort_key(catalog, point)),
            Some(Shape::Tuple(elements)) => {
                let elements: Vec<String> = elements
                    .iter()
                    .map(|(name, ty)| format!("{name}:{}", self.sort_key(catalog, *ty)))
                    .collect();
                format!("tuple{{{}}}", elements.join(","))
            }
            Some(Shape::Choice(members)) => {
                let members: Vec<String> = members
                    .iter()
                    .map(|&member| self.sort_key(catalog, member))
                    .collect();
                format!("choice<{}>", members.join(","))
            }
            Some(Shape::Named(_)) | None => self.display(catalog, ty),
        }
    }

    fn intern(&self, shape: Shape) -> TypeId {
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
        composites.shapes.push(shape.clone());
        composites.ids.insert(shape, id);
        id
    }

    /// The shape of `ty`, or `None` for the error type.
    pub(crate) fn shape(&self, ty: TypeId) -> Option<Shape> {
        if ty == TypeId::ERROR {
            return None;
        }
        if ty.0 < COMPOSITE_BASE {
            return Some(Shape::Named(ty));
        }
        self.composites
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .shapes
            .get((ty.0 - COMPOSITE_BASE) as usize)
            .cloned()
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

    /// The elements, if `ty` is a tuple type.
    pub(crate) fn elements(&self, ty: TypeId) -> Option<Elements> {
        match self.shape(ty) {
            Some(Shape::Tuple(elements)) => Some(elements),
            _ => None,
        }
    }

    /// The alternatives, if `ty` is a choice.
    pub(crate) fn alternatives(&self, ty: TypeId) -> Option<Arc<[TypeId]>> {
        match self.shape(ty) {
            Some(Shape::Choice(members)) => Some(members),
            _ => None,
        }
    }

    /// Whether `sub` is `sup` or one of its subtypes. Every type is a subtype of `Any`, and
    /// lists and intervals are covariant. A tuple type is a subtype of another with the same
    /// element names whose element types are each a supertype, in any order, as the translator
    /// compares them (`TupleType.isSubTypeOf`). A choice is a subtype of a type that each of its
    /// alternatives is a subtype of, and of a choice that has a supertype of each (ADR 0008);
    /// nothing else is a subtype of a choice, as a value needs a cast to become one.
    pub(crate) fn is_subtype(&self, catalog: &Catalog, sub: TypeId, sup: TypeId) -> bool {
        if sub == TypeId::ERROR || sup == TypeId::ERROR {
            return false;
        }
        if sub == sup || sup == TypeId::ANY {
            return true;
        }
        match (self.shape(sub), self.shape(sup)) {
            (Some(Shape::Named(_)), Some(Shape::Named(_))) => {
                let mut current = self.base(catalog, sub);
                while let Some(ty) = current {
                    if ty == sup {
                        return true;
                    }
                    current = self.base(catalog, ty);
                }
                false
            }
            (Some(Shape::List(sub)), Some(Shape::List(sup)))
            | (Some(Shape::Interval(sub)), Some(Shape::Interval(sup))) => {
                self.is_subtype(catalog, sub, sup)
            }
            (Some(Shape::Tuple(sub)), Some(Shape::Tuple(sup))) => {
                sub.len() == sup.len()
                    && sorted(&sub)
                        .iter()
                        .zip(sorted(&sup))
                        .all(|(a, b)| a.0 == b.0 && self.is_subtype(catalog, a.1, b.1))
            }
            (Some(Shape::Choice(sub)), Some(Shape::Choice(sup))) => sub
                .iter()
                .all(|&ty| sup.iter().any(|&sup| self.is_subtype(catalog, ty, sup))),
            (Some(Shape::Choice(sub)), Some(_)) => {
                sub.iter().all(|&ty| self.is_subtype(catalog, ty, sup))
            }
            _ => false,
        }
    }

    /// The translator's type-precedence score, used to break ties between overloads.
    pub(crate) fn precedence(&self, catalog: &Catalog, ty: TypeId) -> u32 {
        match self.shape(ty) {
            Some(Shape::Named(named)) => self
                .kind(catalog, named)
                .map_or(Kind::OTHER_PRECEDENCE, Kind::precedence),
            Some(Shape::List(_)) => Kind::LIST_PRECEDENCE,
            Some(Shape::Interval(_)) => Kind::INTERVAL_PRECEDENCE,
            Some(Shape::Tuple(_)) => Kind::TUPLE_PRECEDENCE,
            Some(Shape::Choice(_)) => Kind::CHOICE_PRECEDENCE,
            None => Kind::OTHER_PRECEDENCE,
        }
    }

    /// The type as CQL writes it, for Diagnostics.
    pub(crate) fn display(&self, catalog: &Catalog, ty: TypeId) -> String {
        match self.shape(ty) {
            Some(Shape::Named(named)) if named.is_model() => self
                .model(named)
                .and_then(|model| {
                    let ty = model.type_at(named)?;
                    Some(format!("{}.{}", model.name, ty.name))
                })
                .unwrap_or_else(|| "<error>".to_owned()),
            Some(Shape::Named(named)) => catalog
                .named(named)
                .map_or_else(|| "<error>".to_owned(), |named| named.name.to_owned()),
            Some(Shape::List(element)) => format!("List<{}>", self.display(catalog, element)),
            Some(Shape::Interval(point)) => {
                format!("Interval<{}>", self.display(catalog, point))
            }
            Some(Shape::Tuple(elements)) if elements.is_empty() => "Tuple { }".to_owned(),
            Some(Shape::Tuple(elements)) => {
                let elements: Vec<String> = elements
                    .iter()
                    .map(|(name, ty)| format!("{name} {}", self.display(catalog, *ty)))
                    .collect();
                format!("Tuple {{ {} }}", elements.join(", "))
            }
            Some(Shape::Choice(members)) => {
                let members: Vec<String> = members
                    .iter()
                    .map(|&member| self.display(catalog, member))
                    .collect();
                format!("Choice<{}>", members.join(", "))
            }
            None => "<error>".to_owned(),
        }
    }
}

/// Tuple elements ordered by name.
fn sorted(elements: &[(String, TypeId)]) -> Vec<&(String, TypeId)> {
    let mut sorted: Vec<_> = elements.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    sorted
}

#[cfg(test)]
mod tests {
    use super::{Shape, TypeId, Types};
    use crate::catalog::SYSTEM;

    #[test]
    fn subtyping_walks_the_base_chain() {
        let types = Types::default();
        assert!(types.is_subtype(&SYSTEM, TypeId::BOOLEAN, TypeId::ANY));
        assert!(types.is_subtype(&SYSTEM, TypeId::VALUE_SET, TypeId::VOCABULARY));
        assert!(!types.is_subtype(&SYSTEM, TypeId::VOCABULARY, TypeId::VALUE_SET));
        assert!(!types.is_subtype(&SYSTEM, TypeId::ANY, TypeId::BOOLEAN));
        assert!(!types.is_subtype(&SYSTEM, TypeId::INTEGER, TypeId::DECIMAL));
    }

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

    #[test]
    fn choices_are_flattened_deduplicated_and_ordered() {
        let types = Types::default();
        let choice = |members: &[TypeId]| types.choice(&SYSTEM, members.iter().copied());
        let Some(ab) = choice(&[TypeId::STRING, TypeId::INTEGER, TypeId::STRING]) else {
            unreachable!("a choice of two types")
        };
        assert_eq!(choice(&[TypeId::INTEGER, TypeId::STRING]), Some(ab));
        assert_eq!(choice(&[ab, TypeId::INTEGER]), Some(ab));
        assert_eq!(choice(&[TypeId::INTEGER]), Some(TypeId::INTEGER));
        assert_eq!(choice(&[]), None);
        assert_eq!(
            choice(&[TypeId::INTEGER, TypeId::ERROR]),
            Some(TypeId::ERROR)
        );
        assert_eq!(types.display(&SYSTEM, ab), "Choice<Integer, String>");
        let Some(abc) = choice(&[ab, types.list(TypeId::CODE)]) else {
            unreachable!("a choice of three types")
        };
        assert_eq!(
            types.display(&SYSTEM, abc),
            "Choice<Integer, String, List<Code>>"
        );
        assert!(types.is_subtype(&SYSTEM, ab, abc));
        assert!(!types.is_subtype(&SYSTEM, abc, ab));
        assert!(!types.is_subtype(&SYSTEM, TypeId::INTEGER, ab));
        assert!(types.is_subtype(&SYSTEM, ab, TypeId::ANY));
        let Some(vocabularies) = choice(&[TypeId::VALUE_SET, TypeId::CODE_SYSTEM]) else {
            unreachable!("a choice of two types")
        };
        assert!(types.is_subtype(&SYSTEM, vocabularies, TypeId::VOCABULARY));
    }

    #[test]
    fn tuples_are_interned_by_element_order_and_subtype_by_name() {
        let types = Types::default();
        let element = |name: &str, ty| (name.to_owned(), ty);
        let ab = types.tuple(vec![
            element("a", TypeId::INTEGER),
            element("b", TypeId::STRING),
        ]);
        assert_eq!(
            types.tuple(vec![
                element("a", TypeId::INTEGER),
                element("b", TypeId::STRING)
            ]),
            ab
        );
        let ba_any = types.tuple(vec![
            element("b", TypeId::ANY),
            element("a", TypeId::INTEGER),
        ]);
        assert_ne!(ab, ba_any);
        assert!(types.is_subtype(&SYSTEM, ab, ba_any));
        assert!(!types.is_subtype(&SYSTEM, ba_any, ab));
        let a = types.tuple(vec![element("a", TypeId::INTEGER)]);
        assert!(!types.is_subtype(&SYSTEM, a, ab));
        assert_eq!(types.display(&SYSTEM, ab), "Tuple { a Integer, b String }");
        assert_eq!(
            types.tuple(vec![element("a", TypeId::ERROR)]),
            TypeId::ERROR
        );
    }
}
