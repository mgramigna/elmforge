//! Models: the types a Model Info declares, indexed for lookup (ADR 0003, #15).
//!
//! A [`Model`] is built once per [`Cache`](crate::Cache) from its [`info::ModelInfo`]. Building
//! it resolves every base type; a class's elements are resolved when one is first asked for.
//!
//! The class types a Library declares (CQL 2.0) make a Model too, so everything that works on a
//! Model Info's types works on them. The checker resolves their bases and elements, since they
//! are named as the Library names types, and gives them to the Model once every type has an id. So
//! it does with the contexts that the Library declares.

mod info;
mod load;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub(crate) use load::{Loaded, Loader, described};

use self::info::{ElementInfo, Problem, Specifier};
use crate::catalog::{Kind, SYSTEM};
use crate::source::{SourceId, TextRange};
use crate::syntax::ast::CodePath;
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
    /// Its Model Info's source; `None` for the types a Library declares, which compiles of
    /// different texts share.
    pub(crate) source: Option<SourceId>,
    /// The id of `types[0]`; the rest follow.
    first: TypeId,
    types: Vec<ModelType>,
    names: HashMap<String, TypeId>,
    /// Each label's types: more than one makes the label ambiguous.
    labels: HashMap<String, Vec<TypeId>>,
    /// Its implicit conversions, by the type each converts from.
    conversions: HashMap<TypeId, Vec<ModelConversion>>,
    /// Empty only for the contexts a Library declares before the checker has resolved them.
    contexts: OnceLock<HashMap<String, ModelContext>>,
    /// Whether a retrieve's terminology must be comparable with its code path.
    pub(crate) strict_retrieves: bool,
    /// The Models it requires, other than System, which every Model is linked to.
    pub(crate) required: Vec<Arc<Model>>,
}

/// A named type of a Model.
#[derive(Debug)]
pub(crate) struct ModelType {
    /// The name without the model qualifier.
    pub(crate) name: String,
    pub(crate) kind: Kind,
    /// Empty only for a declared type the checker has not resolved, or whose base failed.
    base: OnceLock<TypeId>,
    /// The identifier of a class, a profile's URL.
    pub(crate) identifier: Option<String>,
    /// Whether a retrieve may name it.
    pub(crate) retrievable: bool,
    /// The path that a retrieve's terminology filters by when it names none.
    pub(crate) code_path: Option<CodePath>,
    infos: Vec<ElementInfo>,
    elements: OnceLock<Vec<Element>>,
}

/// What identifies a class type that a Library declares, before its base and elements resolve.
#[derive(Debug)]
pub(crate) struct DeclaredType {
    /// The name without the Library's.
    pub(crate) name: String,
    pub(crate) label: Option<String>,
    pub(crate) identifier: Option<String>,
    pub(crate) retrievable: bool,
    pub(crate) code_path: Option<CodePath>,
}

impl ModelType {
    /// The direct supertype.
    pub(crate) fn base(&self) -> TypeId {
        self.base.get().copied().unwrap_or(TypeId::ANY)
    }
}

/// A context a Model declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelContext {
    /// The type of its subject.
    pub(crate) subject: TypeId,
    /// The path of each element of its key from the subject, as element names. Empty when a Model
    /// Info does not say.
    pub(crate) keys: Vec<Vec<String>>,
    /// The path of the subject's birth date.
    pub(crate) birth_date: Option<String>,
}

/// An implicit conversion by a function of a Library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelConversion {
    pub(crate) from: TypeId,
    pub(crate) to: TypeId,
    pub(crate) library: String,
    pub(crate) function: String,
    /// Its position in the Model Info.
    position: usize,
}

impl ModelConversion {
    /// Whether `other` converts by the same function.
    pub(crate) fn same_function(&self, other: &Self) -> bool {
        (&self.library, &self.function) == (&other.library, &other.function)
    }
}

/// A conversion that a Library declares (CQL 2.0), as the Library that uses it sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeclaredConversion {
    pub(crate) from: TypeId,
    pub(crate) to: TypeId,
    /// Whether it applies without a `convert`.
    pub(crate) implicit: bool,
    pub(crate) function: ConversionFunction,
}

/// The declared conversions in effect in a Library, by the type they convert.
#[derive(Debug, Default)]
pub(crate) struct DeclaredConversions {
    /// In the order of their declarations, the Library's own first.
    all: Vec<DeclaredConversion>,
    /// The positions of those from a named type.
    named: HashMap<TypeId, Vec<usize>>,
    /// The positions of the others.
    structured: Vec<usize>,
}

