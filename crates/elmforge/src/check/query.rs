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
//! the iteration index (a Deviation: the translator rejects it). Anywhere but there and in the
//! argument of a `FHIRPath` iteration method ([`super::method`]), `$this`, `$index`, and `$total`
//! are errors.
//!
//! An element access reads through lists (03-developersguide#path-traversal) and through choices,
//! where it reads the element of whichever alternatives have it.

use std::collections::HashMap;

use super::{
    AggregateNode, Checker, ElementOf, NodeId, NodeKind, QueryNode, QueryScope, RelationshipNode,
    ReturnNode, SortItemNode, SortKey, SortNode,
};
use crate::LanguageVersion;
use crate::catalog::{Kind, OperatorName, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::model::ElementType;
use crate::resolve::{self, Outcome};
use crate::source::{Span, TextRange};
use crate::syntax::ast::{self, Expr, Special};
use crate::types::{Shape, TypeId};

/// The alias of the item that a `FHIRPath` iteration method or a list traversal is on, as the
/// translator names it.
pub(super) const THIS: &str = "$this";

/// What a name is of a type.
enum Lookup {
    /// An element of this type; each element that is `System.Any` because its type is not declared
    /// is also listed.
    Found(TypeId, Vec<UnresolvedElement>),
    Missing,
    /// An element its class, declared here, forbids referring to.
    Prohibited(TypeId, Option<Span>),
    Unsupported(&'static str),
}

impl Lookup {
    fn found(ty: TypeId) -> Self {
        Self::Found(ty, Vec::new())
    }
}

/// An element whose type its Model Info does not declare.
struct UnresolvedElement {
    class: TypeId,
    /// The type's name, if there is one.
    reason: Option<String>,
    declared: Option<Span>,
}

impl Checker<'_> {
    /// A tuple, instance, or Concept selector, a query, a retrieve, or `$this`, `$index`, or `$total`. Out of line,
    /// so these add nothing to the frame of every level of expression nesting (ADR 0009).
    #[inline(never)]
    pub(super) fn structured(&mut self, expr: &Expr, range: TextRange) -> NodeId {
        let (kind, ty) = match expr {
            Expr::Tuple(node) => self.tuple(node),
            Expr::Instance(node) => self.instance(node),
            Expr::Concept(node) => (
                NodeKind::Concept {
                    display: node.display.as_ref().map(|display| display.value.clone()),
                },
                TypeId::CONCEPT,
            ),
            Expr::Query(node) => self.query(node),
            Expr::Retrieve(node) => self.retrieve(node),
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

    /// Whether a query-scoped name `name` is in scope.
    pub(super) fn has_local(&self, name: &str) -> bool {
        let scopes = self.visible();
        scopes.last().is_some_and(|scope| {
            let element = scope.sort_element.or(scope.item);
            element.is_some_and(|ty| !matches!(self.find_element(ty, name), Lookup::Missing))
        }) || scopes.iter().any(|scope| {
            let mut names = scope.aliases.iter().chain(&scope.lets);
            names.any(|(other, _)| other == name)
        })
    }

    /// The query-scoped name `name`, if one is in scope: a sort clause's result element, an
    /// element of a `FHIRPath` method's item, an alias, or a `let`, in that order.
    #[inline(never)]
    pub(super) fn local(&mut self, name: &ast::Text) -> Option<(NodeKind, TypeId)> {
        let scope = self.visible().last()?;
        let (sort_element, item) = (scope.sort_element, scope.item);
        for (of, sorting) in [(sort_element, true), (item, false)] {
            let Some(of) = of else { continue };
            let Some(ty) = self.element(of, name, false) else {
                continue;
            };
            let name = name.value.clone();
            let kind = if ty == TypeId::ERROR {
                NodeKind::Error
            } else if sorting {
                NodeKind::IdentifierRef(name)
            } else {
                NodeKind::Element {
                    source: ElementOf::Alias(THIS.to_owned()),
                    path: name,
                }
            };
            return Some((kind, ty));
        }
        let name = name.value.as_str();
        let scopes = self.visible();
        let found = if let Some(ty) = scopes.iter().rev().find_map(|scope| {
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

    /// What `name` is of `ty`, which is not a list.
    ///
    /// A class has its own elements and its base types', its own first. A choice has those of
    /// each alternative that has any, and its element is a choice of theirs
    /// (03-developersguide#choice-types).
    fn find_element(&self, ty: TypeId, name: &str) -> Lookup {
        match self.types.shape(ty) {
            None | Some(Shape::List(_)) => Lookup::Missing,
            Some(Shape::Tuple(elements)) => elements
                .iter()
                .find(|(element, _)| element == name)
                .map_or(Lookup::Missing, |&(_, ty)| Lookup::found(ty)),
            // 04-logicalspecification#property
            Some(Shape::Interval(point)) => match name {
                "low" | "high" => Lookup::found(point),
                "lowClosed" | "highClosed" => Lookup::found(TypeId::BOOLEAN),
                _ => Lookup::Missing,
            },
            Some(Shape::Choice(alternatives)) => {
                let mut found = Vec::new();
                let mut unresolved = Vec::new();
                for &alternative in alternatives.iter() {
                    match self.find_element(alternative, name) {
                        Lookup::Found(ty, more) => {
                            found.push(ty);
                            unresolved.extend(more);
                        }
                        Lookup::Missing => {}
                        refused => return refused,
                    }
                }
                self.types
                    .choice(&SYSTEM, found)
                    .map_or(Lookup::Missing, |ty| Lookup::Found(ty, unresolved))
            }
            Some(Shape::Named(named)) if named.is_model() => self.find_class_element(named, name),
            Some(Shape::Named(named)) => self.find_system_element(named, name),
        }
    }

    /// The type at the path `names` from `ty`, through lists, without reporting anything; `None`
    /// when there is none.
    pub(super) fn find_path(&self, mut ty: TypeId, names: &[String]) -> Option<TypeId> {
        for name in names {
            let Lookup::Found(found, _) =
                self.find_element(self.types.element(ty).unwrap_or(ty), name)
            else {
                return None;
            };
            ty = found;
        }
        Some(ty)
    }

    /// What `name` is of `ty`, a System type.
    fn find_system_element(&self, ty: TypeId, name: &str) -> Lookup {
        self.class_elements(ty)
            .and_then(|elements| elements.into_iter().find(|&(element, _)| element == name))
            .map_or(Lookup::Missing, |(_, ty)| Lookup::found(ty))
    }

    /// What `name` is of `ty`, a type of a Model.
    fn find_class_element(&self, ty: TypeId, name: &str) -> Lookup {
        let mut class = ty;
        while let Some(model) = self.types.model(class) {
            let own = model.elements(self.types, class).unwrap_or_default();
            if let Some(element) = own.iter().find(|element| element.name == name) {
                if element.prohibited {
                    return Lookup::Prohibited(class, self.element_span(&model, class, element));
                }
                return match &element.ty {
                    ElementType::Type(ty) => Lookup::found(*ty),
                    ElementType::Unsupported(what) => Lookup::Unsupported(what),
                    ElementType::Unresolved(reason) => Lookup::Found(
                        TypeId::ANY,
                        vec![UnresolvedElement {
                            class,
                            reason: reason.clone(),
                            declared: self.element_span(&model, class, element),
                        }],
                    ),
                };
            }
            class = self.types.base(&SYSTEM, class).unwrap_or(TypeId::ANY);
        }
        // The bases may end in a System class, which has elements but no Model.
        self.find_system_element(class, name)
    }

    /// The type of element `name` of `ty`, which is not a list. It is the error type once reported,
    /// and `None` when there is no such element, reported when it is `required`.
    ///
    /// An element whose type the Model Info does not declare is `System.Any`, with a warning the
    /// first time a Library reads it (#15, decision 13).
    #[inline(never)]
    pub(super) fn element(
        &mut self,
        ty: TypeId,
        name: &ast::Text,
        required: bool,
    ) -> Option<TypeId> {
        match self.find_element(ty, &name.value) {
            Lookup::Found(element, unresolved) => {
                for unresolved in unresolved {
                    self.warn_unresolved(unresolved, name);
                }
                Some(element)
            }
            Lookup::Missing => {
                if required {
                    self.report_unknown_element(ty, name);
                }
                None
            }
            Lookup::Prohibited(class, declared) => {
                let diagnostic = Diagnostic::error(
                    Code::ProhibitedElement,
                    name.range.in_source(self.source),
                    format!(
                        "the element `{}` of {} is prohibited",
                        name.value,
                        self.display(class)
                    ),
                );
                self.diagnostics.push(match declared {
                    Some(declared) => diagnostic.with_label(declared, "declared here"),
                    None => diagnostic,
                });
                Some(TypeId::ERROR)
            }
            Lookup::Unsupported(what) => {
                self.unsupported(name.range, &format!("elements with {what}"));
                Some(TypeId::ERROR)
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn warn_unresolved(&mut self, element: UnresolvedElement, name: &ast::Text) {
        let UnresolvedElement {
            class,
            reason,
            declared,
        } = element;
        if !self.unresolved_elements.insert((class, name.value.clone())) {
            return;
        }
        let reason = match reason {
            Some(reason) => format!("has the type `{reason}`, which is not declared"),
            None => "has no type".to_owned(),
        };
        let diagnostic = Diagnostic::warning(
            Code::ModelElementUnresolved,
            name.range.in_source(self.source),
            format!(
                "the element `{}` of {} {reason}, so it is read as `System.Any`",
                name.value,
                self.display(class),
            ),
        );
        self.diagnostics.push(match declared {
            Some(declared) => diagnostic.with_label(declared, "declared here"),
            None => diagnostic,
        });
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
            // spec: 09-b-cqlreference#vocabulary, #valueset. The translator's System Model Info
            // has only `id` and `version` (Deviation `vocabulary-spec-elements`).
            TypeId::VOCABULARY | TypeId::CODE_SYSTEM => vec![
                ("id", TypeId::STRING),
                ("version", TypeId::STRING),
                ("name", TypeId::STRING),
            ],
            TypeId::VALUE_SET => vec![
                ("id", TypeId::STRING),
                ("version", TypeId::STRING),
                ("name", TypeId::STRING),
                ("codesystems", self.types.list(TypeId::CODE_SYSTEM)),
            ],
            _ => return None,
        })
    }

    /// `$this`, `$index`, or `$total`: in a sort clause, or in the argument of a `FHIRPath`
    /// iteration method, whose names nested queries see too.
    fn special(&mut self, special: Special, range: TextRange) -> (NodeKind, TypeId) {
        let scopes = self.visible();
        let sort_element = scopes.last().and_then(|scope| scope.sort_element);
        let innermost = scopes.last().is_some_and(|scope| scope.item.is_some());
        let item = scopes.iter().rev().find_map(|scope| scope.item);
        let total = scopes.iter().rev().find_map(|scope| scope.total);
        match (special, sort_element, item) {
            (Special::This | Special::Index, Some(TypeId::ERROR), _) => {
                (NodeKind::Error, TypeId::ERROR)
            }
            (Special::This, Some(element), _) => {
                (NodeKind::IdentifierRef(THIS.to_owned()), element)
            }
            (Special::Index, Some(_), _) => (NodeKind::Iteration, TypeId::INTEGER),
            (Special::This, None, Some(item)) => (NodeKind::AliasRef(THIS.to_owned()), item),
            (Special::Index, None, Some(_)) if innermost => (NodeKind::Iteration, TypeId::INTEGER),
            // `Iteration` would count the nested query's own iterations.
            (Special::Index, None, Some(_)) => {
                self.unsupported(range, "`$index` in a query inside a method's argument")
            }
            (Special::This | Special::Index, None, None) => {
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
            (Special::Total, ..) => match total {
                Some(TypeId::ERROR) => (NodeKind::Error, TypeId::ERROR),
                Some(total) => (NodeKind::Total, total),
                None => {
                    self.report_accessor(
                        range,
                        "`$total` is not defined here".to_owned(),
                        "only the FHIRPath `aggregate` method defines it",
                    );
                    (NodeKind::Error, TypeId::ERROR)
                }
            },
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

    /// `<type> { … }`, for a class type; each value converts to its element's type.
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
        // spec: 09-b-cqlreference#vocabulary: Vocabulary is the abstract base of ValueSet and
        // CodeSystem, and the ELM schema declares it `abstract`.
        if ty == TypeId::VOCABULARY {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::TypeMismatch,
                    node.type_name.range.in_source(self.source),
                    "`Vocabulary` is abstract, so it has no instance selector".to_owned(),
                )
                .with_note("select a `ValueSet` or a `CodeSystem` instead"),
            );
            return error;
        }
        let is_class = if ty.is_model() {
            self.types.kind(&SYSTEM, ty) == Some(Kind::Class)
        } else {
            self.class_elements(ty).is_some()
        };
        if !is_class {
            self.diagnostics.push(Diagnostic::error(
                Code::TypeMismatch,
                node.type_name.range.in_source(self.source),
                format!(
                    "`{}` is not a class type, so it has no instance selector",
                    self.display(ty)
                ),
            ));
            return error;
        }
        let mut elements = Vec::with_capacity(values.len());
        let mut failed = false;
        let mut given: HashMap<&str, TextRange> = HashMap::new();
        for (element, value) in node.elements.iter().zip(values) {
            let name = &element.name;
            // The Reference Translator keeps both, and so does 1.5.
            if self.version >= LanguageVersion::V2_0
                && let Some(&first) = given.get(name.value.as_str())
            {
                self.report_given_twice(name, first);
                failed = true;
                continue;
            }
            given.insert(&name.value, name.range);
            let element_type = self.element(ty, name, true).unwrap_or(TypeId::ERROR);
            if element_type == TypeId::ERROR {
                failed = true;
                continue;
            }
            let value = self.converted(value, element_type, &format!("the `{}`", name.value));
            failed |= self.ty(value) == TypeId::ERROR;
            elements.push((name.value.clone(), value));
        }
        if failed {
            return error;
        }
        (NodeKind::Instance(elements), ty)
    }

    #[cold]
    #[inline(never)]
    fn report_given_twice(&mut self, name: &ast::Text, first: TextRange) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::DuplicateName,
                name.range.in_source(self.source),
                format!("the element `{}` already has a value", name.value),
            )
            .with_label(first.in_source(self.source), "first given here"),
        );
    }

    /// `<receiver>.<name>`: an element of a tuple, class instance, interval, or choice, read
    /// through the alias's scope when the receiver is a query alias; or, of a list, the elements of
    /// its items.
    #[inline(never)]
    pub(super) fn element_access(&mut self, member: &ast::Member) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let name = &member.name;
        let source = self.expression(&member.receiver);
        let ty = self.ty(source);
        if ty == TypeId::ERROR {
            return error;
        }
        if self.types.element(ty).is_some() {
            return self.list_traversal(source, name, member.range);
        }
        let Some(element) = self
            .element(ty, name, true)
            .filter(|&ty| ty != TypeId::ERROR)
        else {
            return error;
        };
        let kind = NodeKind::Element {
            source: self.element_source(source),
            path: name.value.clone(),
        };
        (kind, element)
    }

    /// `source` as what an element is read from: an alias reference, the newest node, becomes the
    /// alias's scope.
    fn element_source(&mut self, source: NodeId) -> ElementOf {
        if source.index() + 1 == self.nodes.len()
            && let Some(node) = self
                .nodes
                .pop_if(|node| matches!(node.kind, NodeKind::AliasRef(_)))
            && let NodeKind::AliasRef(alias) = node.kind
        {
            return ElementOf::Alias(alias);
        }
        ElementOf::Node(source)
    }

    /// `<source>.<name>` of a list: the non-null elements `name` of its items, flattened when each
    /// is a list itself (03-developersguide#path-traversal). It is spelled as the translator spells
    /// it: `source $this where $this.name is not null return all $this.name`. A list of lists is
    /// flattened first, so that the items are not lists.
    #[inline(never)]
    pub(super) fn list_traversal(
        &mut self,
        mut source: NodeId,
        name: &ast::Text,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let Some(mut item) = self.types.element(self.ty(source)) else {
            return error;
        };
        while let Some(inner) = self.types.element(item) {
            source = self.bare_operator(OperatorName::Flatten, source, item, range);
            item = inner;
        }
        let Some(element) = self
            .element(item, name, true)
            .filter(|&ty| ty != TypeId::ERROR)
        else {
            return error;
        };
        let read = |checker: &mut Self| {
            let this = checker.push_synthesized(NodeKind::AliasRef(THIS.to_owned()), item, range);
            let kind = NodeKind::Element {
                source: ElementOf::Node(this),
                path: name.value.clone(),
            };
            checker.push_synthesized(kind, element, range)
        };
        let tested = read(self);
        let is_null = self.bare_operator(OperatorName::IsNull, tested, TypeId::BOOLEAN, range);
        let not_null = self.bare_operator(OperatorName::Not, is_null, TypeId::BOOLEAN, range);
        let value = read(self);
        let query = QueryNode {
            sources: vec![(THIS.to_owned(), source, range)],
            r#where: Some(not_null),
            r#return: Some(ReturnNode {
                distinct: Some(false),
                value,
                range: None,
            }),
            ..QueryNode::default()
        };
        let kind = NodeKind::Query(Box::new(query));
        let ty = self.types.list(element);
        if self.types.element(element).is_none() {
            return (kind, ty);
        }
        let query = self.push_synthesized(kind, ty, range);
        let kind = NodeKind::Operator {
            name: OperatorName::Flatten,
            operands: vec![query],
            signature: Vec::new(),
            precision: None,
            modifier: None,
        };
        (kind, element)
    }

    /// A System operator the translator builds without resolving it, so without a signature.
    fn bare_operator(
        &mut self,
        name: OperatorName,
        operand: NodeId,
        ty: TypeId,
        range: TextRange,
    ) -> NodeId {
        let kind = NodeKind::Operator {
            name,
            operands: vec![operand],
            signature: Vec::new(),
            precision: None,
            modifier: None,
        };
        self.push_synthesized(kind, ty, range)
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
            written: true,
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
                self.push_synthesized(NodeKind::Null, TypeId::ANY, clause.name.range),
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
            let reference = self.push_synthesized(NodeKind::AliasRef(alias.clone()), ty, *range);
            elements.push((alias.clone(), reference));
            types.push((alias.clone(), ty));
        }
        let ty = self.types.tuple(types);
        let range = sources
            .iter()
            .map(|source| source.2)
            .reduce(TextRange::cover)
            .unwrap_or_default();
        let value = self.push_synthesized(NodeKind::Tuple(elements), ty, range);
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

    /// A `where` or `such that` condition, converted implicitly to Boolean if it needs to be (the
    /// translator converts nothing here, a Deviation). An untyped `null` is not a condition. `None`
    /// once reported.
    pub(super) fn clause_condition(&mut self, condition: NodeId, what: &str) -> Option<NodeId> {
        let ty = self.ty(condition);
        if ty == TypeId::ERROR {
            return None;
        }
        if ty != TypeId::ANY
            && let Some(conversion) = resolve::implicit(self.env(), ty, TypeId::BOOLEAN)
        {
            return Some(self.convert(condition, conversion, TypeId::BOOLEAN));
        }
        let range = self.nodes[condition.index()].range;
        self.diagnostics.push(Diagnostic::error(
            Code::TypeMismatch,
            range.in_source(self.source),
            format!("{what} must be Boolean, found {}", self.display(ty)),
        ));
        None
    }

    /// Whether values of type `ty` can be ordered, as sorting needs; reported at `range` when
    /// they cannot. A sort compares the values as they are, so a declared conversion gives no order.
    fn comparable(&mut self, ty: TypeId, range: TextRange) -> bool {
        if !matches!(
            resolve::resolve(self.env().undeclared(), OperatorName::Less, &[ty, ty]),
            Outcome::NoMatch
        ) {
            return true;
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
