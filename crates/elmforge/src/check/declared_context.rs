//! The contexts a Library declares with `define context`, and the relationships of its class types
//! to contexts (CQL 2.0, 03-developersguide#defining-contexts).
//!
//! A declared context goes in the [`Model`] of the Library's own types, so a `context` declaration,
//! a Retrieve, and an age function use it as they do one of a Model Info. A context name is looked
//! up in every model in use: the Library itself, each Library it includes, and each `using`. Two of
//! them may declare a context of one name for the same type, as a Library that declares FHIR's
//! `Patient` again does, and that is one context. Where its birth date is, comes from the first of
//! them that says: the Library's own, then the included ones, then the `using`s. Each Library's
//! context has that of the Model Info's own context when its tags give none.
//!
//! A relationship is only checked, and written to ELM: nothing that Elmforge compiles uses it. So
//! the Model does not have it, and does not depend on the contexts of other Models.

use std::collections::HashMap;
use std::sync::Arc;

use super::declared::LibraryTags;
use super::{CheckedTypeSpec, Checker};
use crate::LanguageVersion;
use crate::bind::Binding;
use crate::catalog::{Kind, OperatorName, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::model::{Loaded, Model, ModelContext};
use crate::resolve::{self, Outcome};
use crate::source::TextRange;
use crate::syntax::ast::{self, CodePath, TypeDef};
use crate::syntax::tag_path;
use crate::types::TypeId;

/// The context that every Library has without a declaration.
const UNFILTERED: &str = "Unfiltered";

/// A context as the ELM `ContextInfoDef` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedContext {
    pub(crate) name: String,
    pub(crate) type_spec: CheckedTypeSpec,
    /// The path of each key element.
    pub(crate) keys: Vec<String>,
    pub(crate) range: TextRange,
}

/// A relationship to a context as the ELM `RelationshipInfoDef` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedRelationship {
    /// The name as written, with the model it may be qualified by.
    pub(crate) context: String,
    /// The path of each element that relates to the key.
    pub(crate) elements: Vec<String>,
    pub(crate) range: TextRange,
}

/// The birth date of the subjects of one class, which the Library's tags give.
struct BirthDate {
    class: TypeId,
    path: String,
}