impl DeclaredConversions {
    /// Returns its position.
    pub(crate) fn push(&mut self, conversion: DeclaredConversion) -> usize {
        let position = self.all.len();
        if conversion.from.is_named() {
            self.named
                .entry(conversion.from)
                .or_default()
                .push(position);
        } else {
            self.structured.push(position);
        }
        self.all.push(conversion);
        position
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub(crate) fn all(&self) -> &[DeclaredConversion] {
        &self.all
    }

    pub(crate) fn get_mut(&mut self, position: usize) -> Option<&mut DeclaredConversion> {
        self.all.get_mut(position)
    }

    /// Those from exactly the named type `from`, or every one from a structured type if it is one,
    /// with their positions.
    pub(crate) fn like(
        &self,
        from: TypeId,
    ) -> impl Iterator<Item = (usize, &DeclaredConversion)> + use<'_> {
        let positions = if from.is_named() {
            self.named.get(&from).map_or(&[][..], Vec::as_slice)
        } else {
            &self.structured
        };
        let conversions = positions.iter();
        conversions.filter_map(|&position| Some((position, self.all.get(position)?)))
    }
}

/// The function of a [`DeclaredConversion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConversionFunction {
    /// The Library's own, by its definition's index.
    Own(usize),
    /// An included Library's, by the index of the `include`.
    Included {
        include: usize,
        name: String,
        params: Vec<TypeId>,
    },
    /// One of a Library that only an included Library includes.
    NotIncluded { library: String, name: String },
    /// One that failed, or that cannot convert these types, which has been reported.
    Failed,
}

