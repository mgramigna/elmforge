//! `FHIRPath` methods (16-i-fhirpathtranslation): `x.where(…)` and the others, each rewritten as
//! the operator or query the appendix gives for it, spelled as the translator spells it.
//!
//! The argument of an iteration method (`where`, `select`, `all`, `exists`, `repeat`, and
//! `aggregate`) is evaluated for each item of the receiver, `$this`. Directly in it, a bare name
//! that is an element of the item reads that element, before any alias, `let`, operand, or
//! Library-level name; a query nested there has names of its own, and reaches the item only as
//! `$this`. Anywhere in it, a call of a method name is that method of `$this`, and a call that a
//! fluent function accepts with `$this` as its first argument is that call. System functions never
//! take `$this` implicitly (a Deviation).
//!
//! `all` is always true and `select` drops duplicates, as the 1.5.3 appendix writes them and the
//! translator emits them; in CQL 2.0, `select` keeps them (`return all`). `repeat` and, in 2.0,
//! `repeatAll`, which keeps duplicates, are lists of the type of `select` applied twice.
//!
//! An operator method added after 1.5 takes precedence only when its System overload is visible.
//! In older versions, try user-defined functions first, then check for a version Diagnostic
//! (ADR 0010).

use std::collections::HashSet;

use super::query::THIS;
use super::{
    Checker, NodeId, NodeKind, Phase, QueryNode, QueryScope, ReturnNode, StructureOperator,
};
use crate::LanguageVersion;
use crate::catalog::{Kind, OperatorName, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::model::ElementType;
use crate::resolve;
use crate::source::TextRange;
use crate::syntax::NESTING_LIMIT;
use crate::syntax::ast::{self, Expr, LiteralKind, SetModifier};
use crate::types::TypeId;

/// The name of the `let` item of `select`, as the translator names it.
const SELECTED: &str = "$a";

/// The 1.5 names the translator reads as `FHIRPath` methods before any fluent function
/// (`SystemMethodResolver.kt` at v5.7.0).
const METHODS: &[&str] = &[
    "abs",
    "aggregate",
    "all",
    "allFalse",
    "allTrue",
    "anyFalse",
    "anyTrue",
    "as",
    "ceiling",
    "children",
    "combine",
    "contains",
    "convertsToBoolean",
    "convertsToDate",
    "convertsToDateTime",
    "convertsToDecimal",
    "convertsToInteger",
    "convertsToQuantity",
    "convertsToString",
    "convertsToTime",
    "count",
    "descendants",
    "descendents",
    "distinct",
    "empty",
    "endsWith",
    "exclude",
    "exists",
    "exp",
    "first",
    "floor",
    "hasValue",
    "iif",
    "indexOf",
    "intersect",
    "is",
    "last",
    "lastIndexOf",
    "length",
    "ln",
    "log",
    "lower",
    "matches",
    "memberOf",
    "not",
    "ofType",
    "power",
    "repeat",
    "replace",
    "replaceMatches",
    "round",
    "select",
    "single",
    "skip",
    "sqrt",
    "startsWith",
    "subsetOf",
    "substring",
    "subsumedBy",
    "subsumes",
    "supersetOf",
    "tail",
    "take",
    "toBoolean",
    "toChars",
    "toDate",
    "toDateTime",
    "toDecimal",
    "toInteger",
    "toQuantity",
    "toString",
    "toTime",
    "trace",
    "truncate",
    "union",
    "upper",
    "where",
];

/// The methods CQL 2.0 adds that are not only a System operator.
const METHODS_SINCE_2_0: &[&str] = &["repeatAll"];

/// The System operator that a method is, with the receiver as its first operand, if it is only that.
pub(super) fn operator_of(method: &str) -> Option<OperatorName> {
    Some(match method {
        "abs" => OperatorName::Abs,
        "allTrue" => OperatorName::AllTrue,
        "anyTrue" => OperatorName::AnyTrue,
        "ceiling" => OperatorName::Ceiling,
        "comparable" => OperatorName::Comparable, // spec: 16-i-fhirpathtranslation#comparable
        "convertsToBoolean" => OperatorName::ConvertsToBoolean,
        "convertsToDate" => OperatorName::ConvertsToDate,
        "convertsToDateTime" => OperatorName::ConvertsToDateTime,
        "convertsToDecimal" => OperatorName::ConvertsToDecimal,
        "convertsToInteger" => OperatorName::ConvertsToInteger,
        "convertsToQuantity" => OperatorName::ConvertsToQuantity,
        "convertsToString" => OperatorName::ConvertsToString,
        "convertsToTime" => OperatorName::ConvertsToTime,
        "count" => OperatorName::Count,
        "distinct" => OperatorName::Distinct,
        "endsWith" => OperatorName::EndsWith,
        "exclude" => OperatorName::Except,
        "exists" => OperatorName::Exists,
        "exp" => OperatorName::Exp,
        "first" => OperatorName::First,
        "floor" => OperatorName::Floor,
        "intersect" => OperatorName::Intersect,
        "last" => OperatorName::Last,
        "length" => OperatorName::Length,
        "ln" => OperatorName::Ln,
        "log" => OperatorName::Log,
        "lower" => OperatorName::Lower,
        "matches" => OperatorName::Matches,
        "matchesFull" => OperatorName::MatchesFull, // spec: 16-i-fhirpathtranslation#matchesfull
        "memberOf" => OperatorName::InValueSet,
        "not" => OperatorName::Not,
        "power" => OperatorName::Power,
        "replaceMatches" => OperatorName::ReplaceMatches,
        "round" => OperatorName::Round,
        "single" => OperatorName::SingletonFrom,
        "skip" => OperatorName::Skip,
        "startsWith" => OperatorName::StartsWith,
        "subsetOf" => OperatorName::IncludedIn,
        "substring" => OperatorName::Substring,
        "subsumedBy" => OperatorName::SubsumedBy,
        "subsumes" => OperatorName::Subsumes,
        "supersetOf" => OperatorName::Includes,
        "tail" => OperatorName::Tail,
        "take" => OperatorName::Take,
        "toBoolean" => OperatorName::ToBoolean,
        "toChars" => OperatorName::ToChars,
        "toDate" => OperatorName::ToDate,
        "toDateTime" => OperatorName::ToDateTime,
        "toDecimal" => OperatorName::ToDecimal,
        "toInteger" => OperatorName::ToInteger,
        "toQuantity" => OperatorName::ToQuantity,
        "toString" => OperatorName::ToString,
        "toTime" => OperatorName::ToTime,
        "truncate" => OperatorName::Truncate,
        "union" => OperatorName::Union,
        "upper" => OperatorName::Upper,
        _ => return None,
    })
}

/// How many arguments a method that is not only an operator takes, under `version`.
fn arity(method: &str, version: LanguageVersion) -> Option<std::ops::RangeInclusive<usize>> {
    Some(match method {
        // spec: 16-i-fhirpathtranslation#combine
        "combine" if version >= LanguageVersion::V2_0 => 1..=2,
        "allFalse" | "anyFalse" | "children" | "descendants" | "descendents" | "empty"
        | "hasValue" | "sqrt" => 0..=0,
        "aggregate" | "iif" => 1..=2,
        "exists" => 0..=1,
        "all" | "as" | "combine" | "contains" | "indexOf" | "is" | "lastIndexOf" | "ofType"
        | "repeat" | "repeatAll" | "select" | "trace" | "where" => 1..=1,
        _ => return None,
    })
}

impl Checker<'_> {
    /// Recognize methods available in the selected Language Version.
    pub(super) fn is_method(&self, name: &str) -> bool {
        METHODS.contains(&name)
            || (self.version >= LanguageVersion::V2_0 && METHODS_SINCE_2_0.contains(&name))
            || operator_of(name)
                .is_some_and(|op| SYSTEM.overloads_in(op, self.version).next().is_some())
    }

    /// The item `$this` is, in the argument of a `FHIRPath` iteration method.
    pub(super) fn implicit_this(&self) -> Option<TypeId> {
        let scopes = self.visible();
        // In a sort clause, `$this` is the query's result.
        if scopes.last()?.sort_element.is_some() {
            return None;
        }
        scopes.iter().rev().find_map(|scope| scope.item)
    }

    /// `$this`, an implicit receiver at `range`.
    fn this(&mut self, item: TypeId, range: TextRange) -> NodeId {
        self.push_synthesized(NodeKind::AliasRef(THIS.to_owned()), item, range)
    }

    /// A call by name in the argument of an iteration method: a method of `$this`, a fluent call
    /// of it, or else an ordinary call.
    #[inline(never)]
    pub(super) fn call_of_this(&mut self, item: TypeId, call: &ast::Call) -> (NodeKind, TypeId) {
        let name = &call.name;
        if self.is_method(&name.value) {
            let this = self.this(item, name.range);
            return self.method(this, name, &call.args, call.range);
        }
        let gated = self.is_gated_method(&name.value, call.args.len());
        if gated && !self.has_method_candidate(&name.value) {
            return self.method_version_error(name, call.range);
        }
        let Some(args) = self.arguments(&call.args) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        let before = self.nodes.len();
        let mut operands = vec![self.this(item, name.range)];
        operands.extend(&args);
        let local = self.bound.functions(&name.value);
        // An ordinary call that needs no declared conversion is before a fluent one that does.
        let phase = Phase::before(self.system_takes(name, &args) || self.local_takes(local, &args));
        if let Some(resolved) = self.fluent_call(&operands, name, (true, phase)) {
            return resolved;
        }
        self.nodes.truncate(before);
        if let Some(resolved) = self.user_call(local, args.clone(), name, (false, None)) {
            return resolved;
        }
        if gated {
            return self.method_version_error(name, call.range);
        }
        if let Some(operator) = operator_of(&name.value) {
            // The fluent call's synthetic receiver was discarded before trying the ordinary call.
            operands[0] = self.this(item, name.range);
            let shadowing = !local.is_empty() || self.bound.has_failed_function(&name.value);
            if self.should_try_system(operator, &operands, shadowing) {
                return self.operator(operator, operands, call.range);
            }
            self.nodes.truncate(before);
        }
        self.system_call(args, call)
    }

    /// A 2.0 iteration method in 1.5 can still be a user function (ADR 0010).
    pub(super) fn is_gated_method(&self, name: &str, count: usize) -> bool {
        self.version < LanguageVersion::V2_0
            && METHODS_SINCE_2_0.contains(&name)
            && arity(name, LanguageVersion::V2_0).is_some_and(|args| args.contains(&count))
            && !self.bound.has_failed_function(name)
            && !self
                .includes
                .iter()
                .flatten()
                .any(|lib| lib.has_failed_function(name))
    }

    /// Without a candidate, skip checking the projection as an ordinary argument.
    /// Its element names and `$this` only have meaning in the method's scope.
    pub(super) fn has_method_candidate(&self, name: &str) -> bool {
        !self.bound.functions(name).is_empty()
            || self.includes.iter().flatten().any(|lib| {
                lib.functions(name)
                    .iter()
                    .any(|sig| sig.access == ast::Access::Public)
            })
    }

    pub(super) fn method_version_error(
        &mut self,
        name: &ast::Text,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        self.diagnostics.push(Diagnostic::version_required(
            range.in_source(self.source),
            &format!("the `{}()` method", name.value),
            self.version,
            LanguageVersion::V2_0,
        ));
        (NodeKind::Error, TypeId::ERROR)
    }

    /// `<receiver>.<name>(<args>)`, for a `FHIRPath` method.
    #[inline(never)]
    pub(super) fn method(
        &mut self,
        receiver: NodeId,
        name: &ast::Text,
        args: &[Expr],
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        if let Some(takes) = arity(&name.value, self.version)
            && !takes.contains(&args.len())
        {
            // Only 2.0 has the two-argument `combine`.
            if name.value == "combine" && args.len() == 2 {
                self.diagnostics.push(Diagnostic::version_required(
                    range.in_source(self.source),
                    "the two-argument `combine()` method",
                    self.version,
                    LanguageVersion::V2_0,
                ));
            } else {
                self.report_arity(name, &takes);
            }
            return error;
        }
        match (name.value.as_str(), args) {
            // An argument that is evaluated for each item of a failed receiver cannot be checked.
            (
                "where" | "select" | "all" | "exists" | "repeat" | "repeatAll" | "aggregate" | "as"
                | "is" | "ofType" | "children" | "descendants" | "descendents",
                _,
            ) if self.ty(receiver) == TypeId::ERROR => error,
            ("where" | "select" | "all" | "exists", [argument]) => {
                self.filter(receiver, name, argument, range)
            }
            ("repeat", [element]) => self.repeat(receiver, element, false),
            ("repeatAll", [element]) => self.repeat(receiver, element, true),
            ("combine", [other, ordered]) => self.combine_all(receiver, other, ordered, range),
            ("aggregate", [iteration, initial @ ..]) => {
                self.aggregate_method(receiver, name, iteration, initial.first())
            }
            ("as" | "is" | "ofType", [ty]) => self.type_method(receiver, name, ty, range),
            ("children", _) => self.structure(StructureOperator::Children, receiver, name),
            ("descendants", _) => self.structure(StructureOperator::Descendants, receiver, name),
            ("descendents", _) => self.structure(StructureOperator::Descendents, receiver, name),
            _ => match self.arguments(args) {
                Some(args) if self.ty(receiver) != TypeId::ERROR => {
                    self.operator_method(receiver, name, args, range)
                }
                _ => error,
            },
        }
    }

    /// `X.combine(Y, true)`, which is `X union all ordered Y`, or `X.combine(Y, false)`, which is
    /// `X union all Y` (CQL 2.0). The flag decides the ELM, so it must be a Boolean literal.
    /// `X.combine(Y)` keeps the 1.5 translation, `Flatten({ X, Y })`.
    // spec: 16-i-fhirpathtranslation#combine
    #[inline(never)]
    fn combine_all(
        &mut self,
        receiver: NodeId,
        other: &Expr,
        ordered: &Expr,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let other = self.expression(other);
        if self.ty(other) == TypeId::ERROR || self.ty(receiver) == TypeId::ERROR {
            return error;
        }
        let mut flag = ordered;
        while let Expr::Paren(paren) = flag {
            flag = &paren.inner;
        }
        let modifier = match flag {
            Expr::Literal(ast::Literal {
                kind: LiteralKind::Boolean(true),
                ..
            }) => SetModifier::AllOrdered,
            Expr::Literal(ast::Literal {
                kind: LiteralKind::Boolean(false),
                ..
            }) => SetModifier::All,
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    Code::TypeMismatch,
                    ordered.range().in_source(self.source),
                    "the second argument of `combine()` must be `true` or `false`, \
                     which selects the translation at compile time",
                ));
                return error;
            }
        };
        self.set_operator(
            OperatorName::Union,
            [receiver, other],
            Some((modifier, ordered.range())),
            range,
        )
    }

    #[cold]
    #[inline(never)]
    fn report_arity(&mut self, name: &ast::Text, takes: &std::ops::RangeInclusive<usize>) {
        let takes = match (*takes.start(), *takes.end()) {
            (0, 0) => "no arguments".to_owned(),
            (1, 1) => "one argument".to_owned(),
            (least, most) => format!("{least} or {most} arguments"),
        };
        self.diagnostics.push(Diagnostic::error(
            Code::NoMatchingOverload,
            name.range.in_source(self.source),
            format!("`{}()` takes {takes}", name.value),
        ));
    }

    /// A method whose arguments are ordinary expressions.
    #[inline(never)]
    fn operator_method(
        &mut self,
        mut receiver: NodeId,
        name: &ast::Text,
        mut args: Vec<NodeId>,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        if matches!(name.value.as_str(), "union" | "intersect" | "exclude")
            && let &[other] = args.as_slice()
        {
            let [left, right] = self.lists_of_choice([receiver, other]);
            receiver = left;
            args = vec![right];
        }
        if let Some(operator) = operator_of(&name.value) {
            args.insert(0, receiver);
            return self.operator(operator, args, range);
        }
        match (name.value.as_str(), args.as_slice()) {
            ("empty", _) => self.negation_of(OperatorName::Exists, receiver, range),
            ("hasValue", _) => self.negation_of(OperatorName::IsNull, receiver, range),
            ("allFalse", _) => self.each_negated(OperatorName::AllTrue, receiver, range),
            ("anyFalse", _) => self.each_negated(OperatorName::AnyTrue, receiver, range),
            ("sqrt", _) => {
                let kind = NodeKind::Literal("0.5".to_owned());
                let half = self.push_synthesized(kind, TypeId::DECIMAL, range);
                self.operator(OperatorName::Power, vec![receiver, half], range)
            }
            ("indexOf", &[pattern]) => {
                self.operator(OperatorName::PositionOf, vec![pattern, receiver], range)
            }
            ("lastIndexOf", &[pattern]) => {
                self.operator(OperatorName::LastPositionOf, vec![pattern, receiver], range)
            }
            ("contains", &[pattern]) => {
                let (kind, ty) =
                    self.operator(OperatorName::PositionOf, vec![pattern, receiver], range);
                let position = self.push_synthesized(kind, ty, range);
                let kind = NodeKind::Literal("0".to_owned());
                let zero = self.push_synthesized(kind, TypeId::INTEGER, range);
                self.operator(OperatorName::GreaterOrEqual, vec![position, zero], range)
            }
            ("combine", &[other]) => {
                let mut operands = vec![receiver, other];
                let types = [self.ty(receiver), self.ty(other)];
                if resolve::common_type(self.env().undeclared(), &types, false).is_none() {
                    operands = self.lists_of_choice([receiver, other]).to_vec();
                }
                let (lists, ty) = self.unify_or_choice(operands);
                let list = self.push_synthesized(NodeKind::List(lists), self.types.list(ty), range);
                self.operator(OperatorName::Flatten, vec![list], range)
            }
            ("trace", &[message]) => {
                let kind = NodeKind::Literal("true".to_owned());
                let condition = self.push_synthesized(kind, TypeId::BOOLEAN, range);
                let [code, severity] = ["TRACE", "Trace"].map(|text| {
                    self.push_synthesized(NodeKind::Literal(text.to_owned()), TypeId::STRING, range)
                });
                let operands = vec![receiver, condition, code, severity, message];
                self.operator(OperatorName::Message, operands, range)
            }
            ("iif", &[then, ref otherwise @ ..]) => {
                let condition = if self.types.element(self.ty(receiver)).is_some() {
                    let (kind, ty) =
                        self.operator(OperatorName::SingletonFrom, vec![receiver], range);
                    self.push_synthesized(kind, ty, range)
                } else {
                    receiver
                };
                let condition = self.condition(condition);
                let otherwise = match otherwise {
                    &[otherwise] => otherwise,
                    _ => self.push_synthesized(NodeKind::Null, TypeId::ANY, range),
                };
                let (branches, ty) = self.branches(vec![then, otherwise], range);
                match (condition, branches.as_slice()) {
                    (Some(condition), &[then, otherwise]) if ty != TypeId::ERROR => (
                        NodeKind::If {
                            condition,
                            then,
                            otherwise,
                        },
                        ty,
                    ),
                    _ => error,
                }
            }
            // `replace` has no operator in CQL 1.5.
            _ => {
                self.report_no_function(name, "function or FHIRPath method");
                error
            }
        }
    }

    /// `not <operator> <operand>`.
    fn negation_of(
        &mut self,
        operator: OperatorName,
        operand: NodeId,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let checked = self.operator(operator, vec![operand], range);
        self.negated(checked, true, range)
    }

    /// `<operator>(<list> $this return not $this)`.
    fn each_negated(
        &mut self,
        operator: OperatorName,
        list: NodeId,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let ty = self.ty(list);
        let element = self.types.element(ty);
        let this = self.this(element.unwrap_or(ty), range);
        let (kind, not) = self.operator(OperatorName::Not, vec![this], range);
        let value = self.push_synthesized(kind, not, range);
        let query = QueryNode {
            sources: vec![(THIS.to_owned(), list, range)],
            r#return: Some(ReturnNode {
                distinct: Some(false),
                value,
                range: None,
            }),
            singular: element.is_none(),
            ..QueryNode::default()
        };
        let result = match element {
            Some(_) => self.types.list(not),
            None => not,
        };
        let query = self.push_synthesized(NodeKind::Query(Box::new(query)), result, range);
        self.operator(operator, vec![query], range)
    }

    /// `argument`, checked for each item of a method's receiver, `$this`; `total` is the type of
    /// `$total`.
    fn per_item(&mut self, item: TypeId, total: Option<TypeId>, argument: &Expr) -> NodeId {
        self.scopes.push(QueryScope {
            owner: self.in_progress.len(),
            item: Some(item),
            total,
            ..QueryScope::default()
        });
        let value = self.expression(argument);
        self.scopes.pop();
        value
    }

    /// `where`, `select`, `all`, or `exists` with a criterion: a query of the receiver's items.
    #[inline(never)]
    fn filter(
        &mut self,
        receiver: NodeId,
        name: &ast::Text,
        argument: &Expr,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let ty = self.ty(receiver);
        let element = self.types.element(ty);
        let value = self.per_item(element.unwrap_or(ty), None, argument);
        let mut query = QueryNode {
            sources: vec![(THIS.to_owned(), receiver, range)],
            singular: element.is_none(),
            ..QueryNode::default()
        };
        if name.value == "select" {
            return self.select(query, value, range);
        }
        let what = format!("the criterion of `{}`", name.value);
        query.r#where = self.clause_condition(value, &what);
        if query.r#where.is_none() {
            return error;
        }
        match name.value.as_str() {
            "where" => (NodeKind::Query(Box::new(query)), ty),
            "all" => {
                let kind = NodeKind::Literal("true".to_owned());
                query.r#return = Some(ReturnNode {
                    distinct: None,
                    value: self.push_synthesized(kind, TypeId::BOOLEAN, range),
                    range: None,
                });
                let ty = match element {
                    Some(_) => self.types.list(TypeId::BOOLEAN),
                    None => TypeId::BOOLEAN,
                };
                let query = self.push_synthesized(NodeKind::Query(Box::new(query)), ty, range);
                self.operator(OperatorName::AllTrue, vec![query], range)
            }
            _ => {
                let query = self.push_synthesized(NodeKind::Query(Box::new(query)), ty, range);
                self.operator(OperatorName::Exists, vec![query], range)
            }
        }
    }

    /// `X $this let $a: <value> where $a is not null return $a`, flattened when both `X` and the
    /// value are lists. CQL 2.0 returns `all $a`, keeping duplicates (FHIR-53904).
    // spec: 16-i-fhirpathtranslation#select
    fn select(
        &mut self,
        mut query: QueryNode,
        value: NodeId,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let ty = self.ty(value);
        if ty == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        let selected = |checker: &mut Self| {
            checker.push_synthesized(NodeKind::QueryLetRef(SELECTED.to_owned()), ty, range)
        };
        query.lets = vec![(SELECTED.to_owned(), value, range)];
        let tested = selected(self);
        let (kind, not_null) = self.negation_of(OperatorName::IsNull, tested, range);
        query.r#where = Some(self.push_synthesized(kind, not_null, range));
        query.r#return = Some(ReturnNode {
            distinct: (self.version >= LanguageVersion::V2_0).then_some(false),
            value: selected(self),
            range: None,
        });
        let singular = query.singular;
        let kind = NodeKind::Query(Box::new(query));
        if singular {
            return (kind, ty);
        }
        let list = self.types.list(ty);
        if self.types.element(ty).is_none() {
            return (kind, list);
        }
        let query = self.push_synthesized(kind, list, range);
        self.operator(OperatorName::Flatten, vec![query], range)
    }

    /// `<receiver>.repeat(<element>)`, or with `all`, `<receiver>.repeatAll(<element>)`: a list of
    /// the type of `<receiver>.select(<element>).select(<element>)`. The second `select` is only
    /// checked for its type, and not again inside another one, which would take time exponential
    /// in their nesting.
    // spec: 16-i-fhirpathtranslation#repeat, #repeatall
    #[inline(never)]
    fn repeat(&mut self, receiver: NodeId, argument: &Expr, all: bool) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let ty = self.ty(receiver);
        let item = self.types.element(ty).unwrap_or(ty);
        let element = self.per_item(item, None, argument);
        let mut selected = self.ty(element);
        if selected == TypeId::ERROR {
            return error;
        }
        selected = self.types.element(selected).unwrap_or(selected);
        if selected != item && !self.repeating {
            let (nodes, reported) = (self.nodes.len(), self.diagnostics.len());
            self.repeating = true;
            let again = self.per_item(selected, None, argument);
            self.repeating = false;
            let again = self.ty(again);
            self.nodes.truncate(nodes);
            if again == TypeId::ERROR {
                return error;
            }
            self.diagnostics.truncate(reported);
            selected = self.types.element(again).unwrap_or(again);
        }
        (
            NodeKind::Repeat {
                source: receiver,
                element,
                all,
            },
            self.types.list(selected),
        )
    }

    /// `<receiver>.aggregate(<iteration>, <initial>)`: the iteration's last value, with `$total`
    /// the previous one, starting as `initial` or null.
    #[inline(never)]
    fn aggregate_method(
        &mut self,
        receiver: NodeId,
        name: &ast::Text,
        iteration: &Expr,
        initial: Option<&Expr>,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let ty = self.ty(receiver);
        let Some(item) = self.types.element(ty) else {
            self.diagnostics.push(Diagnostic::error(
                Code::NoMatchingOverload,
                name.range.in_source(self.source),
                format!("`aggregate()` takes a list, found {}", self.display(ty)),
            ));
            return error;
        };
        let initial = initial.map(|initial| self.expression(initial));
        let total = initial.map_or(TypeId::ANY, |initial| self.ty(initial));
        let iteration = self.per_item(item, Some(total), iteration);
        let result = self.ty(iteration);
        if total == TypeId::ERROR || result == TypeId::ERROR {
            return error;
        }
        let kind = NodeKind::Aggregate {
            source: receiver,
            iteration,
            initial,
        };
        (kind, result)
    }

    /// `as`, `is`, or `ofType`.
    #[inline(never)]
    fn type_method(
        &mut self,
        receiver: NodeId,
        name: &ast::Text,
        argument: &Expr,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let Some(target) = self.type_argument(name, argument) else {
            return error;
        };
        let ty = self.ty(receiver);
        if name.value == "is" {
            let kind = NodeKind::IsType {
                operand: receiver,
                ty: target,
            };
            return (kind, TypeId::BOOLEAN);
        }
        let element = self.types.element(ty).filter(|_| name.value == "ofType");
        let item = element.unwrap_or(ty);
        if !self.castable(item, target) {
            self.report_uncastable(item, target, range);
            return error;
        }
        if name.value == "as" {
            let kind = NodeKind::Convert {
                conversion: super::ConvertKind::As,
                operand: receiver,
                implicit: false,
            };
            return (kind, target);
        }
        let this = self.this(item, range);
        let kind = NodeKind::IsType {
            operand: this,
            ty: target,
        };
        let is = self.push_synthesized(kind, TypeId::BOOLEAN, range);
        let query = QueryNode {
            sources: vec![(THIS.to_owned(), receiver, range)],
            r#where: Some(is),
            singular: element.is_none(),
            ..QueryNode::default()
        };
        let result = match element {
            Some(_) => self.types.list(target),
            None => target,
        };
        (NodeKind::Query(Box::new(query)), result)
    }

    /// The type that the argument of `as`, `is`, or `ofType` names, as a String literal or as a
    /// name, which `FHIRPath` writes it as; `None` once reported.
    fn type_argument(&mut self, method: &ast::Text, argument: &Expr) -> Option<TypeId> {
        match argument {
            Expr::Literal(ast::Literal {
                kind: LiteralKind::String(text),
                range,
            }) => self.type_text(text, *range, 0),
            argument => {
                if let Some(mut parts) = ast::dotted_names(argument)
                    && let Some(name) = parts.pop()
                {
                    return self.named_type(&ast::QualifiedName {
                        qualifiers: parts,
                        name,
                        range: argument.range(),
                    });
                }
                self.diagnostics.push(Diagnostic::error(
                    Code::TypeMismatch,
                    argument.range().in_source(self.source),
                    format!("the argument of `{}` must name a type", method.value),
                ));
                None
            }
        }
    }

    /// The type a String names: a type name, or `List<…>` or `Interval<…>` of one, in any case, as
    /// the translator reads it.
    fn type_text(&mut self, text: &str, range: TextRange, depth: u32) -> Option<TypeId> {
        if depth >= NESTING_LIMIT {
            self.report_too_deep(range);
            return None;
        }
        let text = text.trim();
        if let Some((outer, inner)) = text.split_once('<')
            && let Some(inner) = inner.strip_suffix('>')
        {
            let outer = outer.trim().to_ascii_lowercase();
            return match outer.as_str() {
                "list" => {
                    let element = self.type_text(inner, range, depth + 1)?;
                    Some(self.types.list(element))
                }
                "interval" => {
                    let point = self.type_text(inner, range, depth + 1)?;
                    Some(self.types.interval(point))
                }
                _ => {
                    self.unsupported(range, "this type specifier");
                    None
                }
            };
        }
        let mut parts: Vec<ast::Text> = text
            .split('.')
            .map(|part| ast::Text {
                value: part.trim().to_owned(),
                range,
            })
            .collect();
        let name = parts.pop()?;
        self.named_type(&ast::QualifiedName {
            qualifiers: parts,
            name,
            range,
        })
    }

    /// `<receiver>.children()`, `.descendents()`, or `.descendants()`: a list of the receiver's
    /// child types, or of a choice of them (03-developersguide#type-resolution).
    #[inline(never)]
    fn structure(
        &mut self,
        operator: StructureOperator,
        source: NodeId,
        name: &ast::Text,
    ) -> (NodeKind, TypeId) {
        let recurse = operator != StructureOperator::Children;
        let Some(children) = self.child_types(self.ty(source), recurse) else {
            return self.unsupported(name.range, "elements with generic Model Info types");
        };
        // A class without elements has no child to give a type.
        let child = self.types.choice(&SYSTEM, children).unwrap_or(TypeId::ANY);
        (
            NodeKind::Structure { operator, source },
            self.types.list(child),
        )
    }

    /// The distinct types of the elements of `ty`, inherited ones included, and of theirs when
    /// `recurse`. A list-valued element counts as its element type, and a choice as its
    /// alternatives. A list's child is its element type; any other type without elements has
    /// `Any`. `None` when an element's type is not supported.
    fn child_types(&self, ty: TypeId, recurse: bool) -> Option<Vec<TypeId>> {
        let mut seen: HashSet<TypeId> = HashSet::new();
        let mut found: Vec<TypeId> = Vec::new();
        let mut pending = vec![ty];
        while let Some(ty) = pending.pop() {
            for child in self.children_of(ty)? {
                let child = self.types.element(child).unwrap_or(child);
                let alternatives = self.types.alternatives(child);
                for &child in alternatives.as_deref().unwrap_or(&[child]) {
                    if seen.insert(child) {
                        found.push(child);
                        if recurse {
                            pending.push(child);
                        }
                    }
                }
            }
        }
        Some(found)
    }

    /// The types of the elements of `ty`, with duplicates.
    fn children_of(&self, ty: TypeId) -> Option<Vec<TypeId>> {
        if let Some(elements) = self.types.elements(ty) {
            return Some(elements.iter().map(|&(_, element)| element).collect());
        }
        if let Some(alternatives) = self.types.alternatives(ty) {
            let mut children = Vec::new();
            for &alternative in alternatives.iter() {
                children.extend(self.children_of(alternative)?);
            }
            return Some(children);
        }
        if let Some(elements) = self.class_elements(ty) {
            return Some(elements.into_iter().map(|(_, element)| element).collect());
        }
        if let Some(element) = self.types.element(ty) {
            return Some(vec![element]);
        }
        if !ty.is_model() || self.types.kind(&SYSTEM, ty) != Some(Kind::Class) {
            return Some(vec![TypeId::ANY]);
        }
        // An element that a subclass declares again hides its base's.
        let mut names: HashSet<String> = HashSet::new();
        let mut children = Vec::new();
        let mut class = ty;
        while let Some(model) = self.types.model(class) {
            for element in model.elements(self.types, class).unwrap_or_default() {
                if !names.insert(element.name.clone()) || element.prohibited {
                    continue;
                }
                match &element.ty {
                    ElementType::Type(ty) => children.push(*ty),
                    ElementType::Unresolved(_) => children.push(TypeId::ANY),
                    ElementType::Unsupported(_) => return None,
                }
            }
            class = self.types.base(&SYSTEM, class).unwrap_or(TypeId::ANY);
        }
        // The bases may end in a System class, which has elements but no Model.
        for (name, element) in self.class_elements(class).unwrap_or_default() {
            if !names.contains(name) {
                children.push(element);
            }
        }
        Some(children)
    }
}
