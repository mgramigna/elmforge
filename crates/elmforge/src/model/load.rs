//! Loading the Models one compilation uses, through the Resolver and the cache (ADR 0003).

use std::sync::Arc;

use super::info::{self, Required};
use super::{Model, SYSTEM_VERSION};
use crate::diagnostic::{Code, Diagnostic};
use crate::options::{Cache, ModelKey, ModelUse};
use crate::resolver::{ModelInfoRequest, Resolver};
use crate::source::Span;
use crate::syntax::ast;

/// The longest `requiredModelInfo` chain followed, so a host that answers every name cannot
/// recurse without end.
const CHAIN_LIMIT: usize = 64;

/// What a `using` declaration loaded.
#[derive(Debug, Clone)]
pub(crate) enum Loaded {
    /// The built-in System model, declared explicitly.
    System,
    Model(Arc<Model>),
    /// Reported at the `using`.
    Failed,
}

/// Loads Models for one compilation, which may use one version of each.
pub(crate) struct Loader<'a> {
    resolver: &'a dyn Resolver,
    cache: &'a Cache,
    in_use: Vec<ModelUse>,
}

/// A failure to load a Model, before it is tied to a `using`.
struct Failure {
    code: Code,
    message: String,
    /// Locations in Model Info sources, innermost first.
    labels: Vec<(Span, String)>,
}

impl Failure {
    fn new(code: Code, message: String) -> Self {
        Self {
            code,
            message,
            labels: Vec::new(),
        }
    }

    fn label(mut self, span: Span, message: &str) -> Self {
        self.labels.push((span, message.to_owned()));
        self
    }
}

impl<'a> Loader<'a> {
    pub(crate) fn new(resolver: &'a dyn Resolver, cache: &'a Cache) -> Self {
        Self {
            resolver,
            cache,
            in_use: Vec::new(),
        }
    }

    /// Loads the Model of one `using`, at `span`, by its actual name and namespace: the local
    /// alias is only the Library's name for it.
    pub(crate) fn using(
        &mut self,
        using: &ast::Using,
        span: &Span,
    ) -> Result<Loaded, Box<Diagnostic>> {
        // The parser kept the declaration for dependency scans and already reported the
        // version error. Avoid a second error or a host lookup for an invalid declaration.
        if self.cache.options().language_version == crate::LanguageVersion::V1_5
            && (using.namespace.is_some() || using.alias.is_some())
        {
            return Ok(Loaded::Failed);
        }
        let key = ModelKey {
            name: using.model.value.clone(),
            namespace: using.namespace.clone(),
            url: None,
            version: using.version.as_ref().map(|v| v.value.clone()),
        };
        let mut path = Vec::new();
        let loaded = self.load(&key, &mut path).map_err(|failure| {
            let mut diagnostic = Diagnostic::error(failure.code, span.clone(), failure.message);
            for (span, message) in failure.labels {
                diagnostic = diagnostic.with_label(span, message);
            }
            Box::new(diagnostic)
        })?;
        let Some(model) = loaded else {
            return Ok(Loaded::System);
        };
        self.adopt(&model, using.namespace.as_deref(), span)?;
        Ok(Loaded::Model(model))
    }

    /// Puts `model`, and every Model it requires, in use by the `using` at `span`. Another
    /// version of one already in use is an error.
    pub(crate) fn adopt(
        &mut self,
        model: &Arc<Model>,
        namespace: Option<&str>,
        span: &Span,
    ) -> Result<(), Box<Diagnostic>> {
        let mut pending = vec![(model.clone(), namespace)];
        while let Some((next, namespace)) = pending.pop() {
            // A qualified name must resolve consistently even if the URL changes with the
            // version. Different namespace names can also point to the same model URL.
            let mut seen = false;
            for usage in &self.in_use {
                let other = &usage.model;
                let same_namespace = usage.namespace.as_deref() == namespace;
                if other.name != next.name || (!same_namespace && other.url != next.url) {
                    continue;
                }
                if Arc::ptr_eq(other, &next) {
                    seen |= same_namespace;
                    continue;
                }
                let mut diagnostic = Diagnostic::error(
                    Code::ModelVersionConflict,
                    span.clone(),
                    format!(
                        "the model `{}` is already in use at {}, so {} cannot be used too",
                        next.name,
                        described(other),
                        described(&next)
                    ),
                )
                .with_label(usage.span.clone(), format!("uses {}", described(other)))
                .with_note("a compilation uses one version of each model");
                if next.name != model.name {
                    diagnostic =
                        diagnostic.with_note(format!("`{}` requires `{}`", model.name, next.name));
                }
                return Err(Box::new(diagnostic));
            }
            if !seen {
                pending.extend(
                    next.required
                        .iter()
                        .rev()
                        .map(|model| (model.clone(), None)),
                );
                self.in_use.push(ModelUse {
                    model: next,
                    namespace: namespace.map(str::to_owned),
                    span: span.clone(),
                });
            }
        }
        Ok(())
    }