/// An element of a class, with its type resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) ty: ElementType,
    /// Whether the Model Info forbids referring to it.
    pub(crate) prohibited: bool,
    /// The `element` start tag, in the Model's source, if it has one.
    pub(crate) range: Option<TextRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ElementType {
    Type(TypeId),
    /// A type that could not be resolved, by the name that failed; `None` when the element names
    /// no type. Either way the element is `System.Any` (#15, decision 13).
    Unresolved(Option<String>),
    /// A type Elmforge cannot represent yet: a generic type or its parameter.
    Unsupported(&'static str),
}

/// Why a specifier has no type.
enum Unresolvable {
    Name(String),
    Missing,
    Unsupported(&'static str),
}

impl Model {
    /// The Model of the class types a Library declares, whose types take the ids from `first`. The
    /// Library identifies it: its name is the Library's, and so is its namespace, as the Library
    /// is in none (03-developersguide#model-metadata).
    pub(crate) fn declared_by(
        library: &str,
        version: Option<&str>,
        declared: Vec<DeclaredType>,
        strict_retrieves: bool,
        first: TypeId,
    ) -> Self {
        let mut model = Self {
            name: library.to_owned(),
            version: version.map(str::to_owned),
            url: library.to_owned(),
            source: None,
            first,
            types: Vec::with_capacity(declared.len()),
            names: HashMap::with_capacity(declared.len()),
            labels: HashMap::new(),
            conversions: HashMap::new(),
            contexts: OnceLock::new(),
            strict_retrieves,
            required: Vec::new(),
        };
        for (index, ty) in declared.into_iter().enumerate() {
            let id = first.offset(index);
            model.names.entry(ty.name.clone()).or_insert(id);
            if let Some(label) = ty.label {
                model.labels.entry(label).or_default().push(id);
            }
            model.types.push(ModelType {
                name: ty.name,
                kind: Kind::Class,
                base: OnceLock::new(),
                identifier: ty.identifier,
                retrievable: ty.retrievable,
                // Compiles of different texts share the Model, so it says nothing of the source.
                code_path: ty.code_path.map(|path| path.at(TextRange::default())),
                infos: Vec::new(),
                elements: OnceLock::new(),
            });
        }
        model
    }

    /// Gives a type of [`Self::declared_by`] its base. Every compile sharing the Model does so
    /// before it reads one, and gives the same: a [`DeclaredKey`](crate::options::DeclaredKey) has
    /// all that it depends on. So the first stays, and none sees a type that is not resolved.
    pub(crate) fn define_base(&self, ty: TypeId, base: TypeId) {
        if let Some(ty) = self.type_at(ty) {
            let kept = *ty.base.get_or_init(|| base);
            debug_assert_eq!(kept, base, "the base of `{}`", ty.name);
        }
    }

    /// Gives a type of [`Self::declared_by`] its elements, as [`Self::define_base`] its base.
    pub(crate) fn define_elements(&self, ty: TypeId, elements: &[Element]) {
        if let Some(ty) = self.type_at(ty) {
            let kept = ty.elements.get_or_init(|| elements.to_vec());
            debug_assert_eq!(kept, elements, "the elements of `{}`", ty.name);
        }
    }

    /// Gives a Model of [`Self::declared_by`] its contexts, as [`Self::define_base`] a type its
    /// base.
    pub(crate) fn define_contexts(&self, contexts: &HashMap<String, ModelContext>) {
        let kept = self.contexts.get_or_init(|| contexts.clone());
        debug_assert_eq!(kept, contexts, "the contexts of `{}`", self.name);
    }

    /// The id of its first type; of a Model without types, that of the next Model.
    pub(crate) fn first(&self) -> TypeId {
        self.first
    }

    /// Indexes `info`, whose types take the ids from `first`. A base type that does not resolve,
    /// or that leads back to itself, makes the Model Info malformed: every subtype check depends
    /// on it.
    fn build(
        types: &Types,
        info: info::ModelInfo,
        source: SourceId,
        required: Vec<Arc<Self>>,
        first: TypeId,
    ) -> Result<Self, Problem> {
        let mut model = Self {
            name: info.name,
            version: info.version,
            url: info.url,
            source: Some(source),
            first,
            types: Vec::with_capacity(info.types.len()),
            names: HashMap::with_capacity(info.types.len()),
            labels: HashMap::new(),
            conversions: HashMap::new(),
            contexts: OnceLock::new(),
            strict_retrieves: info.strict_retrieves,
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
                base: OnceLock::from(base),
                identifier: ty.identifier,
                retrievable: ty.retrievable,
                code_path: ty
                    .code_path
                    .map(|path| CodePath::dotted(&path, TextRange::default())),
                infos: ty.elements,
                elements: OnceLock::new(),
            });
        }
        model.check_bases(&ranges)?;
        for (position, conversion) in info.conversions.into_iter().enumerate() {
            model.add_conversion(types, conversion, position)?;
        }
        let mut contexts = HashMap::with_capacity(info.contexts.len());
        for context in info.contexts {
            let subject = model.declared(types, &context.ty, context.range)?;
            let keys = context.keys.iter();
            contexts.entry(context.name).or_insert(ModelContext {
                subject,
                keys: keys
                    .map(|key| key.split('.').map(str::to_owned).collect())
                    .collect(),
                birth_date: context.birth_date,
            });
        }
        model.contexts = OnceLock::from(contexts);
        Ok(model)
    }

    /// The type of a specifier that must have one.
    fn declared(
        &self,
        types: &Types,
        specifier: &Specifier,
        range: TextRange,
    ) -> Result<TypeId, Problem> {
        // A choice is ordered by its alternatives' names, which need the Model this builds.
        if specifier.has_choice() {
            return Err(Problem::unsupported("a conversion of a choice type", range));
        }
        self.resolve_specifier(types, specifier)
            .map_err(|problem| match problem {
                Unresolvable::Name(name) => {
                    Problem::malformed(format!("the type `{name}` is not declared"), range)
                }
                Unresolvable::Missing => Problem::malformed("a type is missing", range),
                Unresolvable::Unsupported(what) => Problem::unsupported(what, range),
            })
    }

    /// Indexes a conversion. A second one between the same types would make every use of either
    /// ambiguous.
    fn add_conversion(
        &mut self,
        types: &Types,
        info: info::ConversionInfo,
        position: usize,
    ) -> Result<(), Problem> {
        let from = self.declared(types, &info.from, info.range)?;
        let to = self.declared(types, &info.to, info.range)?;
        let conversions = self.conversions.entry(from).or_default();
        if conversions.iter().any(|other| other.to == to) {
            return Err(Problem::malformed(
                "another conversion is declared between these types",
                info.range,
            ));
        }
        conversions.push(ModelConversion {
            from,
            to,
            library: info.library,
            function: info.function,
            position,
        });
        Ok(())
    }

    /// The implicit conversions it declares from exactly `from`.
    pub(crate) fn conversions(&self, from: TypeId) -> &[ModelConversion] {
        self.conversions.get(&from).map_or(&[], Vec::as_slice)
    }

    /// Every implicit conversion it declares, in source order.
    pub(crate) fn all_conversions(&self) -> Vec<&ModelConversion> {
        let mut conversions: Vec<_> = self.conversions.values().flatten().collect();
        conversions.sort_unstable_by_key(|conversion| conversion.position);
        conversions
    }

    /// Every context it declares, by name, in no order.
    pub(crate) fn contexts(&self) -> impl Iterator<Item = (&String, &ModelContext)> {
        self.contexts.get().into_iter().flatten()
    }

    /// The context it declares as `name`.
    pub(crate) fn context(&self, name: &str) -> Option<&ModelContext> {
        self.contexts.get()?.get(name)
    }

    /// Reports a type whose base types lead back to it.
    fn check_bases(&self, ranges: &[TextRange]) -> Result<(), Problem> {
        // The walk that first reached each type: one that meets its own mark has gone round.
        let mut reached = vec![None; self.types.len()];
        for start in 0..self.types.len() {
            let mut at = start;
            while reached[at].is_none() {
                reached[at] = Some(start);
                match self.index_of(self.types[at].base()) {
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
        match self.labelled(name) {
            [] => self.named(name).into_iter().collect(),
            types => types.to_vec(),
        }
    }

    /// The types with the label `label`.
    pub(crate) fn labelled(&self, label: &str) -> &[TypeId] {
        self.labels.get(label).map_or(&[], Vec::as_slice)
    }

    /// The type with the name `name`, whatever its label.
    pub(crate) fn named(&self, name: &str) -> Option<TypeId> {
        self.names.get(name).copied()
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
                let choices = choices
                    .iter()
                    .map(|choice| self.resolve_specifier(types, choice))
                    .collect::<Result<Vec<_>, _>>()?;
                types.choice(&SYSTEM, choices).ok_or(Unresolvable::Missing)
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
                    prohibited: info.prohibited,
                    range: Some(info.range),
                })
                .collect()
        }))
    }
}
