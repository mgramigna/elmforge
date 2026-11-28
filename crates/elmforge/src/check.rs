//! Check: builds a Checked Tree for each definition (ADR 0009).
//!
//! The driver checks definitions iteratively, in post-order of the binder's reference graph, so a
//! definition's dependencies are done before its turn and long reference chains never recurse.
//! A reference to a definition that is not done yet, which happens only inside a cycle, checks it
//! on demand; those entries count against the nesting limit. A reference back to a definition
//! still in progress closes a cycle: it gets one Diagnostic, with the chain as labels, and every
//! definition on the cycle gets the error type silently.
//!
//! Everything this slice cannot compile yet is reported as [`Code::Unsupported`], so a Library is
//! never silently half-compiled.

use crate::bind::{Binding, Bound};
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};
use crate::syntax::NESTING_LIMIT;
use crate::syntax::ast::{self, Access, DefinitionKind, Expr, LiteralKind};
use crate::types::Type;

/// A checked Library: everything lowering needs, with every decision made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedLibrary {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    /// Expression definitions, in source order.
    pub(crate) definitions: Vec<CheckedDef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedDef {
    pub(crate) name: String,
    pub(crate) access: Access,
    /// From `define` to the end of the body.
    pub(crate) range: TextRange,
    pub(crate) tree: Tree,
}

impl CheckedDef {
    pub(crate) fn result_type(&self) -> Type {
        self.tree.root().ty
    }
}

/// One definition's Checked Tree: an arena of nodes, so dropping it never recurses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tree {
    nodes: Vec<Node>,
    root: NodeId,
}

impl Tree {
    fn single(node: Node) -> Self {
        Self {
            nodes: vec![node],
            root: NodeId(0),
        }
    }