    /// The Model for `key`; `None` is System. `path` names the Models whose requirements led
    /// here.
    fn load(&self, key: &ModelKey, path: &mut Vec<String>) -> Result<Option<Arc<Model>>, Failure> {
        if key.name == "System" {
            return system(key).map(|()| None);
        }
        if let Some(position) = path.iter().position(|name| *name == key.name) {
            let mut chain: Vec<String> = path[position..]
                .iter()
                .map(|name| format!("`{name}`"))
                .collect();
            chain.push(format!("`{}`", key.name));
            return Err(Failure::new(
                Code::ModelInfoCycle,
                format!("a Model Info requires itself: {}", chain.join(" requires ")),
            ));
        }
        if path.len() >= CHAIN_LIMIT {
            return Err(Failure::new(
                Code::ModelInfoMalformed,
                format!("a chain of required Model Infos is longer than {CHAIN_LIMIT}"),
            ));
        }
        if let Some(model) = self.cache.model(key) {
            return Ok(Some(model));
        }
        let wanted = wanted(key);
        let request = ModelInfoRequest {
            name: &key.name,
            namespace: key.namespace.as_deref(),
            url: key.url.as_deref(),
            version: key.version.as_deref(),
        };
        let Some(source) = self.resolver.model_info(&request) else {
            return Err(Failure::new(
                Code::ModelNotFound,
                format!("no Model Info was found for `{}`{wanted}", shown(key)),
            ));
        };
        let malformed = |problem: info::Problem| {
            let message = if problem.code == Code::Unsupported {
                problem.message.clone()
            } else {
                format!(
                    "the Model Info for `{}` cannot be read: {}",
                    shown(key),
                    problem.message
                )
            };
            Failure::new(problem.code, message).label(problem.range.in_source(&source.id), "here")
        };
        let info = info::parse(&source.text).map_err(malformed)?;
        let declared = info.range.in_source(&source.id);
        if info.name != key.name {
            return Err(Failure::new(
                Code::ModelNameMismatch,
                format!(
                    "the Model Info found for `{}` declares the model `{}`",
                    shown(key),
                    info.name
                ),
            )
            .label(declared, "declared here"));
        }
        if key.version.is_some() && key.version != info.version {
            let found = info
                .version
                .as_ref()
                .map_or_else(|| "no version".to_owned(), |v| format!("version '{v}'"));
            return Err(Failure::new(
                Code::ModelVersionMismatch,
                format!(
                    "`{}`{wanted} was asked for, but the Model Info found declares {found}",
                    shown(key)
                ),
            )
            .label(declared, "declared here"));
        }
        let identity = ModelKey {
            name: info.name.clone(),
            namespace: None,
            url: Some(info.url.clone()),
            version: info.version.clone(),
        };
        // Another request found the same model.
        if let Some(model) = self.cache.model(&identity) {
            return Ok(Some(self.cache.insert_model(key.clone(), model)));
        }
        path.push(key.name.clone());
        let required = self.requirements(&info.required, &source.id, path);
        path.pop();
        let types = self.cache.types();
        let build = |first| {
            Model::build(types, info, source.id.clone(), required?, first).map_err(malformed)
        };
        let model = types.add_model(build)?;
        let model = self.cache.insert_model(identity, model);
        Ok(Some(self.cache.insert_model(key.clone(), model)))
    }

    fn requirements(
        &self,
        required: &[Required],
        source: &crate::source::SourceId,
        path: &mut Vec<String>,
    ) -> Result<Vec<Arc<Model>>, Failure> {
        let mut models = Vec::new();
        for required in required {
            let key = ModelKey {
                name: required.name.clone(),
                namespace: None,
                url: required.url.clone(),
                version: required.version.clone(),
            };
            let model = self.load(&key, path).map_err(|failure| {
                failure.label(required.range.in_source(source), "required here")
            })?;
            models.extend(model);
        }
        Ok(models)
    }
}

/// Checks a request for the built-in System model, which is in no namespace.
fn system(key: &ModelKey) -> Result<(), Failure> {
    if key.namespace.is_some() {
        return Err(Failure::new(
            Code::ModelNotFound,
            format!(
                "no Model Info was found for `{}`: the built-in `System` model has no namespace",
                shown(key)
            ),
        ));
    }
    match &key.version {
        Some(version) if version != SYSTEM_VERSION => Err(Failure::new(
            Code::ModelVersionMismatch,
            format!(
                "`System` version '{version}' was asked for, but the built-in version is \
                 '{SYSTEM_VERSION}'"
            ),
        )),
        _ => Ok(()),
    }
}

/// The model that `key` asks for, qualified by its namespace name, for Diagnostics.
fn shown(key: &ModelKey) -> String {
    match &key.namespace {
        Some(namespace) => format!("{namespace}.{}", key.name),
        None => key.name.clone(),
    }
}

/// The version that `key` asks for, if any, for Diagnostics.
fn wanted(key: &ModelKey) -> String {
    let version = key.version.as_ref();
    version.map_or_else(String::new, |v| format!(" version '{v}'"))
}

/// A Model's version, for Diagnostics.
pub(crate) fn described(model: &Model) -> String {
    match &model.version {
        Some(version) => format!("version '{version}'"),
        None => match &model.source {
            Some(source) => format!("an unversioned Model Info ({source})"),
            None => "an unversioned model".to_owned(),
        },
    }
}
