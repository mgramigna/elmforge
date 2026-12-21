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
//! A type whose base is missing, or whose bases lead back to it, has no ELM and no hierarchy to
//! check against. References to it, and types that extend it, fail silently once that is
//! reported (ADR 0007).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::{CheckedTypeSpec, Checker};
use crate::bind::Binding;
use crate::catalog::{Kind, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::interface::{DeclaredTypes, IncludedTypes, Interface};
use crate::model::{DeclaredType, Element, ElementType, Loaded, Model};
use crate::options::{Cache, DeclaredKey, IncludedModel, UsedTypes};
use crate::source::{Source, Span, TextRange};
use crate::syntax::Tag;
use crate::syntax::ast::{self, TypeDef};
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
    /// The `extends` type; `System.Any` without one.
    pub(crate) base: Option<CheckedTypeSpec>,
    pub(crate) elements: Vec<CheckedElement>,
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
    library: String,
    types: DeclaredTypes,
    /// By position in the Model: the declarations.
    defs: Vec<&'a TypeDef>,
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

    fn is_failed(&self, ty: TypeId) -> bool {
        self.index(ty)
            .is_some_and(|index| self.types.access.get(index).copied().flatten().is_none())
    }

    fn fail(&mut self, index: usize) {
        if let Some(access) = self.types.access.get_mut(index) {
            *access = None;
        }
    }
}

/// The label and the identifier of a type, from its clauses or its tags.
#[derive(Default)]
struct Metadata {
    label: Option<String>,
    identifier: Option<String>,
}

impl Checker<'_> {
    /// Resolves the types the Library declares, and returns those with no errors of their own, in
    /// source order.
    pub(super) fn declared_types(&mut self, source: &Source, cache: &Cache) -> Vec<CheckedType> {
        let library = self.library;
        if library.types.is_empty() && library.failed_types.is_empty() {
            return Vec::new();
        }
        self.unsupported_library_tags();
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
            });
        }
        let model =
            (!kept.is_empty()).then(|| self.own_model(source, cache, &kept, &failed, declared));
        self.own = Some(OwnTypes {
            library: name.to_owned(),
            types: DeclaredTypes {
                model: model.clone(),
                access: kept.iter().map(|ty| Some(ty.access)).collect(),
                failed,
            },
            defs: kept.clone(),
        });
        let Some(model) = model else {
            return Vec::new();
        };
        self.type_bodies(&model, &kept, &positions, metadata, &prohibited)
    }

    /// The Model of the types `kept`, which has their names only. Checking the same types against
    /// the same models gives the same Model, so a host that recompiles a Library adds no types.
    fn own_model(
        &self,
        source: &Source,
        cache: &Cache,
        kept: &[&TypeDef],
        failed: &BTreeSet<String>,
        declared: Vec<DeclaredType>,
    ) -> Arc<Model> {
        let header = self.library.header.as_ref();
        let name = header.map_or("", |header| header.name.name.value.as_str());
        let version = header.and_then(|header| header.version.as_ref());
        let version = version.map(|version| version.value.as_str());
        let key = DeclaredKey {
            library: name.to_owned(),
            version: version.map(str::to_owned),
            types: kept
                .iter()
                .zip(&declared)
                .map(|(ty, declared)| {
                    let text = ty.range.slice(&source.text).to_owned();
                    (text, declared.label.clone(), declared.identifier.clone())
                })
                .collect(),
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
        };
        cache.declared_model(key, |first| {
            Model::declared_by(name, version, declared, first)
        })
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
                        given = Some(self.prohibited_tag(tag, range, given));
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

    /// What the `@prohibited` at `range` says, after the one before it, if any. Without a value it
    /// is `true`.
    fn prohibited_tag(
        &mut self,
        tag: &Tag,
        range: TextRange,
        first: Option<(bool, TextRange)>,
    ) -> (bool, TextRange) {
        let invalid = |message: &str| {
            let at = range.in_source(self.source);
            Diagnostic::error(Code::TypeMetadataInvalid, at, message)
        };
        if let Some(first) = first {
            let given = first.1.in_source(self.source);
            let diagnostic = invalid("`@prohibited` is given more than once for this element");
            self.diagnostics
                .push(diagnostic.with_label(given, "also given here"));
            return first;
        }
        let prohibited = match tag.value.as_deref() {
            None | Some("true") => true,
            Some("false") => false,
            Some(_) => {
                let diagnostic = invalid("`@prohibited` must be `true` or `false`");
                self.diagnostics.push(diagnostic);
                false
            }
        };
        (prohibited, range)
    }

    /// The label and identifier of a type, each from its clause or from its tag, once. The other
    /// tags the Developer's Guide gives a type are about Retrieves.
    fn metadata(&mut self, def: &TypeDef) -> Metadata {
        let library = self.library;
        let tags = library.tags.get(&def.range.start);
        let tags = tags.map_or(&[][..], Vec::as_slice);
        for tag in tags {
            let what = match tag.name.as_str() {
                "retrievable" if tag.value.as_deref() != Some("false") => "a retrievable type",
                "primaryCodePath" => "the primary code path of a type",
                "primaryValueSetPath" => "the primary value set path of a type",
                _ => continue,
            };
            self.unsupported(tag.range.unwrap_or(def.name.range), what);
        }
        Metadata {
            label: self.given_once("label", def.label.as_ref(), tags, def.name.range),
            identifier: self.given_once(
                "identifier",
                def.identifier.as_ref(),
                tags,
                def.name.range,
            ),
        }
    }

    /// The value of `clause`, or of the tag `name`. More than one is an error, even if they agree.
    fn given_once(
        &mut self,
        name: &str,
        clause: Option<&ast::Text>,
        tags: &[Tag],
        fallback: TextRange,
    ) -> Option<String> {
        let mut first = clause.map(|clause| (clause.value.clone(), clause.range));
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
                (Some((_, given)), _) => {
                    let message = format!("the {name} of this type is given more than once");
                    let given = given.in_source(self.source);
                    self.diagnostics
                        .push(invalid(message).with_label(given, "also given here"));
                }
                (None, None) => self
                    .diagnostics
                    .push(invalid(format!("`@{name}` has no value"))),
                (None, Some(value)) => first = Some((value.clone(), range)),
            }
        }
        first.map(|(value, _)| value)
    }

    /// Reports the Library's tags that would map its types onto another model, as a Model Info's
    /// `targetUrl` does.
    // spec: 03-developersguide#model-metadata
    fn unsupported_library_tags(&mut self) {
        let library = self.library;
        let Some(header) = &library.header else {
            return;
        };
        let tags = library.tags.get(&header.range.start);
        for tag in tags.into_iter().flatten() {
            if matches!(tag.name.as_str(), "targetUrl" | "targetQualifier") {
                let what = format!("a model with a `@{}`", tag.name);
                self.unsupported(tag.range.unwrap_or(header.range), &what);
            }
        }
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
