//! Bind: the Library-level namespace and the syntactic reference graph (ADR 0009).
//!
//! The namespace is flat: every Library-level declaration shares it, and a second declaration
//! with a name already taken is a Diagnostic. The first one keeps the name. A declaration that
//! failed to parse, or that Elmforge cannot compile yet, is still registered, so references to it
//! fail silently.
//!
//! Functions live apart from it: each name has a set of overloads, so `define F` and
//! `define function F()` can coexist. A function whose definition failed marks its name, so calls
//! to it fail silently too.

use std::collections::{HashMap, HashSet};

use crate::diagnostic::{Code, Diagnostic};
use crate::source::SourceId;
use crate::syntax::ast::{self, DefinitionKind, Expr};

/// What a Library-level name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Binding {
    /// The declaration at this index of [`ast::Library::definitions`]: an expression, a
    /// parameter, or a terminology declaration.
    Definition(usize),
    /// The included Library at this index of [`ast::Library::includes`], by its local name.
    Library(usize),
    /// A model named by a `using`, or the built-in System model.
    Model,
    /// A declaration that has already been reported.
    Failed,
}

#[derive(Debug)]
pub(crate) struct Bound<'a> {
    names: HashMap<&'a str, Binding>,
    /// Each function name's overloads, as definition indices in source order.
    functions: HashMap<&'a str, Vec<usize>>,
    /// Function names with a definition that failed.
    failed_functions: HashSet<&'a str>,
    /// For each definition, the definitions its body might refer to, in source order.
    pub(crate) references: Vec<Vec<usize>>,
    /// For each `using`, whether its local name refers to its model: not when an earlier
    /// declaration of a different model took the name.
    usings: Vec<bool>,
}

impl Bound<'_> {
    pub(crate) fn lookup(&self, name: &str) -> Option<Binding> {
        self.names.get(name).copied()
    }

    /// The overloads named `name`, in source order.
    pub(crate) fn functions(&self, name: &str) -> &[usize] {
        self.functions.get(name).map_or(&[], Vec::as_slice)
    }

    /// Whether a function named `name` failed, so a call that matches nothing is not reported.
    pub(crate) fn has_failed_function(&self, name: &str) -> bool {
        self.failed_functions.contains(name)
    }

    /// Whether the `using` at this index of [`ast::Library::usings`] is in effect: its local name
    /// was not already taken by a different model.
    pub(crate) fn in_effect(&self, using: usize) -> bool {
        self.usings.get(using).copied().unwrap_or(false)
    }
}

pub(crate) fn bind<'a>(
    library: &'a ast::Library,
    source: &SourceId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Bound<'a> {
    // Where each name is declared: the System model's own is nowhere.
    let mut names: HashMap<&str, (Binding, Option<&ast::Text>)> = HashMap::new();
    names.insert("System", (Binding::Model, None));
    let mut models: HashMap<&str, &ast::Using> = HashMap::new();
    let mut usings = Vec::with_capacity(library.usings.len());
    for using in &library.usings {
        let local = using.local_name();
        // Repeating a plain 1.5 declaration is allowed. The loader checks its version.
        let taken = match models.get(local.value.as_str()) {
            Some(first) => {
                first.model.value != using.model.value
                    || first.namespace != using.namespace
                    || first.alias.is_some()
                    || using.alias.is_some()
            }
            None => local.value == "System" && using.model.value != "System",
        };
        usings.push(!taken);
        if taken {
            let first = models
                .get(local.value.as_str())
                .map(|first| first.local_name());
            diagnostics.push(duplicate(local, first, source));
            continue;
        }
        models.entry(&local.value).or_insert(using);
        names
            .entry(&local.value)
            .or_insert((Binding::Model, Some(local)));
    }
    let mut functions: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut failed_functions = HashSet::new();
    for (index, include) in library.includes.iter().enumerate() {
        let name = include.local_name();
        if let Some((_, first)) = names.get(name.value.as_str()) {
            diagnostics.push(duplicate(name, *first, source));
            continue;
        }
        names.insert(&name.value, (Binding::Library(index), Some(name)));
    }
    for (index, definition) in library.definitions.iter().enumerate() {
        let name = &definition.name;
        match definition.kind {
            DefinitionKind::Function(_) => {
                functions.entry(&name.value).or_default().push(index);
                continue;
            }
            DefinitionKind::FailedFunction => {
                failed_functions.insert(name.value.as_str());
                continue;
            }
            _ => {}
        }
        if let Some((_, first)) = names.get(name.value.as_str()) {
            diagnostics.push(duplicate(name, *first, source));
            continue;
        }
        let binding = match definition.kind {
            DefinitionKind::Failed => Binding::Failed,
            _ => Binding::Definition(index),
        };
        names.insert(&name.value, (binding, Some(name)));
    }
    let names: HashMap<&str, Binding> = names
        .into_iter()
        .map(|(name, (binding, _))| (name, binding))
        .collect();
    let references = library
        .definitions
        .iter()
        .map(|definition| {
            let mut targets = Vec::new();
            for reference in referenced_names(&definition.kind) {
                match reference {
                    Reference::Name(name) => {
                        if let Some(&Binding::Definition(target)) = names.get(name) {
                            targets.push(target);
                        }
                    }
                    Reference::Call(name) => {
                        targets.extend(functions.get(name).into_iter().flatten());
                    }
                }
            }
            targets
        })
        .collect();
    Bound {
        names,
        functions,
        failed_functions,
        references,
        usings,
    }
}

