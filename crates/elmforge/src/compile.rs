//! The compile driver (ADR 0009): resolve the whole include graph, then check its Libraries from
//! the leaves up, so nothing recurses across Libraries, and lower only the root.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::check::CheckedLibrary;
use crate::diagnostic::{Code, Diagnostic};
use crate::interface::Interface;
use crate::lower::Lowered;
use crate::model::{Loaded, Loader};
use crate::options::{Cache, CachedLibrary, LibraryKey, ModelUse};
use crate::resolver::{LibraryRequest, Resolver};
use crate::source::{Source, SourceId, Span, TextRange};
use crate::syntax::ast;
use crate::{bind, check, elm, lower, narrative, strip, syntax};

/// The result of compiling one Library.
#[derive(Debug, Clone, PartialEq)]
pub struct Compilation {
    /// The ELM Library, present exactly when no Diagnostic is an error.
    pub elm: Option<elm::Library>,
    /// Every error and warning: the root Library's in source order, then each included
    /// Library's, grouped by source.
    pub diagnostics: Vec<Diagnostic>,
}

impl Compilation {
    /// Whether any Diagnostic is an error, so that no ELM was produced.
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// Compiles one root Library to ELM.
///
/// Runs parse, bind, and check over the root and every Library it includes, then, only when
/// there are no errors anywhere, lowers the root, builds its narrative, and strips it. The
/// `resolver` supplies Model Infos and included Libraries, and `cache` holds loaded ones to share
/// with other compiles under the same options. An error in an included Library fails the root.
/// Invalid CQL is reported as Diagnostics, never as a panic. Call [`to_json`](crate::to_json) to serialize the result.
pub fn compile(source: &Source, resolver: &dyn Resolver, cache: &Cache) -> Compilation {
    let Some(root) = Unit::parse(source.clone(), None, cache) else {
        return Compilation {
            elm: None,
            diagnostics: vec![too_large(&source.id)],
        };
    };
    let mut graph = Graph {
        units: vec![root],
        keys: HashMap::new(),
        resolver,
        cache,
        loader: Loader::new(resolver, cache),
        uncacheable: false,
    };
    graph.usings(0);
    let order = graph.resolve();
    let mut root_library = None;
    for index in order {
        if let Some(library) = graph.check(index) {
            root_library = Some(library);
        }
    }
    let mut diagnostics = graph.diagnostics();
    let root = &graph.units[0];
    let elm = match root_library {
        Some(checked) if !diagnostics.iter().any(Diagnostic::is_error) => {
            lower_root(&checked, root, cache, &mut diagnostics)
        }
        _ => None,
    };
    let root_id = root.source.id.clone();
    diagnostics.sort_by(|a, b| {
        let key = |d: &Diagnostic| (d.span.source != root_id, d.span.source.clone());
        key(a)
            .cmp(&key(b))
            .then((a.span.start, a.span.end).cmp(&(b.span.start, b.span.end)))
    });
    Compilation { elm, diagnostics }
}

fn too_large(source: &SourceId) -> Diagnostic {
    Diagnostic::error(
        Code::SourceTooLarge,
        Span {
            source: source.clone(),
            start: 0,
            end: 0,
        },
        "a Library source must be smaller than 4 GiB",
    )
}

fn lower_root(
    checked: &CheckedLibrary,
    root: &Unit,
    cache: &Cache,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<elm::Library> {
    let options = cache.options();
    let text = &root.source.text;
    let locator = syntax::Locator::new(text, &root.parsed.tokens);
    let lowered = lower::lower(checked, cache.types(), &locator, &root.source.id, options);
    let Lowered {
        mut library,
        declarations,
    } = match lowered {
        Ok(lowered) => lowered,
        Err(internal) => {
            diagnostics.push(*internal);
            return None;
        }
    };
    if options.narrative {
        let header_comments = syntax::header_comments(&root.parsed.library, text);
        narrative::Sources::new(text, declarations, &header_comments, options.local_ids)
            .attach(&mut library, checked.range);
    }
    match strip::strip(&mut library, options) {
        Ok(()) => Some(library),
        Err(kind) => {
            diagnostics.push(Diagnostic::error(
                Code::Internal,
                TextRange::default().in_source(&root.source.id),
                format!("the strip pass does not know {kind}; please report this"),
            ));
            None
        }
    }
}

/// One Library compiled in this run: the root, or an included Library not yet in the cache.
struct Unit {
    /// The `include` request that found it; `None` for the root.
    key: Option<LibraryKey>,
    source: Source,
    parsed: syntax::Parse,
    /// Its own Diagnostics, in its own source.
    diagnostics: Vec<Diagnostic>,
    /// What each of its `include`s resolved to.
    includes: Vec<Target>,
    /// What each of its `using`s loaded.
    usings: Vec<Loaded>,
    /// The Models it and the Libraries it includes use, once it is checked, each with a `using`
    /// that loaded it.
    models: Vec<ModelUse>,
    interface: Option<Arc<Interface>>,
    /// Whether its result may go in the cache: everything it uses and includes resolved, and
    /// everything it includes is cached or cacheable too.
    cacheable: bool,
}

impl Unit {
    /// Parses `source`; `None` when it is too large for spans to address.
    fn parse(source: Source, key: Option<LibraryKey>, cache: &Cache) -> Option<Self> {
        u32::try_from(source.text.len()).ok()?;
        let parsed = syntax::parse(&source.text, &source.id, cache.options().language_version);
        let diagnostics = parsed.diagnostics.clone();
        Some(Self {
            key,
            source,
            parsed,
            diagnostics,
            includes: Vec::new(),
            usings: Vec::new(),
            models: Vec::new(),
            interface: None,
            cacheable: false,
        })
    }
}

#[derive(Clone)]
enum Target {
    Unit(usize),
    Cached(LibraryKey, Arc<CachedLibrary>),
    /// Reported at the `include`.
    Failed,
}

struct Graph<'a> {
    units: Vec<Unit>,
    keys: HashMap<LibraryKey, usize>,
    resolver: &'a dyn Resolver,
    cache: &'a Cache,
    loader: Loader<'a>,
    /// Whether an include cycle or a conflict between model versions was found; then nothing from
    /// this run is cached, because where either is reported depends on where the walk started.
    uncacheable: bool,
}

impl Graph<'_> {
    /// Loads the Model of each `using` of a unit the walk has just reached.
    fn usings(&mut self, index: usize) {
        let unit = &mut self.units[index];
        for using in &unit.parsed.library.usings {
            let span = using.range.in_source(&unit.source.id);
            let loaded = self
                .loader
                .using(using, &span)
                .unwrap_or_else(|diagnostic| {
                    self.uncacheable |= diagnostic.code == Code::ModelVersionConflict;
                    unit.diagnostics.push(*diagnostic);
                    Loaded::Failed
                });
            unit.usings.push(loaded);
        }
    }

