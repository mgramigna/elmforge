//! The conversions a Library declares with `define implicit conversion` and `define explicit
//! conversion` (CQL 2.0, 03-developersguide#defining-conversions).
//!
//! They work as the conversions of a Model Info do, but apply only where nothing resolves without one
//! ([`Env::prefer_undeclared`]), so that declaring one never changes what compiled before. Overload
//! resolution finds an implicit one by [`Env::function_conversion`] and never applies two in a row. A `convert` takes an explicit one too. Only the conversions in effect
//! differ: the Library's own, and the public ones of each Library it includes directly.
//!
//! The function is chosen from the declared types alone, before any body is checked and without any
//! conversion, so neither the order of declarations nor another conversion can change it. What it
//! returns may be known only once its body is checked, so a use has the type that the conversion
//! declares, and the function is compared with that at the end. A function whose body needs its own
//! conversion is a cycle, found at the end too, so that a long chain costs heap rather than stack.
//!
//! A conversion that failed is still in effect, and using it fails silently (ADR 0007).

use super::{Checker, NodeKind, State};
use crate::bind::Binding;
use crate::catalog::SYSTEM;
use crate::check::CheckedTypeSpec;
use crate::diagnostic::{Code, Diagnostic};
use crate::interface::{ConversionSig, FunctionId, Interface, LibraryIdentity};
use crate::model::{ConversionFunction, DeclaredConversion, ModelConversion};
use crate::resolve::{self, Choice, Conversion, Env};
use crate::source::TextRange;
use crate::syntax::ast::{self, Access, ConversionDef};
use crate::types::TypeId;

/// A conversion as the ELM `ConversionInfoDef` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedConversion {
    pub(crate) from: CheckedTypeSpec,
    pub(crate) to: CheckedTypeSpec,
    /// The name of its function, qualified by the name of the Library that has it.
    pub(crate) function: String,
    pub(crate) range: TextRange,
}

/// One of the Library's own conversions, for its interface.
#[derive(Debug)]
pub(super) struct OwnConversion<'a> {
    def: &'a ConversionDef,
    from: TypeId,
    to: TypeId,
    /// The function, and how this Library refers to it; `None` once reported.
    function: Option<(FunctionId, ConversionFunction)>,
}

/// Where a conversion in effect is from.
struct Origin {
    /// Its function; `None` when it failed.
    id: Option<FunctionId>,
    /// The declaration, or the `include` that brings it.
    range: TextRange,
}

/// One reference from a definition of the Library to another.
#[derive(Debug)]
pub(super) struct Use {
    from: usize,
    to: usize,
    /// Where a conversion makes it, with the types of that.
    conversion: Option<(TextRange, [TypeId; 2])>,
}

/// An overload that a conversion may name.
struct Candidate {
    params: Vec<TypeId>,
    /// The function's name, for one of this Library.
    declared: Option<TextRange>,
}

impl<'a> Checker<'a> {
    /// Resolves the conversions the Library declares, and puts them in effect with those of the
    /// Libraries it includes. The signatures of its functions are known. Returns them as ELM has
    /// them.
    pub(super) fn declared_conversions(&mut self) -> Vec<CheckedConversion> {
        let mut checked = Vec::with_capacity(self.library.conversions.len());
        // Of each conversion in effect, in the same order.
        let mut origins: Vec<Origin> = Vec::new();
        for def in &self.library.conversions {
            let from = self.type_spec(&def.from);
            let to = self.type_spec(&def.to);
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            if self.already_converts(def, from.ty, to.ty) {
                continue;
            }
            let function = self.conversion_function(def, from.ty, to.ty);
            if let Some((id, _)) = &function {
                checked.push(CheckedConversion {
                    from: from.clone(),
                    to: to.clone(),
                    function: format!("{}.{}", id.library.name, id.name),
                    range: def.range,
                });
            }
            let (id, call) = function.clone().unzip();
            self.own_conversions.push(OwnConversion {
                def,
                from: from.ty,
                to: to.ty,
                function,
            });
            let conversion = DeclaredConversion {
                from: from.ty,
                to: to.ty,
                implicit: def.implicit,
                function: call.unwrap_or(ConversionFunction::Failed),
            };
            self.put_in_effect(&mut origins, conversion, id, def.range);
        }
        for index in 0..self.includes.len() {
            let include = &self.library.includes[index];
            let Some(interface) = self.include_in_effect(index) else {
                continue;
            };
            for sig in &interface.conversions {
                if sig.access == Access::Public {
                    let conversion = DeclaredConversion {
                        from: sig.from,
                        to: sig.to,
                        implicit: sig.implicit,
                        function: self.included_function(index, interface, sig),
                    };
                    let id = sig.function.clone();
                    self.put_in_effect(&mut origins, conversion, id, include.range);
                }
            }
        }
        checked
    }

