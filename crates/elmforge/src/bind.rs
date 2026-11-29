//! Bind: the Library-level namespace and the syntactic reference graph (ADR 0009).
//!
//! The namespace is flat: every Library-level declaration shares it, and a second declaration
//! with a name already taken is a Diagnostic. The first one keeps the name. A declaration that
//! failed to parse, or that Elmforge cannot compile yet, is still registered, so references to it
//! fail silently.

use std::collections::HashMap;

use crate::diagnostic::{Code, Diagnostic};
use crate::source::SourceId;
use crate::syntax::ast::{self, DefinitionKind, Expr};

/// What a Library-level name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Binding {
    /// The declaration at this index of [`ast::Library::definitions`]: an expression, a
    /// parameter, or a terminology declaration.
    Definition(usize),
    /// A declaration that has already been reported.
    Failed,
}

#[derive(Debug)]
pub(crate) struct Bound<'a> {
    names: HashMap<&'a str, Binding>,
    /// For each definition, the definitions its body might refer to, in source order.
    pub(crate) references: Vec<Vec<usize>>,
}

impl Bound<'_> {
    pub(crate) fn lookup(&self, name: &str) -> Option<Binding> {
        self.names.get(name).copied()
    }
}

pub(crate) fn bind<'a>(
    library: &'a ast::Library,
    source: &SourceId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Bound<'a> {
    let mut names: HashMap<&str, (Binding, &ast::Text)> = HashMap::new();
    for (index, definition) in library.definitions.iter().enumerate() {
        let name = &definition.name;
        if let Some((_, first)) = names.get(name.value.as_str()) {
            diagnostics.push(
                Diagnostic::error(
                    Code::DuplicateName,
                    name.range.in_source(source),
                    format!("`{}` is already declared in this Library", name.value),
                )
                .with_label(first.range.in_source(source), "first declared here"),
            );
            continue;
        }
        let binding = match definition.kind {
            DefinitionKind::Failed => Binding::Failed,
            _ => Binding::Definition(index),
        };
        names.insert(&name.value, (binding, name));
    }
    let names: HashMap<&str, Binding> = names
        .into_iter()
        .map(|(name, (binding, _))| (name, binding))
        .collect();
    let references = library
        .definitions
        .iter()
        .map(|definition| {
            referenced_names(&definition.kind)
                .filter_map(|name| match names.get(name) {
                    Some(&Binding::Definition(target)) => Some(target),
                    _ => None,
                })
                .collect()
        })
        .collect();
    Bound { names, references }
}

/// Every unqualified name a declaration might refer to, in source order. Nothing shadows a
/// Library-level name yet, so this over-approximation is exact.
fn referenced_names(kind: &DefinitionKind) -> impl Iterator<Item = &str> {
    let (expr, terminology): (Option<&Expr>, Vec<&ast::QualifiedName>) = match kind {
        DefinitionKind::Expression(def) => (Some(&def.body), Vec::new()),
        DefinitionKind::Parameter(def) => (def.default.as_ref(), Vec::new()),
        DefinitionKind::ValueSet(def) => (None, def.code_systems.iter().collect()),
        DefinitionKind::Code(def) => (None, vec![&def.code_system]),
        DefinitionKind::Concept(def) => (None, def.codes.iter().collect()),
        DefinitionKind::CodeSystem(_) | DefinitionKind::Failed => (None, Vec::new()),
    };
    let terminology = terminology
        .into_iter()
        .filter(|name| name.qualifiers.is_empty())
        .map(|name| name.name.value.as_str());
    let mut stack: Vec<&Expr> = expr.into_iter().collect();
    terminology.chain(std::iter::from_fn(move || {
        while let Some(expr) = stack.pop() {
            match expr {
                Expr::Name(name) => return Some(name.value.as_str()),
                // Last child first, so the first comes off the stack first.
                other => stack.extend(other.children().into_iter().rev()),
            }
        }
        None
    }))
}
