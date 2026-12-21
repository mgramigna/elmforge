//! The class types a Library declares with `define type` (CQL 2.0,
//! 03-developersguide#defining-class-types).
//!
//! They make a [`Model`] of their own, identified by the Library, so element access, subtyping,
//! overloads, and instance selectors treat them as a Model Info's classes. Types may refer to
//! each other in any order (ADR 0008): every type gets its id first, then its base, then its
//! elements.
//!
//! A type name is looked up in the Library's own types as in one more declared model. So it takes
//! precedence over a System type, and is ambiguous with a type of a used model unless it is
//! qualified, by the Library's name for its own. A declared name may have dots, and is looked up
//! by the whole of it too.
//!
//! The types of an included Library are those of one more model too, which goes by the Library's
//! local name (03-developersguide#multiple-data-models). Its [`Interface`] has the Model itself, so
//! they are the same types in every Library that includes it.
//!
//! The contexts a Library declares, and how its types relate to contexts, are in
//! [`super::declared_context`].
//!
//! A type whose base is missing, or whose bases lead back to it, has no ELM and no hierarchy to
//! check against. References to it, and types that extend it, fail silently once that is
//! reported (ADR 0007).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::declared_context::{CheckedContext, CheckedRelationship};
use super::declared_conversion::CheckedConversion;
use super::{CheckedTypeSpec, Checker};
use crate::bind::Binding;
use crate::catalog::{Kind, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::interface::{DeclaredTypes, IncludedTypes, Interface};
use crate::model::{DeclaredType, Element, ElementType, Loaded, Model};
use crate::options::{Cache, DeclaredKey, DeclaredTypeKey, IncludedModel, ModelTags, UsedTypes};
use crate::source::{Source, Span, TextRange};
use crate::syntax::ast::{self, CodePath, TypeDef};
use crate::syntax::{Tag, tag_path};
use crate::types::TypeId;

/// The tags of an element that change what it means.
const ELEMENT_TAGS: [&str; 6] = ["prohibited", "oneBased", "target", "min", "max", "binding"];

/// A class type as the ELM `ClassInfoDef` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedType {
    /// The name without the Library's.
    pub(crate) name: String,
    pub(crate) label: Option<String>,
    pub(crate) identifier: Option<String>,
    pub(crate) retrievable: bool,
    pub(crate) code_path: Option<String>,
    /// The `extends` type; `System.Any` without one.
    pub(crate) base: Option<CheckedTypeSpec>,
    pub(crate) elements: Vec<CheckedElement>,
    pub(crate) relationships: Vec<CheckedRelationship>,
    pub(crate) range: TextRange,
}

/// One element of a class type: its name, its type, and the source of both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedElement {
    pub(crate) name: String,
    pub(crate) type_spec: CheckedTypeSpec,
    pub(crate) prohibited: bool,
    pub(crate) range: TextRange,
}

/// The types a Library declares, for looking up their names.
#[derive(Debug)]
pub(super) struct OwnTypes<'a> {
    /// The Library's name, which qualifies them.
    pub(super) library: String,
    pub(super) types: DeclaredTypes,
    /// By position in the Model: the declarations.
    defs: Vec<&'a TypeDef>,
    /// The position in the Model of each type declaration, in source order; `None` for one that lost
    /// its name to another.
    positions: Vec<Option<usize>>,
}

/// What a name means among the types of the included Libraries.
#[derive(Debug, Default)]
pub(super) struct Included {
    /// The public types it may mean, each once.
    pub(super) types: Vec<TypeId>,
    /// The local name of a Library that has it as a private type.
    pub(super) private: Option<String>,
    /// Whether a Library declares it as a type that failed, which has been reported.
    pub(super) failed: bool,
    /// Whether it may be a type of a Library whose `include` failed, which has been reported.
    pub(super) unknown: bool,
}

/// The Library's own types with some name.
enum Own {
    Types(Vec<TypeId>),
    /// One that failed and has been reported.
    Failed,
}

impl OwnTypes<'_> {
    fn lookup(&self, name: &str) -> Own {
        let types = self
            .types
            .model
            .as_ref()
            .map_or_else(Vec::new, |model| model.lookup(name));
        if types.iter().any(|&ty| self.is_failed(ty)) || self.types.failed.contains(name) {
            return Own::Failed;
        }
        Own::Types(types)
    }

    fn index(&self, ty: TypeId) -> Option<usize> {
        self.types.model.as_ref()?.index_of(ty)
    }

    pub(super) fn is_failed(&self, ty: TypeId) -> bool {
        self.index(ty)
            .is_some_and(|index| self.types.access.get(index).copied().flatten().is_none())
    }

    fn fail(&mut self, index: usize) {
        if let Some(access) = self.types.access.get_mut(index) {
            *access = None;
        }
    }
}