fn duplicate(name: &ast::Text, first: Option<&ast::Text>, source: &SourceId) -> Diagnostic {
    let diagnostic = Diagnostic::error(
        Code::DuplicateName,
        name.range.in_source(source),
        format!("`{}` is already declared in this Library", name.value),
    );
    match first {
        Some(first) => diagnostic.with_label(first.range.in_source(source), "first declared here"),
        None => diagnostic.with_note(format!("`{}` names the built-in model", name.value)),
    }
}

/// A name a declaration might refer to.
enum Reference<'a> {
    /// A bare name: an expression, parameter, or terminology declaration.
    Name(&'a str),
    /// A call, plain or fluent: any overload of the function.
    Call(&'a str),
}

/// Every unqualified name a declaration might refer to, in source order. In a function body,
/// a bare name equal to an operand refers to the operand, so it is left out.
fn referenced_names(kind: &DefinitionKind) -> impl Iterator<Item = Reference<'_>> {
    let (expr, terminology, operands): (Option<&Expr>, Vec<&ast::QualifiedName>, Vec<&str>) =
        match kind {
            DefinitionKind::Expression(def) => (Some(&def.body), Vec::new(), Vec::new()),
            DefinitionKind::Parameter(def) => (def.default.as_ref(), Vec::new(), Vec::new()),
            DefinitionKind::ValueSet(def) => (None, def.code_systems.iter().collect(), Vec::new()),
            DefinitionKind::Code(def) => (None, vec![&def.code_system], Vec::new()),
            DefinitionKind::Concept(def) => (None, def.codes.iter().collect(), Vec::new()),
            DefinitionKind::Function(def) => (
                def.body.as_ref(),
                Vec::new(),
                def.operands.iter().map(|o| o.name.value.as_str()).collect(),
            ),
            DefinitionKind::CodeSystem(_)
            | DefinitionKind::Context(..)
            | DefinitionKind::Failed
            | DefinitionKind::FailedFunction => (None, Vec::new(), Vec::new()),
        };
    let terminology = terminology
        .into_iter()
        .filter(|name| name.qualifiers.is_empty())
        .map(|name| Reference::Name(name.name.value.as_str()));
    let mut stack: Vec<&Expr> = expr.into_iter().collect();
    terminology.chain(std::iter::from_fn(move || {
        while let Some(expr) = stack.pop() {
            // Last child first, so the first comes off the stack first.
            stack.extend(expr.children().into_iter().rev());
            match expr {
                Expr::Name(name) if !operands.contains(&name.value.as_str()) => {
                    return Some(Reference::Name(name.value.as_str()));
                }
                Expr::Call(call) => return Some(Reference::Call(call.name.value.as_str())),
                Expr::Member(member) if member.args.is_some() => {
                    return Some(Reference::Call(member.name.value.as_str()));
                }
                _ => {}
            }
        }
        None
    }))
}