impl Checker<'_> {
    /// The context that `name`, qualified by `model` or not, means; `None` once reported. Its birth
    /// date is that of the first of the models that `name` may mean it in to have one.
    pub(super) fn find_context(
        &mut self,
        model: Option<&ast::Text>,
        name: &ast::Text,
    ) -> Option<ModelContext> {
        let v2 = self.version >= LanguageVersion::V2_0;
        if v2
            && let Some(model) = model
            && !self.is_model_name(&model.value)
        {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::UnresolvedName,
                    model.range.in_source(self.source),
                    format!("no model named `{}` is declared", model.value),
                )
                .with_note(format!("declare it with `using {}`", model.value)),
            );
            return None;
        }
        let wanted = |local: &str| model.is_none_or(|model| model.value == local);
        // Each with the local name of a model that has it.
        let mut found: Vec<(&str, &ModelContext)> = Vec::new();
        let mut failed = false;
        let mut unknown = false;
        let own = self.own.as_ref();
        let libraries = own
            .map(|own| (own.library.as_str(), Some(&own.types)))
            .into_iter()
            .chain(
                self.includes_in_effect()
                    .map(|(local, interface)| (local, interface.map(|i| &i.types))),
            );
        for (local, types) in libraries.filter(|(local, _)| wanted(local)) {
            let Some(types) = types else {
                unknown = true;
                continue;
            };
            failed |= types.failed_contexts.contains(&name.value);
            let declared = types.model.as_ref();
            found.extend(
                declared
                    .and_then(|model| model.context(&name.value))
                    .map(|context| (local, context)),
            );
        }
        for (using, loaded) in self.models_in_effect() {
            let local = using.local_name().value.as_str();
            if let Loaded::Model(model) = loaded
                && wanted(local)
            {
                let context = model.context(&name.value);
                found.extend(context.map(|context| (local, context)));
            }
        }
        // Under 1.5 a context declaration only fails, and hides nothing that 1.5 finds.
        if failed && (v2 || found.is_empty()) {
            return None;
        }
        let first = found.first().map(|&(_, context)| ModelContext {
            birth_date: found.iter().find_map(|(_, c)| c.birth_date.clone()),
            ..context.clone()
        });
        let one = |first: &ModelContext| found.iter().all(|(_, c)| c.subject == first.subject);
        let diagnostic = match first {
            Some(first) if one(&first) => return Some(first),
            Some(_) => {
                let mut diagnostic = Diagnostic::error(
                    Code::AmbiguousTypeName,
                    name.range.in_source(self.source),
                    format!("the context name `{}` is ambiguous", name.value),
                );
                if v2 {
                    for (local, _) in &found {
                        let note = format!("it may be `{local}.{}`", name.value);
                        diagnostic = diagnostic.with_note(note);
                    }
                }
                diagnostic
            }
            // The context may be one of a model that failed to load, or of a Library that did.
            None if self.failed_using(model) || (unknown && v2) => return None,
            None => Diagnostic::error(
                Code::UnresolvedName,
                name.range.in_source(self.source),
                format!("no model used declares a context named `{}`", name.value),
            ),
        };
        self.diagnostics.push(diagnostic);
        None
    }

    /// Whether `name` is the local name of a model in use: a `using`, an included Library, or the
    /// Library itself when it declares types or contexts.
    fn is_model_name(&self, name: &str) -> bool {
        name == "System"
            || self.own.as_ref().is_some_and(|own| own.library == name)
            || matches!(self.bound.lookup(name), Some(Binding::Library(_)))
            || self
                .models_in_effect()
                .any(|(using, _)| using.local_name().value == name)
    }

    /// Resolves the contexts that the Library declares and gives them to `model`, its own. The name
    /// of one that fails is remembered, so that references to it fail silently. One whose key has
    /// an error keeps its name.
    pub(super) fn declared_contexts(
        &mut self,
        model: &Model,
        tags: &LibraryTags,
    ) -> Vec<CheckedContext> {
        let library = self.library;
        let birth_date = self.birth_date_tags(tags);
        let mut names: HashMap<&str, TextRange> = HashMap::new();
        let mut subjects: HashMap<TypeId, TextRange> = HashMap::new();
        let mut contexts = HashMap::with_capacity(library.context_defs.len());
        let mut checked = Vec::with_capacity(library.context_defs.len());
        for def in &library.context_defs {
            let name = def.name.value.as_str();
            let first = names.get(name).copied();
            if first.is_some() || name == UNFILTERED {
                let at = def.name.range.in_source(self.source);
                let message = format!("the context `{name}` is already declared");
                let diagnostic = Diagnostic::error(Code::DuplicateName, at, message);
                self.diagnostics.push(match first {
                    Some(first) => {
                        diagnostic.with_label(first.in_source(self.source), "first declared here")
                    }
                    None => diagnostic.with_note("every Library has the Unfiltered context"),
                });
            } else {
                names.insert(name, def.name.range);
            }
            let subject = self.context_type(&def.ty);
            if let Some(subject) = subject {
                self.context_keys(subject, &def.keys);
            }
            if first.is_some() || name == UNFILTERED {
                continue;
            }
            let Some(subject) = subject else {
                if let Some(own) = &mut self.own {
                    own.types.failed_contexts.insert(name.to_owned());
                }
                continue;
            };
            if let Some(&first) = subjects.get(&subject) {
                self.report_duplicate_type(subject, def.ty.range, first);
            } else {
                subjects.insert(subject, def.ty.range);
                self.included_duplicate(subject, def.ty.range);
            }
            let tagged = birth_date.as_ref().filter(|birth| birth.class == subject);
            let birth_date = tagged
                .map(|birth| birth.path.clone())
                .or_else(|| self.external_birth_date(name, subject));
            let keys = def.keys.iter().map(key_names).collect();
            contexts.insert(
                name.to_owned(),
                ModelContext {
                    subject,
                    keys,
                    birth_date,
                },
            );
            checked.push(CheckedContext {
                name: name.to_owned(),
                type_spec: CheckedTypeSpec {
                    ty: subject,
                    range: def.ty.range,
                    parts: Vec::new(),
                    elements: Vec::new(),
                },
                keys: def.keys.iter().map(CodePath::text).collect(),
                range: def.range,
            });
        }
        model.define_contexts(&contexts);
        checked
    }

    /// The birth date that a Model Info gives for the context `name` of `subject`, or, when none
    /// used does, that the Model Info of `subject` gives for its own context of that type.
    fn external_birth_date(&self, name: &str, subject: TypeId) -> Option<String> {
        let same = self.models_in_effect().find_map(|(_, loaded)| {
            let Loaded::Model(model) = loaded else {
                return None;
            };
            let context = model.context(name).filter(|c| c.subject == subject)?;
            context.birth_date.clone()
        });
        same.or_else(|| {
            let model = self.external_model(subject)?;
            // By name, as a Model Info may have more than one context of a type, in no order.
            let contexts = model.contexts().filter(|(_, c)| c.subject == subject);
            let births = contexts.filter_map(|(name, c)| Some((name, c.birth_date.as_ref()?)));
            births.min().map(|(_, birth_date)| birth_date.clone())
        })
    }

    /// The Model of `ty` when a Model Info declares it, and not a Library.
    fn external_model(&self, ty: TypeId) -> Option<Arc<Model>> {
        self.types.model(ty).filter(|model| model.source.is_some())
    }

    /// The class type that `of type <name>` names; `None` once reported.
    fn context_type(&mut self, name: &ast::QualifiedName) -> Option<TypeId> {
        let ty = self.named_type(name)?;
        if ty != TypeId::ANY && self.types.kind(&SYSTEM, ty) == Some(Kind::Class) {
            return Some(ty);
        }
        let diagnostic = Diagnostic::error(
            Code::TypeMismatch,
            name.range.in_source(self.source),
            format!("a context cannot be of type {}", self.display(ty)),
        );
        self.diagnostics
            .push(diagnostic.with_note("the type of a context must be a class type"));
        None
    }

    /// Checks that each of `keys` is an element of `subject`, and that none is repeated. The
    /// specification does not restrict their types.
    fn context_keys(&mut self, subject: TypeId, keys: &[CodePath]) {
        let mut seen: HashMap<Vec<String>, TextRange> = HashMap::new();
        for key in keys {
            if let Some(first) = seen.get(&key_names(key)) {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DuplicateName,
                        key.range.in_source(self.source),
                        format!("`{}` is already in this key", key.text()),
                    )
                    .with_label(first.in_source(self.source), "first given here"),
                );
                continue;
            }
            seen.insert(key_names(key), key.range);
            self.path_type(subject, &key.steps);
        }
    }

    /// Reports the context type at `range` that the context type at `first` in this Library is too.
    // spec: 03-developersguide#defining-contexts: "It is not legal to declare more than one context
    // with the same type."
    fn report_duplicate_type(&mut self, ty: TypeId, range: TextRange, first: TextRange) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::DuplicateContextType,
                range.in_source(self.source),
                format!("another context is already of type {}", self.display(ty)),
            )
            .with_label(first.in_source(self.source), "that context comes from here"),
        );
    }

    /// Reports the own context type at `range` if a Library included directly has a context of it.
    fn included_duplicate(&mut self, subject: TypeId, range: TextRange) {
        let include = self
            .context_includes()
            .find(|(_, model)| model.contexts().any(|(_, c)| c.subject == subject))
            .map(|(range, _)| range);
        if let Some(include) = include {
            self.report_duplicate_type(subject, range, include);
        }
    }

    /// Reports each `include` that brings a context of a type that a context of another Library
    /// included before it has: by `include`, then by the name of the type, since the ids of types
    /// depend on what the cache has compiled before. A Library may be included by two names.
    pub(super) fn conflicting_contexts(&mut self) {
        let mut first: HashMap<TypeId, (TextRange, &Arc<Model>)> = HashMap::new();
        let mut conflicts = Vec::new();
        for (range, model) in self.context_includes() {
            let mut subjects: Vec<_> = model.contexts().map(|(_, c)| c.subject).collect();
            subjects.sort_by_cached_key(|&subject| {
                let namespace = self.types.model(subject).map(|model| model.url.clone());
                (self.display(subject), namespace)
            });
            subjects.dedup();
            for subject in subjects {
                let &mut (before, other) = first.entry(subject).or_insert((range, model));
                if !Arc::ptr_eq(other, model) {
                    conflicts.push((subject, range, before));
                }
            }
        }
        for (subject, range, before) in conflicts {
            self.report_duplicate_type(subject, range, before);
        }
    }

    /// Each `include` in effect of a Library that makes a Model, with that.
    fn context_includes(&self) -> impl Iterator<Item = (TextRange, &Arc<Model>)> {
        let includes = self.library.includes.iter().zip(self.includes).enumerate();
        includes.filter_map(|(index, (include, interface))| {
            let model = interface.as_ref()?.types.model.as_ref()?;
            let local = include.local_name().value.as_str();
            (self.bound.lookup(local) == Some(Binding::Library(index)))
                .then_some((include.range, model))
        })
    }

    /// The birth date that `@patientClassName` and `@patientBirthDatePropertyName` give, which
    /// `AgeInYears()` and the others take in a context of that class.
    // spec: 03-developersguide#model-metadata, and `ModelInfo` in the Model Info schema.
    fn birth_date_tags(&mut self, tags: &LibraryTags) -> Option<BirthDate> {
        let class = tags.patient_class.as_ref().map(|tag| {
            let path = tag_path(&tag.value, tag.range, self.version);
            let name = path.as_ref().and_then(CodePath::names).and_then(|names| {
                let (name, qualifiers) = names.split_last()?;
                Some(ast::QualifiedName {
                    qualifiers: qualifiers.iter().map(|&name| name.clone()).collect(),
                    name: (*name).clone(),
                    range: tag.range,
                })
            });
            let Some(name) = name else {
                self.report_tag(
                    tag.range,
                    "the value of `@patientClassName` is not a type name",
                );
                return None;
            };
            self.context_type(&name)
        });
        let tag = tags.birth_date.as_ref()?;
        let path = tag_path(&tag.value, tag.range, self.version);
        let Some(path) = path.filter(|path| path.names().is_some()) else {
            let message = "the value of `@patientBirthDatePropertyName` is not a path of elements";
            self.report_tag(tag.range, message);
            return None;
        };
        let Some(class) = class else {
            let message = "`@patientBirthDatePropertyName` needs a `@patientClassName`";
            self.report_tag(tag.range, message);
            return None;
        };
        let class = class?;
        let ty = self.path_type(class, &path.steps)?;
        if !ty.is_model() && !matches!(ty, TypeId::DATE | TypeId::DATE_TIME) {
            let message = format!("a birth date cannot be of type {}", self.display(ty));
            let at = tag.range.in_source(self.source);
            self.diagnostics
                .push(Diagnostic::error(Code::TypeMismatch, at, message));
            return None;
        }
        Some(BirthDate {
            class,
            path: path.text(),
        })
    }

    fn report_tag(&mut self, range: TextRange, message: &str) {
        let at = range.in_source(self.source);
        self.diagnostics
            .push(Diagnostic::error(Code::TypeMetadataInvalid, at, message));
    }

    /// Checks the relationships of `def`, which has `position` in `model`, or none when it lost its
    /// name to another type.
    pub(super) fn relationships(
        &mut self,
        model: &Model,
        def: &TypeDef,
        position: Option<usize>,
    ) -> Vec<CheckedRelationship> {
        let ty = position.map(|position| model.first().offset(position));
        let ty = ty.filter(|&ty| self.own.as_ref().is_some_and(|own| !own.is_failed(ty)));
        let mut checked = Vec::with_capacity(def.relationships.len());
        for relationship in &def.relationships {
            let name = &relationship.context;
            let qualifier = name.qualifiers.first().zip(name.qualifiers.last());
            let qualifier = qualifier.map(|(first, last)| ast::Text {
                value: name.namespace().unwrap_or_default(),
                range: first.range.cover(last.range),
            });
            let context = self.find_context(qualifier.as_ref(), &name.name);
            if let Some(ty) = ty {
                let types: Vec<Option<TypeId>> = relationship
                    .elements
                    .iter()
                    .map(|element| self.path_type(ty, &element.steps))
                    .collect();
                if let Some(context) = context {
                    self.related_elements(relationship, &types, &context);
                }
            }
            checked.push(CheckedRelationship {
                context: name.dotted(),
                elements: relationship.elements.iter().map(CodePath::text).collect(),
                range: relationship.range,
            });
        }
        checked
    }

    /// Checks the elements of `relationship`, of `types`, against the key of `context`: one for
    /// each, in order. A Model Info may not say what the key is.
    fn related_elements(
        &mut self,
        relationship: &ast::ContextRelationship,
        types: &[Option<TypeId>],
        context: &ModelContext,
    ) {
        if context.keys.is_empty() {
            return;
        }
        let shown: Vec<String> = context.keys.iter().map(|key| key.join(".")).collect();
        let name = relationship.context.dotted();
        if types.len() != context.keys.len() {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::RelationshipInvalid,
                    relationship.range.in_source(self.source),
                    format!(
                        "the key of the {name} context has {}, but this relates {}",
                        elements(context.keys.len()),
                        elements(types.len())
                    ),
                )
                .with_note(format!("the key is `{}`", shown.join("`, `"))),
            );
            return;
        }
        let pairs = relationship.elements.iter().zip(types);
        for ((element, &ty), (key, shown)) in pairs.zip(context.keys.iter().zip(&shown)) {
            // A key that is not an element has been reported.
            let key = self.find_path(context.subject, key);
            let (Some(ty), Some(key)) = (ty, key) else {
                continue;
            };
            if self.relates(ty, key, context.subject) {
                continue;
            }
            self.diagnostics.push(
                Diagnostic::error(
                    Code::TypeMismatch,
                    element.range.in_source(self.source),
                    format!(
                        "`{}` is {}, which cannot relate to `{shown}` of the {name} context",
                        element.text(),
                        self.display(ty)
                    ),
                )
                .with_note(format!("`{shown}` is {}", self.display(key))),
            );
        }
    }

    /// Whether an element of type `ty` may relate to a `key` of `subject`: as a value that `=`
    /// compares with it, as the subject itself, or as a class that refers to it, such as FHIR's
    /// `Reference`. How a class of a Model does so is up to that Model, so any will do but the
    /// subject of another context. An element that is a list or a choice may relate by any of its
    /// types.
    fn relates(&mut self, ty: TypeId, key: TypeId, subject: TypeId) -> bool {
        let ty = self.types.element(ty).unwrap_or(ty);
        let key = self.types.element(key).unwrap_or(key);
        if let Some(alternatives) = self.types.alternatives(ty).map(|all| all.to_vec()) {
            return alternatives
                .into_iter()
                .any(|ty| self.relates(ty, key, subject));
        }
        if matches!(ty, TypeId::ANY | TypeId::ERROR) || key == TypeId::ERROR {
            return true;
        }
        if self.types.is_subtype(&SYSTEM, ty, subject)
            || self.types.is_subtype(&SYSTEM, subject, ty)
        {
            return true;
        }
        if ty.is_model() {
            return ty == key || !self.is_subject(ty);
        }
        // What a key of a Model's type converts to depends on the Libraries included.
        key.is_model()
            || matches!(
                resolve::resolve(self.env(), OperatorName::Equal, &[ty, key]),
                Outcome::Resolved(_)
            )
    }

    /// Whether some context in use is of the class `ty`, or of a base type of it. The contexts of
    /// the Model Info that declares `ty` are in use without a `using`; those of a Library only with
    /// its own `include`.
    // spec: 03-developersguide#defining-contexts
    pub(super) fn is_subject(&self, ty: TypeId) -> bool {
        let external = self.external_model(ty);
        let models = self.models.iter().chain(&external);
        let models = models.chain(self.library_models());
        models
            .flat_map(|model| model.contexts())
            .any(|(_, context)| self.types.is_subtype(&SYSTEM, ty, context.subject))
    }

    /// Whether a context may be missing as its declaration, or the `include` of its Library, failed,
    /// which has been reported.
    pub(super) fn has_failed_context(&self) -> bool {
        let own = self.own.as_ref().map(|own| Some(&own.types));
        let included = self
            .includes_in_effect()
            .map(|(_, interface)| interface.map(|interface| &interface.types));
        own.into_iter()
            .chain(included)
            .any(|types| types.is_none_or(|types| !types.failed_contexts.is_empty()))
    }

    /// The name of the Library that declares `ty`, or a base type of it, and a context of that,
    /// for a `ty` that is not [`Self::is_subject`] as the Library is not included directly.
    pub(super) fn missing_include(&self, ty: TypeId) -> Option<String> {
        let mut class = ty;
        while let Some(model) = self.types.model(class) {
            if model.source.is_none() && model.contexts().any(|(_, c)| c.subject == class) {
                return Some(model.name.clone());
            }
            class = self.types.base(&SYSTEM, class)?;
        }
        None
    }
}

/// The names of the elements of `key`, which has no index.
fn key_names(key: &CodePath) -> Vec<String> {
    let names = key.names().unwrap_or_default();
    names.into_iter().map(|name| name.value.clone()).collect()
}

fn elements(count: usize) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} element{plural}")
}