    /// Resolves every `include`, depth first and without recursion, and returns the units in
    /// post-order: each after everything it includes, the root last.
    fn resolve(&mut self) -> Vec<usize> {
        let mut order = Vec::new();
        let mut on_path = vec![true];
        let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
        while let Some(&(unit, next)) = stack.last() {
            let Some(include) = self.units[unit].parsed.library.includes.get(next).cloned() else {
                stack.pop();
                on_path[unit] = false;
                order.push(unit);
                continue;
            };
            if let Some(top) = stack.last_mut() {
                top.1 += 1;
            }
            let path: Vec<usize> = stack.iter().map(|&(unit, _)| unit).collect();
            let target = self.include(unit, &include, &path, &on_path);
            if let Target::Unit(new) = target
                && new == self.units.len() - 1
                && on_path.len() < self.units.len()
            {
                on_path.push(true);
                stack.push((new, 0));
            }
            self.units[unit].includes.push(target);
        }
        order
    }

    /// Resolves one `include` of `unit`; `path` is the chain of units being walked.
    fn include(
        &mut self,
        unit: usize,
        include: &ast::Include,
        path: &[usize],
        on_path: &[bool],
    ) -> Target {
        // A namespace-qualified include is reported as not compiled yet by the checker.
        if !include.library.qualifiers.is_empty() {
            return Target::Failed;
        }
        let key = LibraryKey {
            name: include.library.name.value.clone(),
            version: include.version.as_ref().map(|v| v.value.clone()),
        };
        // The root was not found through an `include`, so it has no key; any `include` of its
        // name leads back to it.
        let root_name = self.units[0]
            .parsed
            .library
            .header
            .as_ref()
            .map(|header| header.name.name.value.as_str());
        if root_name == Some(key.name.as_str()) {
            self.report_cycle(unit, include, 0, path);
            return Target::Failed;
        }
        if let Some(cached) = self.cache.library(&key) {
            for usage in &cached.models {
                if let Err(diagnostic) =
                    self.loader
                        .adopt(&usage.model, usage.namespace.as_deref(), &usage.span)
                {
                    self.uncacheable = true;
                    self.units[unit].diagnostics.push(*diagnostic);
                }
            }
            return Target::Cached(key, cached);
        }
        if let Some(&existing) = self.keys.get(&key) {
            if on_path.get(existing).copied().unwrap_or(false) {
                self.report_cycle(unit, include, existing, path);
                return Target::Failed;
            }
            return Target::Unit(existing);
        }
        let span = include.range.in_source(&self.units[unit].source.id);
        let request = LibraryRequest {
            namespace: None,
            name: &key.name,
            version: key.version.as_deref(),
        };
        let Some(source) = self.resolver.library(&request) else {
            let version = key
                .version
                .as_ref()
                .map_or_else(String::new, |v| format!(" version '{v}'"));
            self.units[unit].diagnostics.push(Diagnostic::error(
                Code::LibraryNotFound,
                span,
                format!(
                    "no source was found for the Library `{}`{version}",
                    key.name
                ),
            ));
            return Target::Failed;
        };
        let id = source.id.clone();
        let Some(included) = Unit::parse(source, Some(key.clone()), self.cache) else {
            self.units[unit].diagnostics.push(too_large(&id));
            return Target::Failed;
        };
        if let Some(problem) = mismatch(&key, &included, span) {
            self.units[unit].diagnostics.push(problem);
            return Target::Failed;
        }
        self.units.push(included);
        let index = self.units.len() - 1;
        self.keys.insert(key, index);
        self.usings(index);
        Target::Unit(index)
    }

