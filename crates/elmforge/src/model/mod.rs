//! Models: the types a Model Info declares, indexed for lookup (ADR 0003, #15).
//!
//! A [`Model`] is built once per [`Cache`](crate::Cache) from its [`info::ModelInfo`]. Building
//! it resolves every base type; a class's elements are resolved when one is first asked for.

mod info;
mod load;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub(crate) use load::{Loaded, Loader};

use self::info::{ElementInfo, Problem, Specifier};
use crate::catalog::{Kind, SYSTEM};
use crate::source::{SourceId, TextRange};
use crate::types::{TypeId, Types};

/// The version of the built-in System Model Info.
pub(crate) const SYSTEM_VERSION: &str = "1.0.0";

/// A loaded Model Info.
#[derive(Debug)]
pub(crate) struct Model {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    /// The namespace its type names are in.
    pub(crate) url: String,
    pub(crate) source: SourceId,
    /// The id of `types[0]`; the rest follow.
    first: TypeId,
    types: Vec<ModelType>,
    names: HashMap<String, TypeId>,
    /// Each label's types: more than one makes the label ambiguous.
    labels: HashMap<String, Vec<TypeId>>,
    /// The Models it requires, other than System, which every Model is linked to.
    pub(crate) required: Vec<Arc<Model>>,
}

/// A named type of a Model.
#[derive(Debug)]
pub(crate) struct ModelType {
    /// The name without the model qualifier.
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) base: TypeId,
    infos: Vec<ElementInfo>,
    elements: OnceLock<Vec<Element>>,
}