    /// The interface of the include at `index`, if its local name is its own and it did not fail.
    fn include_in_effect(&self, index: usize) -> Option<&'a Interface> {
        let local = &self.library.includes.get(index)?.local_name().value;
        if self.bound.lookup(local) != Some(Binding::Library(index)) {
            return None;
        }
        self.includes.get(index)?.as_deref()
    }

    /// Adds a conversion that the declaration or the `include` at `range` brings, unless one between
    /// its types is in effect: by the same function, that is the same conversion, and by another,
    /// every use of either would be ambiguous.
    fn put_in_effect(
        &mut self,
        origins: &mut Vec<Origin>,
        conversion: DeclaredConversion,
        id: Option<FunctionId>,
        range: TextRange,
    ) {
        let (from, to) = (conversion.from, conversion.to);
        let models = self.models.iter();
        let external = models
            .flat_map(|model| model.conversions(from).iter().map(move |c| (model, c)))
            .find(|(_, external)| self.env().is_same(external.to, to));
        if let Some((model, external)) = external {
            if let Some(id) = &id
                && !self.is_function_of(external, id)
            {
                let by = format!("`{}.{}`", external.library, external.function);
                self.report_ambiguous_conversion(
                    [from, to],
                    range,
                    format!("the model `{}` converts them by {by}", model.name),
                    None,
                );
            }
            return;
        }
        let env = self.env();
        let first = self
            .conversions
            .like(from)
            .find(|(_, c)| env.is_same(c.from, from) && env.is_same(c.to, to))
            .map(|(position, _)| position);
        let Some(position) = first else {
            self.conversions.push(conversion);
            origins.push(Origin { id, range });
            return;
        };
        let Some(first) = origins.get(position) else {
            return;
        };
        match (&first.id, &id) {
            (Some(first_id), Some(id)) if first_id != id => {
                // The Library can change its own declaration, wherever the other one is.
                let is_own = |range: TextRange| {
                    let mut own = self.library.conversions.iter();
                    own.any(|def| def.range == range)
                };
                let (at, other) = if is_own(first.range) && !is_own(range) {
                    (first.range, range)
                } else {
                    (range, first.range)
                };
                let by = format!("`{}.{}`", first_id.library.name, first_id.name);
                let other_by = format!("`{}.{}`", id.library.name, id.name);
                self.report_ambiguous_conversion(
                    [from, to],
                    at,
                    format!("one is by {by}, the other by {other_by}"),
                    Some(other),
                );
            }
            // Declaring it as implicit too makes it so here.
            (Some(_), Some(_)) => {
                if let Some(first) = self.conversions.get_mut(position) {
                    first.implicit |= conversion.implicit;
                }
            }
            // A failed one has been reported.
            _ => {}
        }
    }

    #[cold]
    fn report_ambiguous_conversion(
        &mut self,
        [from, to]: [TypeId; 2],
        range: TextRange,
        note: String,
        other: Option<TextRange>,
    ) {
        let mut diagnostic = Diagnostic::error(
            Code::AmbiguousConversion,
            range.in_source(self.source),
            format!(
                "another conversion from {} to {} is declared, by another function",
                self.display(from),
                self.display(to)
            ),
        )
        .with_note(note);
        if let Some(other) = other {
            diagnostic = diagnostic.with_label(other.in_source(self.source), "the other one");
        }
        self.diagnostics.push(diagnostic);
    }

    /// Whether the conversion of a Model Info is by the function `id`: the one it means here, or,
    /// if its Library is not included, one of that name.
    fn is_function_of(&self, external: &ModelConversion, id: &FunctionId) -> bool {
        let is_library = match self.conversion_library(&external.library) {
            Some(include) => match self.includes.get(include) {
                Some(Some(interface)) => interface.library == id.library,
                // An include that failed has been reported.
                _ => return true,
            },
            None => external.library == id.library.name,
        };
        is_library && external.function == id.name
    }

    /// Reports a declaration between types that need none, as it would never apply or would compete
    /// with System's own conversion.
    // spec: 03-developersguide#conversion-precedence
    fn already_converts(&mut self, def: &ConversionDef, from: TypeId, to: TypeId) -> bool {
        let env = Env {
            models: &[],
            ..self.env().undeclared()
        };
        let system = SYSTEM.explicit_conversion(from, to).is_some();
        let cast = from == TypeId::ANY || resolve::casts(env, from, to);
        if !system && !cast && resolve::implicit(env, from, to).is_none() {
            return self.model_converts(def, from, to);
        }
        // A System function has no Library that ELM could name.
        if self.is_system_function(&def.function) {
            self.unsupported(def.function.range, "a conversion by a System function");
            return true;
        }
        let shown = [from, to].map(|ty| self.display(ty));
        let range = def.from.range().cover(def.to.range());
        let at = range.in_source(self.source);
        let [from, to] = shown;
        self.diagnostics.push(if cast && !system {
            let message = format!("{from} needs no conversion to {to}");
            let note = "a value of a subtype, or of a type that a cast changes, is used as it is";
            Diagnostic::error(Code::ConversionRedundant, at, message).with_note(note)
        } else {
            let message = format!("System already converts {from} to {to}");
            let note = "use `convert` where the conversion is not implicit";
            Diagnostic::error(Code::AmbiguousConversion, at, message).with_note(note)
        });
        true
    }

    /// Reports a declaration that would never apply, as a used model converts a supertype of `from`
    /// to `to`. One from the same type is the same conversion, or ambiguous.
    fn model_converts(&mut self, def: &ConversionDef, from: TypeId, to: TypeId) -> bool {
        let env = self.env();
        let mut models = self.models.iter();
        let is_exact = models.any(|model| {
            let mut conversions = model.conversions(from).iter();
            conversions.any(|external| env.is_same(external.to, to))
        });
        if is_exact || resolve::implicit(env.undeclared(), from, to).is_none() {
            return false;
        }
        let range = def.from.range().cover(def.to.range());
        let [from, to] = [from, to].map(|ty| self.display(ty));
        self.diagnostics.push(
            Diagnostic::error(
                Code::ConversionRedundant,
                range.in_source(self.source),
                format!("a used model already converts {from} to {to}"),
            )
            .with_note("a declared conversion applies only where nothing else converts the value"),
        );
        true
    }

    /// Whether `name` is a System function, and nothing of the Library hides that.
    fn is_system_function(&self, name: &ast::QualifiedName) -> bool {
        let function = &name.name.value;
        let is_system = match name.qualifiers.as_slice() {
            [] => {
                self.bound.functions(function).is_empty()
                    && !self.bound.has_failed_function(function)
            }
            [library] => library.value == "System",
            _ => false,
        };
        is_system && SYSTEM.operator_named(function).is_some()
    }

    /// The function that converts `from` to `to`, by the name in `def`; `None` once reported.
    fn conversion_function(
        &mut self,
        def: &ConversionDef,
        from: TypeId,
        to: TypeId,
    ) -> Option<(FunctionId, ConversionFunction)> {
        let name = &def.function;
        if self.is_system_function(name) {
            self.unsupported(name.range, "a conversion by a System function");
            return None;
        }
        match name.qualifiers.as_slice() {
            [] => self.own_function(def, from),
            [library] => {
                let library = library.clone();
                self.function_of_include(def, &library, from, to)
            }
            _ => {
                self.unsupported(name.range, "namespace-qualified Library names");
                None
            }
        }
    }

    /// The Library's own function that `def` names.
    fn own_function(
        &mut self,
        def: &ConversionDef,
        from: TypeId,
    ) -> Option<(FunctionId, ConversionFunction)> {
        let library = self.library;
        let name = &def.function.name;
        let overloads = self.bound.functions(&name.value);
        let resolved: Vec<(usize, Candidate)> = overloads
            .iter()
            .filter_map(|&index| {
                let candidate = Candidate {
                    params: self.headers[index].as_ref()?.params.clone(),
                    declared: Some(library.definitions[index].name.range),
                };
                Some((index, candidate))
            })
            .collect();
        let failed =
            resolved.len() < overloads.len() || self.bound.has_failed_function(&name.value);
        let (indices, candidates): (Vec<usize>, Vec<Candidate>) = resolved.into_iter().unzip();
        let chosen = self.converting_overload(def, from, &candidates, failed)?;
        let definition = &library.definitions[indices[chosen]];
        // An including Library calls the function itself.
        if def.access == Access::Public && definition.kind.access() == Access::Private {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::PrivateAccess,
                    name.range.in_source(self.source),
                    format!(
                        "a public conversion cannot use the private `{}`",
                        name.value
                    ),
                )
                .with_label(definition.name.range.in_source(self.source), "private")
                .with_note(
                    "a Library that includes this one would call it; declare the conversion \
                     `private` or the function `public`",
                ),
            );
            return None;
        }
        let id = FunctionId {
            library: self.identity(),
            name: name.value.clone(),
            params: candidates[chosen].params.clone(),
        };
        Some((id, ConversionFunction::Own(indices[chosen])))
    }

    /// The function that `def` names in the included `library`.
    fn function_of_include(
        &mut self,
        def: &ConversionDef,
        library: &ast::Text,
        from: TypeId,
        to: TypeId,
    ) -> Option<(FunctionId, ConversionFunction)> {
        let name = &def.function.name;
        let (alias, interface) = self.included(library)?;
        let Some(Binding::Library(include)) = self.bound.lookup(&library.value) else {
            return None;
        };
        let functions = interface.functions(&name.value);
        let candidates: Vec<Candidate> = functions
            .iter()
            .map(|function| Candidate {
                params: function.params.clone(),
                declared: None,
            })
            .collect();
        let failed = interface.has_failed_function(&name.value);
        let chosen = self.converting_overload(def, from, &candidates, failed)?;
        let function = &functions[chosen];
        if function.access == Access::Private {
            self.report_private(&alias, name);
            return None;
        }
        if function.result != TypeId::ERROR && !self.types.is_subtype(&SYSTEM, function.result, to)
        {
            self.report_conversion_result(def, function.result, to, None);
            return None;
        }
        let id = FunctionId {
            library: interface.library.clone(),
            name: name.value.clone(),
            params: function.params.clone(),
        };
        let call = ConversionFunction::Included {
            include,
            name: name.value.clone(),
            params: function.params.clone(),
        };
        Some((id, call))
    }

    /// The one of `candidates` that takes a value of type `from` as it is; `None` once reported, or
    /// if one that `failed` might be it.
    fn converting_overload(
        &mut self,
        def: &ConversionDef,
        from: TypeId,
        candidates: &[Candidate],
        failed: bool,
    ) -> Option<usize> {
        if let Some(exact) = candidates.iter().position(|c| c.params == [from]) {
            return Some(exact);
        }
        let signatures: Vec<&[TypeId]> = candidates.iter().map(|c| c.params.as_slice()).collect();
        let name = &def.function;
        let at = name.range.in_source(self.source);
        let undeclared = Env {
            models: &[],
            ..self.env().undeclared()
        };
        let resolved = resolve::resolve_signatures(undeclared, &signatures, &[from]);
        let (mut diagnostic, shown): (_, Vec<&Candidate>) = match resolved {
            Choice::Resolved(chosen) if chosen.conversions == [Conversion::None] => {
                return Some(chosen.index);
            }
            _ if failed => return None,
            Choice::Ambiguous(positions) => {
                let message = format!(
                    "more than one `{}` takes {} equally well",
                    name.dotted(),
                    self.display(from)
                );
                let shown = positions.into_iter().map(|at| &candidates[at]).collect();
                (Diagnostic::error(Code::AmbiguousCall, at, message), shown)
            }
            _ if candidates.is_empty() => {
                let message = format!("no function named `{}` is declared", name.dotted());
                let diagnostic = Diagnostic::error(Code::UnresolvedName, at, message);
                (diagnostic, Vec::new())
            }
            Choice::Resolved(_) | Choice::NoMatch => {
                let message = format!(
                    "no overload of `{}` takes one operand of type {}",
                    name.dotted(),
                    self.display(from)
                );
                let diagnostic = Diagnostic::error(Code::NoMatchingOverload, at, message)
                    .with_note("the function of a conversion takes just the value to convert");
                (diagnostic, candidates.iter().collect())
            }
        };
        for candidate in shown {
            let shown = format!("`{}({})`", name.name.value, self.shown(&candidate.params));
            diagnostic = match candidate.declared {
                Some(range) => diagnostic.with_label(range.in_source(self.source), shown),
                None => diagnostic.with_note(format!("{shown} is declared")),
            };
        }
        self.diagnostics.push(diagnostic);
        None
    }

    fn report_conversion_result(
        &mut self,
        def: &ConversionDef,
        result: TypeId,
        to: TypeId,
        function: Option<TextRange>,
    ) {
        let mut diagnostic = Diagnostic::error(
            Code::TypeMismatch,
            def.function.range.in_source(self.source),
            format!(
                "`{}` returns {}, not {}",
                def.function.dotted(),
                self.display(result),
                self.display(to)
            ),
        );
        if let Some(function) = function {
            diagnostic = diagnostic.with_label(function.in_source(self.source), "declared here");
        }
        self.diagnostics.push(diagnostic);
    }

    /// How this Library calls the function of a conversion that the include at `index` declares: by
    /// that include, or, for a function of another Library, by an include of the same one.
    fn included_function(
        &self,
        index: usize,
        interface: &Interface,
        sig: &ConversionSig,
    ) -> ConversionFunction {
        let Some(function) = &sig.function else {
            return ConversionFunction::Failed;
        };
        let include = if function.library == interface.library {
            Some(index)
        } else {
            (0..self.includes.len()).find(|&index| {
                self.include_in_effect(index)
                    .is_some_and(|interface| interface.library == function.library)
            })
        };
        match include {
            Some(include) => ConversionFunction::Included {
                include,
                name: function.name.clone(),
                params: function.params.clone(),
            },
            None => ConversionFunction::NotIncluded {
                library: function.library.name.clone(),
                name: function.name.clone(),
            },
        }
    }

    /// Checks what the Library's own functions return, once every definition is checked.
    pub(super) fn conversion_results(&mut self) {
        for own in std::mem::take(&mut self.own_conversions) {
            if let Some((_, ConversionFunction::Own(index))) = own.function
                && let State::Done(result) = self.states[index]
                && result != TypeId::ERROR
                && !self.types.is_subtype(&SYSTEM, result, own.to)
            {
                let name = self.library.definitions[index].name.range;
                self.report_conversion_result(own.def, result, own.to, Some(name));
            }
            self.own_conversions.push(own);
        }
    }

    /// Notes that the definition being checked refers to `to` by name. Its caller is on the on-demand
    /// recursion path, so this keeps the arguments of [`Self::record_use`] off that frame.
    #[inline(never)]
    pub(super) fn record_reference(&mut self, to: usize) {
        self.record_use(to, None);
    }

    /// Notes that the definition being checked refers to `to`, by a conversion if it is one.
    fn record_use(&mut self, to: usize, conversion: Option<(TextRange, [TypeId; 2])>) {
        if !self.own_conversions.is_empty()
            && let Some(&(from, _)) = self.in_progress.last()
        {
            self.uses.push(Use {
                from,
                to,
                conversion,
            });
        }
    }

    /// Reports each cycle of definitions through a conversion, once, at the first use of a
    /// conversion that is part of it. [`Checker::definition_type`] reports the others.
    pub(super) fn conversion_cycles(&mut self) {
        let mut converting: Vec<_> = self
            .uses
            .iter()
            .filter_map(|at| Some((at.from, at.to, at.conversion?)))
            .collect();
        if converting.is_empty() {
            return;
        }
        let count = self.library.definitions.len();
        let (mut edges, mut reversed) = (vec![Vec::new(); count], vec![Vec::new(); count]);
        for at in &self.uses {
            edges[at.from].push(at.to);
            reversed[at.to].push(at.from);
        }
        // Kosaraju's algorithm: two definitions of one component refer to each other.
        let mut component = vec![usize::MAX; count];
        for root in super::post_order(&edges).into_iter().rev() {
            let mut stack = vec![root];
            while let Some(node) = stack.pop() {
                if component[node] == usize::MAX {
                    component[node] = root;
                    stack.extend(&reversed[node]);
                }
            }
        }
        converting.sort_by_key(|&(_, _, (range, _))| (range.start, range.end));
        let mut reported = vec![false; count];
        for (from, to, (range, types)) in converting {
            if component[from] == component[to] && !reported[component[to]] {
                reported[component[to]] = true;
                self.report_conversion_cycle(to, range, types);
            }
        }
    }

    #[cold]
    fn report_conversion_cycle(&mut self, function: usize, range: TextRange, types: [TypeId; 2]) {
        let name = &self.library.definitions[function].name;
        let [from, to] = types.map(|ty| self.display(ty));
        self.diagnostics.push(
            Diagnostic::error(
                Code::CircularReference,
                range.in_source(self.source),
                format!(
                    "`{}` refers to itself through the conversion from {from} to {to}",
                    name.value
                ),
            )
            .with_label(
                name.range.in_source(self.source),
                "the function of the conversion",
            )
            .with_note("this value needs the conversion that the function is for"),
        );
    }

    /// The conversions the Library declares, for its interface.
    pub(super) fn exported_conversions(&self) -> Vec<ConversionSig> {
        let own = self.own_conversions.iter();
        own.map(|own| ConversionSig {
            from: own.from,
            to: own.to,
            implicit: own.def.implicit,
            access: own.def.access,
            function: own.function.as_ref().map(|(id, _)| id.clone()),
        })
        .collect()
    }

    /// The name and version the Library declares.
    pub(super) fn identity(&self) -> LibraryIdentity {
        let header = self.library.header.as_ref();
        LibraryIdentity {
            name: header.map_or_else(String::new, |header| header.name.name.value.clone()),
            version: header.and_then(|header| Some(header.version.as_ref()?.value.clone())),
        }
    }

    /// The call of the function of the declared `conversion` for `operand`, at `range`; `None` once
    /// reported, or when it failed.
    #[inline(never)]
    pub(super) fn declared_conversion_call(
        &mut self,
        operand: super::NodeId,
        conversion: &DeclaredConversion,
        range: TextRange,
    ) -> Option<(NodeKind, TypeId)> {
        if let Some(constant) = self.constant
            && let ConversionFunction::Own(_) | ConversionFunction::Included { .. } =
                conversion.function
        {
            self.report_constant_conversion(constant, conversion, range);
            return None;
        }
        let (name, library, signature) = match &conversion.function {
            &ConversionFunction::Own(index) => {
                self.record_use(index, Some((range, [conversion.from, conversion.to])));
                let signature = self.headers[index].as_ref()?.params.clone();
                let name = self.library.definitions[index].name.value.clone();
                (name, None, signature)
            }
            ConversionFunction::Included {
                include,
                name,
                params,
            } => {
                let include = self.library.includes.get(*include)?;
                let alias = include.local_name().value.clone();
                (name.clone(), Some(alias), params.clone())
            }
            ConversionFunction::NotIncluded { library, name } => {
                self.report_conversion_not_included(conversion, library, name, range);
                return None;
            }
            ConversionFunction::Failed => return None,
        };
        let call = NodeKind::FunctionRef {
            name,
            library,
            operands: vec![operand],
            signature,
        };
        Some((call, conversion.to))
    }

    #[cold]
    #[inline(never)]
    fn report_constant_conversion(
        &mut self,
        constant: super::Constant,
        conversion: &DeclaredConversion,
        range: TextRange,
    ) {
        let name = match &conversion.function {
            ConversionFunction::Own(index) => &self.library.definitions[*index].name.value,
            ConversionFunction::Included { name, .. }
            | ConversionFunction::NotIncluded { name, .. } => name,
            ConversionFunction::Failed => return,
        };
        self.diagnostics.push(
            Diagnostic::error(
                constant.code(),
                range.in_source(self.source),
                format!("{} cannot call the function `{name}`", constant.subject()),
            )
            .with_note(format!(
                "the conversion from {} to {} calls it",
                self.display(conversion.from),
                self.display(conversion.to)
            )),
        );
    }

    #[cold]
    #[inline(never)]
    fn report_conversion_not_included(
        &mut self,
        conversion: &DeclaredConversion,
        library: &str,
        name: &str,
        range: TextRange,
    ) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::ConversionUnavailable,
                range.in_source(self.source),
                format!(
                    "this needs the conversion from {} to {}, by `{library}.{name}`",
                    self.display(conversion.from),
                    self.display(conversion.to)
                ),
            )
            .with_note(format!(
                "add an `include` of the same `{library}` that the Library with the conversion \
                 includes"
            )),
        );
    }

    /// `diagnostic`, which says that values of the types `from` do not convert, with a note for
    /// each declared conversion of one of them that does not apply here: an explicit one, unless
    /// this is a `convert`, or a private one of an included Library.
    #[cold]
    pub(super) fn with_unused_conversions(
        &self,
        mut diagnostic: Diagnostic,
        from: &[TypeId],
        to: Option<TypeId>,
        explicit: bool,
    ) -> Diagnostic {
        let fits = |source: TypeId, target: TypeId| {
            to.is_none_or(|to| self.env().is_same(to, target))
                && from
                    .iter()
                    .any(|&ty| self.types.is_subtype(&SYSTEM, ty, source))
        };
        let mut notes: Vec<String> = Vec::new();
        for conversion in self.conversions.all() {
            if !conversion.implicit && !explicit && fits(conversion.from, conversion.to) {
                let [source, target] = [conversion.from, conversion.to].map(|ty| self.display(ty));
                notes.push(format!(
                    "the conversion from {source} to {target} is explicit; write `convert … to \
                     {target}`"
                ));
            }
        }
        for index in 0..self.includes.len() {
            let Some(interface) = self.include_in_effect(index) else {
                continue;
            };
            for sig in &interface.conversions {
                if sig.access == Access::Private && fits(sig.from, sig.to) {
                    notes.push(format!(
                        "the conversion from {} to {} is private to `{}`",
                        self.display(sig.from),
                        self.display(sig.to),
                        self.library.includes[index].local_name().value
                    ));
                }
            }
        }
        for note in notes {
            if !diagnostic.notes.contains(&note) {
                diagnostic.notes.push(note);
            }
        }
        diagnostic
    }
}