    pub(crate) fn root(&self) -> &Node {
        &self.nodes[self.root.0 as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NodeId(u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Node {
    pub(crate) kind: NodeKind,
    pub(crate) ty: Type,
    /// The source the node came from, enclosing parentheses included.
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NodeKind {
    /// A Boolean, Integer, Decimal, or String literal, with its ELM value text.
    Literal(String),
    Null,
    ExpressionRef(String),
    /// A failed expression, already reported.
    Error,
}

/// Checks `library`. Returns `None` when it has errors, which are added to `diagnostics`.
pub(crate) fn check(
    library: &ast::Library,
    bound: &Bound<'_>,
    source: &SourceId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<CheckedLibrary> {
    let errors_before = diagnostics.iter().filter(|d| d.is_error()).count();
    let unsupported = |range: TextRange, what: &str| {
        Diagnostic::error(
            Code::Unsupported,
            range.in_source(source),
            format!("Elmforge cannot compile {what} yet"),
        )
    };
    for using in &library.usings {
        diagnostics.push(unsupported(using.range, "`using` declarations"));
    }
    for include in &library.includes {
        diagnostics.push(unsupported(include.range, "`include` declarations"));
    }
    let header = match &library.header {
        Some(header) if header.name.qualifiers.is_empty() => Some(header),
        Some(header) => {
            diagnostics.push(unsupported(
                header.name.range,
                "namespace-qualified Library names",
            ));
            None
        }
        // A header with a syntax error has already been reported.
        None if errors_before > 0 => None,
        None => {
            diagnostics.push(unsupported(
                TextRange::default(),
                "a Library without a `library` declaration",
            ));
            None
        }
    };

    let mut checker = Checker {
        library,
        bound,
        source,
        diagnostics,
        states: vec![State::NotStarted; library.definitions.len()],
        trees: vec![None; library.definitions.len()],
        in_progress: Vec::new(),
        on_demand_depth: 0,
    };
    for index in post_order(&bound.references) {
        if checker.states[index] == State::NotStarted {
            checker.check_definition(index, None);
        }
    }
    let trees = checker.trees;

    let errors_after = diagnostics.iter().filter(|d| d.is_error()).count();
    let header = header.filter(|_| errors_after == errors_before)?;
    let definitions = library
        .definitions
        .iter()
        .zip(trees)
        .filter_map(|(definition, tree)| match &definition.kind {
            DefinitionKind::Expression(def) => Some(CheckedDef {
                name: definition.name.value.clone(),
                access: def.access,
                range: def.range,
                tree: tree?,
            }),
            DefinitionKind::Failed => None,
        })
        .collect();
    Some(CheckedLibrary {
        name: header.name.name.value.clone(),
        version: header.version.as_ref().map(|v| v.value.clone()),
        definitions,
    })
}

/// Definition indices in post-order of `references`, visiting roots and edges in source order.
/// Iterative, so a long chain costs heap rather than stack.
fn post_order(references: &[Vec<usize>]) -> Vec<usize> {
    let mut visited = vec![false; references.len()];
    let mut order = Vec::with_capacity(references.len());
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for root in 0..references.len() {
        if visited[root] {
            continue;
        }
        visited[root] = true;
        stack.push((root, 0));
        while let Some((node, next_edge)) = stack.last_mut() {
            let node = *node;
            if let Some(&target) = references[node].get(*next_edge) {
                *next_edge += 1;
                if !visited[target] {
                    visited[target] = true;
                    stack.push((target, 0));
                }
            } else {
                stack.pop();
                order.push(node);
            }
        }
    }
    order
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    NotStarted,
    InProgress,
    Done(Type),
}

struct Checker<'a> {
    library: &'a ast::Library,
    bound: &'a Bound<'a>,
    source: &'a SourceId,
    diagnostics: &'a mut Vec<Diagnostic>,
    states: Vec<State>,
    trees: Vec<Option<Tree>>,
    /// The definitions being checked, outermost first, each with the reference that started it
    /// on demand.
    in_progress: Vec<(usize, Option<TextRange>)>,
    on_demand_depth: u32,
}

impl Checker<'_> {
    fn check_definition(&mut self, index: usize, entered_by: Option<TextRange>) -> Type {
        let Some(definition) = self.library.definitions.get(index) else {
            return Type::Error;
        };
        let DefinitionKind::Expression(def) = &definition.kind else {
            self.states[index] = State::Done(Type::Error);
            return Type::Error;
        };
        self.states[index] = State::InProgress;
        self.in_progress.push((index, entered_by));
        let tree = Tree::single(self.expression(&def.body));
        self.in_progress.pop();
        let ty = tree.root().ty;
        self.states[index] = State::Done(ty);
        self.trees[index] = Some(tree);
        ty
    }

    fn expression(&mut self, expr: &Expr) -> Node {
        // Parentheses produce no node; the node inside takes their range, as the translator's
        // locators do.
        let range = expr.range();
        let mut inner = expr;
        while let Expr::Paren(paren) = inner {
            inner = &paren.inner;
        }
        let (kind, ty) = match inner {
            Expr::Literal(literal) => match &literal.kind {
                LiteralKind::Null => (NodeKind::Null, Type::Any),
                LiteralKind::Boolean(value) => {
                    (NodeKind::Literal(value.to_string()), Type::Boolean)
                }
                LiteralKind::Integer(digits) => (NodeKind::Literal(digits.clone()), Type::Integer),
                LiteralKind::Decimal(digits) => (NodeKind::Literal(digits.clone()), Type::Decimal),
                LiteralKind::String(value) => (NodeKind::Literal(value.clone()), Type::String),
            },
            Expr::Name(name) => self.reference(name),
            Expr::Paren(_) => (NodeKind::Error, Type::Error),
        };
        Node { kind, ty, range }
    }

    fn reference(&mut self, name: &ast::Text) -> (NodeKind, Type) {
        let error = (NodeKind::Error, Type::Error);
        let target = match self.bound.lookup(&name.value) {
            Some(Binding::Expression(target)) => target,
            Some(Binding::Failed) => return error,
            None => {
                self.diagnostics.push(Diagnostic::error(
                    Code::UnresolvedName,
                    name.range.in_source(self.source),
                    format!("nothing named `{}` is declared in this Library", name.value),
                ));
                return error;
            }
        };
        let ty = match self.states[target] {
            State::Done(ty) => ty,
            State::InProgress => {
                self.report_cycle(target, name.range);
                Type::Error
            }
            State::NotStarted if self.on_demand_depth >= NESTING_LIMIT => {
                self.diagnostics.push(Diagnostic::error(
                    Code::NestingTooDeep,
                    name.range.in_source(self.source),
                    format!(
                        "definitions may depend on each other at most {NESTING_LIMIT} levels deep"
                    ),
                ));
                Type::Error
            }
            State::NotStarted => {
                self.on_demand_depth += 1;
                let ty = self.check_definition(target, Some(name.range));
                self.on_demand_depth -= 1;
                ty
            }
        };
        if ty == Type::Error {
            return error;
        }
        (NodeKind::ExpressionRef(name.value.clone()), ty)
    }

    /// Reports the cycle that the reference at `closing` to `target` completes.
    fn report_cycle(&mut self, target: usize, closing: TextRange) {
        let name_of = |index: usize| {
            self.library
                .definitions
                .get(index)
                .map_or("?", |d| d.name.value.as_str())
        };
        let start = self
            .in_progress
            .iter()
            .position(|&(index, _)| index == target)
            .unwrap_or_default();
        let chain = &self.in_progress[start..];
        let message = if chain.len() <= 1 {
            format!("`{}` refers to itself", name_of(target))
        } else {
            let through: Vec<String> = chain[1..]
                .iter()
                .map(|&(index, _)| format!("`{}`", name_of(index)))
                .collect();
            format!(
                "`{}` refers to itself through {}",
                name_of(target),
                through.join(", ")
            )
        };
        let mut diagnostic = Diagnostic::error(
            Code::CircularReference,
            closing.in_source(self.source),
            message,
        );
        for pair in chain.windows(2) {
            if let [(from, _), (to, Some(reference))] = *pair {
                diagnostic = diagnostic.with_label(
                    reference.in_source(self.source),
                    format!("`{}` refers to `{}` here", name_of(from), name_of(to)),
                );
            }
        }
        self.diagnostics.push(diagnostic);
    }
}

#[cfg(test)]
mod tests {
    use super::post_order;

    #[test]
    fn post_order_puts_dependencies_first() {
        // 0 -> 1 -> 2, 3 -> 0
        assert_eq!(
            post_order(&[vec![1], vec![2], vec![], vec![0]]),
            [2, 1, 0, 3]
        );
        // A cycle still yields every node once.
        assert_eq!(post_order(&[vec![1], vec![0]]), [1, 0]);
    }
}