/// The metadata of a type, from its clauses or its tags.
struct Metadata {
    label: Option<String>,
    identifier: Option<String>,
    retrievable: bool,
    /// The primary code path, and as it is written: a path can be written in more than one way.
    code_path: Option<CodePath>,
    written_code_path: Option<String>,
}

/// The tags of the Library that say something of its model, each with where it is.
#[derive(Default)]
pub(super) struct LibraryTags {
    strict_retrieves: bool,
    /// `@patientClassName`.
    pub(super) patient_class: Option<ast::Text>,
    /// `@patientBirthDatePropertyName`.
    pub(super) birth_date: Option<ast::Text>,
}

/// The model that a Library declares, as its ELM `infoDefs` has it: what has no errors of its own,
/// each kind in source order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CheckedModel {
    pub(crate) types: Vec<CheckedType>,
    pub(crate) contexts: Vec<CheckedContext>,
    pub(crate) conversions: Vec<CheckedConversion>,
}

impl Checker<'_> {
    /// Resolves the types and the contexts that the Library declares. Contexts come after every
    /// type, and the relationships of the types, which may take a conversion, after every
    /// conversion ([`Self::type_relationships`]), so that each may be declared in any order.
    pub(super) fn declared_model(&mut self, source: &Source, cache: &Cache) -> CheckedModel {
        let library = self.library;
        let has_types = !(library.types.is_empty() && library.failed_types.is_empty());
        if !has_types && library.context_defs.is_empty() && library.failed_contexts.is_empty() {
            if !library.conversions.is_empty() {
                // It is a model without types, so its tags can only be unsupported or invalid.
                self.model_tags();
            }
            return CheckedModel::default();
        }
        let tags = self.model_tags();
        let metadata: Vec<Metadata> = library.types.iter().map(|ty| self.metadata(ty)).collect();
        let prohibited: Vec<_> = library.types.iter().map(|ty| self.prohibited(ty)).collect();
        let header = library.header.as_ref();
        let name = header.map_or("", |header| header.name.name.value.as_str());
        let failed = library
            .failed_types
            .iter()
            .map(|failed| own_name(failed, name));
        let failed: BTreeSet<String> = failed.collect();
        // The declarations that keep their name, by position in the Model, and the position of each.
        let mut kept = Vec::with_capacity(library.types.len());
        let mut positions: Vec<Option<usize>> = Vec::with_capacity(library.types.len());
        let mut declared = Vec::with_capacity(library.types.len());
        let mut written = Vec::with_capacity(library.types.len());
        let mut names: HashMap<String, TextRange> = HashMap::new();
        for (ty, metadata) in library.types.iter().zip(&metadata) {
            let own = own_name(&ty.name, name);
            if let Some(first) = names.get(&own) {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DuplicateName,
                        ty.name.range.in_source(self.source),
                        format!("the type `{own}` is already declared in this Library"),
                    )
                    .with_label(first.in_source(self.source), "first declared here"),
                );
                positions.push(None);
                continue;
            }
            names.insert(own.clone(), ty.name.range);
            positions.push(Some(kept.len()));
            kept.push(ty);
            declared.push(DeclaredType {
                name: own,
                label: metadata.label.clone(),
                identifier: metadata.identifier.clone(),
                retrievable: metadata.retrievable,
                code_path: metadata.code_path.clone(),
            });
            written.push(metadata.written_code_path.clone());
        }
        let has_model = !(kept.is_empty() && library.context_defs.is_empty());
        let key = has_model.then(|| self.key(source, &kept, &declared, written, &failed, &tags));
        let model = key.map(|key| {
            let (name, version) = (key.library.clone(), key.version.clone());
            let strict = tags.strict_retrieves;
            cache.declared_model(key, |first| {
                Model::declared_by(&name, version.as_deref(), declared, strict, first)
            })
        });
        self.own = Some(OwnTypes {
            library: name.to_owned(),
            types: DeclaredTypes {
                model: model.clone(),
                access: kept.iter().map(|ty| Some(ty.access)).collect(),
                failed,
                failed_contexts: library
                    .failed_contexts
                    .iter()
                    .map(|name| name.value.clone())
                    .collect(),
            },
            defs: kept.clone(),
            positions: positions.clone(),
        });
        let Some(model) = model else {
            return CheckedModel::default();
        };
        let paths: Vec<_> = positions
            .iter()
            .zip(&metadata)
            .filter_map(|(position, metadata)| position.map(|_| metadata.code_path.clone()))
            .collect();
        let types = self.type_bodies(&model, &kept, &positions, metadata, &prohibited);
        self.code_paths(&model, &paths);
        let contexts = self.declared_contexts(&model, &tags);
        CheckedModel {
            types,
            contexts,
            conversions: Vec::new(),
        }
    }

    /// Resolves the relationships of the types that the Library declares, once its contexts and
    /// conversions are, and gives them to `checked`.
    pub(super) fn type_relationships(&mut self, checked: &mut CheckedModel) {
        let own = self.own.as_ref();
        let Some((model, positions)) =
            own.and_then(|own| Some((own.types.model.clone()?, own.positions.clone())))
        else {
            return;
        };
        let mut found = Vec::with_capacity(checked.types.len());
        for (def, position) in self.library.types.iter().zip(positions) {
            // Checked even for a declaration that lost its name, for its Diagnostics.
            let relationships = self.relationships(&model, def, position);
            if position.is_some() {
                found.push(relationships);
            }
        }
        for (ty, relationships) in checked.types.iter_mut().zip(found) {
            ty.relationships = relationships;
        }
    }

    /// Everything that the Model of the types `kept` and of the Library's contexts depends on.
    /// Checking the same declarations against the same models gives the same Model, so a host that
    /// recompiles a Library adds no types. `written` has the primary code path of each type.
    fn key(
        &self,
        source: &Source,
        kept: &[&TypeDef],
        declared: &[DeclaredType],
        written: Vec<Option<String>>,
        failed: &BTreeSet<String>,
        tags: &LibraryTags,
    ) -> DeclaredKey {
        let header = self.library.header.as_ref();
        let name = header.map_or("", |header| header.name.name.value.as_str());
        let version = header.and_then(|header| header.version.as_ref());
        let version = version.map(|version| version.value.as_str());
        let value = |tag: &Option<ast::Text>| tag.as_ref().map(|tag| tag.value.clone());
        DeclaredKey {
            library: name.to_owned(),
            version: version.map(str::to_owned),
            types: kept
                .iter()
                .zip(declared)
                .zip(written)
                .map(|((ty, declared), code_path)| DeclaredTypeKey {
                    text: ty.range.slice(&source.text).to_owned(),
                    label: declared.label.clone(),
                    identifier: declared.identifier.clone(),
                    retrievable: declared.retrievable,
                    code_path,
                })
                .collect(),
            contexts: self
                .library
                .context_defs
                .iter()
                .map(|context| context.range.slice(&source.text).to_owned())
                .collect(),
            tags: ModelTags {
                strict_retrieves: tags.strict_retrieves,
                patient_class: value(&tags.patient_class),
                birth_date: value(&tags.birth_date),
            },
            failed: failed.clone(),
            usings: self
                .models_in_effect()
                .map(|(using, loaded)| {
                    let types = match loaded {
                        Loaded::System => UsedTypes::System,
                        Loaded::Model(model) => UsedTypes::Model(model.first(), model.end()),
                        Loaded::Failed => UsedTypes::Failed,
                    };
                    (using.local_name().value.clone(), types)
                })
                .collect(),
            includes: self.included_models(),
        }
    }

    /// The types that each `include` in effect brings, for those that bring any.
    fn included_models(&self) -> Vec<(String, IncludedModel)> {
        self.includes_in_effect()
            .filter_map(|(local, interface)| {
                let types = &interface?.types;
                let model = types.model.as_ref();
                let ids = model.map(|model| (model.first(), model.end()));
                (ids.is_some() || !types.failed.is_empty())
                    .then(|| (local.to_owned(), (ids, types.failed.clone())))
            })
            .collect()
    }

    /// Resolves the base and the elements of every type and gives them to `model`. `positions` has
    /// the position in `kept`, and so in `model`, of each declaration that keeps its name.
    /// `prohibited` says of each element of each declaration whether it is.
    fn type_bodies(
        &mut self,
        model: &Model,
        kept: &[&TypeDef],
        positions: &[Option<usize>],
        metadata: Vec<Metadata>,
        prohibited: &[Vec<bool>],
    ) -> Vec<CheckedType> {
        let library = self.library;
        let bases = self.bases(model, kept);
        let mut checked = Vec::with_capacity(kept.len());
        let mut elements = Vec::with_capacity(library.types.len());
        for ((ty, position), prohibited) in library.types.iter().zip(positions).zip(prohibited) {
            // Checked even for a declaration that lost its name, for its Diagnostics.
            let specs: Vec<_> = ty
                .elements
                .iter()
                .map(|(_, spec)| self.type_spec(spec))
                .collect();
            if let Some(position) = *position {
                let resolved = ty.elements.iter().zip(&specs).zip(prohibited).map(
                    |(((name, _), spec), &prohibited)| Element {
                        name: name.value.clone(),
                        ty: ElementType::Type(spec.as_ref().map_or(TypeId::ERROR, |spec| spec.ty)),
                        prohibited,
                        // The Model has no source for it: see `Self::element_span`.
                        range: None,
                    },
                );
                let resolved: Vec<Element> = resolved.collect();
                model.define_elements(model.first().offset(position), &resolved);
            }
            elements.push(specs);
        }
        for (((ty, specs), prohibited), (position, metadata)) in library
            .types
            .iter()
            .zip(elements)
            .zip(prohibited)
            .zip(positions.iter().copied().zip(metadata))
        {
            let base = position.and_then(|position| bases[position].clone());
            self.redeclared(ty, base.as_ref().map(|base| base.ty));
            let Some(position) = position else {
                continue;
            };
            let Some(own) = model.type_at(model.first().offset(position)) else {
                continue;
            };
            checked.push(CheckedType {
                name: own.name.clone(),
                label: metadata.label,
                identifier: metadata.identifier,
                retrievable: metadata.retrievable,
                code_path: metadata.code_path.as_ref().map(CodePath::text),
                base,
                elements: ty
                    .elements
                    .iter()
                    .zip(specs)
                    .zip(prohibited)
                    .filter_map(|(((name, _), spec), &prohibited)| {
                        let type_spec = spec?;
                        Some(CheckedElement {
                            name: name.value.clone(),
                            range: name.range.cover(type_spec.range),
                            type_spec,
                            prohibited,
                        })
                    })
                    .collect(),
                // They need the contexts and conversions, which come later.
                relationships: Vec::new(),
                range: ty.range,
            });
        }
        checked
    }

    /// Resolves each type's `extends`, by position in the Model, and gives the Model the bases. A
    /// type whose base fails, or leads back to it, fails, and so does every type that extends it.
    fn bases(&mut self, model: &Model, kept: &[&TypeDef]) -> Vec<Option<CheckedTypeSpec>> {
        let mut bases = Vec::with_capacity(kept.len());
        for (position, ty) in kept.iter().enumerate() {
            let base = ty.base.as_ref().map(|name| self.base(name));
            if base == Some(None) {
                self.fail_type(position);
            }
            bases.push(base.flatten());
        }
        let next: Vec<Option<usize>> = bases
            .iter()
            .map(|base| model.index_of(base.as_ref()?.ty))
            .collect();
        // The walk that first reached each type: one that meets its own mark has gone round.
        let mut reached: Vec<Option<usize>> = vec![None; kept.len()];
        for start in 0..kept.len() {
            let mut path = Vec::new();
            let mut at = Some(start);
            while let Some(position) = at.filter(|&position| reached[position].is_none()) {
                reached[position] = Some(start);
                path.push(position);
                at = next[position];
            }
            let round = at.and_then(|end| path.iter().position(|&position| position == end));
            if let Some(first) = round {
                self.report_base_cycle(&path[first..], kept);
            }
            let end = at.or(path.last().copied());
            let failed = round.is_some()
                || end.is_some_and(|end| {
                    let access = self.own.as_ref().and_then(|own| own.types.access.get(end));
                    access.is_some_and(Option::is_none)
                });
            if failed {
                for position in path {
                    self.fail_type(position);
                }
            }
        }
        for (position, base) in bases.iter().enumerate() {
            let ty = model.first().offset(position);
            if self.own.as_ref().is_some_and(|own| !own.is_failed(ty)) {
                model.define_base(ty, base.as_ref().map_or(TypeId::ANY, |base| base.ty));
            }
        }
        for (position, base) in bases.iter_mut().enumerate() {
            let ty = model.first().offset(position);
            if self.own.as_ref().is_some_and(|own| own.is_failed(ty)) {
                *base = None;
            }
        }
        bases
    }

    fn fail_type(&mut self, position: usize) {
        if let Some(own) = &mut self.own {
            own.fail(position);
        }
    }

    /// The class type that `extends <name>` names; `None` once reported.
    fn base(&mut self, name: &ast::QualifiedName) -> Option<CheckedTypeSpec> {
        let ty = self.named_type(name)?;
        let is_class = ty == TypeId::ANY || self.types.kind(&SYSTEM, ty) == Some(Kind::Class);
        if !is_class {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::TypeMismatch,
                    name.range.in_source(self.source),
                    format!("a class type cannot extend {}", self.display(ty)),
                )
                .with_note("the base must be a class type or `System.Any`"),
            );
            return None;
        }
        Some(CheckedTypeSpec {
            ty,
            range: name.range,
            parts: Vec::new(),
            elements: Vec::new(),
        })
    }

    /// Reports the types at `cycle`, each extending the next and the last the first, once: at the
    /// `extends` of the one declared first.
    #[cold]
    fn report_base_cycle(&mut self, cycle: &[usize], kept: &[&TypeDef]) {
        let first = cycle
            .iter()
            .enumerate()
            .min_by_key(|&(_, &position)| position);
        let turn = first.map_or(0, |(turn, _)| turn);
        let chain: Vec<&TypeDef> = cycle[turn..]
            .iter()
            .chain(&cycle[..turn])
            .map(|&position| kept[position])
            .collect();
        let Some((start, through)) = chain.split_first() else {
            return;
        };
        let name = |ty: &TypeDef| format!("`{}`", ty.name.dotted());
        let message = if through.is_empty() {
            format!("the type {} extends itself", name(start))
        } else {
            let through: Vec<String> = through.iter().map(|ty| name(ty)).collect();
            format!(
                "the type {} extends itself through {}",
                name(start),
                through.join(", ")
            )
        };
        let at = |ty: &TypeDef| ty.base.as_ref().unwrap_or(&ty.name).range;
        let mut diagnostic = Diagnostic::error(
            Code::CircularReference,
            at(start).in_source(self.source),
            message,
        );
        for ty in through {
            let label = format!("{} extends this", name(ty));
            diagnostic = diagnostic.with_label(at(ty).in_source(self.source), label);
        }
        self.diagnostics.push(diagnostic);
    }

    /// Reports each element of `def` that it, or the `base` it extends, already declares.
    // spec: 03-developersguide#defining-class-types: "Derived types cannot redeclare elements that
    // are defined in its base types."
    fn redeclared(&mut self, def: &TypeDef, base: Option<TypeId>) {
        let mut seen: HashMap<&str, TextRange> = HashMap::new();
        for (name, _) in &def.elements {
            if let Some(first) = seen.get(name.value.as_str()) {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DuplicateName,
                        name.range.in_source(self.source),
                        format!("`{}` is already an element of this type", name.value),
                    )
                    .with_label(first.in_source(self.source), "first declared here"),
                );
                continue;
            }
            seen.insert(&name.value, name.range);
            let inherited = base.and_then(|base| self.inherited(base, &name.value));
            if let Some((class, declared)) = inherited {
                let diagnostic = Diagnostic::error(
                    Code::ElementRedeclared,
                    name.range.in_source(self.source),
                    format!(
                        "`{}` is already an element of the base type {}",
                        name.value,
                        self.display(class)
                    ),
                )
                .with_note("a type has every element of its base types, and cannot change one");
                self.diagnostics.push(match declared {
                    Some(declared) => diagnostic.with_label(declared, "declared here"),
                    None => diagnostic,
                });
            }
        }
    }

    /// The type that declares element `name`, of `base` and its base types, and where it does: a
    /// System type has no source.
    fn inherited(&self, base: TypeId, name: &str) -> Option<(TypeId, Option<Span>)> {
        let mut class = base;
        while let Some(model) = self.types.model(class) {
            if let Some(element) = model
                .elements(self.types, class)
                .unwrap_or_default()
                .iter()
                .find(|element| element.name == name)
            {
                return Some((class, self.element_span(&model, class, element)));
            }
            class = self.types.base(&SYSTEM, class).unwrap_or(TypeId::ANY);
        }
        let elements = self.class_elements(class)?;
        let declares = elements.iter().any(|&(element, _)| element == name);
        declares.then_some((class, None))
    }

    /// Where `element` of `class`, a type of `model`, is declared, if it is known: compiles share
    /// the Model of a Library's own types, so only the Library itself knows where its own are.
    pub(super) fn element_span(
        &self,
        model: &Model,
        class: TypeId,
        element: &Element,
    ) -> Option<Span> {
        if let Some((range, source)) = element.range.zip(model.source.as_ref()) {
            return Some(range.in_source(source));
        }
        let own = self.own.as_ref()?;
        let def = own.defs.get(own.index(class)?)?;
        let mut names = def.elements.iter().map(|(name, _)| name);
        let name = names.find(|name| name.value == element.name)?;
        Some(name.range.in_source(self.source))
    }

    /// Whether each element of `def` is prohibited, which a tag before it says. A Model Info can
    /// say more of an element; what changes the meaning of the element, and is not in ELM or not
    /// followed yet, is unsupported. What only describes it stays an ordinary tag.
    // spec: 03-developersguide#defining-class-types, 04-logicalspecification#classinfodefelement,
    // and `ClassInfoElement` in the Model Info schema, whose attributes the tags are named for.
    fn prohibited(&mut self, def: &TypeDef) -> Vec<bool> {
        let library = self.library;
        let mut all = Vec::with_capacity(def.elements.len());
        for (name, _) in &def.elements {
            let mut given: Option<(bool, TextRange)> = None;
            for tag in library.tags.get(&name.range.start).into_iter().flatten() {
                let range = tag.range.unwrap_or(name.range);
                let what = match tag.name.as_str() {
                    "prohibited" => {
                        given = Some(self.boolean_tag(tag, range, given, "this element"));
                        continue;
                    }
                    "oneBased" if tag.value.as_deref() != Some("false") => "a one-based element",
                    "target" => "the target path of an element",
                    "min" | "max" => "the cardinality of an element",
                    "binding" => "the terminology binding of an element",
                    _ => continue,
                };
                self.unsupported(range, what);
            }
            all.push(given.is_some_and(|(prohibited, _)| prohibited));
        }
        let close = def.braces.map(|(_, close)| close);
        let after = close.and_then(|close| library.tags.get(&close.start));
        for tag in after.into_iter().flatten() {
            let name = tag.name.as_str();
            if ELEMENT_TAGS.contains(&name) {
                let range = tag.range.unwrap_or(def.name.range);
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::TypeMetadataInvalid,
                        range.in_source(self.source),
                        format!("`@{name}` has no element after it"),
                    )
                    .with_note("write the tags of an element in a comment before it"),
                );
            }
        }
        all
    }

    /// What the tag at `range`, which says yes or no of `what`, says after `first`, the clause or
    /// the tag before it, if any. Without a value it is `true`.
    fn boolean_tag(
        &mut self,
        tag: &Tag,
        range: TextRange,
        first: Option<(bool, TextRange)>,
        what: &str,
    ) -> (bool, TextRange) {
        let name = &tag.name;
        let invalid = |message: String| {
            let at = range.in_source(self.source);
            Diagnostic::error(Code::TypeMetadataInvalid, at, message)
        };
        if let Some(first) = first {
            let given = first.1.in_source(self.source);
            let diagnostic = invalid(format!("`@{name}` is given more than once for {what}"));
            self.diagnostics
                .push(diagnostic.with_label(given, "also given here"));
            return first;
        }
        let says = match tag.value.as_deref() {
            None | Some("true") => true,
            Some("false") => false,
            Some(_) => {
                let diagnostic = invalid(format!("`@{name}` must be `true` or `false`"));
                self.diagnostics.push(diagnostic);
                false
            }
        };
        (says, range)
    }

    /// The metadata of a type, each part from its clause or from its tag, once.
    fn metadata(&mut self, def: &TypeDef) -> Metadata {
        let library = self.library;
        let tags = library.tags.get(&def.range.start);
        let tags = tags.map_or(&[][..], Vec::as_slice);
        let fallback = def.name.range;
        let mut retrievable = def.retrievable.map(|range| (true, range));
        for tag in tags {
            let range = tag.range.unwrap_or(fallback);
            match tag.name.as_str() {
                "retrievable" => {
                    retrievable = Some(self.boolean_tag(tag, range, retrievable, "this type"));
                }
                "primaryValueSetPath" => {
                    self.unsupported(range, "the primary value set path of a type");
                }
                _ => {}
            }
        }
        let clause = def.code_path.as_ref().map(|path| ast::Text {
            value: path.text(),
            range: path.range,
        });
        let mut once = |name, clause| self.given_once(name, clause, tags, fallback, "this type");
        let label = once("label", def.label.as_ref());
        let identifier = once("identifier", def.identifier.as_ref());
        let written = once("primaryCodePath", clause.as_ref());
        let code_path = match (&def.code_path, &written) {
            (None, Some(tag)) => self.path_tag(tag, "primaryCodePath"),
            (path, _) => path.clone(),
        };
        Metadata {
            label: label.map(|label| label.value),
            identifier: identifier.map(|identifier| identifier.value),
            retrievable: retrievable.is_some_and(|(retrievable, _)| retrievable),
            written_code_path: written.map(|written| written.value),
            code_path,
        }
    }

    /// The path that the value of the tag `name` is; `None` once reported.
    fn path_tag(&mut self, tag: &ast::Text, name: &str) -> Option<CodePath> {
        let path = tag_path(&tag.value, tag.range, self.version);
        if path.is_none() {
            self.diagnostics.push(Diagnostic::error(
                Code::TypeMetadataInvalid,
                tag.range.in_source(self.source),
                format!("the value of `@{name}` is not a path of elements"),
            ));
        }
        path
    }

    /// The value of `clause`, or of the tag `name`, of `what`, and where it is. More than one is an
    /// error, even if they agree.
    fn given_once(
        &mut self,
        name: &str,
        clause: Option<&ast::Text>,
        tags: &[Tag],
        fallback: TextRange,
        what: &str,
    ) -> Option<ast::Text> {
        let mut first = clause.cloned();
        for tag in tags.iter().filter(|tag| tag.name == name) {
            let range = tag.range.unwrap_or(fallback);
            let invalid = |message| {
                Diagnostic::error(
                    Code::TypeMetadataInvalid,
                    range.in_source(self.source),
                    message,
                )
            };
            match (&first, &tag.value) {
                (Some(given), _) => {
                    let message = format!("the {name} of {what} is given more than once");
                    let given = given.range.in_source(self.source);
                    self.diagnostics
                        .push(invalid(message).with_label(given, "also given here"));
                }
                (None, None) => self
                    .diagnostics
                    .push(invalid(format!("`@{name}` has no value"))),
                (None, Some(value)) => {
                    first = Some(ast::Text {
                        value: value.clone(),
                        range,
                    });
                }
            }
        }
        first
    }

    /// The Library's tags that say something of its model, which are named for the attributes of a
    /// Model Info. What Elmforge does not follow yet is unsupported: it would map the types onto
    /// another model, as `targetUrl` does, or change what a Library without a `context` means.
    // spec: 03-developersguide#model-metadata, and `ModelInfo` in the Model Info schema.
    fn model_tags(&mut self) -> LibraryTags {
        let library = self.library;
        let Some(header) = &library.header else {
            return LibraryTags::default();
        };
        let tags = library.tags.get(&header.range.start);
        let tags = tags.map_or(&[][..], Vec::as_slice);
        let mut strict = None;
        for tag in tags {
            let range = tag.range.unwrap_or(header.range);
            match tag.name.as_str() {
                "strictRetrieveTyping" => {
                    strict = Some(self.boolean_tag(tag, range, strict, "this Library"));
                }
                "targetUrl"
                | "targetVersion"
                | "targetQualifier"
                | "defaultContext"
                | "patientClassIdentifier" => {
                    self.unsupported(range, &format!("a model with a `@{}`", tag.name));
                }
                _ => {}
            }
        }
        let mut once = |name| self.given_once(name, None, tags, header.range, "this Library");
        LibraryTags {
            strict_retrieves: strict.is_some_and(|(strict, _)| strict),
            patient_class: once("patientClassName"),
            birth_date: once("patientBirthDatePropertyName"),
        }
    }

    /// Checks that the primary code path of each type leads to something that a terminology may be
    /// compared with. A Retrieve that uses one that does not fails silently.
    // spec: 04-logicalspecification#classinfodef
    fn code_paths(&mut self, model: &Model, paths: &[Option<CodePath>]) {
        for (position, path) in paths.iter().enumerate() {
            let ty = model.first().offset(position);
            if self.own.as_ref().is_some_and(|own| own.is_failed(ty)) {
                continue;
            }
            let Some(path) = path else {
                continue;
            };
            let Some(found) = self.path_type(ty, &path.steps) else {
                continue;
            };
            if !self.may_have_codes(found) {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::TypeMismatch,
                        path.range.in_source(self.source),
                        format!(
                            "the primary code path `{}` is {}, which no terminology can filter",
                            path.text(),
                            self.display(found)
                        ),
                    )
                    .with_note(
                        "it must be a Code, a Concept, a String, a value set, a code system, a \
                         type of a model, or a list or choice of these",
                    ),
                );
            }
        }
    }

    /// Whether a code path of type `ty` may have codes: the comparison is up to each Retrieve, so
    /// this leaves out only what no comparison takes. What a type of a model converts to depends on
    /// the Library that has the Retrieve.
    pub(super) fn may_have_codes(&self, ty: TypeId) -> bool {
        let ty = self.types.element(ty).unwrap_or(ty);
        if let Some(alternatives) = self.types.alternatives(ty) {
            return alternatives.iter().any(|&ty| self.may_have_codes(ty));
        }
        ty.is_model()
            || matches!(
                ty,
                TypeId::ANY | TypeId::STRING | TypeId::CODE | TypeId::CONCEPT
            )
            || self.types.is_subtype(&SYSTEM, ty, TypeId::VOCABULARY)
    }

    /// The Library's own types that `name` may mean: with its whole name, or with the rest of it
    /// after the Library's name. `None` when one of them failed.
    pub(super) fn own_types(&self, name: &ast::QualifiedName) -> Option<Vec<TypeId>> {
        let Some(own) = &self.own else {
            return Some(Vec::new());
        };
        let mut names = vec![name.dotted()];
        if self.is_own_qualifier(name) {
            names.push(name.dotted_after(1));
        }
        let mut found = Vec::new();
        for name in &names {
            let Own::Types(types) = own.lookup(name) else {
                return None;
            };
            // Both may find one type, by its name and by its label.
            for ty in types {
                if !found.contains(&ty) {
                    found.push(ty);
                }
            }
        }
        Some(found)
    }

    /// Whether `name` is qualified by the Library's own name, for one that declares types.
    pub(super) fn is_own_qualifier(&self, name: &ast::QualifiedName) -> bool {
        name.qualifiers
            .first()
            .zip(self.own.as_ref())
            .is_some_and(|(qualifier, own)| qualifier.value == own.library)
    }

    /// Each `include` in effect, one whose local name is its own, with that name and the interface
    /// of its Library; `None` for one that failed.
    pub(super) fn includes_in_effect(&self) -> impl Iterator<Item = (&str, Option<&Interface>)> {
        let includes = self.library.includes.iter().zip(self.includes).enumerate();
        includes.filter_map(|(index, (include, interface))| {
            let local = include.local_name().value.as_str();
            (self.bound.lookup(local) == Some(Binding::Library(index)))
                .then_some((local, interface.as_deref()))
        })
    }

    /// What `name` means in the included Libraries: in the one that its first qualifier names, or,
    /// without a qualifier, in every one, since each that declares types is a model in use.
    // spec: 03-developersguide#multiple-data-models
    pub(super) fn included_types(&self, name: &ast::QualifiedName) -> Included {
        let mut included = Included::default();
        let library = name.qualifiers.first().map(|text| text.value.as_str());
        let own = library.map_or_else(|| name.name.value.clone(), |_| name.dotted_after(1));
        for (local, interface) in self.includes_in_effect() {
            if library.is_some_and(|library| library != local) {
                continue;
            }
            let Some(interface) = interface else {
                included.unknown = true;
                continue;
            };
            match interface.types.lookup(&own) {
                IncludedTypes::Public(types) => {
                    for ty in types {
                        // A Library may be included by two local names.
                        if !included.types.contains(&ty) {
                            included.types.push(ty);
                        }
                    }
                }
                IncludedTypes::Private => {
                    included.private.get_or_insert_with(|| local.to_owned());
                }
                IncludedTypes::Failed => included.failed = true,
                IncludedTypes::Missing => {}
            }
        }
        included
    }

    /// `ty` as this Library can write it, for Diagnostics: a type of an included Library goes by
    /// the Library's local name.
    pub(super) fn qualified_display(&self, ty: TypeId) -> String {
        for (local, interface) in self.includes_in_effect() {
            let model = interface.and_then(|interface| interface.types.model.as_ref());
            if let Some(ty) = model.and_then(|model| model.type_at(ty)) {
                return format!("{local}.{}", ty.name);
            }
        }
        let system = if ty.is_model() { "" } else { "System." };
        format!("{system}{}", self.display(ty))
    }

    /// The Model of the Library's own declarations, and that of each included Library in effect.
    pub(super) fn library_models(&self) -> impl Iterator<Item = &Arc<Model>> {
        let own = self.own.as_ref().and_then(|own| own.types.model.as_ref());
        let included = self
            .includes_in_effect()
            .filter_map(|(_, interface)| interface?.types.model.as_ref());
        own.into_iter().chain(included)
    }

    /// The types the Library declares, for its interface.
    pub(super) fn exported_types(&self) -> DeclaredTypes {
        self.own
            .as_ref()
            .map_or_else(DeclaredTypes::default, |own| own.types.clone())
    }
}

/// The name a type is declared by, without the Library's own as a qualifier: a type is always in
/// the namespace of its Library (03-developersguide#defining-class-types).
fn own_name(name: &ast::QualifiedName, library: &str) -> String {
    match name.qualifiers.first() {
        Some(qualifier) if qualifier.value == library => name.dotted_after(1),
        _ => name.dotted(),
    }
}
