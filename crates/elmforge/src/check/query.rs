//! Queries, tuple and instance selectors, element access, and the names queries bring into
//! scope.
//!
//! Names resolve in the translator's order, not "newest hides" (issue #8): in a sort clause, an
//! element of the query's result first; then aliases of every enclosing query, innermost first;
//! then `let` items of every enclosing query, innermost first; then function operands; then
//! Library-level declarations. So an alias hides a newer `let` of the same name, even one of an
//! inner query. A query's sources see only the enclosing queries' names, a `let` item sees the
//! items before it, and a `with` or `without` alias is in scope only in its `such that`. A sort
//! clause sees none of its own query's aliases and `let`s.
//!
//! A query is singular when no primary source is a list; it then returns one value, and may not
//! sort. A multi-source query without a `return` or `aggregate` returns a tuple of its aliases,
//! distinct. An aggregate's accumulator is a `let` typed by its `starting` value, or `Any`
//! without one, when the clause starts from `null`. A sort item that is a bare result element,
//! or `$this`, sorts by that column; any other is an expression. `$index` in a sort clause is
//! the iteration index (a Deviation: the translator rejects it), and `$this`, `$index`, and
//! `$total` anywhere else are errors.

use std::sync::Arc;

use super::{
    AggregateNode, Checker, ElementOf, NodeId, NodeKind, QueryNode, QueryScope, RelationshipNode,
    ReturnNode, SortItemNode, SortKey, SortNode,
};
use crate::catalog::{OperatorName, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::model::{ElementType, Model};
use crate::resolve::{self, Outcome};
use crate::source::TextRange;
use crate::syntax::ast::{self, Expr, Special};
use crate::types::TypeId;

impl Checker<'_> {
    /// A tuple or instance selector, a query, or `$this`, `$index`, or `$total`. Out of line,
    /// so these add nothing to the frame of every level of expression nesting (ADR 0009).
    #[inline(never)]
    pub(super) fn structured(&mut self, expr: &Expr, range: TextRange) -> NodeId {
        let (kind, ty) = match expr {
            Expr::Tuple(node) => self.tuple(node),
            Expr::Instance(node) => self.instance(node),
            Expr::Query(node) => self.query(node),
            Expr::Special(special, at) => self.special(*special, *at),
            _ => (NodeKind::Error, TypeId::ERROR),
        };
        self.push(kind, ty, range)
    }

    /// The query scopes of the definition being checked, outermost first.
    pub(super) fn visible(&self) -> &[QueryScope] {
        let owner = self.in_progress.len();
        let first = self
            .scopes
            .iter()
            .position(|scope| scope.owner == owner)
            .unwrap_or(self.scopes.len());
        &self.scopes[first..]
    }

    /// The query-scoped name `name`, if one is in scope: a sort clause's result element, an
    /// alias, or a `let`, in that order.
    #[inline(never)]
    pub(super) fn local(&self, name: &str) -> Option<(NodeKind, TypeId)> {
        let scopes = self.visible();
        let found = if let Some(element) = scopes.last().and_then(|scope| scope.sort_element)
            && let Some(ty) = self.element_of(element, name)
        {
            (NodeKind::IdentifierRef(name.to_owned()), ty)
        } else if let Some(ty) = scopes.iter().rev().find_map(|scope| {
            scope
                .aliases
                .iter()
                .rev()
                .find(|(alias, _)| alias == name)
                .map(|&(_, ty)| ty)
        }) {
            (NodeKind::AliasRef(name.to_owned()), ty)
        } else {
            let ty = scopes.iter().rev().find_map(|scope| {
                scope
                    .lets
                    .iter()
                    .rev()
                    .find(|(item, _)| item == name)
                    .map(|&(_, ty)| ty)
            })?;
            (NodeKind::QueryLetRef(name.to_owned()), ty)
        };
        // A name whose source or value failed fails silently.
        Some(if found.1 == TypeId::ERROR {
            (NodeKind::Error, TypeId::ERROR)
        } else {
            found
        })
    }

    /// The type of element `name` of a tuple type or a System class type.
    fn element_of(&self, ty: TypeId, name: &str) -> Option<TypeId> {
        if let Some(elements) = self.types.elements(ty) {
            return elements
                .iter()
                .find(|(element, _)| element == name)
                .map(|&(_, ty)| ty);
        }
        self.class_elements(ty)?
            .into_iter()
            .find(|&(element, _)| element == name)
            .map(|(_, ty)| ty)
    }

    /// The elements of a System class type that has them (the System Model Info).
    pub(super) fn class_elements(&self, ty: TypeId) -> Option<Vec<(&'static str, TypeId)>> {
        Some(match ty {
            TypeId::QUANTITY => vec![("value", TypeId::DECIMAL), ("unit", TypeId::STRING)],
            TypeId::RATIO => vec![
                ("numerator", TypeId::QUANTITY),
                ("denominator", TypeId::QUANTITY),
            ],
            TypeId::CODE => vec![
                ("code", TypeId::STRING),
                ("system", TypeId::STRING),
                ("version", TypeId::STRING),
                ("display", TypeId::STRING),
            ],
            TypeId::CONCEPT => vec![
                ("codes", self.types.list(TypeId::CODE)),
                ("display", TypeId::STRING),
            ],
            // The translator's System Model Info has only these two. The spec's `name` and
            // `ValueSet.codesystems` are reported as unsupported by `instance`.
            TypeId::VOCABULARY | TypeId::VALUE_SET | TypeId::CODE_SYSTEM => {
                vec![("id", TypeId::STRING), ("version", TypeId::STRING)]
            }
            _ => return None,
        })
    }

    /// `$this`, `$index`, or `$total`.
    fn special(&mut self, special: Special, range: TextRange) -> (NodeKind, TypeId) {
        let sort_element = self.visible().last().and_then(|scope| scope.sort_element);
        match (special, sort_element) {
            (_, Some(TypeId::ERROR)) => (NodeKind::Error, TypeId::ERROR),
            (Special::This, Some(element)) => {
                (NodeKind::IdentifierRef("$this".to_owned()), element)
            }
            (Special::Index, Some(_)) => (NodeKind::Iteration, TypeId::INTEGER),
            (Special::This | Special::Index, None) => {
                let name = if special == Special::This {
                    "$this"
                } else {
                    "$index"
                };
                self.report_accessor(
                    range,
                    format!("`{name}` is defined only in a sort clause here"),
                    "outside a sort clause, only FHIRPath iteration methods such as `where` \
                     define it",
                );
                (NodeKind::Error, TypeId::ERROR)
            }
            (Special::Total, _) => {
                self.report_accessor(
                    range,
                    "`$total` is not defined here".to_owned(),
                    "only the FHIRPath `aggregate` method defines it",
                );
                (NodeKind::Error, TypeId::ERROR)
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn report_accessor(&mut self, range: TextRange, message: String, note: &str) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::AccessorOutOfScope,
                range.in_source(self.source),
                message,
            )
            .with_note(note),
        );
    }

    /// `Tuple { … }`; elements keep their order, and their types make the tuple type.
    fn tuple(&mut self, node: &ast::TupleSelector) -> (NodeKind, TypeId) {
        let mut elements = Vec::with_capacity(node.elements.len());
        let mut types = Vec::with_capacity(node.elements.len());
        for element in &node.elements {
            let value = self.expression(&element.value);
            types.push((element.name.value.clone(), self.ty(value)));
            elements.push((element.name.value.clone(), value));
        }
        let ty = self.types.tuple(types);
        if ty == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        (NodeKind::Tuple(elements), ty)
    }

    /// `<type> { … }`, for a System class type; each value converts to its element's type.
    fn instance(&mut self, node: &ast::InstanceSelector) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let values: Vec<NodeId> = node
            .elements
            .iter()
            .map(|element| self.expression(&element.value))
            .collect();
        let Some(ty) = self.named_type(&node.type_name) else {
            return error;
        };
        if ty.is_model() {
            return self.unsupported(node.range, "instance selectors of Model Info types");
        }
        // spec: 09-b-cqlreference#vocabulary: Vocabulary is the abstract base of ValueSet and
        // CodeSystem.
        if ty == TypeId::VOCABULARY {
            return self.unsupported(node.range, "instance selectors of `Vocabulary`");
        }
        if let Some(element) = node.elements.iter().find(|element| {
            element.name.value == "name"
                || (ty == TypeId::VALUE_SET && element.name.value == "codesystems")
        }) && [TypeId::CODE_SYSTEM, TypeId::VALUE_SET].contains(&ty)
        {
            return self.unsupported(
                element.name.range,
                "the `name` and `codesystems` elements of terminology types",
            );
        }
        let Some(declared) = self.class_elements(ty) else {
            self.diagnostics.push(Diagnostic::error(
                Code::TypeMismatch,
                node.type_name.range.in_source(self.source),
                format!(
                    "`{}` is not a class type, so it has no instance selector",
                    self.display(ty)
                ),
            ));
            return error;
        };
        let mut elements = Vec::with_capacity(values.len());
        let mut failed = false;
        for (element, value) in node.elements.iter().zip(values) {
            let name = &element.name;
            let Some(&(_, element_type)) = declared.iter().find(|(n, _)| *n == name.value) else {
                self.report_unknown_element(ty, name);
                failed = true;
                continue;
            };
            let value = self.converted(value, element_type, &format!("the `{}`", name.value));
            failed |= self.ty(value) == TypeId::ERROR;
            elements.push((name.value.clone(), value));
        }
        if failed {
            return error;
        }
        (NodeKind::Instance(elements), ty)
    }

    /// `<receiver>.<name>`: an element of a tuple or class instance, read through the alias's
    /// scope when the receiver is a query alias.
    #[inline(never)]
    pub(super) fn element_access(&mut self, member: &ast::Member) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let name = &member.name;
        let (source, ty) = if let Expr::Name(receiver) = &member.receiver
            && let Some((NodeKind::AliasRef(alias), ty)) = self.local(&receiver.value)
        {
            (ElementOf::Alias(alias), ty)
        } else {
            let source = self.expression(&member.receiver);
            (ElementOf::Node(source), self.ty(source))
        };
        if ty == TypeId::ERROR {
            return error;
        }
        if self.types.element(ty).is_some() {
            return self.unsupported(member.range, "element access on a list");
        }
        if let Some(model) = self.types.model(ty) {
            let Some(element_type) = self.model_element(ty, model, name) else {
                return error;
            };
            let kind = NodeKind::Element {
                source,
                path: name.value.clone(),
            };
            return (kind, element_type);
        }
        let Some(element_type) = self.element_of(ty, &name.value) else {
            self.report_unknown_element(ty, name);
            return error;
        };
        let kind = NodeKind::Element {
            source,
            path: name.value.clone(),
        };
        (kind, element_type)
    }

    /// The type of element `name` of a class of `model`, its own or inherited; `None` once
    /// reported.
    ///
    /// An element whose type the Model Info does not declare is `System.Any`, with a warning the
    /// first time a Library reads it (#15, decision 13).
    #[inline(never)]
    fn model_element(
        &mut self,
        ty: TypeId,
        mut model: Arc<Model>,
        name: &ast::Text,
    ) -> Option<TypeId> {
        let mut class = ty;
        let (class, element) = loop {
            let own = model.elements(self.types, class).unwrap_or_default();
            if let Some(element) = own.iter().find(|element| element.name == name.value) {
                break (class, element.clone());
            }
            let base = self.types.base(&SYSTEM, class).unwrap_or(TypeId::ANY);
            let Some(next) = self.types.model(base) else {
                self.report_unknown_element(ty, name);
                return None;
            };
            (class, model) = (base, next);
        };
        let unresolved = match element.ty {
            ElementType::Type(ty) => return Some(ty),
            ElementType::Unsupported(what) => {
                self.unsupported(name.range, &format!("elements with {what}"));
                return None;
            }
            ElementType::Unresolved(unresolved) => unresolved,
        };
        if self
            .unresolved_elements
            .insert((class, element.name.clone()))
        {
            let reason = match unresolved {
                Some(unresolved) => format!("has the type `{unresolved}`, which is not declared"),
                None => "has no type".to_owned(),
            };
            self.diagnostics.push(
                Diagnostic::warning(
                    Code::ModelElementUnresolved,
                    name.range.in_source(self.source),
                    format!(
                        "the element `{}` of {} {reason}, so it is read as `System.Any`",
                        element.name,
                        self.display(class),
                    ),
                )
                .with_label(element.range.in_source(&model.source), "declared here"),
            );
        }
        Some(TypeId::ANY)
    }

    #[cold]
    #[inline(never)]
    fn report_unknown_element(&mut self, ty: TypeId, name: &ast::Text) {
        self.diagnostics.push(Diagnostic::error(
            Code::UnknownElement,
            name.range.in_source(self.source),
            format!("{} has no element named `{}`", self.display(ty), name.value),
        ));
    }

    /// A query. Its sources are checked before its aliases are in scope.
    fn query(&mut self, node: &ast::Query) -> (NodeKind, TypeId) {
        let mut sources = Vec::with_capacity(node.sources.len());
        let mut aliases = Vec::with_capacity(node.sources.len());
        let mut singular = true;
        for source in &node.sources {
            let id = self.expression(&source.source);
            let ty = self.ty(id);
            let element = match self.types.element(ty) {
                Some(element) => {
                    singular = false;
                    element
                }
                None => ty,
            };
            aliases.push((source.alias.value.clone(), element));
            sources.push((source.alias.value.clone(), id, source.range()));
        }
        self.scopes.push(QueryScope {
            owner: self.in_progress.len(),
            aliases,
            ..QueryScope::default()
        });
        let checked = self.query_clauses(node, sources, singular);
        self.scopes.pop();
        checked.unwrap_or((NodeKind::Error, TypeId::ERROR))
    }

    /// Brings `name` into the innermost query's scope, as a `let` when `is_let`, else as an
    /// alias; a no-op outside a query.
    fn bind(&mut self, name: &str, ty: TypeId, is_let: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            let names = if is_let {
                &mut scope.lets
            } else {
                &mut scope.aliases
            };
            names.push((name.to_owned(), ty));
        }
    }

    /// Takes the newest `let` when `is_let`, else the newest alias, out of the innermost query's
    /// scope.
    fn unbind(&mut self, is_let: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            if is_let {
                scope.lets.pop();
            } else {
                scope.aliases.pop();
            }
        }
    }

    /// Everything after a query's sources, with its aliases in scope; `None` when any part
    /// failed, once reported.
    fn query_clauses(
        &mut self,
        node: &ast::Query,
        sources: Vec<(String, NodeId, TextRange)>,
        singular: bool,
    ) -> Option<(NodeKind, TypeId)> {
        let mut failed = sources.iter().any(|s| self.ty(s.1) == TypeId::ERROR);
        let mut lets = Vec::with_capacity(node.lets.len());
        for item in &node.lets {
            let value = self.expression(&item.value);
            let ty = self.ty(value);
            failed |= ty == TypeId::ERROR;
            self.bind(&item.name.value, ty, true);
            let range = item.name.range.cover(item.value.range());
            lets.push((item.name.value.clone(), value, range));
        }
        let mut relationships = Vec::with_capacity(node.relationships.len());
        for relationship in &node.relationships {
            let source = self.expression(&relationship.source.source);
            let ty = self.ty(source);
            let alias = relationship.source.alias.value.clone();
            let element = self.types.element(ty).unwrap_or(ty);
            self.bind(&alias, element, false);
            let such_that = self.expression(&relationship.such_that);
            let such_that = self.clause_condition(such_that, "a `such that` condition");
            self.unbind(false);
            match such_that {
                Some(such_that) if ty != TypeId::ERROR => relationships.push(RelationshipNode {
                    without: relationship.without,
                    alias,
                    source,
                    such_that,
                    range: relationship.range,
                }),
                _ => failed = true,
            }
        }
        let r#where = match &node.r#where {
            Some(condition) => {
                let condition = self.expression(condition);
                let condition = self.clause_condition(condition, "a `where` condition");
                failed |= condition.is_none();
                condition
            }
            None => None,
        };
        let (r#return, aggregate) = match &node.result {
            Some(ast::QueryResult::Return(clause)) => {
                let value = self.expression(&clause.value);
                let clause = ReturnNode {
                    distinct: clause.distinct,
                    value,
                    range: Some(clause.range),
                };
                (Some(clause), None)
            }
            Some(ast::QueryResult::Aggregate(clause)) => (None, Some(self.aggregate(clause))),
            None if sources.len() > 1 => (Some(self.implicit_return(&sources)), None),
            None => (None, None),
        };
        let ty = match (&aggregate, &r#return, sources.first()) {
            (Some(aggregate), _, _) => self.ty(aggregate.value),
            (None, Some(r#return), _) if singular => self.ty(r#return.value),
            (None, Some(r#return), _) => self.types.list(self.ty(r#return.value)),
            (None, None, Some(source)) => self.ty(source.1),
            (None, None, None) => TypeId::ERROR,
        };
        failed |= ty == TypeId::ERROR;
        let sort = match &node.sort {
            None => None,
            Some(sort) if aggregate.is_some() || singular => {
                self.report_sort_not_allowed(sort.range, aggregate.is_some());
                failed = true;
                None
            }
            // A failed result already failed the query; its sort is not checked against it.
            Some(_) if failed => None,
            Some(sort) => {
                let element = self.types.element(ty).unwrap_or(TypeId::ERROR);
                let sort = self.sort(sort, element);
                failed |= sort.is_none();
                sort
            }
        };
        if failed {
            return None;
        }
        let query = QueryNode {
            sources,
            lets,
            relationships,
            r#where,
            r#return,
            aggregate,
            sort,
            singular,
        };
        Some((NodeKind::Query(Box::new(query)), ty))
    }

    /// A sort clause on a query that returns one value: an aggregate query, or one over a
    /// single value.
    #[cold]
    #[inline(never)]
    fn report_sort_not_allowed(&mut self, range: TextRange, aggregate: bool) {
        let kind = if aggregate {
            "an aggregate query"
        } else {
            "a query over a single value"
        };
        self.diagnostics.push(
            Diagnostic::error(
                Code::SortNotAllowed,
                range.in_source(self.source),
                format!("{kind} cannot have a sort clause"),
            )
            .with_note(format!("{kind} returns one value, which has no order")),
        );
    }

    /// `aggregate [all|distinct] <name> [starting <value>]: <body>`; the accumulator is in
    /// scope in the body only.
    fn aggregate(&mut self, clause: &ast::AggregateClause) -> AggregateNode {
        let (starting, accumulator) = match &clause.starting {
            Some(starting) => {
                let starting = self.expression(starting);
                (starting, self.ty(starting))
            }
            None => (
                self.push(NodeKind::Null, TypeId::ANY, clause.name.range),
                TypeId::ANY,
            ),
        };
        self.bind(&clause.name.value, accumulator, true);
        let value = self.expression(&clause.value);
        self.unbind(true);
        AggregateNode {
            name: clause.name.value.clone(),
            distinct: clause.distinct,
            starting,
            value,
            range: clause.range,
        }
    }

    /// The return clause of a multi-source query without one: a tuple of its aliases, distinct.
    fn implicit_return(&mut self, sources: &[(String, NodeId, TextRange)]) -> ReturnNode {
        let mut elements = Vec::with_capacity(sources.len());
        let mut types = Vec::with_capacity(sources.len());
        for (alias, source, range) in sources {
            let ty = self.ty(*source);
            let ty = self.types.element(ty).unwrap_or(ty);
            let reference = self.push(NodeKind::AliasRef(alias.clone()), ty, *range);
            elements.push((alias.clone(), reference));
            types.push((alias.clone(), ty));
        }
        let ty = self.types.tuple(types);
        let range = sources
            .iter()
            .map(|source| source.2)
            .reduce(TextRange::cover)
            .unwrap_or_default();
        let value = self.push(NodeKind::Tuple(elements), ty, range);
        ReturnNode {
            distinct: Some(true),
            value,
            range: None,
        }
    }

    /// A sort clause over results of type `element`; `None` once reported.
    fn sort(&mut self, sort: &ast::Sort, element: TypeId) -> Option<SortNode> {
        if let Some(scope) = self.scopes.last_mut() {
            scope.aliases.clear();
            scope.lets.clear();
            scope.sort_element = Some(element);
        }
        let mut items = Vec::new();
        let mut failed = false;
        match &sort.by {
            ast::SortBy::Direction(direction, range) => {
                failed |= !self.comparable(element, *range);
                items.push(SortItemNode {
                    key: SortKey::Direction,
                    direction: *direction,
                    range: sort.range,
                });
            }
            ast::SortBy::Items(sort_items) => {
                for item in sort_items {
                    let key = self.expression(&item.key);
                    let ty = self.ty(key);
                    if ty == TypeId::ERROR {
                        failed = true;
                        continue;
                    }
                    failed |= !self.comparable(ty, item.key.range());
                    let node = &mut self.nodes[key.index()];
                    let key = if let NodeKind::IdentifierRef(name) = &node.kind {
                        let name = name.clone();
                        node.kind = NodeKind::Moved;
                        SortKey::Column(name, ty)
                    } else {
                        SortKey::Expression(key)
                    };
                    items.push(SortItemNode {
                        key,
                        direction: item.direction.unwrap_or(ast::SortDirection::Asc),
                        range: item.range,
                    });
                }
            }
        }
        (!failed).then_some(SortNode {
            items,
            range: sort.range,
        })
    }

    /// A `where` or `such that` condition, which must already be Boolean: unlike `if`, the
    /// translator casts nothing to Boolean here, not even `null`. `None` once reported.
    fn clause_condition(&mut self, condition: NodeId, what: &str) -> Option<NodeId> {
        let ty = self.ty(condition);
        if ty == TypeId::ERROR {
            return None;
        }
        if self.types.is_subtype(&SYSTEM, ty, TypeId::BOOLEAN) {
            return Some(condition);
        }
        let range = self.nodes[condition.index()].range;
        if self.unsupported_model(&[ty], range) {
            return None;
        }
        self.diagnostics.push(Diagnostic::error(
            Code::TypeMismatch,
            range.in_source(self.source),
            format!("{what} must be Boolean, found {}", self.display(ty)),
        ));
        None
    }

    /// Whether values of type `ty` can be ordered, as sorting needs; reported at `range` when
    /// they cannot.
    fn comparable(&mut self, ty: TypeId, range: TextRange) -> bool {
        if !matches!(
            resolve::resolve(&SYSTEM, self.types, OperatorName::Less, &[ty, ty]),
            Outcome::NoMatch
        ) {
            return true;
        }
        if self.unsupported_model(&[ty], range) {
            return false;
        }
        self.diagnostics.push(Diagnostic::error(
            Code::TypeMismatch,
            range.in_source(self.source),
            format!(
                "values of type {} cannot be sorted, as they have no order",
                self.display(ty)
            ),
        ));
        false
    }
}
