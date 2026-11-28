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
    /// The expression definition at this index of [`ast::Library::definitions`].
    Expression(usize),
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
            DefinitionKind::Expression(_) => Binding::Expression(index),
            DefinitionKind::Failed => Binding::Failed,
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
        .map(|definition| match &definition.kind {
            DefinitionKind::Expression(def) => referenced_names(&def.body)
                .filter_map(|name| match names.get(name) {
                    Some(&Binding::Expression(target)) => Some(target),
                    _ => None,
                })
                .collect(),
            DefinitionKind::Failed => Vec::new(),
        })
        .collect();
    Bound { names, references }
}

/// Every unqualified name in `expr`, in source order. Nothing shadows a Library-level name yet,
/// so this over-approximation is exact.
fn referenced_names(expr: &Expr) -> impl Iterator<Item = &str> {
    let mut stack = vec![expr];
    std::iter::from_fn(move || {
        while let Some(expr) = stack.pop() {
            match expr {
                Expr::Paren(paren) => stack.push(&paren.inner),
                Expr::Unary(unary) => stack.push(&unary.operand),
                // Right first, so the left operand comes off the stack first.
                Expr::Binary(binary) => stack.extend([&binary.right, &binary.left]),
                Expr::Name(name) => return Some(name.value.as_str()),
                Expr::Literal(_) => {}
            }
        }
        None
    })
}