    fn report_cycle(&mut self, unit: usize, include: &ast::Include, target: usize, path: &[usize]) {
        self.uncacheable = true;
        let name = |graph: &Self, index: usize| {
            graph.units[index]
                .parsed
                .library
                .header
                .as_ref()
                .map_or_else(|| "?".to_owned(), |h| h.name.name.value.clone())
        };
        let start = path.iter().position(|&p| p == target).unwrap_or_default();
        let mut chain: Vec<String> = path[start..].iter().map(|&p| name(self, p)).collect();
        chain.push(name(self, target));
        let source = self.units[unit].source.id.clone();
        let mut diagnostic = Diagnostic::error(
            Code::IncludeCycle,
            include.range.in_source(&source),
            format!(
                "this `include` closes a cycle: {}",
                chain
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(" includes ")
            ),
        )
        .with_note("a Library may not include itself, directly or through others");
        // Each earlier step of the chain, at its own `include`.
        for pair in path[start..].windows(2) {
            if let [from, to] = *pair
                && let Some(step) = self.include_of(from, to)
            {
                diagnostic =
                    diagnostic.with_label(step, format!("`{}` included here", name(self, to)));
            }
        }
        self.units[unit].diagnostics.push(diagnostic);
    }

    /// The span of the `include` in `from` that resolved to `to`.
    fn include_of(&self, from: usize, to: usize) -> Option<Span> {
        let unit = &self.units[from];
        let position = unit
            .includes
            .iter()
            .position(|target| matches!(target, Target::Unit(t) if *t == to))?;
        let include = unit.parsed.library.includes.get(position)?;
        Some(include.range.in_source(&unit.source.id))
    }

    /// Binds and checks one unit against its includes' interfaces, caches it when it can, and
    /// returns the Checked Library of the root.
    fn check(&mut self, index: usize) -> Option<CheckedLibrary> {
        let interfaces: Vec<Option<Arc<Interface>>> = self.units[index]
            .includes
            .iter()
            .map(|target| match target {
                Target::Unit(unit) => self.units[*unit].interface.clone(),
                Target::Cached(_, cached) => Some(cached.interface.clone()),
                Target::Failed => None,
            })
            .collect();
        let cacheable = !self.uncacheable
            && !self.units[index]
                .usings
                .iter()
                .any(|using| matches!(using, Loaded::Failed))
            && self.units[index]
                .includes
                .iter()
                .all(|target| match target {
                    Target::Unit(unit) => self.units[*unit].cacheable,
                    Target::Cached(..) => true,
                    Target::Failed => false,
                });
        let models = self.models(index);
        let unit = &mut self.units[index];
        unit.models = models;
        let mut diagnostics = std::mem::take(&mut unit.diagnostics);
        let bound = bind::bind(&unit.parsed.library, &unit.source.id, &mut diagnostics);
        let checked = check::check(
            &unit.parsed.library,
            &bound,
            &unit.source.id,
            self.cache,
            &unit.usings,
            &interfaces,
            &mut diagnostics,
        );
        unit.diagnostics = diagnostics;
        let interface = Arc::new(checked.interface);
        unit.interface = Some(interface.clone());
        unit.cacheable = cacheable;
        let Some(key) = unit.key.clone() else {
            return checked.library;
        };
        if cacheable {
            let includes = self.units[index]
                .includes
                .iter()
                .filter_map(|target| match target {
                    Target::Unit(unit) => self.units[*unit].key.clone(),
                    Target::Cached(key, _) => Some(key.clone()),
                    Target::Failed => None,
                })
                .collect();
            self.cache.insert(
                key,
                CachedLibrary {
                    interface,
                    diagnostics: self.units[index].diagnostics.clone(),
                    includes,
                    models: self.units[index].models.clone(),
                },
            );
        }
        None
    }

