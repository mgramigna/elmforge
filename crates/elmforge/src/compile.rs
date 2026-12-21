//! The compile driver (ADR 0009): resolve the whole include graph, then check its Libraries from
//! the leaves up, so nothing recurses across Libraries, and lower only the root and any included
//! Library whose ELM depends on a default comparison precision policy from above it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::check::{Checked, CheckedLibrary, PrecisionUse};
use crate::diagnostic::{Code, Diagnostic};
use crate::interface::Interface;
use crate::lower::Lowered;
use crate::model::{Loaded, Loader, Model, described};
use crate::options::{Cache, CachedLibrary, LibraryKey, ModelUse};
use crate::resolver::{LibraryRequest, Resolver};
use crate::source::{Source, SourceId, Span, TextRange};
use crate::syntax::ast::{self, Precision};
use crate::{bind, check, elm, lower, narrative, policy, strip, syntax};

/// The result of compiling one Library.
#[derive(Debug, Clone, PartialEq)]
pub struct Compilation {
    /// The ELM Library, present exactly when no Diagnostic is an error.
    pub elm: Option<elm::Library>,
    /// The ELM of each included Library, at any depth, that [`compile`] does not give for it as a
    /// root, sorted by name and version. As a root, a Library has only its own
    /// `#DefaultComparisonPrecision` directive (CQL 2.0) and those of the Libraries it includes. So
    /// a Library is here when a directive of one that includes it
    ///
    /// - changes its ELM, or
    /// - resolves a [`Code::DirectivePrecisionConflict`] that it has as a root.
    ///
    /// Use these with [`Self::elm`]. Every other included Library is in [`Self::unchanged`]. Empty
    /// when there are errors.
    pub included: Vec<elm::Library>,
    /// The name and version of every other included Library, at any depth, sorted. [`Self::elm`]
    /// needs the ELM that [`compile`] gives for each of these as a root, so it cannot be used with
    /// another Compilation that has the same Library in [`Self::included`]. Empty when there are
    /// errors.
    pub unchanged: Vec<elm::VersionedIdentifier>,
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
/// there are no errors anywhere, lowers the root, builds its narrative, and strips it. It does the
/// same for an included Library only if [`Compilation::included`] has it. The
/// `resolver` supplies Model Infos and included Libraries, and `cache` holds loaded ones to share
/// with other compiles under the same options. An error in an included Library fails the root.
/// Invalid CQL is reported as Diagnostics, never as a panic. Call [`to_json`](crate::to_json) to serialize the result.
pub fn compile(source: &Source, resolver: &dyn Resolver, cache: &Cache) -> Compilation {
    let Some(root) = Unit::parse(source.clone(), None, cache) else {
        return Compilation {
            elm: None,
            included: Vec::new(),
            unchanged: Vec::new(),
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
        clear_of_root: HashSet::new(),
    };
    graph.usings(0);
    let order = graph.resolve();
    let mut root_library = None;
    for index in order {
        if let Some(library) = graph.check(index) {
            root_library = Some(library);
        }
    }
    let reached = graph.reached();
    let mut diagnostics: Vec<Diagnostic> = reached
        .iter()
        .flat_map(|reached| graph.facts(&reached.library).diagnostics)
        .cloned()
        .collect();
    let decided = graph.decide(&reached);
    diagnostics.extend(decided.diagnostics);
    let mut elm = None;
    let mut included = Vec::new();
    let mut unchanged = Vec::new();
    if let Some(checked) = root_library
        && !diagnostics.iter().any(Diagnostic::is_error)
    {
        let with_policy = decided
            .included
            .iter()
            .map(|&(index, precision)| graph.included(&reached[index].library, precision))
            .collect::<Result<Vec<_>, _>>();
        let root = &graph.units[0];
        let own = root.precision.own.map(|own| own.precision);
        let lowered =
            with_policy.and_then(|included| Ok((lower(checked, own, root, cache)?, included)));
        match lowered {
            Ok((root, with_policy)) => {
                elm = Some(root);
                included = with_policy;
                unchanged = graph.unchanged(&reached, &decided.included);
            }
            Err(internal) => diagnostics.push(*internal),
        }
    }
    let root_id = graph.units[0].source.id.clone();
    diagnostics.sort_by(|a, b| {
        let key = |d: &Diagnostic| (d.span.source != root_id, d.span.source.clone());
        key(a)
            .cmp(&key(b))
            .then((a.span.start, a.span.end).cmp(&(b.span.start, b.span.end)))
    });
    Compilation {
        elm,
        included,
        unchanged,
        diagnostics,
    }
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

/// The ELM of a checked Library whose default comparison precision is `default`.
fn lower(
    mut checked: CheckedLibrary,
    default: Option<Precision>,
    unit: &Unit,
    cache: &Cache,
) -> Result<elm::Library, Box<Diagnostic>> {
    let options = cache.options();
    let source = &unit.source;
    if let Some(precision) = default {
        checked.set_default_precision(precision, cache.types());
    }
    let locator = syntax::Locator::new(&source.text, &unit.parsed.tokens);
    let Lowered {
        mut library,
        declarations,
    } = lower::lower(&checked, cache.types(), &locator, &source.id, options)?;
    if options.narrative {
        let header_comments = syntax::header_comments(&unit.parsed.library, &source.text);
        narrative::Sources::new(
            &source.text,
            declarations,
            &header_comments,
            options.local_ids,
        )
        .attach(&mut library, checked.range);
    }
    match strip::strip(&mut library, options) {
        Ok(()) => Ok(library),
        Err(kind) => {
            let message = format!("the strip pass does not know {kind}");
            Err(Box::new(internal(&source.id, &message)))
        }
    }
}

/// A broken invariant in Elmforge, with no better place than the start of `source`.
fn internal(source: &SourceId, message: &str) -> Diagnostic {
    Diagnostic::error(
        Code::Internal,
        TextRange::default().in_source(source),
        format!("{message}; please report this"),
    )
}

/// One Library compiled in this run: the root, or an included Library not yet in the cache.
struct Unit {
    /// The `include` request that found it; `None` for the root.
    key: Option<LibraryKey>,
    source: Arc<Source>,
    parsed: syntax::Parse,
    /// Its own Diagnostics, in its own source.
    diagnostics: Vec<Diagnostic>,
    /// What each of its `include`s resolved to; `None` when reported there.
    includes: Vec<Option<Found>>,
    /// What each of its `using`s loaded.
    usings: Vec<Loaded>,
    /// The Models it and the Libraries it includes use, once it is checked, each with a `using`
    /// that loaded it.
    models: Vec<ModelUse>,
    /// The Model of the types that it, and each Library it includes, directly or not, declares
    /// (CQL 2.0), once it is checked. No two have one name.
    declared: Vec<Arc<Model>>,
    interface: Option<Arc<Interface>>,
    /// What a default comparison precision means to it, once it is checked.
    precision: PrecisionUse,
    /// Whether its result may go in the cache: everything it uses and includes resolved, and
    /// everything it includes is cached or cacheable too.
    cacheable: bool,
}

impl Unit {
    /// Parses `source`; `None` when it is too large for spans to address.
    fn parse(
        source: impl Into<Arc<Source>>,
        key: Option<LibraryKey>,
        cache: &Cache,
    ) -> Option<Self> {
        let source = source.into();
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
            declared: Vec::new(),
            interface: None,
            precision: PrecisionUse::default(),
            cacheable: false,
        })
    }

    /// The name and version it declares.
    fn identity(&self) -> (Option<&str>, Option<&str>) {
        let header = self.parsed.library.header.as_ref();
        (
            header.map(|header| header.name.name.value.as_str()),
            header.and_then(|header| Some(header.version.as_ref()?.value.as_str())),
        )
    }
}

/// An included Library.
#[derive(Clone)]
enum Found {
    Unit(usize),
    Cached(LibraryKey, Arc<CachedLibrary>),
}

/// One Library that the root includes, directly or not, or the root itself.
struct Reached {
    /// A unit or a cached Library.
    library: Found,
    /// Each `include` that resolved: where it is, and the position of its Library among those
    /// reached.
    includes: Vec<(TextRange, usize)>,
}

/// What a unit and a cached Library both know, once checked.
struct Facts<'a> {
    name: &'a str,
    version: Option<&'a str>,
    source: &'a SourceId,
    precision: &'a PrecisionUse,
    diagnostics: &'a [Diagnostic],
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
    /// The cached Libraries known not to include the root, directly or not.
    clear_of_root: HashSet<LibraryKey>,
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
            if let Some(Found::Unit(new)) = target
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
    ) -> Option<Found> {
        // A namespace-qualified include is reported as not compiled yet by the checker.
        if !include.library.qualifiers.is_empty() {
            return None;
        }
        let key = LibraryKey {
            name: include.library.name.value.clone(),
            version: include.version.as_ref().map(|v| v.value.clone()),
        };
        // The root was not found through an `include`, so it has no key: an `include` leads back to
        // it when it finds the root's name and version. Without a version, the host decides which
        // one it finds.
        if key.version.is_some() && self.is_root(&key.name, key.version.as_deref()) {
            self.report_cycle(unit, include, 0, path);
            return None;
        }
        // The cache does not know this root, so a cached Library that leads back to it is walked
        // again, which finds the cycle where a compile with an empty cache does.
        if let Some(cached) = self.cache.library(&key)
            && !self.includes_root(&key, &cached)
        {
            for usage in &cached.models {
                if let Err(diagnostic) =
                    self.loader
                        .adopt(&usage.model, usage.namespace.as_deref(), &usage.span)
                {
                    self.uncacheable = true;
                    self.units[unit].diagnostics.push(*diagnostic);
                }
            }
            return Some(Found::Cached(key, cached));
        }
        if let Some(&existing) = self.keys.get(&key) {
            if on_path.get(existing).copied().unwrap_or(false) {
                self.report_cycle(unit, include, existing, path);
                return None;
            }
            return Some(Found::Unit(existing));
        }
        let span = include.range.in_source(&self.units[unit].source.id);
        let request = LibraryRequest {
            namespace: None,
            name: &key.name,
            version: key.version.as_deref(),
        };
        let Some(source) = self.resolver.library(&request) else {
            // The root is the one Library of its name, whether or not the host can find it.
            if key.version.is_none() && self.units[0].identity().0 == Some(key.name.as_str()) {
                self.report_cycle(unit, include, 0, path);
                return None;
            }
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
            return None;
        };
        let id = source.id.clone();
        let Some(included) = Unit::parse(source, Some(key.clone()), self.cache) else {
            self.units[unit].diagnostics.push(too_large(&id));
            return None;
        };
        if let Some(problem) = mismatch(&key, &included, span) {
            self.units[unit].diagnostics.push(problem);
            return None;
        }
        if self.is_root(&key.name, included.identity().1) {
            self.report_cycle(unit, include, 0, path);
            return None;
        }
        self.units.push(included);
        let index = self.units.len() - 1;
        self.keys.insert(key, index);
        self.usings(index);
        Some(Found::Unit(index))
    }

    /// Whether a Library that declares `name` and `version` is the root. Another version of the
    /// root is another Library.
    fn is_root(&self, name: &str, version: Option<&str>) -> bool {
        self.units[0].identity() == (Some(name), version)
    }

    /// Whether a cached Library is the root or includes it, directly or not.
    fn includes_root(&mut self, key: &LibraryKey, library: &Arc<CachedLibrary>) -> bool {
        if self.clear_of_root.contains(key) {
            return false;
        }
        let mut seen = HashSet::from([key.clone()]);
        let mut stack = vec![(key.clone(), library.clone())];
        while let Some((key, library)) = stack.pop() {
            if self.is_root(&key.name, library.version.as_deref()) {
                return true;
            }
            for (_, key) in &library.includes {
                if !self.clear_of_root.contains(key)
                    && seen.insert(key.clone())
                    && let Some(library) = self.cache.library(key)
                {
                    stack.push((key.clone(), library));
                }
            }
        }
        self.clear_of_root.extend(seen);
        false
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
            .position(|target| matches!(target, Some(Found::Unit(t)) if *t == to))?;
        let include = unit.parsed.library.includes.get(position)?;
        Some(include.range.in_source(&unit.source.id))
    }

    /// Binds and checks one unit against its includes' interfaces.
    fn check_unit(&self, index: usize, diagnostics: &mut Vec<Diagnostic>) -> Checked {
        let unit = &self.units[index];
        let interfaces: Vec<Option<Arc<Interface>>> = unit
            .includes
            .iter()
            .map(|target| match target {
                Some(Found::Unit(unit)) => self.units[*unit].interface.clone(),
                Some(Found::Cached(_, cached)) => Some(cached.interface.clone()),
                None => None,
            })
            .collect();
        let bound = bind::bind(&unit.parsed.library, &unit.source.id, diagnostics);
        check::check(
            &unit.parsed.library,
            &bound,
            &unit.source,
            self.cache,
            &unit.usings,
            &interfaces,
            diagnostics,
        )
    }

    /// Checks one unit, caches it when it can, and returns the Checked Library of the root.
    fn check(&mut self, index: usize) -> Option<CheckedLibrary> {
        let cacheable = !self.uncacheable
            && !self.units[index]
                .usings
                .iter()
                .any(|using| matches!(using, Loaded::Failed))
            && self.units[index]
                .includes
                .iter()
                .all(|target| match target {
                    Some(Found::Unit(unit)) => self.units[*unit].cacheable,
                    Some(Found::Cached(..)) => true,
                    None => false,
                });
        let models = self.models(index);
        let mut diagnostics = std::mem::take(&mut self.units[index].diagnostics);
        let checked = self.check_unit(index, &mut diagnostics);
        let interface = Arc::new(checked.interface);
        let declared = self.declared(index, interface.types.model.as_ref(), &mut diagnostics);
        let unit = &mut self.units[index];
        unit.models = models;
        unit.declared = declared;
        unit.diagnostics = diagnostics;
        unit.interface = Some(interface.clone());
        unit.precision = checked.precision;
        unit.cacheable = cacheable;
        let Some(key) = unit.key.clone() else {
            return checked.library;
        };
        if cacheable {
            let unit = &self.units[index];
            let includes = unit
                .parsed
                .library
                .includes
                .iter()
                .zip(&unit.includes)
                .filter_map(|(include, found)| {
                    let key = self.key(found.as_ref()?)?;
                    Some((include.range, key.clone()))
                })
                .collect();
            self.cache.insert(
                key,
                CachedLibrary {
                    source: unit.source.clone(),
                    version: unit.identity().1.map(str::to_owned),
                    interface,
                    precision: unit.precision,
                    diagnostics: unit.diagnostics.clone(),
                    includes,
                    models: unit.models.clone(),
                    declared: unit.declared.clone(),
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
            Some(Found::Unit(unit)) => self.units[*unit].models.as_slice(),
            Some(Found::Cached(_, cached)) => cached.models.as_slice(),
            None => &[],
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

    /// The Model of the types that a unit, whose own is `own`, and everything it includes declare.
    /// A type name in ELM has the name of its Library and not the version, so another version of a
    /// Library already in use is an error, at the `include` that brings it. That depends on what
    /// the unit includes only, not on where the walk started, so the unit can still be cached.
    // spec: 03-developersguide#data-models-1: "all references to a given model in the same library
    // must be to the same version", and of versions that included Libraries introduce, "the
    // simplest implementation just raises an error".
    fn declared(
        &self,
        index: usize,
        own: Option<&Arc<Model>>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Arc<Model>> {
        let unit = &self.units[index];
        // Each with the `include` that brings it; `None` for the unit's own.
        let mut in_use: Vec<(Arc<Model>, Option<TextRange>)> =
            own.map(|own| (own.clone(), None)).into_iter().collect();
        for (include, target) in unit.parsed.library.includes.iter().zip(&unit.includes) {
            let included = match target {
                Some(Found::Unit(unit)) => &self.units[*unit].declared,
                Some(Found::Cached(_, cached)) => &cached.declared,
                None => continue,
            };
            for model in included {
                let Some((other, first)) = in_use.iter().find(|(m, _)| m.name == model.name) else {
                    in_use.push((model.clone(), Some(include.range)));
                    continue;
                };
                if Arc::ptr_eq(other, model) {
                    continue;
                }
                let source = &unit.source.id;
                let first = first.or(unit.parsed.library.header.as_ref().map(|h| h.range));
                let mut diagnostic = Diagnostic::error(
                    Code::ModelVersionConflict,
                    include.range.in_source(source),
                    format!(
                        "the types or contexts of the Library `{}` are already in use at {}, so those of {} \
                         cannot be used too",
                        model.name,
                        described(other),
                        described(model)
                    ),
                );
                if let Some(first) = first {
                    let label = format!("uses {}", described(other));
                    diagnostic = diagnostic.with_label(first.in_source(source), label);
                }
                diagnostics
                    .push(diagnostic.with_note("a compilation uses one version of each model"));
            }
        }
        in_use.into_iter().map(|(model, _)| model).collect()
    }

    /// The root, first, and every Library it includes, directly or not, each once. Another compile
    /// may cache a Library while this one runs, so one can be both a unit and cached here.
    fn reached(&self) -> Vec<Reached> {
        let mut reached = vec![Reached {
            library: Found::Unit(0),
            includes: Vec::new(),
        }];
        let mut positions: HashMap<LibraryKey, usize> = HashMap::new();
        let mut next = 0;
        while let Some(Reached { library, .. }) = reached.get(next) {
            let includes: Vec<(TextRange, Found)> = match library {
                Found::Unit(index) => {
                    let unit = &self.units[*index];
                    let includes = unit.parsed.library.includes.iter();
                    includes
                        .zip(&unit.includes)
                        .filter_map(|(include, found)| Some((include.range, found.clone()?)))
                        .collect()
                }
                Found::Cached(_, library) => library
                    .includes
                    .iter()
                    .filter_map(|(range, key)| {
                        let library = self.cache.library(key)?;
                        Some((*range, Found::Cached(key.clone(), library)))
                    })
                    .collect(),
            };
            for (range, library) in includes {
                let Some(key) = self.key(&library) else {
                    continue;
                };
                let position = *positions.entry(key.clone()).or_insert_with(|| {
                    reached.push(Reached {
                        library,
                        includes: Vec::new(),
                    });
                    reached.len() - 1
                });
                reached[next].includes.push((range, position));
            }
            next += 1;
        }
        reached
    }

    /// The request that found a Library; `None` for the root.
    fn key<'b>(&'b self, library: &'b Found) -> Option<&'b LibraryKey> {
        match library {
            Found::Unit(index) => self.units[*index].key.as_ref(),
            Found::Cached(key, _) => Some(key),
        }
    }

    fn facts<'b>(&'b self, library: &'b Found) -> Facts<'b> {
        match library {
            Found::Unit(index) => {
                let unit = &self.units[*index];
                let (name, version) = unit.identity();
                let asked = unit.key.as_ref().map(|key| key.name.as_str());
                Facts {
                    name: name.or(asked).unwrap_or_default(),
                    version,
                    source: &unit.source.id,
                    precision: &unit.precision,
                    diagnostics: &unit.diagnostics,
                }
            }
            Found::Cached(key, library) => Facts {
                name: &key.name,
                version: library.version.as_deref(),
                source: &library.source.id,
                precision: &library.precision,
                diagnostics: &library.diagnostics,
            },
        }
    }

    /// Resolves the default comparison precision policies of the root and everything it includes.
    fn decide(&self, reached: &[Reached]) -> policy::Decided {
        let nodes: Vec<policy::Node<'_>> = reached
            .iter()
            .map(|reached| {
                let facts = self.facts(&reached.library);
                policy::Node {
                    name: facts.name,
                    version: facts.version,
                    source: facts.source,
                    precision: facts.precision,
                    includes: &reached.includes,
                }
            })
            .collect();
        policy::decide(&nodes)
    }

    /// The name and version of each included Library that is not in `included`, sorted and each
    /// once, whether or not an `include` asks for the version.
    fn unchanged(
        &self,
        reached: &[Reached],
        included: &[(usize, Option<Precision>)],
    ) -> Vec<elm::VersionedIdentifier> {
        let identity = |reached: &Reached| {
            let facts = self.facts(&reached.library);
            (facts.name.to_owned(), facts.version.map(str::to_owned))
        };
        let mut unchanged: BTreeSet<_> = reached.iter().skip(1).map(identity).collect();
        for &(index, _) in included {
            unchanged.remove(&identity(&reached[index]));
        }
        unchanged
            .into_iter()
            .map(|(name, version)| elm::VersionedIdentifier {
                id: Some(name),
                system: None,
                version,
            })
            .collect()
    }

    /// The ELM of an included Library with the default comparison precision the policies give it,
    /// from the cache or by checking it again: the Checked Tree of an included Library is not
    /// kept (ADR 0009).
    fn included(
        &mut self,
        library: &Found,
        precision: Option<Precision>,
    ) -> Result<elm::Library, Box<Diagnostic>> {
        let source = self.facts(library).source.clone();
        let broken = || {
            let message = "an included Library did not check a second time";
            Box::new(internal(&source, message))
        };
        let key = (self.key(library).ok_or_else(broken)?.clone(), precision);
        if let Some(library) = self.cache.included(&key) {
            return Ok((*library).clone());
        }
        let index = match library {
            Found::Unit(index) => *index,
            Found::Cached(key, library) => self.reopen(key, library).ok_or_else(broken)?,
        };
        let checked = self.check_unit(index, &mut Vec::new());
        let checked = checked.library.ok_or_else(broken)?;
        let unit = &self.units[index];
        let library = lower(checked, precision, unit, self.cache)?;
        if unit.cacheable {
            self.cache.insert_included(key, library.clone());
        }
        Ok(library)
    }

    /// Makes a cached Library a unit again.
    fn reopen(&mut self, key: &LibraryKey, library: &CachedLibrary) -> Option<usize> {
        let mut unit = Unit::parse(library.source.clone(), Some(key.clone()), self.cache)?;
        for (_, key) in &library.includes {
            let included = self.cache.library(key)?;
            unit.includes
                .push(Some(Found::Cached(key.clone(), included)));
        }
        unit.cacheable = true;
        self.units.push(unit);
        let index = self.units.len() - 1;
        self.usings(index);
        Some(index)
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