/// An element of a class, with its type resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) ty: ElementType,
    /// The `element` start tag, in the Model's source.
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ElementType {
    Type(TypeId),
    /// A type that could not be resolved, by the name that failed; `None` when the element names
    /// no type. Either way the element is `System.Any` (#15, decision 13).
    Unresolved(Option<String>),
    /// A type Elmforge cannot represent yet: a choice, or a generic type's parameter.
    Unsupported(&'static str),
}

/// Why a specifier has no type.
enum Unresolvable {
    Name(String),
    Missing,
    Unsupported(&'static str),
}

impl Model {
    /// Indexes `info`, whose types take the ids from `first`. A base type that does not resolve,
    /// or that leads back to itself, makes the Model Info malformed: every subtype check depends
    /// on it.
    fn build(
        info: info::ModelInfo,
        source: SourceId,
        required: Vec<Arc<Self>>,
        first: TypeId,
    ) -> Result<Self, Problem> {
        let mut model = Self {
            name: info.name,
            version: info.version,
            url: info.url,
            source,
            first,
            types: Vec::with_capacity(info.types.len()),
            names: HashMap::with_capacity(info.types.len()),
            labels: HashMap::new(),
            required,
        };
        for (index, ty) in info.types.iter().enumerate() {
            let id = first.offset(index);
            // The first of several types with one name keeps it.
            model.names.entry(ty.name.clone()).or_insert(id);
            if let Some(label) = &ty.label {
                model.labels.entry(label.clone()).or_default().push(id);
            }
        }
        let mut ranges = Vec::with_capacity(info.types.len());
        for ty in info.types {
            let base = match &ty.base {
                None => TypeId::ANY,
                Some(Specifier::Named(name)) => model.resolve(name).ok_or_else(|| {
                    Problem::malformed(
                        format!("the base type `{name}` of `{}` is not declared", ty.name),
                        ty.range,
                    )
                })?,
                Some(_) => {
                    return Err(Problem::malformed(
                        format!("the base type of `{}` is not a named type", ty.name),
                        ty.range,
                    ));
                }
            };
            ranges.push(ty.range);
            model.types.push(ModelType {
                name: ty.name,
                kind: ty.kind,
                base,
                infos: ty.elements,
                elements: OnceLock::new(),
            });
        }
        model.check_bases(&ranges)?;
        Ok(model)
    }

    /// Reports a type whose base types lead back to it.
    fn check_bases(&self, ranges: &[TextRange]) -> Result<(), Problem> {
        // The walk that first reached each type: one that meets its own mark has gone round.
        let mut reached = vec![None; self.types.len()];
        for start in 0..self.types.len() {
            let mut at = start;
            while reached[at].is_none() {
                reached[at] = Some(start);
                match self.index_of(self.types[at].base) {
                    Some(base) => at = base,
                    None => break,
                }
                if reached[at] == Some(start) {
                    return Err(Problem::malformed(
                        format!(
                            "the base types of `{}` lead back to it",
                            self.types[at].name
                        ),
                        ranges[at],
                    ));
                }
            }
        }
        Ok(())
    }

    /// The index of `ty` in this Model.
    pub(crate) fn index_of(&self, ty: TypeId) -> Option<usize> {
        ty.offset_from(self.first)
            .filter(|&index| index < self.types.len())
    }

    /// The type with id `ty`, if it is this Model's.
    pub(crate) fn type_at(&self, ty: TypeId) -> Option<&ModelType> {
        self.types.get(self.index_of(ty)?)
    }

    /// The first id after this Model's types.
    pub(crate) fn end(&self) -> TypeId {
        self.first.offset(self.types.len())
    }

    /// The types a name in CQL may mean: those with that label, else the one with that name.
    /// Both match exactly, whatever `caseSensitive` says: CQL is case-sensitive, and the
    /// attribute can only ask for that.
    pub(crate) fn lookup(&self, name: &str) -> Vec<TypeId> {
        match self.labels.get(name) {
            Some(types) => types.clone(),
            None => self.names.get(name).copied().into_iter().collect(),
        }
    }

    /// The type a name in the Model Info means: one of this Model's, qualified or not, or a
    /// qualified one of a Model it requires or of System.
    fn resolve(&self, name: &str) -> Option<TypeId> {
        if let Some((qualifier, rest)) = name.split_once('.') {
            if qualifier == self.name {
                return self.names.get(rest).copied();
            }
            if let Some(model) = self.required.iter().find(|model| model.name == qualifier) {
                return model.names.get(rest).copied();
            }
            if qualifier == "System" {
                return SYSTEM.type_named(rest);
            }
        }
        self.names.get(name).copied()
    }

    fn resolve_specifier(
        &self,
        types: &Types,
        specifier: &Specifier,
    ) -> Result<TypeId, Unresolvable> {
        match specifier {
            Specifier::Named(name) => self
                .resolve(name)
                .ok_or_else(|| Unresolvable::Name(name.clone())),
            Specifier::List(element) => Ok(types.list(self.resolve_specifier(types, element)?)),
            Specifier::Interval(point) => Ok(types.interval(self.resolve_specifier(types, point)?)),
            Specifier::Tuple(elements) => Ok(types.tuple(
                elements
                    .iter()
                    .map(|(name, ty)| Ok((name.clone(), self.resolve_specifier(types, ty)?)))
                    .collect::<Result<_, _>>()?,
            )),
            Specifier::Choice(choices) => {
                // A name that does not resolve is reported even though the choice itself has no
                // type yet.
                for choice in choices {
                    if let Err(Unresolvable::Name(name)) = self.resolve_specifier(types, choice) {
                        return Err(Unresolvable::Name(name));
                    }
                }
                Err(Unresolvable::Unsupported("choice types"))
            }
            Specifier::Missing => Err(Unresolvable::Missing),
            Specifier::Generic => Err(Unresolvable::Unsupported("generic Model Info types")),
        }
    }

    /// The elements `ty` itself declares, resolved on first use; `None` for a type of another
    /// Model.
    pub(crate) fn elements(&self, types: &Types, ty: TypeId) -> Option<&[Element]> {
        let ty = self.type_at(ty)?;
        Some(ty.elements.get_or_init(|| {
            ty.infos
                .iter()
                .map(|info| Element {
                    name: info.name.clone(),
                    ty: match &info.specifier {
                        None => ElementType::Unresolved(None),
                        Some(specifier) => match self.resolve_specifier(types, specifier) {
                            Ok(ty) => ElementType::Type(ty),
                            Err(Unresolvable::Missing) => ElementType::Unresolved(None),
                            Err(Unresolvable::Name(name)) => ElementType::Unresolved(Some(name)),
                            Err(Unresolvable::Unsupported(what)) => ElementType::Unsupported(what),
                        },
                    },
                    range: info.range,
                })
                .collect()
        }))
    }
}