    /// The Models a unit and everything it includes use, its own first.
    fn models(&self, index: usize) -> Vec<ModelUse> {
        let unit = &self.units[index];
        let own = unit
            .usings
            .iter()
            .zip(&unit.parsed.library.usings)
            .filter_map(|(loaded, using)| match loaded {
                Loaded::Model(model) => Some(ModelUse {
                    model: model.clone(),
                    namespace: using.namespace.clone(),
                    span: using.range.in_source(&unit.source.id),
                }),
                Loaded::System | Loaded::Failed => None,
            });
        let included = unit.includes.iter().flat_map(|target| match target {
            Target::Unit(unit) => self.units[*unit].models.as_slice(),
            Target::Cached(_, cached) => cached.models.as_slice(),
            Target::Failed => &[],
        });
        let mut models: Vec<ModelUse> = Vec::new();
        for usage in own.chain(included.cloned()) {
            if !models.iter().any(|other| {
                other.namespace == usage.namespace && Arc::ptr_eq(&other.model, &usage.model)
            }) {
                models.push(usage);
            }
        }
        models
    }

    /// The root's Diagnostics and those of every Library it includes, directly or not, each
    /// Library once.
    fn diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        let mut seen_units = HashSet::new();
        let mut seen_keys = HashSet::new();
        let mut units = vec![0];
        let mut cached: Vec<(LibraryKey, Arc<CachedLibrary>)> = Vec::new();
        while let Some(index) = units.pop() {
            if !seen_units.insert(index) {
                continue;
            }
            let unit = &self.units[index];
            diagnostics.extend(unit.diagnostics.iter().cloned());
            for target in &unit.includes {
                match target {
                    Target::Unit(next) => units.push(*next),
                    Target::Cached(key, library) => cached.push((key.clone(), library.clone())),
                    Target::Failed => {}
                }
            }
        }
        while let Some((key, library)) = cached.pop() {
            if !seen_keys.insert(key) {
                continue;
            }
            diagnostics.extend(library.diagnostics.iter().cloned());
            cached.extend(
                library
                    .includes
                    .iter()
                    .filter_map(|key| Some((key.clone(), self.cache.library(key)?))),
            );
        }
        diagnostics
    }
}

/// Why an included source is not the Library its `include` asks for, if it is not: its
/// `library` declaration names another Library, or another version, or no version where one
/// is asked for (03-developersguide#libraries).
fn mismatch(key: &LibraryKey, included: &Unit, span: Span) -> Option<Diagnostic> {
    let header = included.parsed.library.header.as_ref()?;
    let name = &header.name.name.value;
    if *name != key.name {
        return Some(
            Diagnostic::error(
                Code::LibraryNameMismatch,
                span,
                format!(
                    "the source found for `{}` declares the Library `{name}`",
                    key.name
                ),
            )
            .with_label(
                header.name.range.in_source(&included.source.id),
                "declared here",
            ),
        );
    }
    let wanted = key.version.as_ref()?;
    let found = header.version.as_ref().map(|v| v.value.as_str());
    if found == Some(wanted.as_str()) {
        return None;
    }
    let found = found.map_or_else(|| "no version".to_owned(), |v| format!("version '{v}'"));
    Some(
        Diagnostic::error(
            Code::LibraryVersionMismatch,
            span,
            format!(
                "`{}` version '{wanted}' was asked for, but the source found declares {found}",
                key.name
            ),
        )
        .with_label(header.range.in_source(&included.source.id), "declared here"),
    )
}
