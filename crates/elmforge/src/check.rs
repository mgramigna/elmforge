//! Check: builds a Checked Tree for each definition (ADR 0009).
//!
//! The driver checks definitions iteratively, in post-order of the binder's reference graph, so a
//! definition's dependencies are done before its turn and long reference chains never recurse.
//! A reference to a definition that is not done yet, which happens only inside a cycle, checks it
//! on demand; those entries count against the nesting limit. A reference back to a definition
//! still in progress closes a cycle: it gets one Diagnostic, with the chain as labels, and every
//! definition on the cycle gets the error type silently.
//!
//! Operators and function calls resolve against the System Catalog (ADR 0008). An implicit
//! conversion becomes an explicit [`NodeKind::Convert`] node around the operand it converts; a
//! list converts element by element in a [`NodeKind::ListConvert`], which the translator spells
//! as a Query. List promotion and demotion never apply. List selectors and the branches of `if`
//! and `case` take the common type of their parts, and conditions must be Boolean. `includes`,
//! `included in`, and their `properly` forms resolve both the list form and the point form
//! (`Contains`, `In`) and keep the cheaper (ADR 0008). `Skip`, `Take`, and `Tail` are `Slice`s
//! with the translator's bounds, and the 2.0 `Slice` function fills in null for omitted indexes.
//! The 2.0 `MatchesFull` is `Matches` with the pattern anchored to the whole string.
//! A call that only matches an overload from a later Language Version gets the version
//! Diagnostic (ADR 0010). A call with no matching overload gets one Diagnostic and the error
//! type, and nothing that depends on it reports again.
//!
//! An interval selector's bounds take their common type, and bounds with none are an error. An
//! interval converts point by point: a selector is rebuilt with converted bounds, and any other
//! interval becomes a selector over its `low`, `lowClosed`, `high`, and `highClosed` properties, as
//! the translator spells it. Interval promotion applies only to `same or before` and `same or
//! after` (ADR 0008); `before` and `after` take the spec's point-interval overloads. Timing
//! phrases with an offset, `or less`, `less than`, and `within` are spelled out with `Start`, `End`,
//! `Add`, `Subtract`, and `In` an interval, copying an operand wherever the translator uses it
//! twice. `width of` an interval of Date, `DateTime`, or Time is an error, as the spec leaves it
//! undefined.
//!
//! Literals get their Literal Checks (ADR 0011). An Integer literal outside the 32-bit range or
//! a Long literal outside the 64-bit range is an error, although the translator accepts it;
//! `-2147483648` and `-9223372036854775808L` are valid because the literal is the direct operand
//! of a negation. A Decimal beyond 28 digits of precision or 8 of scale, Quantity and Ratio values
//! included, compiles with a warning. A Quantity's unit, and the unit of `convert … to`, is a
//! calendar-duration keyword, bare or quoted and matched exactly, or must be valid UCUM; a unit
//! with an arbitrary UCUM unit gets a warning. A Date, `DateTime`, or Time literal with a component
//! the calendar or clock lacks, or a timezone offset outside -13:00..+14:00, is an error; year
//! `0000` and more than three fractional-second digits, which are cut to milliseconds, compile
//! with warnings. Selectors such as `DateTime(10000, 1, 1)` are never checked.
//! `!=` and `!~` become `Not` around `Equal` and `Equivalent`, and `x between a and b` becomes
//! `x >= a and x <= b` with a copy of `x`'s tree in each comparison, as the translator spells
//! them.
//!
//! A parameter takes its declared type, and its default is converted to it; without one, the
//! default's type. A default must be computable at compile time, so it may not refer to any
//! Library-level declaration. Terminology declarations refer only to earlier ones of the right
//! kind, as the translator requires; the spec allows forward references only to expressions and
//! functions.
//!
//! Function signatures are resolved before any body, so calls resolve against every overload.
//! An unqualified call tries the Library's own overloads first, then System; a dot call
//! `x.f(…)` passes `x` as the first argument and needs a `fluent` function, which may also be
//! called normally (a Deviation). A function's body is checked with its operands in scope, which
//! hide Library-level names with a warning, and a call back into a function still being checked
//! is a cycle, even with a declared return type.
//!
//! Included Libraries are checked first, and the checker sees only their interfaces. `L.x` and
//! `L.f(…)` reach `L`'s public declarations; a private one is an error. A fluent call that no
//! local function takes falls back to each include's public fluent functions in order.
//!
//! Tuple selectors take a tuple type of their elements, in order, and tuples compare with `=` and
//! `~` through the System Catalog's tuple overloads. `x.name` reads an element of a tuple or of a
//! class instance. Queries, their scopes, element access, and `$this`, `$index`, and `$total` are
//! in [`query`], and `FHIRPath` methods in [`method`].
//!
//! A Model Info's conversion is a call of the function it names, in the included Library it names. A
//! choice converts by an `As`, or by a conversion of each alternative that has one, in a `case` when
//! there are several. Set operators over lists of different types cast both to a list of the Choice
//! of their types, and conditionals and list selectors whose parts have no common type are a Choice.
//! `in` a value set or a code system is a terminology operator.
//!
//! Contexts, references between them, and the age functions are in [`context`], and retrieves in
//! [`retrieve`].
//!
//! The class types a Library declares (CQL 2.0) are in [`declared`], and its conversions in
//! [`declared_conversion`].
//!
//! Everything this slice cannot compile yet is reported as [`Code::Unsupported`], so a Library is
//! never silently half-compiled.

mod constraint;
mod context;
mod declared;
mod declared_context;
mod declared_conversion;
mod directive;
mod method;
mod query;
mod retrieve;

use crate::LanguageVersion;
use crate::bind::{Binding, Bound};
use crate::catalog::{OperatorName, Param, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::resolve::{self, Choice, Conversion, Env, FunctionConversion, Outcome};
use crate::source::{Source, SourceId, TextRange};
use crate::syntax::ast::{
    self, Access, BinaryOp, DefinitionKind, Digits, Expr, LiteralKind, Offset, Precision,
    SetModifier, TemporalKind, TestKind, UnaryOp,
};
use crate::syntax::{NESTING_LIMIT, Tag};

impl RefKind {
    /// The kind with its article, for Diagnostics.
    fn describe(self) -> &'static str {
        match self {
            Self::Expression => "an expression",
            Self::Parameter => "a parameter",
            Self::CodeSystem => "a code system",
            Self::ValueSet => "a value set",
            Self::Code => "a code",
            Self::Concept => "a concept",
        }
    }
}
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(crate) use self::context::SpecificContext;
pub(crate) use self::declared::{CheckedModel, CheckedType};
pub(crate) use self::declared_context::{CheckedContext, CheckedRelationship};
pub(crate) use self::declared_conversion::CheckedConversion;
pub(crate) use self::directive::{DefaultPrecision, PrecisionSet, PrecisionUse};
pub(crate) use self::retrieve::RetrieveNode;
use crate::interface::{FunctionSig, Interface, Member};
use crate::model::{DeclaredConversions, Loaded, Model, ModelConversion};
use crate::options::Cache;
use crate::types::{SYSTEM_URI, TypeId, Types};

/// A checked Library: everything lowering needs, with every decision made but the default
/// comparison precision, which the Libraries that include it can change
/// ([`Self::set_default_precision`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedLibrary {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    /// The `using System` declaration, if there is one.
    pub(crate) system: Option<TextRange>,
    /// Each directive (CQL 2.0), as written, in source order.
    pub(crate) directives: Vec<ast::Directive>,
    /// Each model used, apart from the built-in System entry, in source order.
    pub(crate) usings: Vec<CheckedUsing>,
    /// Each `include`, in source order.
    pub(crate) includes: Vec<CheckedInclude>,
    /// Each `context` declaration, as named, in source order.
    pub(crate) contexts: Vec<(String, TextRange)>,
    /// The `library` declaration.
    pub(crate) range: TextRange,
    /// The comment tags of the Library and of each declaration, by where it starts.
    pub(crate) tags: HashMap<u32, Vec<Tag>>,
    /// Every declaration that checked, in source order.
    pub(crate) definitions: Vec<CheckedDef>,
    /// The class types and contexts the Library declares (CQL 2.0).
    pub(crate) model: CheckedModel,
}

/// One model used, as the ELM `UsingDef` names it. A model declared more than once under the same
/// local name has the version its first `using` asks for and the range of its last, as the
/// translator has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedUsing {
    /// The name the Library refers to the model by: its alias, else its unqualified name.
    pub(crate) local_name: String,
    /// The model's fully qualified name, when it is qualified or aliased.
    pub(crate) name: Option<String>,
    /// The Model Info's URL.
    pub(crate) url: String,
    /// The version the `using` asks for, if any.
    pub(crate) version: Option<String>,
    pub(crate) range: TextRange,
}

/// One `include`, as the ELM `IncludeDef` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedInclude {
    pub(crate) local_name: String,
    pub(crate) path: String,
    pub(crate) version: Option<String>,
    /// The `bind` clause: a tuple with a value for each parameter it names, converted to the
    /// parameter's type.
    pub(crate) bind: Option<Tree>,
    pub(crate) range: TextRange,
}

/// What checking a Library produced: the Checked Library when it has no errors, and its
/// interface, which an includer checks against even when it has errors.
#[derive(Debug)]
pub(crate) struct Checked {
    pub(crate) library: Option<CheckedLibrary>,
    pub(crate) interface: Interface,
    pub(crate) precision: PrecisionUse,
}

/// One checked Library-level declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedDef {
    pub(crate) name: String,
    pub(crate) access: Access,
    /// The whole declaration.
    pub(crate) range: TextRange,
    /// The declaration's type: an expression's result type, a parameter's type, or the System
    /// type of a terminology declaration.
    pub(crate) ty: TypeId,
    /// The context it is in, as the source names it.
    pub(crate) context: String,
    pub(crate) kind: CheckedKind,
}

impl CheckedDef {
    pub(crate) fn result_type(&self) -> TypeId {
        self.ty
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckedKind {
    Expression(Tree),
    Parameter {
        type_spec: Option<CheckedTypeSpec>,
        default: Option<Tree>,
    },
    CodeSystem {
        id: String,
        version: Option<String>,
    },
    ValueSet {
        id: String,
        version: Option<String>,
        code_systems: Vec<TermRef>,
    },
    Code {
        id: String,
        display: Option<String>,
        code_system: TermRef,
    },
    Concept {
        display: Option<String>,
        codes: Vec<TermRef>,
    },
    Function {
        operands: Vec<CheckedOperand>,
        fluent: bool,
        /// The body, or `None` for an external function.
        body: Option<Tree>,
    },
    /// The subject of a context, of the class with this identifier.
    Context {
        template: Option<String>,
    },
}

/// The overload a call chose: its definition index, each argument's conversion, and its operand
/// types.
type Overload = (usize, Vec<Conversion>, Vec<TypeId>);

/// A function's signature, known before any body is checked so calls can resolve against it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Header {
    operands: Vec<CheckedOperand>,
    params: Vec<TypeId>,
    returns: Option<TypeId>,
    fluent: bool,
}

/// A type specifier as written, with the type it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedTypeSpec {
    pub(crate) ty: TypeId,
    pub(crate) range: TextRange,
    /// The element specifier of a `List<…>`, the point specifier of an `Interval<…>`, the
    /// element specifiers of a `Tuple { … }`, or the specifiers of a `Choice<…>`'s alternatives, in
    /// the order of the type.
    pub(crate) parts: Vec<CheckedTypeSpec>,
    /// The source of each element of a `Tuple { … }`, name and type, in the order of `parts`;
    /// empty for any other specifier.
    pub(crate) elements: Vec<TextRange>,
}

/// A function operand: its name, its declared type, and its source, name and type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedOperand {
    pub(crate) name: String,
    pub(crate) type_spec: CheckedTypeSpec,
    pub(crate) range: TextRange,
}

/// A resolved reference from one terminology declaration to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TermRef {
    pub(crate) name: String,
    /// The local name of the included Library it is in, if any.
    pub(crate) library: Option<String>,
    pub(crate) range: TextRange,
}

/// What a reference to a Library-level declaration is to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefKind {
    Expression,
    Parameter,
    CodeSystem,
    ValueSet,
    Code,
    Concept,
}

/// One definition's Checked Tree: an arena of nodes, so dropping it never recurses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tree {
    nodes: Vec<Node>,
    root: NodeId,
}

impl Tree {
    pub(crate) fn root_id(&self) -> NodeId {
        self.root
    }

    pub(crate) fn root(&self) -> &Node {
        self.node(self.root)
    }

    pub(crate) fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    /// Every node, in post-order: operands before the node that uses them, the root last.
    pub(crate) fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NodeId(u32);

impl NodeId {
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Node {
    pub(crate) kind: NodeKind,
    pub(crate) ty: TypeId,
    /// The source the node came from, enclosing parentheses included.
    pub(crate) range: TextRange,
    /// Where it came from, which decides whether it has a source span of its own (ADR 0004).
    pub(crate) origin: Origin,
}

/// Where a Checked Tree node came from. Narrative gives a chunk to each node with a source span
/// (ADR 0004), and a locator to each written one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Written in the source, at the node's range.
    Written,
    /// An implicit conversion of the node `of`, at its range. It shares that node's span when
    /// that node has one, and nests outside it.
    Conversion(NodeId),
    /// Built by a phrase, a conversion, or a copy, with no source of its own: the parts of
    /// `x between a and b` or of a timing phrase, an operand copied into several places, or the
    /// alias of a list conversion.
    Synthesized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NodeKind {
    /// A Boolean, Integer, Decimal, or String literal, with its ELM value text.
    Literal(String),
    Null,
    /// A Date, `DateTime`, or Time literal: each component present, as Integer text, from the
    /// year (the hour for a Time) to the millisecond, and a `DateTime`'s offset in hours, as
    /// Decimal text.
    Temporal {
        kind: TemporalKind,
        components: Vec<String>,
        offset: Option<String>,
    },
    /// A Quantity literal: its value as written and its unit.
    Quantity {
        value: String,
        unit: String,
    },
    /// A Ratio literal: its numerator and denominator, boxed so that this rare kind doesn't
    /// widen every node on the stack (ADR 0009).
    Ratio(Box<[RatioTerm; 2]>),
    /// A reference to an operand of the function being checked.
    OperandRef(String),
    /// A call to a user-defined function; `signature` holds the overload's operand types.
    FunctionRef {
        name: String,
        /// The local name of the included Library it is in, if any.
        library: Option<String>,
        operands: Vec<NodeId>,
        signature: Vec<TypeId>,
    },
    /// A reference to a Library-level declaration by name.
    Ref {
        kind: RefKind,
        name: String,
        /// The local name of the included Library it is in, if any.
        library: Option<String>,
    },
    /// A list selector; this node's type is the list type.
    List(Vec<NodeId>),
    If {
        condition: NodeId,
        then: NodeId,
        otherwise: NodeId,
    },
    /// A `case`, with a comparand when it is a selected case.
    Case {
        comparand: Option<NodeId>,
        items: Vec<CaseItem>,
        otherwise: NodeId,
    },
    /// An explicit `as` to this node's type, as written; `cast … as` when `strict`.
    Cast {
        operand: NodeId,
        type_spec: CheckedTypeSpec,
        strict: bool,
    },
    /// `operand is <type>`.
    Is {
        operand: NodeId,
        type_spec: CheckedTypeSpec,
    },
    /// `minimum` or `maximum` of this node's type.
    Extent {
        maximum: bool,
    },
    /// A resolved System operator. `signature` holds the overload's parameter types,
    /// `precision` the date and time precision of an operator that takes one, and `modifier`
    /// the duplicate and order behavior of a list `Union`, `Intersect`, or `Except` (CQL 2.0).
    Operator {
        name: OperatorName,
        operands: Vec<NodeId>,
        signature: Vec<TypeId>,
        precision: Option<Precision>,
        modifier: Option<SetModifier>,
    },
    /// A conversion of `operand` to this node's type. An implicit one was inserted by
    /// resolution and takes the operand's range.
    Convert {
        conversion: ConvertKind,
        operand: NodeId,
        implicit: bool,
    },
    /// The element alias `X` of the enclosing [`NodeKind::ListConvert`].
    Alias,
    /// A list converted element by element: `element` is the conversion of the [`NodeKind::Alias`]
    /// for each element of `source` to this node's element type.
    ListConvert {
        source: NodeId,
        element: NodeId,
    },
    /// An interval selector; this node's type is the interval type. An `implicit` one was built
    /// by a conversion or a promotion and has no source of its own.
    Interval {
        low: NodeId,
        low_closed: Closed,
        high: NodeId,
        high_closed: Closed,
        implicit: bool,
    },
    /// A property of `source`, an interval being converted point by point: `low`, `high`,
    /// `lowClosed`, or `highClosed`.
    Property {
        source: NodeId,
        path: &'static str,
    },
    /// A reference to a query source's alias.
    AliasRef(String),
    /// A reference to a query's `let` item, or to an aggregate clause's accumulator.
    QueryLetRef(String),
    /// A reference, in a sort clause, to an element of the query's result, or to the result
    /// itself as `$this`.
    IdentifierRef(String),
    /// `$index`: the 0-based index of the current iteration.
    Iteration,
    /// `$total` in the `FHIRPath` `aggregate` method: its accumulator.
    Total,
    /// A tuple selector; this node's type is the tuple type.
    Tuple(Vec<(String, NodeId)>),
    /// An instance selector of this node's class type.
    Instance(Vec<(String, NodeId)>),
    /// A Concept selector with no codes (CQL 2.0), and its display.
    Concept {
        display: Option<String>,
    },
    /// An element of a tuple or an instance: of `source`, or, as `scope`, of a query alias.
    Element {
        source: ElementOf,
        path: String,
    },
    Query(Box<QueryNode>),
    /// A retrieve; this node's type is a list of the type retrieved.
    Retrieve(Box<RetrieveNode>),
    /// A list of one item, the operand, as a retrieve's terminology needs.
    ToList(NodeId),
    /// `.children()`, `.descendents()`, or `.descendants()`: the element values of `source`.
    Structure {
        operator: StructureOperator,
        source: NodeId,
    },
    /// `.is(<type>)`, or the test of `.ofType(<type>)`, which name the type as `asType` does.
    IsType {
        operand: NodeId,
        ty: TypeId,
    },
    /// `.repeat(<element>)`, with the alias `$this` for the item, or `.repeatAll(<element>)`
    /// (CQL 2.0), which keeps duplicates.
    Repeat {
        source: NodeId,
        element: NodeId,
        all: bool,
    },
    /// `.aggregate(<iteration>, <initial>)`, with the alias `$this` for the item.
    Aggregate {
        source: NodeId,
        iteration: NodeId,
        initial: Option<NodeId>,
    },
    /// A node whose operands moved into a later node, as an interval selector does when a
    /// conversion rebuilds it. It lowers to nothing.
    Moved,
    /// A failed expression, already reported.
    Error,
}

/// A term of a Ratio literal: its value as written, its unit, and its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RatioTerm {
    pub(crate) value: String,
    pub(crate) unit: String,
    pub(crate) range: TextRange,
}

/// The `FHIRPath` methods that read a value's structure, each its own ELM node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StructureOperator {
    Children,
    /// The deprecated spelling, which the translator still emits for `descendents()`.
    Descendents,
    Descendants,
}

/// What an element access reads from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ElementOf {
    Node(NodeId),
    /// A query alias, named directly.
    Alias(String),
}

/// A checked query. Every clause's nodes come before it in the arena.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct QueryNode {
    /// Each primary source: its alias, expression, and range with the alias.
    pub(crate) sources: Vec<(String, NodeId, TextRange)>,
    /// Each `let` item: its name, value, and range.
    pub(crate) lets: Vec<(String, NodeId, TextRange)>,
    pub(crate) relationships: Vec<RelationshipNode>,
    pub(crate) r#where: Option<NodeId>,
    pub(crate) r#return: Option<ReturnNode>,
    pub(crate) aggregate: Option<AggregateNode>,
    pub(crate) sort: Option<SortNode>,
    /// Whether every primary source is a single value rather than a list, so the query is one
    /// value too.
    pub(crate) singular: bool,
    /// Whether its clauses are written in the source. Those of a query that a method or a list
    /// traversal builds have no source of their own.
    pub(crate) written: bool,
}

/// A `with` or `without` clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelationshipNode {
    pub(crate) without: bool,
    pub(crate) alias: String,
    pub(crate) source: NodeId,
    pub(crate) such_that: NodeId,
    pub(crate) range: TextRange,
}

/// A return clause; an implicit one, which a multi-source query without one gets, has no range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReturnNode {
    pub(crate) distinct: Option<bool>,
    pub(crate) value: NodeId,
    pub(crate) range: Option<TextRange>,
}

/// An aggregate clause. Without `starting`, `starting` is an implicit `null`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AggregateNode {
    pub(crate) name: String,
    pub(crate) distinct: Option<bool>,
    pub(crate) starting: NodeId,
    pub(crate) value: NodeId,
    pub(crate) range: TextRange,
}

/// A sort clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SortNode {
    pub(crate) items: Vec<SortItemNode>,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SortItemNode {
    pub(crate) key: SortKey,
    pub(crate) direction: ast::SortDirection,
    pub(crate) range: TextRange,
}

/// What a sort item orders by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SortKey {
    /// The result elements themselves, as `sort asc` has it.
    Direction,
    /// An element of the result, or `$this`, by name, with its type.
    Column(String, TypeId),
    Expression(NodeId),
}

impl QueryNode {
    /// The nodes the query uses, in clause order.
    fn children(&self) -> Vec<NodeId> {
        let mut children: Vec<NodeId> = self.sources.iter().map(|s| s.1).collect();
        children.extend(self.lets.iter().map(|l| l.1));
        for relationship in &self.relationships {
            children.extend([relationship.source, relationship.such_that]);
        }
        children.extend(self.r#where);
        children.extend(self.r#return.as_ref().map(|r| r.value));
        if let Some(aggregate) = &self.aggregate {
            children.extend([aggregate.starting, aggregate.value]);
        }
        for item in self.sort.iter().flat_map(|sort| &sort.items) {
            if let SortKey::Expression(id) = item.key {
                children.push(id);
            }
        }
        children
    }

    /// This query with every node it uses replaced by `map` of it.
    fn remap(self, map: &impl Fn(NodeId) -> NodeId) -> Self {
        Self {
            sources: self
                .sources
                .into_iter()
                .map(|(alias, id, range)| (alias, map(id), range))
                .collect(),
            lets: self
                .lets
                .into_iter()
                .map(|(name, id, range)| (name, map(id), range))
                .collect(),
            relationships: self
                .relationships
                .into_iter()
                .map(|r| RelationshipNode {
                    source: map(r.source),
                    such_that: map(r.such_that),
                    ..r
                })
                .collect(),
            r#where: self.r#where.map(map),
            r#return: self.r#return.map(|r| ReturnNode {
                value: map(r.value),
                ..r
            }),
            aggregate: self.aggregate.map(|a| AggregateNode {
                starting: map(a.starting),
                value: map(a.value),
                ..a
            }),
            sort: self.sort.map(|sort| SortNode {
                items: sort
                    .items
                    .into_iter()
                    .map(|item| SortItemNode {
                        key: match item.key {
                            SortKey::Expression(id) => SortKey::Expression(map(id)),
                            key => key,
                        },
                        ..item
                    })
                    .collect(),
                range: sort.range,
            }),
            singular: self.singular,
            written: self.written,
        }
    }
}

/// Whether a bound of an interval is closed: fixed, or computed at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closed {
    Fixed(bool),
    Expr(NodeId),
}

impl NodeKind {
    /// The nodes this one uses, in operand order.
    pub(crate) fn children(&self) -> Vec<NodeId> {
        match self {
            Self::List(elements) => elements.clone(),
            Self::If {
                condition,
                then,
                otherwise,
            } => vec![*condition, *then, *otherwise],
            Self::Case {
                comparand,
                items,
                otherwise,
            } => comparand
                .iter()
                .copied()
                .chain(items.iter().flat_map(|item| [item.when, item.then]))
                .chain([*otherwise])
                .collect(),
            Self::Cast { operand, .. }
            | Self::Is { operand, .. }
            | Self::IsType { operand, .. }
            | Self::ToList(operand)
            | Self::Convert { operand, .. } => vec![*operand],
            Self::Operator { operands, .. } | Self::FunctionRef { operands, .. } => {
                operands.clone()
            }
            Self::ListConvert { source, element }
            | Self::Repeat {
                source, element, ..
            } => {
                vec![*source, *element]
            }
            Self::Aggregate {
                source,
                iteration,
                initial,
            } => [*source, *iteration].into_iter().chain(*initial).collect(),
            Self::Interval {
                low,
                low_closed,
                high,
                high_closed,
                ..
            } => {
                let mut children = vec![*low, *high];
                for closed in [low_closed, high_closed] {
                    if let Closed::Expr(id) = closed {
                        children.push(*id);
                    }
                }
                children
            }
            Self::Property { source, .. }
            | Self::Structure { source, .. }
            | Self::Element {
                source: ElementOf::Node(source),
                ..
            } => vec![*source],
            Self::Tuple(elements) | Self::Instance(elements) => {
                elements.iter().map(|(_, id)| *id).collect()
            }
            Self::Query(query) => query.children(),
            Self::Retrieve(retrieve) => {
                retrieve.context.into_iter().chain(retrieve.codes).collect()
            }
            Self::Element {
                source: ElementOf::Alias(_),
                ..
            }
            | Self::AliasRef(_)
            | Self::QueryLetRef(_)
            | Self::IdentifierRef(_)
            | Self::Iteration
            | Self::Total
            | Self::Literal(_)
            | Self::Null
            | Self::Concept { .. }
            | Self::Temporal { .. }
            | Self::Quantity { .. }
            | Self::Ratio(_)
            | Self::Ref { .. }
            | Self::OperandRef(_)
            | Self::Extent { .. }
            | Self::Alias
            | Self::Moved
            | Self::Error => Vec::new(),
        }
    }

    /// This node with every node it uses replaced by `map` of it.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per Checked Tree node kind, each rebuilding its operands"
    )]
    fn remap(self, map: impl Fn(NodeId) -> NodeId) -> Self {
        let closed = |closed: Closed| match closed {
            Closed::Expr(id) => Closed::Expr(map(id)),
            fixed @ Closed::Fixed(_) => fixed,
        };
        match self {
            Self::List(elements) => Self::List(elements.into_iter().map(&map).collect()),
            Self::If {
                condition,
                then,
                otherwise,
            } => Self::If {
                condition: map(condition),
                then: map(then),
                otherwise: map(otherwise),
            },
            Self::Case {
                comparand,
                items,
                otherwise,
            } => Self::Case {
                comparand: comparand.map(&map),
                items: items
                    .into_iter()
                    .map(|item| CaseItem {
                        when: map(item.when),
                        then: map(item.then),
                        range: item.range,
                    })
                    .collect(),
                otherwise: map(otherwise),
            },
            Self::Cast {
                operand,
                type_spec,
                strict,
            } => Self::Cast {
                operand: map(operand),
                type_spec,
                strict,
            },
            Self::Is { operand, type_spec } => Self::Is {
                operand: map(operand),
                type_spec,
            },
            Self::IsType { operand, ty } => Self::IsType {
                operand: map(operand),
                ty,
            },
            Self::Repeat {
                source,
                element,
                all,
            } => Self::Repeat {
                source: map(source),
                element: map(element),
                all,
            },
            Self::Aggregate {
                source,
                iteration,
                initial,
            } => Self::Aggregate {
                source: map(source),
                iteration: map(iteration),
                initial: initial.map(&map),
            },
            Self::Operator {
                name,
                operands,
                signature,
                precision,
                modifier,
            } => Self::Operator {
                name,
                operands: operands.into_iter().map(&map).collect(),
                signature,
                precision,
                modifier,
            },
            Self::Convert {
                conversion,
                operand,
                implicit,
            } => Self::Convert {
                conversion,
                operand: map(operand),
                implicit,
            },
            Self::FunctionRef {
                name,
                library,
                operands,
                signature,
            } => Self::FunctionRef {
                name,
                library,
                operands: operands.into_iter().map(&map).collect(),
                signature,
            },
            Self::ListConvert { source, element } => Self::ListConvert {
                source: map(source),
                element: map(element),
            },
            Self::Interval {
                low,
                low_closed,
                high,
                high_closed,
                implicit,
            } => Self::Interval {
                low: map(low),
                low_closed: closed(low_closed),
                high: map(high),
                high_closed: closed(high_closed),
                implicit,
            },
            Self::Property { source, path } => Self::Property {
                source: map(source),
                path,
            },
            Self::Structure { operator, source } => Self::Structure {
                operator,
                source: map(source),
            },
            Self::Tuple(elements) => Self::Tuple(
                elements
                    .into_iter()
                    .map(|(name, id)| (name, map(id)))
                    .collect(),
            ),
            Self::Instance(elements) => Self::Instance(
                elements
                    .into_iter()
                    .map(|(name, id)| (name, map(id)))
                    .collect(),
            ),
            Self::Element {
                source: ElementOf::Node(source),
                path,
            } => Self::Element {
                source: ElementOf::Node(map(source)),
                path,
            },
            Self::Query(query) => Self::Query(Box::new(query.remap(&map))),
            Self::Retrieve(retrieve) => Self::Retrieve(Box::new(RetrieveNode {
                context: retrieve.context.map(&map),
                codes: retrieve.codes.map(&map),
                ..*retrieve
            })),
            Self::ToList(operand) => Self::ToList(map(operand)),
            leaf @ (Self::Element {
                source: ElementOf::Alias(_),
                ..
            }
            | Self::AliasRef(_)
            | Self::QueryLetRef(_)
            | Self::IdentifierRef(_)
            | Self::Iteration
            | Self::Total
            | Self::Literal(_)
            | Self::Null
            | Self::Concept { .. }
            | Self::Temporal { .. }
            | Self::Quantity { .. }
            | Self::Ratio(_)
            | Self::Ref { .. }
            | Self::OperandRef(_)
            | Self::Extent { .. }
            | Self::Alias
            | Self::Moved
            | Self::Error) => leaf,
        }
    }
}

/// One `when … then …` of a `case`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CaseItem {
    pub(crate) when: NodeId,
    pub(crate) then: NodeId,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConvertKind {
    /// `As`, a cast that changes only the static type.
    As,
    /// A System conversion operator such as `ToDecimal`.
    Operator(OperatorName),
}

/// Checks `library` with the types and Language Version of `cache` against what each of its
/// `using`s loaded, in source order, and the interfaces of its includes, one per `include` in source
/// order, `None` for one that failed and has been reported. The Checked Library is present only
/// when there are no errors, which are added to `diagnostics`.
pub(crate) fn check(
    library: &ast::Library,
    bound: &Bound<'_>,
    text: &Source,
    cache: &Cache,
    usings: &[Loaded],
    includes: &[Option<Arc<Interface>>],
    diagnostics: &mut Vec<Diagnostic>,
) -> Checked {
    let source = &text.id;
    let errors_before = diagnostics.iter().filter(|d| d.is_error()).count();
    let unsupported = |range: TextRange, what: &str| {
        Diagnostic::error(
            Code::Unsupported,
            range.in_source(source),
            format!("Elmforge cannot compile {what} yet"),
        )
    };
    for include in &library.includes {
        if !include.library.qualifiers.is_empty() {
            diagnostics.push(unsupported(
                include.library.range,
                "namespace-qualified Library names",
            ));
        }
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

    let models = used_models(usings);
    report_conflicts(library, usings, &models, source, diagnostics);
    let mut checker = Checker {
        library,
        contexts: Vec::new(),
        bound,
        source,
        diagnostics,
        states: vec![State::NotStarted; library.definitions.len()],
        checked: vec![None; library.definitions.len()],
        types: cache.types(),
        version: cache.options().language_version,
        usings,
        models: &models,
        includes,
        unresolved_elements: HashSet::new(),
        nodes: Vec::new(),
        in_progress: Vec::new(),
        on_demand_depth: 0,
        constant: None,
        headers: vec![None; library.definitions.len()],
        operands: Vec::new(),
        scopes: Vec::new(),
        repeating: false,
        own: None,
        own_conversions: Vec::new(),
        conversions: DeclaredConversions::default(),
        uses: Vec::new(),
    };
    let own = checker.directives();
    let mut model = checker.declared_model(text, cache);
    checker.conflicting_contexts();
    checker.resolve_contexts();
    checker.headers();
    model.conversions = checker.declared_conversions();
    checker.type_relationships(&mut model);
    checker.check_definitions();
    let binds = checker.bind_clauses();
    checker.constraint_tags();
    let interface = checker.interface();
    let Checker {
        checked, states, ..
    } = checker;

    let errors_after = diagnostics.iter().filter(|d| d.is_error()).count();
    let Some(header) = header.filter(|_| errors_after == errors_before) else {
        return Checked {
            library: None,
            interface,
            precision: PrecisionUse {
                own,
                ..PrecisionUse::default()
            },
        };
    };
    let mut library = assemble(library, bound, header, usings, checked, states, binds);
    library.model = model;
    let takes = match cache.options().language_version {
        LanguageVersion::V1_5 => PrecisionSet::default(),
        LanguageVersion::V2_0 => library.takes_precisions(cache.types()),
    };
    Checked {
        library: Some(library),
        interface,
        precision: PrecisionUse { own, takes },
    }
}

/// Each Model used, once.
fn used_models(usings: &[Loaded]) -> Vec<Arc<Model>> {
    let mut models: Vec<Arc<Model>> = Vec::new();
    for using in usings {
        if let Loaded::Model(model) = using
            && !models.iter().any(|other| Arc::ptr_eq(other, model))
        {
            models.push(model.clone());
        }
    }
    models
}

/// Reports two Models that convert between the same types by different functions (#16, Q7).
fn report_conflicts(
    library: &ast::Library,
    loaded: &[Loaded],
    models: &[Arc<Model>],
    source: &SourceId,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (position, model) in models.iter().enumerate() {
        for other in &models[..position] {
            let conflict = model.all_conversions().into_iter().find(|conversion| {
                other
                    .conversions(conversion.from)
                    .iter()
                    .any(|o| o.to == conversion.to && !o.same_function(conversion))
            });
            let using = library
                .usings
                .iter()
                .zip(loaded)
                .find(|(_, loaded)| matches!(loaded, Loaded::Model(m) if Arc::ptr_eq(m, model)))
                .map(|(using, _)| using);
            if let (Some(conversion), Some(using)) = (conflict, using) {
                diagnostics.push(Diagnostic::error(
                    Code::AmbiguousConversion,
                    using.range.in_source(source),
                    format!(
                        "the models `{}` and `{}` declare different implicit conversions between \
                         the same types, one by `{}.{}`",
                        other.name, model.name, conversion.library, conversion.function
                    ),
                ));
            }
        }
    }
}

/// The Checked Library of a Library that checked without errors.
fn assemble(
    library: &ast::Library,
    bound: &Bound<'_>,
    header: &ast::LibraryHeader,
    loaded: &[Loaded],
    checked: Vec<Option<CheckedKind>>,
    states: Vec<State>,
    binds: Vec<Option<Tree>>,
) -> CheckedLibrary {
    let definitions = library
        .definitions
        .iter()
        .enumerate()
        .zip(checked)
        .zip(states)
        .filter_map(|(((index, definition), kind), state)| {
            let State::Done(ty) = state else {
                return None;
            };
            Some(CheckedDef {
                name: definition.name.value.clone(),
                access: definition.kind.access(),
                range: definition.kind.range(),
                ty,
                context: match &definition.kind {
                    DefinitionKind::Context(at, _) => library.contexts.get(*at),
                    _ => library.context_of(index),
                }
                .map_or_else(|| ast::Context::UNFILTERED.to_owned(), ast::Context::text),
                kind: kind?,
            })
        })
        .collect();
    let contexts = library
        .contexts
        .iter()
        .map(|context| (context.text(), context.range))
        .collect();
    let includes = library
        .includes
        .iter()
        .zip(binds)
        .map(|(include, bind)| CheckedInclude {
            local_name: include.local_name().value.clone(),
            path: include.library.name.value.clone(),
            version: include.version.as_ref().map(|v| v.value.clone()),
            bind,
            range: include.range,
        })
        .collect();
    let mut system = None;
    let mut usings: Vec<CheckedUsing> = Vec::new();
    let in_effect = library
        .usings
        .iter()
        .zip(loaded)
        .enumerate()
        .filter(|&(index, _)| bound.in_effect(index));
    for (_, (using, loaded)) in in_effect {
        let local_name = &using.local_name().value;
        let url = match loaded {
            Loaded::Failed => continue,
            Loaded::System if local_name == "System" => {
                system = Some(using.range);
                continue;
            }
            // A local alias is a separate declaration alongside the implicit System model.
            Loaded::System => SYSTEM_URI,
            Loaded::Model(model) => &model.url,
        };
        match usings
            .iter_mut()
            .find(|other| &other.local_name == local_name)
        {
            Some(first) => first.range = using.range,
            None => usings.push(CheckedUsing {
                local_name: local_name.clone(),
                name: qualified_model_name(using),
                url: url.to_owned(),
                version: using.version.as_ref().map(|v| v.value.clone()),
                range: using.range,
            }),
        }
    }
    CheckedLibrary {
        system,
        directives: library.directives.clone(),
        usings,
        name: header.name.name.value.clone(),
        version: header.version.as_ref().map(|v| v.value.clone()),
        includes,
        contexts,
        range: header.range,
        tags: library.tags.clone(),
        definitions,
        model: CheckedModel::default(),
    }
}

/// The fully qualified name of the model a `using` names, when it differs from the local name or
/// has a qualifier, as the ELM `UsingDef` has it (04-logicalspecification#usingdef).
fn qualified_model_name(using: &ast::Using) -> Option<String> {
    if using.namespace.is_none() && using.alias.is_none() {
        return None;
    }
    Some(match &using.namespace {
        Some(namespace) => format!("{namespace}.{}", using.model.value),
        None => using.model.value.clone(),
    })
}

/// The types `minimum` and `maximum` are defined for that the catalog has (09-b#minimum).
const EXTENT_TYPES: [TypeId; 7] = [
    TypeId::INTEGER,
    TypeId::LONG,
    TypeId::DECIMAL,
    TypeId::QUANTITY,
    TypeId::DATE,
    TypeId::DATE_TIME,
    TypeId::TIME,
];

/// The calendar-duration keywords, singular and plural, with the UCUM unit each converts to
/// (09-b-cqlreference#convertquantity; the translator's `ensureUcumUnit`). As a Quantity's unit,
/// bare or quoted, they are matched exactly and never checked as UCUM (ADR 0011).
const CALENDAR_UNITS: [(&str, &str); 16] = [
    ("year", "a"),
    ("years", "a"),
    ("month", "mo"),
    ("months", "mo"),
    ("week", "wk"),
    ("weeks", "wk"),
    ("day", "d"),
    ("days", "d"),
    ("hour", "h"),
    ("hours", "h"),
    ("minute", "min"),
    ("minutes", "min"),
    ("second", "s"),
    ("seconds", "s"),
    ("millisecond", "ms"),
    ("milliseconds", "ms"),
];

/// The UCUM unit of the calendar-duration keyword `unit`, if it is one.
fn calendar_ucum(unit: &str) -> Option<&'static str> {
    CALENDAR_UNITS
        .iter()
        .find(|(keyword, _)| *keyword == unit)
        .map(|&(_, ucum)| ucum)
}

/// The System operator that a call of the function `name` is.
fn called_operator(name: &str) -> Option<OperatorName> {
    // CQL names these two operators only by the age functions.
    SYSTEM.operator_named(name).filter(|operator| {
        !matches!(
            operator,
            OperatorName::CalculateAge | OperatorName::CalculateAgeAt
        )
    })
}

/// `checked`, an operator node, with `precision` set if there is one.
fn with_precision(checked: (NodeKind, TypeId), precision: Option<Precision>) -> (NodeKind, TypeId) {
    if precision.is_none() {
        return checked;
    }
    match checked {
        (
            NodeKind::Operator {
                name,
                operands,
                signature,
                modifier,
                ..
            },
            ty,
        ) => (
            NodeKind::Operator {
                name,
                operands,
                signature,
                precision,
                modifier,
            },
            ty,
        ),
        other => other,
    }
}

/// The days in `month` of `year`, in the proleptic Gregorian calendar.
fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The most Checked Tree nodes copied at once. Each nested `between` doubles its operand, so
/// without a cap a short Library could need exponential memory.
const MAX_COPIED_NODES: usize = 1 << 16;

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
    Done(TypeId),
}

struct Checker<'a> {
    library: &'a ast::Library,
    /// What each `context` declaration names; `None` for Unfiltered.
    contexts: Vec<Option<context::ContextUse>>,
    bound: &'a Bound<'a>,
    source: &'a SourceId,
    diagnostics: &'a mut Vec<Diagnostic>,
    states: Vec<State>,
    /// Each declaration's checked form, once it has checked without errors of its own.
    checked: Vec<Option<CheckedKind>>,
    types: &'a Types,
    /// The compilation's Language Version (ADR 0010).
    version: LanguageVersion,
    /// What each `using` loaded.
    usings: &'a [Loaded],
    /// The Models among them, each once.
    models: &'a [Arc<Model>],
    /// The Model elements whose unresolved type this Library has been warned about.
    unresolved_elements: HashSet<(TypeId, String)>,
    /// The interface of each `include`, `None` for one that failed.
    includes: &'a [Option<Arc<Interface>>],
    /// The arena of the tree being built.
    nodes: Vec<Node>,
    /// The definitions being checked, outermost first, each with the reference that started it
    /// on demand.
    in_progress: Vec<(usize, Option<TextRange>)>,
    on_demand_depth: u32,
    /// The restricted position of the expression being checked, if it is in one.
    constant: Option<Constant>,
    /// Each function's signature; `None` for other declarations and for a function whose
    /// signature failed or duplicates an earlier one.
    headers: Vec<Option<Header>>,
    /// The operands of the function whose body is being checked.
    operands: Vec<(String, TypeId)>,
    /// The queries enclosing the expression being checked, outermost first. Only those owned by
    /// the innermost definition in progress are in scope.
    scopes: Vec<QueryScope>,
    /// Whether a `repeat` is checking its argument a second time, to find its type.
    repeating: bool,
    /// The types and contexts the Library declares, if it declares any.
    own: Option<declared::OwnTypes<'a>>,
    /// The conversions the Library declares (CQL 2.0).
    own_conversions: Vec<declared_conversion::OwnConversion<'a>>,
    /// Those in effect, with the ones that each included Library declares.
    conversions: DeclaredConversions,
    /// What uses what, in a Library that declares conversions: the only cycles that checking on
    /// demand does not find are those through a conversion.
    uses: Vec<declared_conversion::Use>,
}

/// Which conversions apply while the checker chooses between interpretations that overload resolution
/// does not compare, such as a local function and System's. Every interpretation is tried without a
/// declared conversion before any is tried with one, so that declaring one never changes the meaning
/// of what compiled before (ADR 0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Those of System and the Model Infos.
    Undeclared,
    /// Also those that a Library declares (CQL 2.0).
    Declared,
}

impl Phase {
    /// The last phase of an interpretation that comes before another, which `takes` the operands
    /// without any declared conversion or not.
    fn before(takes: bool) -> Self {
        if takes {
            Self::Undeclared
        } else {
            Self::Declared
        }
    }
}

/// How a comparison that promotes a point takes its operands: see [`Checker::promoted`].
struct Promotion {
    /// The position of the point to promote, and its conversion to the point type of the other
    /// operand, if it has one.
    point: Option<(usize, Option<(Conversion, TypeId)>)>,
    /// The types of the operands after that.
    types: [TypeId; 2],
    /// The cost of the point's conversion.
    cost: u32,
}

/// A position whose expression may not use the Library's data or logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Constant {
    /// A parameter default, which must be computable at compile time.
    Default,
    /// A value in an include's `bind` clause, which is evaluated like a parameter value: it may
    /// refer to the including Library's parameters.
    // spec: 03-developersguide#parameter-binding
    Bind,
    /// The body of a CQL 2.0 parameter constraint, which has access to this Library's
    /// parameters only.
    // spec: 03-developersguide#parameter-constraints
    Constraint,
}

impl Constant {
    /// The position with its article, for Diagnostics.
    fn subject(self) -> &'static str {
        match self {
            Self::Default => "a parameter default",
            Self::Bind => "a bind expression",
            Self::Constraint => "a parameter constraint",
        }
    }

    fn code(self) -> Code {
        match self {
            Self::Default => Code::NonConstantDefault,
            Self::Bind => Code::BindOutOfScope,
            Self::Constraint => Code::ConstraintOutOfScope,
        }
    }

    /// What the position allows, to follow "and" in a note.
    fn rule(self) -> &'static str {
        match self {
            Self::Default => "a parameter default must be computable when the Library compiles",
            Self::Bind => "a bind expression may refer only to this Library's parameters",
            Self::Constraint => {
                "a parameter constraint may refer only to this Library's parameters"
            }
        }
    }

    /// Whether the position may refer to this Library's parameters.
    fn allows_parameters(self) -> bool {
        matches!(self, Self::Bind | Self::Constraint)
    }
}

/// The names one query brings into scope.
#[derive(Debug, Default)]
struct QueryScope {
    /// How many definitions were in progress when the query started. A definition checked on
    /// demand from inside the query sees none of its names.
    owner: usize,
    /// Its aliases, each with its element type: the primary sources, and a `with` or `without`
    /// source's alias inside its `such that`.
    aliases: Vec<(String, TypeId)>,
    /// The type of the item that the argument of a `FHIRPath` iteration method is evaluated for:
    /// `$this` there. The scope is that method's, not a query's.
    item: Option<TypeId>,
    /// The type of `$total`, in the argument of the `FHIRPath` `aggregate` method.
    total: Option<TypeId>,
    /// Its `let` items so far, and an aggregate clause's accumulator, each with its type.
    lets: Vec<(String, TypeId)>,
    /// In the sort clause, the type of each element of the query's result. The query's own
    /// aliases and `let`s are out of scope there; names resolve against this type first.
    sort_element: Option<TypeId>,
}

impl Checker<'_> {
    /// Checks every definition, then what the conversions need of them.
    fn check_definitions(&mut self) {
        for index in post_order(&self.bound.references) {
            if self.states[index] == State::NotStarted {
                self.check_definition(index, None);
            }
        }
        self.conversion_results();
        self.conversion_cycles();
    }

    fn check_definition(&mut self, index: usize, entered_by: Option<TextRange>) -> TypeId {
        let Some(definition) = self.library.definitions.get(index) else {
            return TypeId::ERROR;
        };
        self.states[index] = State::InProgress;
        self.in_progress.push((index, entered_by));
        // Only expressions recurse back here through references, so the other kinds are
        // checked out of line, keeping this frame small for long on-demand chains (ADR 0009).
        let ty = match &definition.kind {
            DefinitionKind::Expression(def) => {
                let tree = if self.is_constraint(def.range) {
                    self.constraint_body(def)
                } else {
                    self.tree(&def.body, None)
                };
                let ty = tree.root().ty;
                self.checked[index] = Some(CheckedKind::Expression(tree));
                ty
            }
            DefinitionKind::Function(def) => self.function(index, def),
            kind => self.declaration(index, kind),
        };
        self.in_progress.pop();
        self.states[index] = State::Done(ty);
        ty
    }

    /// Checks the declaration at `index`, other than an expression definition, and returns its
    /// type. A terminology declaration that failed fails its references silently.
    #[inline(never)]
    fn declaration(&mut self, index: usize, kind: &DefinitionKind) -> TypeId {
        let (ty, checked) = self.declaration_kind(kind);
        let ty = if checked.is_none() && !matches!(kind, DefinitionKind::Parameter(_)) {
            TypeId::ERROR
        } else {
            ty
        };
        self.checked[index] = checked;
        ty
    }

    fn declaration_kind(&mut self, kind: &DefinitionKind) -> (TypeId, Option<CheckedKind>) {
        match kind {
            DefinitionKind::Expression(def) => {
                let tree = self.tree(&def.body, None);
                (tree.root().ty, Some(CheckedKind::Expression(tree)))
            }
            DefinitionKind::Parameter(def) => self.parameter(def),
            DefinitionKind::CodeSystem(def) => (
                TypeId::CODE_SYSTEM,
                Some(CheckedKind::CodeSystem {
                    id: def.id.value.clone(),
                    version: def.version.as_ref().map(|v| v.value.clone()),
                }),
            ),
            DefinitionKind::ValueSet(def) => {
                let code_systems: Option<Vec<TermRef>> = def
                    .code_systems
                    .iter()
                    .map(|name| self.term_ref(name, RefKind::CodeSystem))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .collect();
                let checked = code_systems.map(|code_systems| CheckedKind::ValueSet {
                    id: def.id.value.clone(),
                    version: def.version.as_ref().map(|v| v.value.clone()),
                    code_systems,
                });
                (TypeId::VALUE_SET, checked)
            }
            DefinitionKind::Code(def) => {
                let checked =
                    self.term_ref(&def.code_system, RefKind::CodeSystem)
                        .map(|code_system| CheckedKind::Code {
                            id: def.id.value.clone(),
                            display: def.display.as_ref().map(|d| d.value.clone()),
                            code_system,
                        });
                (TypeId::CODE, checked)
            }
            DefinitionKind::Concept(def) => {
                let codes: Option<Vec<TermRef>> = def
                    .codes
                    .iter()
                    .map(|name| self.term_ref(name, RefKind::Code))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .collect();
                let checked = codes.map(|codes| CheckedKind::Concept {
                    display: def.display.as_ref().map(|d| d.value.clone()),
                    codes,
                });
                (TypeId::CONCEPT, checked)
            }
            DefinitionKind::Context(index, _) => self.context(*index),
            DefinitionKind::Function(_)
            | DefinitionKind::FailedFunction
            | DefinitionKind::Failed => (TypeId::ERROR, None),
        }
    }

    /// The Library's interface, once every declaration is checked.
    fn interface(&self) -> Interface {
        let mut interface = Interface::new(self.identity(), self.library.allows_fluent());
        interface.types = self.exported_types();
        interface.conversions = self.exported_conversions();
        for (index, definition) in self.library.definitions.iter().enumerate() {
            let name = definition.name.value.as_str();
            let ty = match self.states[index] {
                State::Done(ty) => ty,
                _ => TypeId::ERROR,
            };
            match &definition.kind {
                DefinitionKind::Function(def) => match &self.headers[index] {
                    Some(header) => interface.declare_function(
                        name,
                        FunctionSig {
                            params: header.params.clone(),
                            result: ty,
                            fluent: header.fluent,
                            access: def.access,
                        },
                    ),
                    None => interface.fail_function(name),
                },
                DefinitionKind::FailedFunction => interface.fail_function(name),
                kind => match self.ref_kind(index) {
                    Some(ref_kind) => interface.declare(
                        name,
                        Member::Declared {
                            kind: ref_kind,
                            ty,
                            access: kind.access(),
                            context: self.context_of_member(index).cloned(),
                        },
                    ),
                    None => interface.declare(name, Member::Failed),
                },
            }
        }
        interface
    }

    /// Resolves every function's signature, before any body is checked. An overload whose
    /// operand types repeat an earlier one's is an error, and the earlier one keeps the
    /// signature. An operand that hides a Library-level name gets a warning.
    fn headers(&mut self) {
        let mut seen: Vec<(&str, Vec<TypeId>, TextRange)> = Vec::new();
        for (index, definition) in self.library.definitions.iter().enumerate() {
            let DefinitionKind::Function(def) = &definition.kind else {
                continue;
            };
            let mut operands = Vec::with_capacity(def.operands.len());
            let mut failed = false;
            for operand in &def.operands {
                let name = &operand.name;
                if let Some(first) = def.operands.iter().find(|o| o.name.value == name.value)
                    && first.name.range != name.range
                {
                    self.diagnostics.push(
                        Diagnostic::error(
                            Code::DuplicateName,
                            name.range.in_source(self.source),
                            format!("`{}` is already an operand of this function", name.value),
                        )
                        .with_label(
                            first.name.range.in_source(self.source),
                            "first declared here",
                        ),
                    );
                    failed = true;
                }
                if let Some(Binding::Definition(hidden)) = self.bound.lookup(&name.value) {
                    let hidden = self.library.definitions[hidden].name.range;
                    self.diagnostics.push(
                        Diagnostic::warning(
                            Code::HidesName,
                            name.range.in_source(self.source),
                            format!(
                                "the operand `{}` hides the declaration of the same name",
                                name.value
                            ),
                        )
                        .with_label(hidden.in_source(self.source), "hidden declaration"),
                    );
                }
                match self.type_spec(&operand.type_spec) {
                    Some(type_spec) => operands.push(CheckedOperand {
                        name: name.value.clone(),
                        range: name.range.cover(type_spec.range),
                        type_spec,
                    }),
                    None => failed = true,
                }
            }
            let returns = match &def.returns {
                Some(spec) => {
                    if let Some(spec) = self.type_spec(spec) {
                        Some(spec.ty)
                    } else {
                        failed = true;
                        None
                    }
                }
                None => None,
            };
            if failed {
                continue;
            }
            let params: Vec<TypeId> = operands
                .iter()
                .map(|operand| operand.type_spec.ty)
                .collect();
            let name = &definition.name;
            if let Some((_, _, first)) = seen
                .iter()
                .find(|(other, other_params, _)| *other == name.value && *other_params == params)
            {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DuplicateSignature,
                        name.range.in_source(self.source),
                        format!(
                            "a function `{}` with these operand types is already declared",
                            name.value
                        ),
                    )
                    .with_label(first.in_source(self.source), "first declared here"),
                );
                continue;
            }
            seen.push((&name.value, params.clone(), name.range));
            self.headers[index] = Some(Header {
                operands,
                params,
                returns,
                fluent: def.fluent,
            });
        }
    }

    /// A function's body, checked with its operands in scope, and its result type: the declared
    /// one, which the body must be a subtype of, or the body's. A call to a function whose body
    /// failed still gets its declared type.
    fn function(&mut self, index: usize, def: &ast::FunctionDef) -> TypeId {
        let Some(body) = &def.body else {
            return self.external_function(index, def);
        };
        let Some(scope) = self.headers[index].as_ref().map(|header| {
            header
                .operands
                .iter()
                .map(|operand| (operand.name.clone(), operand.type_spec.ty))
                .collect()
        }) else {
            return TypeId::ERROR;
        };
        let outer = std::mem::replace(&mut self.operands, scope);
        let tree = self.tree(body, None);
        self.operands = outer;
        self.finish_function(index, body, tree)
    }

    /// Checks a function body's type against the declared return type and records the function.
    #[inline(never)]
    fn finish_function(&mut self, index: usize, body: &Expr, tree: Tree) -> TypeId {
        let Some(header) = self.headers[index].clone() else {
            return TypeId::ERROR;
        };
        let body_type = tree.root().ty;
        if body_type == TypeId::ERROR {
            return header.returns.unwrap_or(TypeId::ERROR);
        }
        if let Some(declared) = header.returns
            && !self.types.is_subtype(&SYSTEM, body_type, declared)
        {
            self.diagnostics.push(Diagnostic::error(
                Code::TypeMismatch,
                body.range().in_source(self.source),
                format!(
                    "the body is {}, but the function declares that it returns {}",
                    self.display(body_type),
                    self.display(declared)
                ),
            ));
            return declared;
        }
        self.checked[index] = Some(CheckedKind::Function {
            operands: header.operands,
            fluent: header.fluent,
            body: Some(tree),
        });
        header.returns.unwrap_or(body_type)
    }

    /// An external function, which has no body and must declare its return type.
    #[inline(never)]
    fn external_function(&mut self, index: usize, def: &ast::FunctionDef) -> TypeId {
        let Some(header) = self.headers[index].clone() else {
            return TypeId::ERROR;
        };
        let Some(ty) = header.returns else {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::MissingType,
                    def.range.in_source(self.source),
                    "an external function must declare its return type",
                )
                .with_note("add `returns <type>` before the `:`"),
            );
            return TypeId::ERROR;
        };
        self.checked[index] = Some(CheckedKind::Function {
            operands: header.operands,
            fluent: header.fluent,
            body: None,
        });
        ty
    }

    /// Builds the Checked Tree of `expr` in an arena of its own; the caller's arena resumes
    /// after. With a `target` type, the root is implicitly converted to it, or reported.
    fn tree(&mut self, expr: &Expr, target: Option<(TypeId, &str)>) -> Tree {
        let outer = std::mem::take(&mut self.nodes);
        let mut root = self.expression(expr);
        if let Some((target, what)) = target {
            root = self.converted(root, target, what);
        }
        Tree {
            nodes: std::mem::replace(&mut self.nodes, outer),
            root,
        }
    }

    /// `operand` implicitly converted to `target`. A type that does not convert is reported, and
    /// the result is the error type.
    fn converted(&mut self, operand: NodeId, target: TypeId, what: &str) -> NodeId {
        let ty = self.ty(operand);
        if ty == TypeId::ERROR {
            return operand;
        }
        if let Some(conversion) = resolve::implicit(self.env(), ty, target) {
            return self.convert(operand, conversion, target);
        }
        let range = self.nodes[operand.index()].range;
        let diagnostic = Diagnostic::error(
            Code::TypeMismatch,
            range.in_source(self.source),
            format!(
                "{what} is {}, which does not convert to {}",
                self.display(ty),
                self.display(target)
            ),
        );
        let diagnostic = self.with_unused_conversions(diagnostic, &[ty], Some(target), false);
        self.diagnostics.push(diagnostic);
        self.push(NodeKind::Error, TypeId::ERROR, range)
    }

    /// Checks each include's `bind` clause, in source order; `None` for an include without one, or
    /// with one that has errors.
    fn bind_clauses(&mut self) -> Vec<Option<Tree>> {
        let library = self.library;
        let mut binds = Vec::with_capacity(library.includes.len());
        for (index, include) in library.includes.iter().enumerate() {
            let bind = include.bind.as_ref();
            binds.push(bind.and_then(|bind| self.bind_clause(index, include, bind)));
        }
        binds
    }

    /// The tuple of an include's `bind` clause: each element names a public parameter of the
    /// included Library, once, and its value converts implicitly to that parameter's type. The
    /// values may refer to this Library's parameters, and not to its other declarations, its
    /// includes, or data. `None` once anything in it is reported.
    // spec: 03-developersguide#parameter-binding
    fn bind_clause(
        &mut self,
        index: usize,
        include: &ast::Include,
        bind: &ast::TupleSelector,
    ) -> Option<Tree> {
        let alias = &include.local_name().value;
        // An include that failed, or whose local name an earlier declaration took, has been
        // reported; its values are still checked.
        let interface = match self.bound.lookup(alias) {
            Some(Binding::Library(named)) if named == index => {
                self.includes.get(index).cloned().flatten()
            }
            _ => None,
        };
        let outer = std::mem::take(&mut self.nodes);
        self.constant = Some(Constant::Bind);
        let mut failed = interface.is_none();
        let mut bound: Vec<&ast::Text> = Vec::with_capacity(bind.elements.len());
        let mut elements = Vec::with_capacity(bind.elements.len());
        let mut types = Vec::with_capacity(bind.elements.len());
        for element in &bind.elements {
            let name = &element.name;
            let value = self.expression(&element.value);
            if let Some(first) = bound.iter().find(|first| first.value == name.value) {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DuplicateName,
                        name.range.in_source(self.source),
                        format!("`{}` is already bound in this `bind` clause", name.value),
                    )
                    .with_label(first.range.in_source(self.source), "first bound here"),
                );
                failed = true;
                continue;
            }
            bound.push(name);
            let Some(interface) = &interface else {
                continue;
            };
            let expected = Some((RefKind::Parameter, "parameter"));
            let target = self.qualified_member(alias, interface, name, expected);
            let Some(target) = target.filter(|&ty| ty != TypeId::ERROR) else {
                failed = true;
                continue;
            };
            let what = format!("the value bound to `{}`", name.value);
            let value = self.converted(value, target, &what);
            failed |= self.ty(value) == TypeId::ERROR;
            types.push((name.value.clone(), target));
            elements.push((name.value.clone(), value));
        }
        self.constant = None;
        let ty = self.types.tuple(types);
        let root = self.push(NodeKind::Tuple(elements), ty, bind.range);
        let nodes = std::mem::replace(&mut self.nodes, outer);
        (!failed).then_some(Tree { nodes, root })
    }

    /// A parameter: its declared type, else the type of its default, which must be computable
    /// at compile time.
    fn parameter(&mut self, def: &ast::ParameterDef) -> (TypeId, Option<CheckedKind>) {
        let type_spec = def.type_spec.as_ref().map(|spec| self.type_spec(spec));
        let declared = match &type_spec {
            Some(Some(spec)) => Some(spec.ty),
            Some(None) => return (TypeId::ERROR, None),
            None => None,
        };
        let default = def.default.as_ref().map(|default| {
            self.constant = Some(Constant::Default);
            let tree = self.tree(default, declared.map(|ty| (ty, "the parameter's default")));
            self.constant = None;
            tree
        });
        let ty = match (declared, &default) {
            (Some(ty), _) => ty,
            (None, Some(default)) => default.root().ty,
            (None, None) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::MissingType,
                        def.range.in_source(self.source),
                        "a parameter without a default must declare its type",
                    )
                    .with_note("add a type, such as `parameter P Integer`, or a default"),
                );
                return (TypeId::ERROR, None);
            }
        };
        if default
            .as_ref()
            .is_some_and(|d| d.root().ty == TypeId::ERROR)
        {
            return (ty, None);
        }
        (
            ty,
            Some(CheckedKind::Parameter {
                type_spec: type_spec.flatten(),
                default,
            }),
        )
    }

    /// The type a type specifier names; `None` once reported.
    fn type_spec(&mut self, spec: &ast::TypeSpec) -> Option<CheckedTypeSpec> {
        match spec {
            ast::TypeSpec::Named(name) => Some(CheckedTypeSpec {
                ty: self.named_type(name)?,
                range: name.range,
                parts: Vec::new(),
                elements: Vec::new(),
            }),
            ast::TypeSpec::List(element, range) => {
                let element = self.type_spec(element)?;
                Some(CheckedTypeSpec {
                    ty: self.types.list(element.ty),
                    range: *range,
                    parts: vec![element],
                    elements: Vec::new(),
                })
            }
            ast::TypeSpec::Interval(point, range) => {
                let point = self.type_spec(point)?;
                Some(CheckedTypeSpec {
                    ty: self.types.interval(point.ty),
                    range: *range,
                    parts: vec![point],
                    elements: Vec::new(),
                })
            }
            ast::TypeSpec::Tuple(elements, range) => {
                let mut types = Vec::with_capacity(elements.len());
                let mut parts = Vec::with_capacity(elements.len());
                let mut written = Vec::with_capacity(elements.len());
                for (name, spec) in elements {
                    let part = self.type_spec(spec)?;
                    types.push((name.value.clone(), part.ty));
                    written.push(name.range.cover(part.range));
                    parts.push(part);
                }
                Some(CheckedTypeSpec {
                    ty: self.types.tuple(types),
                    range: *range,
                    parts,
                    elements: written,
                })
            }
            ast::TypeSpec::Choice(choices, range) => self.choice_spec(choices, *range),
        }
    }

    /// `Choice<…>`, with nested choices flattened; of one type alone, that type.
    fn choice_spec(
        &mut self,
        choices: &[ast::TypeSpec],
        range: TextRange,
    ) -> Option<CheckedTypeSpec> {
        let mut written = Vec::with_capacity(choices.len());
        for choice in choices {
            let part = self.type_spec(choice)?;
            if self.types.alternatives(part.ty).is_some() {
                written.extend(part.parts);
            } else {
                written.push(part);
            }
        }
        let ty = self
            .types
            .choice(&SYSTEM, written.iter().map(|part| part.ty))?;
        let Some(alternatives) = self.types.alternatives(ty) else {
            return written.into_iter().next();
        };
        let parts = alternatives
            .iter()
            .filter_map(|&ty| written.iter().find(|part| part.ty == ty).cloned())
            .collect();
        Some(CheckedTypeSpec {
            ty,
            range,
            parts,
            elements: Vec::new(),
        })
    }

    /// A terminology declaration's reference to a code system or code; `None` once reported, or
    /// when the target failed.
    fn term_ref(&mut self, name: &ast::QualifiedName, expected: RefKind) -> Option<TermRef> {
        let what = match expected {
            RefKind::Code => "code",
            _ => "code system",
        };
        if let [library] = name.qualifiers.as_slice() {
            let (alias, interface) = self.included(library)?;
            let ty =
                self.qualified_member(&alias, &interface, &name.name, Some((expected, what)))?;
            return (ty != TypeId::ERROR).then(|| TermRef {
                name: name.name.value.clone(),
                library: Some(alias),
                range: name.range,
            });
        }
        let text = &name.name;
        let found = match self.bound.lookup(&text.value) {
            Some(Binding::Failed) => return None,
            Some(Binding::Definition(target)) => Some(target),
            Some(Binding::Library(_) | Binding::Model) | None => None,
        };
        let target = found.filter(|&target| self.ref_kind(target) == Some(expected));
        let Some(target) = target else {
            let mut diagnostic = Diagnostic::error(
                Code::UnresolvedName,
                text.range.in_source(self.source),
                format!(
                    "no {what} named `{}` is declared in this Library",
                    text.value
                ),
            );
            if let Some(other) = found.and_then(|target| self.ref_kind(target)) {
                diagnostic = diagnostic.with_note(format!(
                    "`{}` is {}, not a {what}",
                    text.value,
                    other.describe()
                ));
            }
            self.diagnostics.push(diagnostic);
            return None;
        };
        // Only expressions and functions may be declared after their use (03-developersguide#
        // identifier-resolution); the translator rejects terminology used before it is declared.
        if let Some(&(current, _)) = self.in_progress.last()
            && target > current
        {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::UnresolvedName,
                    text.range.in_source(self.source),
                    format!("the {what} `{}` is declared after it is used", text.value),
                )
                .with_label(
                    self.library.definitions[target]
                        .name
                        .range
                        .in_source(self.source),
                    "declared here",
                )
                .with_note(format!(
                    "declare the {what} before the declarations that use it"
                )),
            );
            return None;
        }
        (self.definition_type(target, text.range) != TypeId::ERROR).then(|| TermRef {
            name: text.value.clone(),
            library: None,
            range: text.range,
        })
    }

    /// What kind of reference a declaration takes.
    fn ref_kind(&self, index: usize) -> Option<RefKind> {
        Some(match self.library.definitions.get(index)?.kind {
            DefinitionKind::Expression(_) | DefinitionKind::Context(..) => RefKind::Expression,
            DefinitionKind::Parameter(_) => RefKind::Parameter,
            DefinitionKind::CodeSystem(_) => RefKind::CodeSystem,
            DefinitionKind::ValueSet(_) => RefKind::ValueSet,
            DefinitionKind::Code(_) => RefKind::Code,
            DefinitionKind::Concept(_) => RefKind::Concept,
            DefinitionKind::Function(_)
            | DefinitionKind::FailedFunction
            | DefinitionKind::Failed => return None,
        })
    }

    fn push(&mut self, kind: NodeKind, ty: TypeId, range: TextRange) -> NodeId {
        self.push_from(kind, ty, range, Origin::Written)
    }

    fn push_from(
        &mut self,
        kind: NodeKind,
        ty: TypeId,
        range: TextRange,
        origin: Origin,
    ) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).unwrap_or(u32::MAX));
        self.nodes.push(Node {
            kind,
            ty,
            range,
            origin,
        });
        id
    }

    /// A node with no source of its own, which a phrase or a conversion at `range` builds.
    fn push_synthesized(&mut self, kind: NodeKind, ty: TypeId, range: TextRange) -> NodeId {
        self.push_from(kind, ty, range, Origin::Synthesized)
    }

    /// A node that implicitly converts `of`, at its range.
    fn push_conversion(&mut self, kind: NodeKind, ty: TypeId, of: NodeId) -> NodeId {
        let range = self.nodes[of.index()].range;
        self.push_from(kind, ty, range, Origin::Conversion(of))
    }

    fn env(&self) -> Env<'_> {
        Env {
            catalog: &SYSTEM,
            types: self.types,
            models: self.models,
            conversions: (!self.conversions.is_empty()).then_some(&self.conversions),
            version: self.version,
        }
    }

    /// As [`Self::env`], with the conversions that apply in `phase`.
    fn env_in(&self, phase: Phase) -> Env<'_> {
        match phase {
            Phase::Undeclared => self.env().undeclared(),
            Phase::Declared => self.env(),
        }
    }

    /// The phases of a choice between interpretations, in order.
    fn phases(&self) -> &'static [Phase] {
        if self.conversions.is_empty() {
            &[Phase::Undeclared]
        } else {
            &[Phase::Undeclared, Phase::Declared]
        }
    }

    fn ty(&self, id: NodeId) -> TypeId {
        self.nodes[id.index()].ty
    }

    fn expression(&mut self, expr: &Expr) -> NodeId {
        // Parentheses and a prefix `+` produce no node; the node inside takes their range, as
        // the translator's locators do.
        let range = expr.range();
        let mut inner = expr;
        loop {
            match inner {
                Expr::Paren(paren) => inner = &paren.inner,
                Expr::Unary(unary) if unary.op == UnaryOp::Plus => inner = &unary.operand,
                _ => break,
            }
        }
        if let Expr::Convert(node) = inner {
            return self.convert_to(node, range);
        }
        if matches!(
            inner,
            Expr::Tuple(_)
                | Expr::Instance(_)
                | Expr::Concept(_)
                | Expr::Query(_)
                | Expr::Retrieve(_)
                | Expr::Special(..)
        ) {
            return self.structured(inner, range);
        }
        let (kind, ty) = match inner {
            Expr::Literal(literal) => self.literal(literal, false),
            Expr::Name(name) => self.reference(name),
            Expr::Unary(unary) => self.unary(unary, range),
            Expr::Binary(binary) => self.binary(binary, range),
            Expr::Call(call) => self.call(call),
            Expr::List(list) => self.list(list),
            Expr::Interval(node) => self.interval_selector(node),
            Expr::SetAggregate(node) => self.set_aggregate(node, range),
            Expr::If(node) => self.if_then_else(node),
            Expr::Case(node) => self.case(node),
            Expr::Test(test) => self.test(test, range),
            Expr::As(node) => self.cast(node),
            Expr::Is(node) => self.is_type(node),
            Expr::Extent(node) => self.extent(node),
            Expr::Between(node) => self.between(node, range),
            Expr::Member(node) => self.member(node),
            Expr::Indexed(node) => self.index(node, range),
            Expr::Component(node) => self.component_from(node, range),
            Expr::Timing(node) => self.timing(node, range),
            Expr::DurationBetween(node) => {
                let low = self.expression(&node.low);
                let high = self.expression(&node.high);
                let name = if node.difference {
                    OperatorName::DifferenceBetween
                } else {
                    OperatorName::DurationBetween
                };
                let checked = self.operator(name, vec![low, high], range);
                with_precision(checked, Some(node.precision))
            }
            Expr::DurationOf(node) => self.duration_of(node, range),
            Expr::Paren(_)
            | Expr::Convert(_)
            | Expr::Tuple(_)
            | Expr::Instance(_)
            | Expr::Concept(_)
            | Expr::Query(_)
            | Expr::Retrieve(_)
            | Expr::Special(..) => (NodeKind::Error, TypeId::ERROR),
        };
        self.push(kind, ty, range)
    }

    /// A prefix operator other than `+`.
    #[inline(never)]
    fn unary(&mut self, unary: &ast::Unary, range: TextRange) -> (NodeKind, TypeId) {
        let operand = match &unary.operand {
            // `-2147483648` is in range: the literal is the negation's direct operand.
            Expr::Literal(literal) if unary.op == UnaryOp::Negate => {
                let (kind, ty) = self.literal(literal, true);
                self.push(kind, ty, literal.range)
            }
            operand => self.expression(operand),
        };
        let name = match unary.op {
            UnaryOp::Not => OperatorName::Not,
            UnaryOp::Negate => OperatorName::Negate,
            UnaryOp::Predecessor => OperatorName::Predecessor,
            UnaryOp::Successor => OperatorName::Successor,
            UnaryOp::Exists => OperatorName::Exists,
            UnaryOp::Distinct => OperatorName::Distinct,
            UnaryOp::Flatten => OperatorName::Flatten,
            UnaryOp::SingletonFrom => OperatorName::SingletonFrom,
            UnaryOp::Start => OperatorName::Start,
            UnaryOp::End => OperatorName::End,
            UnaryOp::Width => OperatorName::Width,
            UnaryOp::PointFrom => OperatorName::PointFrom,
            // `expression` skips a prefix `+`; it never reaches here.
            UnaryOp::Plus => return (NodeKind::Error, TypeId::ERROR),
        };
        self.operator(name, vec![operand], range)
    }

    #[inline(never)]
    fn binary(&mut self, binary: &ast::Binary, range: TextRange) -> (NodeKind, TypeId) {
        let left = self.expression(&binary.left);
        let before_right = self.diagnostics.len();
        let right = self.expression(&binary.right);
        self.finish_binary(binary, left, right, before_right, range)
    }

    /// Resolves a binary operator after both operands have been checked. Kept out of
    /// [`Self::binary`] so its locals do not sit on the recursive checking stack.
    #[inline(never)]
    fn finish_binary(
        &mut self,
        binary: &ast::Binary,
        left: NodeId,
        right: NodeId,
        before_right: usize,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        self.rewrite_tilde_contains_version(binary, left, before_right);
        if binary.op == BinaryOp::Concatenate {
            return self.concatenate(left, right, range);
        }
        let (name, negated) = match binary.op {
            BinaryOp::And => (OperatorName::And, false),
            BinaryOp::Or => (OperatorName::Or, false),
            BinaryOp::Xor => (OperatorName::Xor, false),
            BinaryOp::Implies => (OperatorName::Implies, false),
            BinaryOp::Equal => (OperatorName::Equal, false),
            BinaryOp::NotEqual => (OperatorName::Equal, true),
            BinaryOp::Equivalent => (OperatorName::Equivalent, false),
            BinaryOp::NotEquivalent => (OperatorName::Equivalent, true),
            BinaryOp::Less => (OperatorName::Less, false),
            BinaryOp::LessOrEqual => (OperatorName::LessOrEqual, false),
            BinaryOp::Greater => (OperatorName::Greater, false),
            BinaryOp::GreaterOrEqual => (OperatorName::GreaterOrEqual, false),
            BinaryOp::Add => (OperatorName::Add, false),
            BinaryOp::Subtract => (OperatorName::Subtract, false),
            BinaryOp::Multiply => (OperatorName::Multiply, false),
            BinaryOp::Divide => (OperatorName::Divide, false),
            BinaryOp::TruncatedDivide => (OperatorName::TruncatedDivide, false),
            BinaryOp::Modulo => (OperatorName::Modulo, false),
            BinaryOp::Power => (OperatorName::Power, false),
            BinaryOp::Concatenate => (OperatorName::Concatenate, false),
            BinaryOp::In => (OperatorName::In, false),
            BinaryOp::Contains => (OperatorName::Contains, false),
            BinaryOp::EquivalentIn => (OperatorName::EquivalentIn, false),
            BinaryOp::EquivalentContains => (OperatorName::EquivalentContains, false),
            BinaryOp::Union => (OperatorName::Union, false),
            BinaryOp::Intersect => (OperatorName::Intersect, false),
            BinaryOp::Except => (OperatorName::Except, false),
        };
        if matches!(
            binary.op,
            BinaryOp::Union | BinaryOp::Intersect | BinaryOp::Except
        ) {
            return self.set_operator(name, [left, right], binary.modifier, range);
        }
        // The 2.0 grammar shares a precision clause across membership operators, but
        // equivalent membership (list or terminology) has no ELM precision.
        // spec: 09-b-cqlreference#equivalentin, 04-logicalspecification#equivalentcontains
        if matches!(
            binary.op,
            BinaryOp::EquivalentIn | BinaryOp::EquivalentContains
        ) && let Some((_, at)) = binary.precision
        {
            self.diagnostics.push(Diagnostic::error(
                Code::TypeMismatch,
                at.in_source(self.source),
                "equivalent membership does not take a date or time precision",
            ));
            return (NodeKind::Error, TypeId::ERROR);
        }
        if matches!(binary.op, BinaryOp::In | BinaryOp::EquivalentIn)
            && binary.precision.is_none()
            && let Some(checked) = self.in_terminology(left, right, range)
        {
            return checked;
        }
        if binary.op == BinaryOp::EquivalentContains
            && let Some(checked) = self.terminology_contains(left, right, range)
        {
            return checked;
        }
        if let Some((Precision::Week, week)) = binary.precision {
            return self.week_precision(week);
        }
        let compared = self.operator(name, vec![left, right], range);
        let compared = with_precision(compared, binary.precision.map(|(p, _)| p));
        // `+` on two Strings is concatenation; the translator spells it `Concatenate`, with no
        // signature.
        let compared = match compared {
            (
                NodeKind::Operator {
                    name: OperatorName::Add,
                    operands,
                    ..
                },
                TypeId::STRING,
            ) => (
                NodeKind::Operator {
                    name: OperatorName::Concatenate,
                    operands,
                    signature: Vec::new(),
                    precision: None,
                    modifier: None,
                },
                TypeId::STRING,
            ),
            other => other,
        };
        self.negated(compared, negated, range)
    }

    /// Rewrites an unresolved `contains` after `~` in 1.5 to a 2.0 version Diagnostic when the
    /// left operand can take `~contains` (ADR 0010).
    ///
    /// The 1.5 reading of `xs ~contains (x)` is equivalence with a function call; likewise
    /// `~contains x` can introduce a query and `~contains -1` a subtraction. Keep those readings
    /// unless the name itself failed to resolve.
    fn rewrite_tilde_contains_version(
        &mut self,
        binary: &ast::Binary,
        left: NodeId,
        before_right: usize,
    ) {
        if let Some(operator) = binary.tilde_contains
            && (matches!(
                self.ty(left),
                TypeId::ANY | TypeId::VALUE_SET | TypeId::CODE_SYSTEM
            ) || self.types.element(self.ty(left)).is_some())
            && !matches!(&binary.right, Expr::Call(call) if call.args.len() != 1)
            && let [error] = &mut self.diagnostics[before_right..]
            && error.code == Code::UnresolvedName
            && error.span.start == binary.right.range().start
            && error.span.end == operator.end
        {
            *error = Diagnostic::version_required(
                operator.in_source(self.source),
                "the `~contains` operator",
                self.version,
                LanguageVersion::V2_0,
            );
        }
    }

    /// `left <name> right`, for `union`, `intersect`, or `except`. The translator pairs the third and
    /// fourth operands of a chain of `union` or `intersect` rather than nest to the left, and so on:
    /// `(a union b) union c`, then `union d`, is `(a union b) union (c union d)`.
    ///
    /// With an `all` or `all ordered` modifier (CQL 2.0), operands keep their source order and
    /// grouping, and no unmodified operand is paired into the node: the translator has no
    /// modifiers to copy, and order is what `all ordered` means.
    #[inline(never)]
    fn set_operator(
        &mut self,
        name: OperatorName,
        [mut left, mut right]: [NodeId; 2],
        modifier: Option<(SetModifier, TextRange)>,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        if let Some((modifier, at)) = modifier {
            // Only the list overloads take a modifier, so two untyped nulls are lists, where
            // without one they would be intervals.
            let operands = if self.ty(left) == TypeId::ANY && self.ty(right) == TypeId::ANY {
                let list = self.types.list(TypeId::ANY);
                [left, right].map(|operand| self.cast_to(operand, list))
            } else {
                self.lists_of_choice([left, right])
            };
            let checked = self.operator(name, operands.to_vec(), range);
            return self.with_set_modifier(checked, modifier, at);
        }
        let operands = |checker: &Self, id: NodeId| match &checker.nodes[id.index()].kind {
            NodeKind::Operator {
                name: operator,
                operands,
                modifier: None,
                ..
            } if *operator == name => <[NodeId; 2]>::try_from(operands.as_slice()).ok(),
            _ => None,
        };
        if name != OperatorName::Except
            && self.ty(right) != TypeId::ERROR
            && let Some([first, second]) = operands(self, left)
            && operands(self, first).is_some()
            && operands(self, second).is_none()
        {
            self.nodes[left.index()].kind = NodeKind::Moved;
            left = first;
            let paired = self.lists_of_choice([second, right]);
            let (kind, ty) = self.operator(name, paired.to_vec(), range);
            right = self.push_synthesized(kind, ty, range);
        }
        let operands = self.lists_of_choice([left, right]);
        self.operator(name, operands.to_vec(), range)
    }

    /// `checked`, a resolved `Union`, `Intersect`, or `Except`, with `modifier` set. Only the
    /// list overloads take one; the interval overloads report a mismatch at the modifier, `at`.
    // spec: 04-logicalspecification#union, #intersect, #except
    fn with_set_modifier(
        &mut self,
        checked: (NodeKind, TypeId),
        modifier: SetModifier,
        at: TextRange,
    ) -> (NodeKind, TypeId) {
        let (mut kind, ty) = checked;
        if let NodeKind::Operator {
            name,
            modifier: slot,
            ..
        } = &mut kind
        {
            if self.types.element(ty).is_none() {
                let name = name.as_str();
                self.diagnostics.push(Diagnostic::error(
                    Code::TypeMismatch,
                    at.in_source(self.source),
                    format!(
                        "an interval `{name}` cannot take `all` or `all ordered`. Use list operands"
                    ),
                ));
                return (NodeKind::Error, TypeId::ERROR);
            }
            *slot = Some(modifier);
        }
        (kind, ty)
    }

    /// The operands of `union`, `intersect`, or `except`: lists of different types are each cast to
    /// a list of the Choice of their element types (ADR 0008; 03-developersguide#choice-types),
    /// unless the elements of one are a subtype of the other's, and neither are choices.
    fn lists_of_choice(&mut self, operands: [NodeId; 2]) -> [NodeId; 2] {
        let lists = operands.map(|id| self.types.element(self.ty(id)));
        let [Some(left), Some(right)] = lists else {
            return operands;
        };
        let is_choice = |ty| self.types.alternatives(ty).is_some();
        let related = self.types.is_subtype(&SYSTEM, left, right)
            || self.types.is_subtype(&SYSTEM, right, left);
        if left == right
            || left == TypeId::ANY
            || right == TypeId::ANY
            || (related && !is_choice(left) && !is_choice(right))
        {
            return operands;
        }
        let Some(element) = self.types.choice(&SYSTEM, [left, right]) else {
            return operands;
        };
        let list = self.types.list(element);
        operands.map(|operand| self.cast_to(operand, list))
    }

    /// `operand` implicitly cast to `to`, with an `As` even when it needs none.
    fn cast_to(&mut self, operand: NodeId, to: TypeId) -> NodeId {
        let kind = NodeKind::Convert {
            conversion: ConvertKind::As,
            operand,
            implicit: true,
        };
        self.push_conversion(kind, to, operand)
    }

    /// `left in right` or `left ~in right`, when `right` is a value set or a code system:
    /// `InValueSet` or `InCodeSystem`, or `AnyInValueSet` or `AnyInCodeSystem` of a list. The
    /// translator's signature leaves out a value set or code system named directly.
    #[inline(never)]
    fn in_terminology(
        &mut self,
        left: NodeId,
        right: NodeId,
        range: TextRange,
    ) -> Option<(NodeKind, TypeId)> {
        let list = self.types.element(self.ty(left)).is_some();
        let name = match (self.ty(right), list) {
            (TypeId::VALUE_SET, false) => OperatorName::InValueSet,
            (TypeId::VALUE_SET, true) => OperatorName::AnyInValueSet,
            (TypeId::CODE_SYSTEM, false) => OperatorName::InCodeSystem,
            (TypeId::CODE_SYSTEM, true) => OperatorName::AnyInCodeSystem,
            _ => return None,
        };
        let named = matches!(
            self.nodes[right.index()].kind,
            NodeKind::Ref {
                kind: RefKind::ValueSet | RefKind::CodeSystem,
                ..
            }
        );
        let mut checked = self.operator(name, vec![left, right], range);
        if let (NodeKind::Operator { signature, .. }, true) = (&mut checked.0, named) {
            signature.truncate(1);
        }
        Some(checked)
    }

    /// `left ~contains right`, when `left` is a value set or a code system: `ValueSetContains` or
    /// `CodeSystemContains`, or `ValueSetContainsAny` or `CodeSystemContainsAny` of a list. As
    /// with [`Self::in_terminology`], the signature leaves out a value set or code system named
    /// directly.
    // spec: 09-b-cqlreference#equivalentcontains-valueset, 09-b-cqlreference#equivalentcontains-codesystem
    #[inline(never)]
    fn terminology_contains(
        &mut self,
        left: NodeId,
        right: NodeId,
        range: TextRange,
    ) -> Option<(NodeKind, TypeId)> {
        let list = self.types.element(self.ty(right)).is_some();
        let name = match (self.ty(left), list) {
            (TypeId::VALUE_SET, false) => OperatorName::ValueSetContains,
            (TypeId::VALUE_SET, true) => OperatorName::ValueSetContainsAny,
            (TypeId::CODE_SYSTEM, false) => OperatorName::CodeSystemContains,
            (TypeId::CODE_SYSTEM, true) => OperatorName::CodeSystemContainsAny,
            _ => return None,
        };
        let named = matches!(
            self.nodes[left.index()].kind,
            NodeKind::Ref {
                kind: RefKind::ValueSet | RefKind::CodeSystem,
                ..
            }
        );
        let mut checked = self.operator(name, vec![left, right], range);
        if let (NodeKind::Operator { signature, .. }, true) = (&mut checked.0, named)
            && !signature.is_empty()
        {
            signature.remove(0);
        }
        Some(checked)
    }

    /// `left & right`: `Concatenate` of each operand, as a String, coalesced with `''`, so a null
    /// operand is the empty string (09-b#concatenate). Each operand converts to String before
    /// `Coalesce` sees it, so `null` becomes `Coalesce(As(null), '')` wherever it is. The
    /// translator spells it that way after any String operand of `&`, through its instantiation
    /// cache; in a fresh Library it spells `null & 'a'` as the equivalent `As(Coalesce(null, ''))`.
    /// Only acceptance is a Deviation (ADR 0001), so this shape is not one.
    fn concatenate(&mut self, left: NodeId, right: NodeId, range: TextRange) -> (NodeKind, TypeId) {
        let mut operands = Vec::with_capacity(2);
        for operand in [left, right] {
            if self.ty(operand) == TypeId::ERROR {
                return (NodeKind::Error, TypeId::ERROR);
            }
            let operand = self.converted(operand, TypeId::STRING, "an operand of `&`");
            if self.ty(operand) == TypeId::ERROR {
                return (NodeKind::Error, TypeId::ERROR);
            }
            let operand_range = self.nodes[operand.index()].range;
            let empty = self.push_synthesized(
                NodeKind::Literal(String::new()),
                TypeId::STRING,
                operand_range,
            );
            let (kind, ty) = self.operator(OperatorName::Coalesce, vec![operand, empty], range);
            operands.push(self.push_synthesized(kind, ty, operand_range));
        }
        self.operator(OperatorName::Concatenate, operands, range)
    }

    /// `<component> from <operand>`: `DateFrom`, `TimeFrom`, `TimezoneOffsetFrom`, or
    /// `DateTimeComponentFrom` with the component as its precision. Values have no week
    /// component.
    fn component_from(
        &mut self,
        node: &ast::ComponentFrom,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let operand = self.expression(&node.operand);
        let (name, precision) = match node.component {
            ast::Component::Date => (OperatorName::DateFrom, None),
            ast::Component::Time => (OperatorName::TimeFrom, None),
            ast::Component::TimezoneOffset => (OperatorName::TimezoneOffsetFrom, None),
            ast::Component::Precision(Precision::Week) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::TypeMismatch,
                        node.component_range.in_source(self.source),
                        "Date, DateTime, and Time values have no week component",
                    )
                    .with_note("`week` is only a precision for durations and arithmetic"),
                );
                return (NodeKind::Error, TypeId::ERROR);
            }
            ast::Component::Precision(precision) => {
                (OperatorName::DateTimeComponentFrom, Some(precision))
            }
        };
        with_precision(self.operator(name, vec![operand], range), precision)
    }

    /// A timing phrase, spelled as the translator spells it. `starts`/`ends` before the phrase
    /// and `start`/`end` after it take `Start` or `End` of that operand; `occurs` changes
    /// nothing.
    ///
    /// `same … as` is `SameAs`, `same … or before` and `on or before` are `SameOrBefore`,
    /// `before` is `Before`, and likewise for `after`, each with the phrase's precision. Only
    /// `SameOrBefore` and `SameOrAfter` promote a point compared with an interval (ADR 0008);
    /// `Before` and `After` take the spec's point-interval overloads. `[properly] includes` and
    /// `[properly] included in` resolve both their list or interval form and their point form,
    /// unless a `start`, `end`, `starts`, or `ends` makes the operand a point. `meets`,
    /// `overlaps`, `starts`, and `ends` as whole phrases are the operators of those names. An
    /// offset and `within` are spelled out in [`Self::offset_phrase`] and [`Self::within`].
    /// Comparing at week precision is an error (09-b-cqlreference#same-as).
    #[inline(never)]
    fn timing(&mut self, node: &ast::Timing, range: TextRange) -> (NodeKind, TypeId) {
        use ast::{PhraseBound, Relation, SameRelation, Side};
        let phrase = &node.phrase;
        if let Some((Precision::Week, week)) = phrase.precision {
            return self.week_precision(week);
        }
        let precision = phrase.precision.map(|(precision, _)| precision);
        let mut left = self.expression(&node.left);
        let mut right = self.expression(&node.right);
        if let Some((bound, at)) = phrase.left_bound {
            left = self.bound_of(left, bound, at);
        }
        if let Some((bound, at)) = phrase.right_bound {
            right = self.bound_of(right, bound, at);
        }
        let to_point = |bound: Option<(PhraseBound, TextRange)>| {
            bound.is_some_and(|(b, _)| b != PhraseBound::Occurs)
        };
        let name = match &phrase.relation {
            Relation::Same(SameRelation::As) => OperatorName::SameAs,
            Relation::Same(SameRelation::OrBefore) => {
                return self.promoted(OperatorName::SameOrBefore, left, right, precision, range);
            }
            Relation::Same(SameRelation::OrAfter) => {
                return self.promoted(OperatorName::SameOrAfter, left, right, precision, range);
            }
            Relation::Includes { proper } | Relation::IncludedIn { proper } => {
                let includes = matches!(phrase.relation, Relation::Includes { .. });
                let (collection, point) = match (includes, proper) {
                    (true, false) => (OperatorName::Includes, OperatorName::Contains),
                    (true, true) => (OperatorName::ProperIncludes, OperatorName::ProperContains),
                    (false, false) => (OperatorName::IncludedIn, OperatorName::In),
                    (false, true) => (OperatorName::ProperIncludedIn, OperatorName::ProperIn),
                };
                let operands = vec![left, right];
                let pointed = if includes {
                    to_point(phrase.right_bound)
                } else {
                    to_point(phrase.left_bound)
                };
                let checked = if pointed {
                    self.operator(point, operands, range)
                } else {
                    self.either(collection, point, operands, range)
                };
                return with_precision(checked, precision);
            }
            Relation::BeforeOrAfter {
                before,
                inclusive,
                offset: None,
            } => {
                let name = match (before, inclusive) {
                    (true, true) => OperatorName::SameOrBefore,
                    (false, true) => OperatorName::SameOrAfter,
                    (true, false) => OperatorName::Before,
                    (false, false) => OperatorName::After,
                };
                if *inclusive {
                    return self.promoted(name, left, right, precision, range);
                }
                name
            }
            Relation::BeforeOrAfter {
                before,
                inclusive,
                offset: Some(offset),
            } => {
                return self.offset_phrase(
                    [left, right],
                    (*before, *inclusive),
                    offset,
                    precision,
                    (node.right.range(), range),
                );
            }
            Relation::Within { proper, quantity } => {
                return self.within(left, right, *proper, quantity, range);
            }
            Relation::Meets(None) => OperatorName::Meets,
            Relation::Meets(Some(Side::Before)) => OperatorName::MeetsBefore,
            Relation::Meets(Some(Side::After)) => OperatorName::MeetsAfter,
            Relation::Overlaps(None) => OperatorName::Overlaps,
            Relation::Overlaps(Some(Side::Before)) => OperatorName::OverlapsBefore,
            Relation::Overlaps(Some(Side::After)) => OperatorName::OverlapsAfter,
            Relation::Starts => OperatorName::Starts,
            Relation::Ends => OperatorName::Ends,
        };
        let checked = self.operator(name, vec![left, right], range);
        with_precision(checked, precision)
    }

    #[cold]
    #[inline(never)]
    fn week_precision(&mut self, week: TextRange) -> (NodeKind, TypeId) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::TypeMismatch,
                week.in_source(self.source),
                "Date, DateTime, and Time values cannot be compared at week precision",
            )
            .with_note("week numbers vary, so the spec does not support comparing by weeks"),
        );
        (NodeKind::Error, TypeId::ERROR)
    }

    /// `Start` or `End` of `operand`, for a `starts`, `ends`, `start`, or `end` at `at`;
    /// `operand` itself for `occurs`. Its source is the keyword and the operand, so that its
    /// narrative chunk holds the operand's.
    fn bound_of(&mut self, operand: NodeId, bound: ast::PhraseBound, at: TextRange) -> NodeId {
        let name = match bound {
            ast::PhraseBound::Start => OperatorName::Start,
            ast::PhraseBound::End => OperatorName::End,
            ast::PhraseBound::Occurs => return operand,
        };
        let (kind, ty) = self.operator(name, vec![operand], at);
        let range = at.cover(self.nodes[operand.index()].range);
        self.push(kind, ty, range)
    }

    /// `name`, which is `SameOrBefore` or `SameOrAfter`, over `left` and `right`, with a point
    /// compared with an interval promoted to an interval (03-developersguide#promotion-and-
    /// demotion), as the translator spells it.
    fn promoted(
        &mut self,
        name: OperatorName,
        left: NodeId,
        right: NodeId,
        precision: Option<Precision>,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let mut operands = [left, right];
        let types = operands.map(|id| self.ty(id));
        let promotion = match self.promotion(name, types) {
            Ok(promotion) => promotion,
            Err(tied) => {
                self.report_ambiguous_operator(name, &types, &tied, range);
                return (NodeKind::Error, TypeId::ERROR);
            }
        };
        if let Some((position, conversion)) = promotion.point {
            let operand = &mut operands[position];
            // The point converts first, to the point type of the other operand.
            if let Some((conversion, point)) = conversion {
                *operand = self.convert(*operand, conversion, point);
            }
            match self.promote(*operand) {
                Some(promoted) => *operand = promoted,
                None => return (NodeKind::Error, TypeId::ERROR),
            }
        }
        let checked = self.operator(name, operands.to_vec(), range);
        with_precision(checked, precision)
    }

    /// How `name` takes operands of `types`. A declared conversion makes an operand an interval only
    /// when the comparison does not resolve otherwise, and then for as few operands as it can;
    /// the operand types of each way when several are equally good.
    fn promotion(
        &self,
        name: OperatorName,
        types: [TypeId; 2],
    ) -> Result<Promotion, Vec<Vec<TypeId>>> {
        let undeclared = self.env().undeclared();
        let intervals = types.map(|ty| self.converts_to_interval(undeclared, ty));
        let plain = self.promotion_of(undeclared, name, types, intervals);
        let env = self.env();
        if env.conversions.is_none()
            || types.contains(&TypeId::ERROR)
            || resolve::resolve(undeclared, name, &plain.types) != Outcome::NoMatch
        {
            return Ok(plain);
        }
        let declared = types.map(|ty| self.converts_to_interval(env, ty));
        let mut best: Vec<((u32, u32), Vec<TypeId>, Promotion)> = Vec::new();
        for chosen in [[false, false], [true, false], [false, true], [true, true]] {
            let is_new = |at: usize| !chosen[at] || declared[at] && !intervals[at];
            if !is_new(0) || !is_new(1) {
                continue;
            }
            let intervals = [0, 1].map(|at| intervals[at] || chosen[at]);
            let promotion = self.promotion_of(env, name, types, intervals);
            let Outcome::Resolved(resolution) = resolve::resolve(env, name, &promotion.types)
            else {
                continue;
            };
            let (score, precedence) = self.rank(&resolution);
            let rank = (score + promotion.cost, precedence);
            let lowest = best.first().map(|&(lowest, ..)| lowest);
            if lowest.is_some_and(|lowest| rank > lowest) {
                continue;
            }
            if lowest.is_some_and(|lowest| rank < lowest) {
                best.clear();
            }
            // Taking an operand as an interval changes nothing when the other is one too.
            if best
                .iter()
                .all(|(_, params, _)| *params != resolution.params)
            {
                best.push((rank, resolution.params, promotion));
            }
        }
        if best.len() > 1 {
            return Err(best.into_iter().map(|(_, params, _)| params).collect());
        }
        Ok(best.pop().map_or(plain, |(_, _, promotion)| promotion))
    }

    /// The promotion of the operand that is no interval when just the other one is.
    fn promotion_of(
        &self,
        env: Env<'_>,
        name: OperatorName,
        types: [TypeId; 2],
        intervals: [bool; 2],
    ) -> Promotion {
        let none = Promotion {
            point: None,
            types,
            cost: 0,
        };
        if intervals[0] == intervals[1] {
            return none;
        }
        let position = usize::from(intervals[0]);
        let (ty, interval) = (types[position], types[1 - position]);
        if matches!(ty, TypeId::ERROR | TypeId::ANY) {
            return none;
        }
        // A choice may have an interval among its alternatives, so it is a point only when the call
        // resolves no other way.
        let has_choice = types
            .iter()
            .any(|&ty| self.types.alternatives(ty).is_some());
        if has_choice
            && !types.contains(&TypeId::ERROR)
            && resolve::resolve(env, name, &types) != Outcome::NoMatch
        {
            return none;
        }
        let point = self.types.point(interval);
        let point = point.or_else(|| env.interval_target(interval));
        let converted = point.and_then(|point| {
            let (cost, conversion) = resolve::scored(env, ty, point)?;
            Some((cost, conversion, point))
        });
        let (cost, promoted) = match converted {
            None | Some((_, Conversion::None, _)) => (0, ty),
            Some((cost, _, point)) => (cost, point),
        };
        let mut types = types;
        types[position] = self.types.interval(promoted);
        Promotion {
            point: Some((
                position,
                converted.map(|(_, conversion, point)| (conversion, point)),
            )),
            types,
            cost,
        }
    }

    /// Whether `ty` is an interval type, or a type that converts to one in `env`, such as
    /// `FHIR.Period`.
    fn converts_to_interval(&self, env: Env<'_>, ty: TypeId) -> bool {
        self.types.point(ty).is_some() || env.interval_targets(ty).next().is_some()
    }

    /// Whether an offset phrase compares a value of type `ty` at one of its bounds, as an interval. A
    /// declared conversion makes it one only when a Quantity cannot be added to it as it is, so that a
    /// Date with a conversion to an interval is still a point.
    fn has_bounds(&self, ty: TypeId) -> bool {
        let env = self.env();
        self.converts_to_interval(env.undeclared(), ty)
            || env.conversions.is_some()
                && self.converts_to_interval(env, ty)
                && resolve::resolve(env, OperatorName::Subtract, &[ty, TypeId::QUANTITY])
                    == Outcome::NoMatch
    }

    /// `point` promoted to an interval: null when it is null, else the closed interval from it to
    /// itself. `None` once reported.
    fn promote(&mut self, point: NodeId) -> Option<NodeId> {
        let ty = self.ty(point);
        let interval = self.types.interval(ty);
        let range = self.nodes[point.index()].range;
        let low = self.duplicate(point)?;
        let high = self.duplicate(point)?;
        // The translator gives this `IsNull` no signature.
        let condition = NodeKind::Operator {
            name: OperatorName::IsNull,
            operands: vec![point],
            signature: Vec::new(),
            precision: None,
            modifier: None,
        };
        let condition = self.push_synthesized(condition, TypeId::BOOLEAN, range);
        let then = self.push_synthesized(NodeKind::Null, interval, range);
        let otherwise = NodeKind::Interval {
            low,
            low_closed: Closed::Fixed(true),
            high,
            high_closed: Closed::Fixed(true),
            implicit: true,
        };
        let otherwise = self.push_synthesized(otherwise, interval, range);
        let kind = NodeKind::If {
            condition,
            then,
            otherwise,
        };
        Some(self.push_conversion(kind, interval, point))
    }

    /// `<left> <offset> before|after <right>`. An interval operand compares at its end nearer the
    /// other operand: before, the left one's end and the right one's start. The right operand
    /// moves by the quantity, back for `before` and forward for `after`: exactly there is
    /// `SameAs`, `or more` is `SameOrBefore`/`SameOrAfter`, and `more than` is
    /// `Before`/`After`. `or less` and `less than` are `In` the interval between the right
    /// operand and where it moved to, closed at the moved end for `or less` and at the right
    /// operand for `on or`; when either is closed, the right operand must also not be null.
    #[inline(never)]
    fn offset_phrase(
        &mut self,
        [mut left, mut right]: [NodeId; 2],
        (before, inclusive): (bool, bool),
        offset: &ast::QuantityOffset,
        precision: Option<Precision>,
        (right_range, range): (TextRange, TextRange),
    ) -> (NodeKind, TypeId) {
        use ast::OffsetQualifier;
        let (near_left, near_right) = if before {
            (OperatorName::End, OperatorName::Start)
        } else {
            (OperatorName::Start, OperatorName::End)
        };
        for (operand, name) in [(&mut left, near_left), (&mut right, near_right)] {
            if self.has_bounds(self.ty(*operand)) {
                let at = self.nodes[operand.index()].range;
                let (kind, ty) = self.operator(name, vec![*operand], at);
                *operand = self.push_synthesized(kind, ty, at);
            }
        }
        let quantity = self.offset_quantity(&offset.quantity);
        let moved = if before {
            OperatorName::Subtract
        } else {
            OperatorName::Add
        };
        let qualifier = offset.qualifier.map(|(qualifier, _)| qualifier);
        let name = match (qualifier, before) {
            (None, _) => OperatorName::SameAs,
            (Some(OffsetQualifier::OrMore), true) => OperatorName::SameOrBefore,
            (Some(OffsetQualifier::OrMore), false) => OperatorName::SameOrAfter,
            (Some(OffsetQualifier::MoreThan), true) => OperatorName::Before,
            (Some(OffsetQualifier::MoreThan), false) => OperatorName::After,
            (Some(OffsetQualifier::OrLess | OffsetQualifier::LessThan), _) => {
                let closed_at_offset = qualifier == Some(OffsetQualifier::OrLess);
                let offset_range = offset.qualifier.map_or(offset.quantity.range, |(_, at)| {
                    offset.quantity.range.cover(at)
                });
                return self.offset_within(
                    [left, right, quantity],
                    (before, inclusive, closed_at_offset),
                    precision,
                    (right_range, offset_range),
                );
            }
        };
        let (kind, ty) = self.operator(moved, vec![right, quantity], right_range);
        let right = self.push_synthesized(kind, ty, right_range);
        let checked = self.operator(name, vec![left, right], range);
        with_precision(checked, precision)
    }

    /// `In` for `or less` and `less than`: see [`Self::offset_phrase`].
    fn offset_within(
        &mut self,
        [left, right, quantity]: [NodeId; 3],
        (before, inclusive, closed_at_offset): (bool, bool, bool),
        precision: Option<Precision>,
        (right_range, offset_range): (TextRange, TextRange),
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let Some(other) = self.duplicate(right) else {
            return error;
        };
        let checked_null = inclusive || closed_at_offset;
        let tested = if checked_null {
            let Some(tested) = self.duplicate(right) else {
                return error;
            };
            Some(tested)
        } else {
            None
        };
        let interval = if before {
            let (kind, ty) =
                self.operator(OperatorName::Subtract, vec![right, quantity], right_range);
            let low = self.push_synthesized(kind, ty, right_range);
            self.make_interval((low, closed_at_offset), (other, inclusive), offset_range)
        } else {
            let (kind, ty) = self.operator(OperatorName::Add, vec![other, quantity], right_range);
            let high = self.push_synthesized(kind, ty, right_range);
            self.make_interval((right, inclusive), (high, closed_at_offset), offset_range)
        };
        let within = self.operator(OperatorName::In, vec![left, interval], offset_range);
        let within = with_precision(within, precision);
        match tested {
            Some(tested) => self.and_not_null(within, tested, offset_range),
            None => within,
        }
    }

    /// `checked and not (tested is null)`, each part at `range`.
    fn and_not_null(
        &mut self,
        (kind, ty): (NodeKind, TypeId),
        tested: NodeId,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let checked = self.push_synthesized(kind, ty, range);
        let (kind, ty) = self.operator(OperatorName::IsNull, vec![tested], range);
        let null = self.push_synthesized(kind, ty, range);
        let (kind, ty) = self.operator(OperatorName::Not, vec![null], range);
        let not_null = self.push_synthesized(kind, ty, range);
        self.operator(OperatorName::And, vec![checked, not_null], range)
    }

    /// The quantity of an offset or a `within`, after its Literal Checks.
    fn offset_quantity(&mut self, quantity: &ast::QuantityLiteral) -> NodeId {
        let (kind, ty) = match self.quantity(quantity, quantity.range) {
            Some((value, unit)) => (NodeKind::Quantity { value, unit }, TypeId::QUANTITY),
            None => (NodeKind::Error, TypeId::ERROR),
        };
        self.push(kind, ty, quantity.range)
    }

    /// `<left> [properly] within <quantity> of <right>`: `In` the interval from the quantity
    /// before the right operand's start to the quantity after its end, closed unless `properly`.
    /// A point right operand is both ends, and without `properly` it must also not be null.
    #[inline(never)]
    fn within(
        &mut self,
        left: NodeId,
        right: NodeId,
        proper: bool,
        quantity: &ast::QuantityLiteral,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let at = quantity.range;
        let Some(other) = self.duplicate(right) else {
            return error;
        };
        let (low, high, tested) = if self.has_bounds(self.ty(right)) {
            let (kind, ty) = self.operator(OperatorName::Start, vec![right], at);
            let low = self.push_synthesized(kind, ty, at);
            let (kind, ty) = self.operator(OperatorName::End, vec![other], at);
            (low, self.push_synthesized(kind, ty, at), None)
        } else if proper {
            (right, other, None)
        } else {
            let Some(tested) = self.duplicate(right) else {
                return error;
            };
            (right, other, Some(tested))
        };
        let before = self.offset_quantity(quantity);
        let (kind, ty) = self.operator(OperatorName::Subtract, vec![low, before], at);
        let low = self.push_synthesized(kind, ty, at);
        // The quantity is written once, so its second use is a copy.
        let after = self.offset_quantity(quantity);
        self.nodes[after.index()].origin = Origin::Synthesized;
        let (kind, ty) = self.operator(OperatorName::Add, vec![high, after], at);
        let high = self.push_synthesized(kind, ty, at);
        let interval = self.make_interval((low, !proper), (high, !proper), at);
        match tested {
            Some(tested) => {
                let within = self.operator(OperatorName::In, vec![left, interval], range);
                self.and_not_null(within, tested, at)
            }
            None => self.operator(OperatorName::In, vec![left, interval], range),
        }
    }

    /// An interval a phrase builds from `low` and `high`, each with whether it is closed, at
    /// `range`, whose point type is the bounds' common type.
    fn make_interval(
        &mut self,
        (low, low_closed): (NodeId, bool),
        (high, high_closed): (NodeId, bool),
        range: TextRange,
    ) -> NodeId {
        let (kind, ty) = self.interval_of([low, high], [low_closed, high_closed], false, range);
        self.push_synthesized(kind, ty, range)
    }

    /// `Interval[low, high]`, with the bounds converted to their common type (ADR 0008); bounds
    /// without one are an error.
    fn interval_of(
        &mut self,
        bounds: [NodeId; 2],
        [low_closed, high_closed]: [bool; 2],
        implicit: bool,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let types = bounds.map(|id| self.ty(id));
        let Some((converted, point)) = self.unify(bounds.to_vec(), false, Phase::Declared) else {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::TypeMismatch,
                    range.in_source(self.source),
                    format!(
                        "the bounds of the interval, {} and {}, have no common type",
                        self.display(types[0]),
                        self.display(types[1])
                    ),
                )
                .with_note("both bounds of an interval must have the same point type"),
            );
            return (NodeKind::Error, TypeId::ERROR);
        };
        let &[low, high] = converted.as_slice() else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        if point == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        (
            NodeKind::Interval {
                low,
                low_closed: Closed::Fixed(low_closed),
                high,
                high_closed: Closed::Fixed(high_closed),
                implicit,
            },
            self.types.interval(point),
        )
    }

    /// `duration in <precisions> of X`: `DurationBetween` the start and the end of `X`, with a
    /// copy of `X`'s tree in each, as the translator spells it; likewise for `difference`.
    #[inline(never)]
    fn duration_of(&mut self, node: &ast::DurationOf, range: TextRange) -> (NodeKind, TypeId) {
        let operand = self.expression(&node.operand);
        if self.ty(operand) == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        let Some(copy) = self.duplicate(operand) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        let (kind, ty) = self.operator(OperatorName::Start, vec![operand], range);
        let start = self.push_synthesized(kind, ty, range);
        let (kind, ty) = self.operator(OperatorName::End, vec![copy], range);
        let end = self.push_synthesized(kind, ty, range);
        let name = if node.difference {
            OperatorName::DifferenceBetween
        } else {
            OperatorName::DurationBetween
        };
        let checked = self.operator(name, vec![start, end], range);
        with_precision(checked, Some(node.precision))
    }

    /// An interval selector, `Interval[low, high]`.
    #[inline(never)]
    fn interval_selector(&mut self, node: &ast::IntervalSelector) -> (NodeKind, TypeId) {
        let low = self.expression(&node.low);
        let high = self.expression(&node.high);
        self.interval_of(
            [low, high],
            [node.low_closed, node.high_closed],
            false,
            node.range,
        )
    }

    /// `expand` or `collapse` of a source, `per` a quantity, as the translator spells them:
    /// without `per`, a null Quantity; `per <precision>`, `1.0` of that precision; and `per` a
    /// number literal, that many of unit `1`.
    #[inline(never)]
    fn set_aggregate(&mut self, node: &ast::SetAggregate, range: TextRange) -> (NodeKind, TypeId) {
        let source = self.expression(&node.source);
        let per = match &node.per {
            None => self.push_synthesized(NodeKind::Null, TypeId::QUANTITY, range),
            Some(ast::Per::Precision(precision, at)) => {
                let unit = format!("{precision:?}").to_lowercase();
                let kind = NodeKind::Quantity {
                    value: "1.0".to_owned(),
                    unit,
                };
                self.push(kind, TypeId::QUANTITY, *at)
            }
            Some(ast::Per::Expr(per)) => match per {
                Expr::Literal(ast::Literal {
                    kind: LiteralKind::Integer(digits) | LiteralKind::Decimal(digits),
                    range,
                }) => {
                    self.check_decimal(digits, *range);
                    let kind = NodeKind::Quantity {
                        value: digits.clone(),
                        unit: "1".to_owned(),
                    };
                    self.push(kind, TypeId::QUANTITY, *range)
                }
                per => self.expression(per),
            },
        };
        let name = if node.collapse {
            OperatorName::Collapse
        } else {
            OperatorName::Expand
        };
        self.operator(name, vec![source, per], range)
    }

    /// `operand`, an interval, converted point by point to the interval type `to`, as the
    /// translator spells it: a selector, also under an `As`, is rebuilt with each bound
    /// converted; any other interval becomes a selector over its `low`, `lowClosed`, `high`, and
    /// `highClosed` properties, with `low` and `high` converted.
    fn convert_interval(&mut self, operand: NodeId, to: TypeId) -> NodeId {
        let from = self.types.point(self.ty(operand));
        let (Some(from), Some(point)) = (from, self.types.point(to)) else {
            return operand;
        };
        let Some(conversion) = resolve::implicit(self.env(), from, point) else {
            return operand;
        };
        let range = self.nodes[operand.index()].range;
        let selector = match &self.nodes[operand.index()].kind {
            NodeKind::Interval { .. } => Some(operand),
            NodeKind::Convert {
                conversion: ConvertKind::As,
                operand: inner,
                ..
            } if matches!(self.nodes[inner.index()].kind, NodeKind::Interval { .. }) => {
                Some(*inner)
            }
            _ => None,
        };
        // A rebuilt selector takes the selector's place; any other interval is converted.
        let origin = match selector {
            Some(selector) => self.nodes[selector.index()].origin,
            None => Origin::Conversion(operand),
        };
        let (low, low_closed, high, high_closed) = if let Some(selector) = selector {
            let NodeKind::Interval {
                low,
                low_closed,
                high,
                high_closed,
                ..
            } = std::mem::replace(&mut self.nodes[selector.index()].kind, NodeKind::Moved)
            else {
                return operand;
            };
            self.nodes[operand.index()].kind = NodeKind::Moved;
            (low, low_closed, high, high_closed)
        } else {
            let mut sources = vec![operand];
            for _ in 0..3 {
                match self.duplicate(operand) {
                    Some(copy) => sources.push(copy),
                    None => return self.push(NodeKind::Error, TypeId::ERROR, range),
                }
            }
            let property = |checker: &mut Self, source: NodeId, path, ty| {
                checker.push_synthesized(NodeKind::Property { source, path }, ty, range)
            };
            let low = property(self, sources[0], "low", from);
            let low_closed = property(self, sources[1], "lowClosed", TypeId::BOOLEAN);
            let high = property(self, sources[2], "high", from);
            let high_closed = property(self, sources[3], "highClosed", TypeId::BOOLEAN);
            (
                low,
                Closed::Expr(low_closed),
                high,
                Closed::Expr(high_closed),
            )
        };
        let low = self.convert(low, conversion, point);
        let high = self.convert(high, conversion, point);
        let kind = NodeKind::Interval {
            low,
            low_closed,
            high,
            high_closed,
            implicit: true,
        };
        self.push_from(kind, to, range, origin)
    }
    /// `operand[index]`: `Indexer`.
    fn index(&mut self, node: &ast::Indexed, range: TextRange) -> (NodeKind, TypeId) {
        let operand = self.expression(&node.operand);
        let index = self.expression(&node.index);
        self.operator(OperatorName::Indexer, vec![operand, index], range)
    }

    /// `is [not] null|true|false`.
    #[inline(never)]
    fn test(&mut self, test: &ast::Test, range: TextRange) -> (NodeKind, TypeId) {
        let operand = self.expression(&test.operand);
        let name = match test.kind {
            TestKind::Null => OperatorName::IsNull,
            TestKind::True => OperatorName::IsTrue,
            TestKind::False => OperatorName::IsFalse,
        };
        let tested = self.operator(name, vec![operand], range);
        self.negated(tested, test.negated, range)
    }

    /// `x [properly] between low and high`: `x >= low and x <= high`, or with `>` and `<`.
    /// Each comparison resolves on its own, so each copy of `x` gets its own conversions.
    fn between(&mut self, node: &ast::Between, range: TextRange) -> (NodeKind, TypeId) {
        let (lower, upper) = if node.proper {
            (OperatorName::Greater, OperatorName::Less)
        } else {
            (OperatorName::GreaterOrEqual, OperatorName::LessOrEqual)
        };
        let start = self.nodes.len();
        let operand = self.expression(&node.operand);
        let end = self.nodes.len();
        let low = self.expression(&node.low);
        let high = self.expression(&node.high);
        if self.ty(operand) == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        if end - start > MAX_COPIED_NODES {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::ExpressionTooLarge,
                    node.operand.range().in_source(self.source),
                    "the operand of `between` is too large to copy into both comparisons",
                )
                .with_note("move the operand into its own definition and refer to it"),
            );
            return (NodeKind::Error, TypeId::ERROR);
        }
        let copy = self.copy_subtree(start, operand);
        let (kind, ty) = self.operator(lower, vec![operand, low], range);
        let lower = self.push_synthesized(kind, ty, range);
        let (kind, ty) = self.operator(upper, vec![copy, high], range);
        let upper = self.push_synthesized(kind, ty, range);
        self.operator(OperatorName::And, vec![lower, upper], range)
    }

    /// Appends a copy of the subtree rooted at `root`, whose nodes are exactly those from
    /// `start` up to and including `root`, and returns the copy's root.
    fn copy_subtree(&mut self, start: usize, root: NodeId) -> NodeId {
        let end = root.index() + 1;
        let offset = u32::try_from(self.nodes.len() - start).unwrap_or(u32::MAX);
        let shift = |id: NodeId| NodeId(id.0 + offset);
        for index in start..end {
            let node = self.nodes[index].clone();
            self.nodes.push(Node {
                kind: node.kind.remap(shift),
                origin: Origin::Synthesized,
                ..node
            });
        }
        shift(root)
    }

    /// Appends a copy of the subtree rooted at `root`, wherever its nodes are in the arena, and
    /// returns the copy's root; `None` once reported, when the subtree is too large to copy.
    fn duplicate(&mut self, root: NodeId) -> Option<NodeId> {
        let mut members = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            members.push(id.index());
            stack.extend(self.nodes[id.index()].kind.children());
        }
        members.sort_unstable();
        members.dedup();
        if members.len() > MAX_COPIED_NODES {
            let range = self.nodes[root.index()].range;
            self.diagnostics.push(
                Diagnostic::error(
                    Code::ExpressionTooLarge,
                    range.in_source(self.source),
                    "this operand is too large to copy into each place that uses it",
                )
                .with_note("move the operand into its own definition and refer to it"),
            );
            return None;
        }
        let mut copies: HashMap<usize, NodeId> = HashMap::with_capacity(members.len());
        for index in members {
            let Node {
                kind, ty, range, ..
            } = self.nodes[index].clone();
            let kind = kind.remap(|id| copies.get(&id.index()).copied().unwrap_or(id));
            let copy = self.push_synthesized(kind, ty, range);
            copies.insert(index, copy);
        }
        copies.get(&root.index()).copied()
    }

    /// `checked` wrapped in `Not` when `negated`, as `!=`, `!~`, and `is not` are spelled.
    fn negated(
        &mut self,
        checked: (NodeKind, TypeId),
        negated: bool,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        if !negated || checked.1 == TypeId::ERROR {
            return checked;
        }
        let (kind, ty) = checked;
        let inner = self.push_synthesized(kind, ty, range);
        self.operator(OperatorName::Not, vec![inner], range)
    }

    /// A literal, after its Literal Check (ADR 0011). An Integer literal must be in the 32-bit
    /// range and a Long literal in the 64-bit range; each reaches one further, to 2^31 or 2^63,
    /// when the literal is `negated`. A Decimal beyond the required precision and scale gets a
    /// warning.
    fn literal(&mut self, literal: &ast::Literal, negated: bool) -> (NodeKind, TypeId) {
        match &literal.kind {
            LiteralKind::Null => (NodeKind::Null, TypeId::ANY),
            LiteralKind::Boolean(value) => (NodeKind::Literal(value.to_string()), TypeId::BOOLEAN),
            LiteralKind::Integer(digits) => {
                self.whole_literal(digits, literal.range, negated, TypeId::INTEGER)
            }
            LiteralKind::Long(digits) => {
                self.whole_literal(digits, literal.range, negated, TypeId::LONG)
            }
            LiteralKind::Decimal(digits) => {
                self.check_decimal(digits, literal.range);
                (NodeKind::Literal(digits.clone()), TypeId::DECIMAL)
            }
            LiteralKind::String(value) => (NodeKind::Literal(value.clone()), TypeId::STRING),
            LiteralKind::Temporal(temporal) => self.temporal(temporal),
            LiteralKind::Quantity(quantity) => match self.quantity(quantity, literal.range) {
                Some((value, unit)) => (NodeKind::Quantity { value, unit }, TypeId::QUANTITY),
                None => (NodeKind::Error, TypeId::ERROR),
            },
            LiteralKind::Ratio(terms) => self.ratio(terms, literal.range),
        }
    }

    /// A Ratio literal at `range`, after the Literal Checks of its terms.
    #[inline(never)]
    fn ratio(&mut self, terms: &[ast::QuantityLiteral; 2], range: TextRange) -> (NodeKind, TypeId) {
        let mut term = |term: &ast::QuantityLiteral| {
            let (value, unit) = self.quantity(term, range)?;
            Some(RatioTerm {
                value,
                unit,
                range: term.range,
            })
        };
        let [numerator, denominator] = terms;
        match (term(numerator), term(denominator)) {
            (Some(numerator), Some(denominator)) => (
                NodeKind::Ratio(Box::new([numerator, denominator])),
                TypeId::RATIO,
            ),
            _ => (NodeKind::Error, TypeId::ERROR),
        }
    }

    /// The value and unit of a Quantity literal, or of a Ratio term, which defaults to the unit
    /// `1`, after their Literal Checks (ADR 0011): the value is a Decimal, and the unit is a
    /// calendar-duration keyword or valid UCUM. An arbitrary unit gets a warning on `literal`.
    /// `None` once reported.
    fn quantity(
        &mut self,
        quantity: &ast::QuantityLiteral,
        literal: TextRange,
    ) -> Option<(String, String)> {
        self.check_decimal(&quantity.value, quantity.value_range);
        let Some(unit) = &quantity.unit else {
            return Some((quantity.value.clone(), "1".to_owned()));
        };
        let text = &unit.text.value;
        if !unit.keyword && calendar_ucum(text).is_none() {
            match crate::unit::check(text) {
                Err(error) => {
                    self.report_invalid_unit(unit, &error);
                    return None;
                }
                Ok(info) if info.arbitrary => self.diagnostics.push(
                    Diagnostic::warning(
                        Code::UnitArbitrary,
                        literal.in_source(self.source),
                        format!("`{text}` is a UCUM arbitrary unit"),
                    )
                    .with_note(
                        "an arbitrary unit is defined by its measurement procedure, so its \
                         quantities compare only with others measured the same way",
                    ),
                ),
                Ok(_) => {}
            }
        }
        Some((quantity.value.clone(), text.clone()))
    }

    #[cold]
    #[inline(never)]
    fn report_invalid_unit(&mut self, unit: &ast::Unit, error: &crate::unit::UnitError) {
        let mut diagnostic = Diagnostic::error(
            Code::UnitInvalid,
            unit.text.range.in_source(self.source),
            format!("`{}` is not a valid UCUM unit: {error}", unit.text.value),
        );
        if unit.text.value.trim() != unit.text.value {
            diagnostic = diagnostic.with_note("UCUM units cannot have surrounding spaces");
        } else if let Some(keyword) = CALENDAR_UNITS
            .iter()
            .find(|(keyword, _)| keyword.eq_ignore_ascii_case(&unit.text.value))
        {
            diagnostic = diagnostic.with_note(format!(
                "calendar-duration keywords are case-sensitive; did you mean `{}`?",
                keyword.0
            ));
        }
        self.diagnostics.push(diagnostic);
    }

    /// An Integer or Long literal, `digits` as written, if its type can hold it.
    fn whole_literal(
        &mut self,
        digits: &str,
        range: TextRange,
        negated: bool,
        ty: TypeId,
    ) -> (NodeKind, TypeId) {
        let (bits, name, bounds) = if ty == TypeId::LONG {
            (
                63,
                "Long",
                "a Long is from -9223372036854775808 to 9223372036854775807",
            )
        } else {
            (
                31,
                "Integer",
                "an Integer is from -2147483648 to 2147483647",
            )
        };
        let limit: u128 = if negated { 1 << bits } else { (1 << bits) - 1 };
        if digits.parse::<u128>().is_ok_and(|value| value <= limit) {
            return (NodeKind::Literal(digits.to_owned()), ty);
        }
        let shown = if negated {
            format!("-{digits}")
        } else {
            digits.to_owned()
        };
        let suffix = if ty == TypeId::LONG { "L" } else { "" };
        self.diagnostics.push(
            Diagnostic::error(
                Code::LiteralOutOfRange,
                range.in_source(self.source),
                format!("`{shown}{suffix}` is outside the {name} range"),
            )
            .with_note(bounds),
        );
        (NodeKind::Error, TypeId::ERROR)
    }

    /// Warns on a Decimal literal, `digits` as written, with more than 28 significant digits or
    /// more than 8 after the point: the spec requires that much, and "may support more precise
    /// values" (03-developersguide#system-defined-types), so it compiles unchanged.
    fn check_decimal(&mut self, digits: &str, range: TextRange) {
        let (integer, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let integer = integer.trim_start_matches('0');
        let precision = integer.len() + fraction.len();
        if precision <= 28 && fraction.len() <= 8 {
            return;
        }
        let what = if fraction.len() > 8 {
            format!("{} digits after the point", fraction.len())
        } else {
            format!("{precision} digits of precision")
        };
        self.diagnostics.push(
            Diagnostic::warning(
                Code::LiteralBeyondRequiredRange,
                range.in_source(self.source),
                format!("`{digits}` has {what}, more than every engine must support"),
            )
            .with_note(
                "a Decimal is only required to hold 28 digits of precision, 8 of them after the \
                 point",
            ),
        );
    }

    /// A Date, `DateTime`, or Time literal, after its Literal Checks (ADR 0011). A component the
    /// calendar or clock lacks, such as month `00`, February 30, hour `24`, or second `60`, is an
    /// error, and so is an offset outside -13:00..+14:00 or with more than 59 minutes. Year
    /// `0000` is beyond the required range and compiles with a warning. More than three
    /// fractional-second digits are cut to milliseconds, as the translator does, with a warning.
    fn temporal(&mut self, literal: &ast::TemporalLiteral) -> (NodeKind, TypeId) {
        let (names, ty): (&[&str], _) = match literal.kind {
            TemporalKind::Date => (&["year", "month", "day"], TypeId::DATE),
            TemporalKind::DateTime => (
                &["year", "month", "day", "hour", "minute", "second"],
                TypeId::DATE_TIME,
            ),
            TemporalKind::Time => (&["hour", "minute", "second"], TypeId::TIME),
        };
        let mut valid = true;
        let mut components = Vec::with_capacity(literal.components.len() + 1);
        let mut year = 0;
        let mut month = None;
        for (digits, &name) in literal.components.iter().zip(names) {
            // The lexer matched two or four digits.
            let value: u32 = digits.text.parse().unwrap_or(u32::MAX);
            let max = match name {
                "year" => {
                    year = value;
                    if value == 0 {
                        self.warn_year_zero(digits);
                    }
                    9999
                }
                "month" => 12,
                "day" => month.map_or(31, |month| days_in_month(year, month)),
                "hour" => 23,
                _ => 59,
            };
            let min = u32::from(matches!(name, "month" | "day"));
            if value < min || value > max {
                valid = false;
                self.report_component(digits, name, literal.kind, min, max);
            }
            if name == "month" {
                month = (min..=max).contains(&value).then_some(value);
            }
            components.push(value.to_string());
        }
        if let Some(fraction) = &literal.fraction {
            if fraction.text.len() > 3 {
                self.warn_truncated(fraction);
            }
            let digits: String = fraction.text.chars().chain("000".chars()).take(3).collect();
            components.push(digits.parse::<u32>().unwrap_or_default().to_string());
        }
        let offset = match &literal.offset {
            None => None,
            Some(Offset::Utc) => Some("0".to_owned()),
            Some(Offset::Hours {
                negative,
                hours,
                minutes,
                range,
            }) => self.offset(*negative, hours, minutes, *range),
        };
        if !valid || literal.offset.is_some() && offset.is_none() {
            return (NodeKind::Error, TypeId::ERROR);
        }
        (
            NodeKind::Temporal {
                kind: literal.kind,
                components,
                offset,
            },
            ty,
        )
    }

    /// A `DateTime` literal's offset in hours, as the translator writes it: the shortest Decimal
    /// that round-trips the double nearest `hours + minutes / 60`. `None` once reported.
    fn offset(
        &mut self,
        negative: bool,
        hours: &Digits,
        minutes: &Digits,
        range: TextRange,
    ) -> Option<String> {
        let whole: u32 = hours.text.parse().unwrap_or(u32::MAX);
        let part: u32 = minutes.text.parse().unwrap_or(u32::MAX);
        if part > 59 {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::LiteralOutOfRange,
                    minutes.range.in_source(self.source),
                    format!("`{}` is not a valid number of offset minutes", minutes.text),
                )
                .with_note("offset minutes are from 00 to 59"),
            );
            return None;
        }
        let total = whole * 60 + part;
        if total > if negative { 13 * 60 } else { 14 * 60 } {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::LiteralOutOfRange,
                    range.in_source(self.source),
                    format!(
                        "`{}{}:{}` is outside the range of timezone offsets",
                        if negative { "-" } else { "+" },
                        hours.text,
                        minutes.text
                    ),
                )
                .with_note("a timezone offset is from -13:00 to +14:00"),
            );
            return None;
        }
        if total == 0 {
            return Some("0".to_owned());
        }
        let value = f64::from(whole) + f64::from(part) / 60.0;
        Some(format!("{}", if negative { -value } else { value }))
    }

    #[cold]
    #[inline(never)]
    fn report_component(
        &mut self,
        digits: &Digits,
        name: &str,
        kind: TemporalKind,
        min: u32,
        max: u32,
    ) {
        let what = match kind {
            TemporalKind::Date => "a Date",
            TemporalKind::DateTime => "a DateTime",
            TemporalKind::Time => "a Time",
        };
        let note = if name == "day" {
            format!("this month has days 01 to {max:02}")
        } else {
            format!("{name}s are from {min:02} to {max:02}")
        };
        let mut diagnostic = Diagnostic::error(
            Code::LiteralOutOfRange,
            digits.range.in_source(self.source),
            format!("`{}` is not a valid {name} in {what} literal", digits.text),
        )
        .with_note(note);
        if name == "hour" && digits.text == "24" {
            diagnostic =
                diagnostic.with_note("midnight at the end of a day is `00` of the next day");
        }
        self.diagnostics.push(diagnostic);
    }

    #[cold]
    #[inline(never)]
    fn warn_year_zero(&mut self, digits: &Digits) {
        self.diagnostics.push(
            Diagnostic::warning(
                Code::LiteralBeyondRequiredRange,
                digits.range.in_source(self.source),
                "year `0000` is before 0001, the earliest year every engine must support",
            )
            .with_note("Date and DateTime values are only required to range from 0001 to 9999"),
        );
    }

    #[cold]
    #[inline(never)]
    fn warn_truncated(&mut self, fraction: &Digits) {
        self.diagnostics.push(
            Diagnostic::warning(
                Code::LiteralPrecisionTruncated,
                fraction.range.in_source(self.source),
                format!(
                    "`.{}` has {} fractional-second digits; only milliseconds are kept",
                    fraction.text,
                    fraction.text.len()
                ),
            )
            .with_note(format!(
                "the literal compiles as `.{}`, its first three digits",
                &fraction.text[..3]
            )),
        );
    }

    /// `minimum <type>` or `maximum <type>`, defined for the ordered types with a finite range.
    fn extent(&mut self, node: &ast::TypeExtent) -> (NodeKind, TypeId) {
        let keyword = if node.maximum { "maximum" } else { "minimum" };
        let name = &node.type_name;
        let Some(ty) = self.named_type(name) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        if !EXTENT_TYPES.contains(&ty) {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::TypeMismatch,
                    name.range.in_source(self.source),
                    format!("`{keyword}` is not defined for {}", self.display(ty)),
                )
                .with_note(
                    "it is defined for Integer, Long, Decimal, Quantity, Date, DateTime, and Time",
                ),
            );
            return (NodeKind::Error, TypeId::ERROR);
        }
        (
            NodeKind::Extent {
                maximum: node.maximum,
            },
            ty,
        )
    }

    /// The type `name` names; `None` once reported, or when its model failed to load.
    ///
    /// The first qualifier names a declared model, or System, and the rest is the type's own
    /// name, which may have dots (`FHIR.Account.Coverage`). An unqualified name is looked up in
    /// every declared model, and then in System, which makes a name ambiguous only when a `using`
    /// declares it too (ADR 0008). The types the Library declares itself, and those that each
    /// included Library declares, are the types of one more model each, which goes by the Library's
    /// name or local name ([`declared`]).
    fn named_type(&mut self, name: &ast::QualifiedName) -> Option<TypeId> {
        let own = name.name.value.as_str();
        let own_types = self.own_types(name)?;
        let mut included = self.included_types(name);
        // Under 1.5 a type declaration only fails, and hides nothing that 1.5 finds.
        if included.failed && self.version >= LanguageVersion::V2_0 {
            return None;
        }
        let (candidates, what) = match name.qualifiers.as_slice() {
            [] => {
                let mut candidates = own_types;
                candidates.extend(self.types_in_effect(None, own));
                candidates.append(&mut included.types);
                if candidates.is_empty() {
                    candidates.extend(SYSTEM.type_named(own));
                }
                (candidates, own.to_owned())
            }
            [model, ..] => {
                let own = name.dotted_after(1);
                let mut candidates = own_types;
                candidates.extend(if model.value == "System" {
                    SYSTEM.type_named(&own).into_iter().collect()
                } else if self
                    .models_in_effect()
                    .any(|(u, _)| u.local_name().value == model.value)
                {
                    self.types_in_effect(Some(&model.value), &own)
                } else if self.version >= LanguageVersion::V2_0
                    && matches!(self.bound.lookup(&model.value), Some(Binding::Library(_)))
                {
                    std::mem::take(&mut included.types)
                } else if !candidates.is_empty() || self.is_own_qualifier(name) {
                    Vec::new()
                } else if included.failed {
                    return None;
                } else {
                    self.diagnostics.push(
                        Diagnostic::error(
                            Code::UnresolvedName,
                            model.range.in_source(self.source),
                            format!("no model named `{}` is declared", model.value),
                        )
                        .with_note(format!("declare it with `using {}`", model.value)),
                    );
                    return None;
                });
                (candidates, format!("{}.{own}", model.value))
            }
        };
        match candidates.as_slice() {
            &[ty] => return Some(ty),
            // The type may be in a model that failed to load.
            [] if self.failed_using(name.qualifiers.first()) || included.failed => {}
            [] if let Some(library) = &included.private => self.report_private(library, &name.name),
            [] if included.unknown && self.version >= LanguageVersion::V2_0 => {}
            [] => self.diagnostics.push(Diagnostic::error(
                Code::UnresolvedName,
                name.range.in_source(self.source),
                format!("no type named `{what}` is declared"),
            )),
            _ => {
                let mut diagnostic = Diagnostic::error(
                    Code::AmbiguousTypeName,
                    name.range.in_source(self.source),
                    format!("the type name `{what}` is ambiguous"),
                );
                for &ty in &candidates {
                    diagnostic =
                        diagnostic.with_note(format!("it may be `{}`", self.qualified_display(ty)));
                }
                self.diagnostics.push(diagnostic);
            }
        }
        None
    }

    /// Each `using` in effect, with what it loaded.
    fn models_in_effect(&self) -> impl Iterator<Item = (&ast::Using, &Loaded)> {
        let bound = self.bound;
        self.library
            .usings
            .iter()
            .zip(self.usings)
            .enumerate()
            .filter(move |&(index, _)| bound.in_effect(index))
            .map(|(_, pair)| pair)
    }

    /// The types called `name` in the declared models, or in the one whose local name is `model`.
    fn types_in_effect(&self, model: Option<&str>, name: &str) -> Vec<TypeId> {
        let mut found: Vec<TypeId> = Vec::new();
        for (using, loaded) in self.models_in_effect() {
            if model.is_some_and(|model| model != using.local_name().value) {
                continue;
            }
            let types = match loaded {
                Loaded::System => SYSTEM.type_named(name).into_iter().collect(),
                Loaded::Model(model) => model.lookup(name),
                Loaded::Failed => Vec::new(),
            };
            for ty in types {
                if !found.contains(&ty) {
                    found.push(ty);
                }
            }
        }
        found
    }

    /// Whether a `using`, of the model whose local name is `model` if one is given, failed.
    fn failed_using(&self, model: Option<&ast::Text>) -> bool {
        self.models_in_effect().any(|(using, loaded)| {
            matches!(loaded, Loaded::Failed)
                && model.is_none_or(|model| model.value == using.local_name().value)
        })
    }

    fn unsupported(&mut self, range: TextRange, what: &str) -> (NodeKind, TypeId) {
        self.diagnostics.push(Diagnostic::error(
            Code::Unsupported,
            range.in_source(self.source),
            format!("Elmforge cannot compile {what} yet"),
        ));
        (NodeKind::Error, TypeId::ERROR)
    }

    fn display(&self, ty: TypeId) -> String {
        self.types.display(&SYSTEM, ty)
    }

    /// A call by name: to the Library's own overloads first, then to System (ADR 0008). A
    /// local overload that wins over a cheaper System match keeps the call, with a warning. In the
    /// argument of a `FHIRPath` iteration method, a method or a fluent function that takes `$this`
    /// comes before both.
    fn call(&mut self, call: &ast::Call) -> (NodeKind, TypeId) {
        if let Some(item) = self.implicit_this() {
            return self.call_of_this(item, call);
        }
        let Some(args) = self.arguments(&call.args) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        let name = &call.name;
        let local = self.bound.functions(&name.value);
        if (!local.is_empty() || self.bound.has_failed_function(&name.value))
            && let Some(resolved) = self.user_call(local, args.clone(), name, (false, None))
        {
            return resolved;
        }
        self.system_call(args, call)
    }

    /// Whether [`Self::system_call`] comes before a user-defined function that needs a declared
    /// conversion, as it takes `args` without one.
    #[inline(never)]
    fn system_takes(&self, name: &ast::Text, args: &[NodeId]) -> bool {
        if self.conversions.is_empty() {
            return false;
        }
        let env = self.env().undeclared();
        let types: Vec<TypeId> = args.iter().map(|&id| self.ty(id)).collect();
        if let Some(age) = context::AgeFunction::named(&name.value) {
            let signatures = age.signatures();
            let overloads: Vec<&[TypeId]> = signatures.iter().map(Vec::as_slice).collect();
            return resolve::resolve_signatures(env, &overloads, &types) != Choice::NoMatch;
        }
        called_operator(&name.value)
            .is_some_and(|operator| resolve::resolve(env, operator, &types) != Outcome::NoMatch)
    }

    /// Whether some of the Library's own overloads take `args` without any declared conversion, when
    /// there are any.
    #[inline(never)]
    fn local_takes(&self, local: &[usize], args: &[NodeId]) -> bool {
        if self.conversions.is_empty() {
            return false;
        }
        let types: Vec<TypeId> = args.iter().map(|&id| self.ty(id)).collect();
        let headers = local.iter().filter_map(|&at| self.headers[at].as_ref());
        let overloads: Vec<&[TypeId]> = headers.map(|header| header.params.as_slice()).collect();
        resolve::resolve_signatures(self.env().undeclared(), &overloads, &types) != Choice::NoMatch
    }

    /// Checks each argument; `None` when one failed.
    #[inline(never)]
    fn arguments<'e>(&mut self, args: impl IntoIterator<Item = &'e Expr>) -> Option<Vec<NodeId>> {
        let args: Vec<NodeId> = args.into_iter().map(|arg| self.expression(arg)).collect();
        (!args.iter().any(|&arg| self.ty(arg) == TypeId::ERROR)).then_some(args)
    }

    /// A call that no local overload took, resolved against System.
    #[inline(never)]
    fn system_call(&mut self, args: Vec<NodeId>, call: &ast::Call) -> (NodeKind, TypeId) {
        let name = &call.name;
        let local = self.bound.functions(&name.value);
        if let Some(age) = context::AgeFunction::named(&name.value) {
            return self.age(age, args, call);
        }
        let operator = called_operator(&name.value);
        let failed = self.bound.has_failed_function(&name.value);
        if let Some(operator) = operator
            && self.should_try_system(operator, &args, !local.is_empty() || failed)
        {
            return self.operator(operator, args, call.range);
        }
        if !failed {
            if local.is_empty() {
                self.report_no_function(name, "function");
            } else {
                self.report_no_overload(local, &args, name);
            }
        }
        (NodeKind::Error, TypeId::ERROR)
    }

    /// After local resolution fails, preserve the local Diagnostic if all System overloads
    /// are hidden, unless a later version would accept this call (ADR 0010).
    fn should_try_system(&self, operator: OperatorName, args: &[NodeId], shadowing: bool) -> bool {
        if !shadowing || SYSTEM.overloads_in(operator, self.version).next().is_some() {
            return true;
        }
        let types: Vec<_> = args.iter().map(|&id| self.ty(id)).collect();
        !types.contains(&TypeId::ERROR)
            && resolve::resolves_in_later_version(self.env(), operator, &types).is_some()
    }

    #[cold]
    #[inline(never)]
    fn report_no_function(&mut self, name: &ast::Text, what: &str) {
        self.diagnostics.push(Diagnostic::error(
            Code::UnresolvedName,
            name.range.in_source(self.source),
            format!("no {what} named `{}` is declared", name.value),
        ));
    }

    /// `<receiver>.<name>(<args>)`: a fluent function call with the receiver as its first
    /// argument. `FHIRPath` method names come first, as the translator has it ([`method`]).
    /// Without arguments it is an element access.
    fn member(&mut self, member: &ast::Member) -> (NodeKind, TypeId) {
        if let Expr::Name(receiver) = &member.receiver
            && !self.has_local(&receiver.value)
            && !self.operands.iter().any(|(n, _)| *n == receiver.value)
            && let Some(Binding::Library(_)) = self.bound.lookup(&receiver.value)
        {
            return self.qualified(receiver, member);
        }
        let Some(args) = &member.args else {
            return self.element_access(member);
        };
        let name = &member.name;
        if self.is_method(&name.value) {
            let receiver = self.expression(&member.receiver);
            return self.method(receiver, name, args, member.range);
        }
        let gated = self.is_gated_method(&name.value, args.len());
        if gated && !self.has_method_candidate(&name.value) {
            let receiver = self.expression(&member.receiver);
            if self.ty(receiver) == TypeId::ERROR {
                return (NodeKind::Error, TypeId::ERROR);
            }
            return self.method_version_error(name, member.range);
        }
        let Some(operands) = self.arguments(std::iter::once(&member.receiver).chain(args)) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        if let Some(resolved) = self.fluent_call(&operands, name, (false, Phase::Declared)) {
            return resolved;
        }
        if gated {
            return self.method_version_error(name, member.range);
        }
        let local = self.bound.functions(&name.value);
        let failed = self.bound.has_failed_function(&name.value)
            || self
                .includes
                .iter()
                .flatten()
                .any(|interface| interface.has_failed_function(&name.value));
        if let Some(operator) = method::operator_of(&name.value)
            && self.should_try_system(operator, &operands, !local.is_empty() || failed)
        {
            return self.operator(operator, operands, member.range);
        }
        if failed {
        } else if local.is_empty() {
            self.report_no_function(name, "fluent function");
        } else {
            self.report_no_overload(local, &operands, name);
        }
        (NodeKind::Error, TypeId::ERROR)
    }

    /// A dot call of a user-defined function, with the receiver the first of `operands`; an
    /// `implicit` one, which has no receiver in the source, considers only fluent functions.
    /// Each phase up to `last` tries every one of them. `None` when none matches and nothing is
    /// reported.
    fn fluent_call(
        &mut self,
        operands: &[NodeId],
        name: &ast::Text,
        (implicit, last): (bool, Phase),
    ) -> Option<(NodeKind, TypeId)> {
        let local: Vec<usize> = self
            .bound
            .functions(&name.value)
            .iter()
            .copied()
            .filter(|&index| {
                !implicit
                    || self.headers[index]
                        .as_ref()
                        .is_some_and(|header| header.fluent)
            })
            .collect();
        for &phase in self.phases() {
            if phase == Phase::Declared && last == Phase::Undeclared {
                break;
            }
            if let Some(resolved) =
                self.user_call(&local, operands.to_vec(), name, (true, Some(phase)))
            {
                return Some(resolved);
            }
            // A fluent call cannot name a Library, so it falls back to each include's public fluent
            // functions in turn, as the translator has it.
            for include in 0..self.includes.len() {
                let Some(interface) = self.includes[include].clone() else {
                    continue;
                };
                let alias = self.library.includes[include].local_name().value.clone();
                let allow_fluent = interface.allow_fluent;
                let public: Vec<FunctionSig> = interface
                    .functions(&name.value)
                    .iter()
                    .filter(|sig| {
                        sig.access == Access::Public && (!implicit || sig.fluent || allow_fluent)
                    })
                    .cloned()
                    .collect();
                if let Some(resolved) = self.library_call(
                    &alias,
                    &public,
                    operands.to_vec(),
                    name,
                    (true, allow_fluent, phase),
                ) {
                    return Some(resolved);
                }
            }
        }
        None
    }

    /// `L.name` or `L.name(…)`, where `L` is an included Library.
    #[inline(never)]
    fn qualified(&mut self, library: &ast::Text, member: &ast::Member) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let Some((alias, interface)) = self.included(library) else {
            return error;
        };
        let name = &member.name;
        if let Some(constant) = self.constant {
            self.diagnostics.push(Diagnostic::error(
                constant.code(),
                member.range.in_source(self.source),
                format!("{} cannot refer to an included Library", constant.subject()),
            ));
            return error;
        }
        let Some(args) = &member.args else {
            let Some(Member::Declared { kind, context, .. }) = interface.member(&name.value) else {
                self.qualified_member(&alias, &interface, name, None);
                return error;
            };
            let ty = self.qualified_member(&alias, &interface, name, None);
            let ty = ty.map(|ty| self.in_context(context.as_ref(), ty, member.range));
            return match ty {
                Some(ty) if ty != TypeId::ERROR => (
                    NodeKind::Ref {
                        kind,
                        name: name.value.clone(),
                        library: Some(alias),
                    },
                    ty,
                ),
                _ => error,
            };
        };
        let Some(operands) = self.arguments(args) else {
            return error;
        };
        let overloads = interface.functions(&name.value);
        let how = (false, false, Phase::Declared);
        if let Some(resolved) = self.library_call(&alias, overloads, operands.clone(), name, how) {
            return resolved;
        }
        if !interface.has_failed_function(&name.value) {
            let args: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
            let mut diagnostic = if overloads.is_empty() {
                Diagnostic::error(
                    Code::UnresolvedName,
                    name.range.in_source(self.source),
                    format!(
                        "no function named `{}` is declared in `{alias}`",
                        name.value
                    ),
                )
            } else {
                Diagnostic::error(
                    Code::NoMatchingOverload,
                    name.range.in_source(self.source),
                    format!(
                        "no overload of `{alias}.{}` takes ({})",
                        name.value,
                        self.shown(&args)
                    ),
                )
            };
            for overload in overloads {
                diagnostic = diagnostic.with_note(format!(
                    "`{}({})` is a candidate",
                    name.value,
                    self.shown(&overload.params)
                ));
            }
            let diagnostic = self.with_unused_conversions(diagnostic, &args, None, false);
            self.diagnostics.push(diagnostic);
        }
        error
    }

    /// The local name and interface of the included Library `library` names; `None` when it
    /// names none, reported, or when that include failed.
    fn included(&mut self, library: &ast::Text) -> Option<(String, Arc<Interface>)> {
        match self.bound.lookup(&library.value) {
            Some(Binding::Library(index)) => {
                Some((library.value.clone(), self.includes.get(index)?.clone()?))
            }
            Some(Binding::Failed) => None,
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    Code::UnresolvedName,
                    library.range.in_source(self.source),
                    format!("no Library is included as `{}`", library.value),
                ));
                None
            }
        }
    }

    /// The type of the public declaration `name` in the included Library `alias`, which must
    /// be of the `expected` kind if one is given; `None` once reported, and the error type when
    /// the declaration failed.
    fn qualified_member(
        &mut self,
        alias: &str,
        interface: &Interface,
        name: &ast::Text,
        expected: Option<(RefKind, &str)>,
    ) -> Option<TypeId> {
        let span = name.range.in_source(self.source);
        match interface.member(&name.value) {
            Some(Member::Failed) => Some(TypeId::ERROR),
            Some(Member::Declared {
                kind, ty, access, ..
            }) => {
                if let Some((expected, what)) = expected
                    && kind != expected
                {
                    self.diagnostics.push(
                        Diagnostic::error(
                            Code::UnresolvedName,
                            span,
                            format!("no {what} named `{}` is declared in `{alias}`", name.value),
                        )
                        .with_note(format!(
                            "`{}` is {}",
                            name.value,
                            kind.describe()
                        )),
                    );
                    return None;
                }
                if access == Access::Private {
                    self.report_private(alias, name);
                    return None;
                }
                Some(ty)
            }
            None => {
                let what = expected.map_or("declaration", |(_, what)| what);
                let mut diagnostic = Diagnostic::error(
                    Code::UnresolvedName,
                    span,
                    format!("no {what} named `{}` is declared in `{alias}`", name.value),
                );
                if !interface.functions(&name.value).is_empty() {
                    diagnostic = diagnostic.with_note(format!(
                        "`{}` is a function; call it with `{alias}.{}(…)`",
                        name.value, name.value
                    ));
                }
                self.diagnostics.push(diagnostic);
                None
            }
        }
    }

    fn report_private(&mut self, alias: &str, name: &ast::Text) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::PrivateAccess,
                name.range.in_source(self.source),
                format!("`{}` is private to `{alias}`", name.value),
            )
            .with_note("only public declarations are visible to including Libraries"),
        );
    }

    /// Resolves a call among `overloads` of an included Library, `fluent` when it uses dot
    /// syntax. Like [`Self::user_call`], `None` when none matches in `phase` and nothing is reported.
    fn library_call(
        &mut self,
        alias: &str,
        overloads: &[FunctionSig],
        mut operands: Vec<NodeId>,
        name: &ast::Text,
        (fluent, allow_fluent, phase): (bool, bool, Phase),
    ) -> Option<(NodeKind, TypeId)> {
        let error = Some((NodeKind::Error, TypeId::ERROR));
        let args: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        let signatures: Vec<&[TypeId]> = overloads.iter().map(|o| o.params.as_slice()).collect();
        let chosen = match resolve::resolve_signatures(self.env_in(phase), &signatures, &args) {
            Choice::Resolved(chosen) => chosen,
            Choice::NoMatch => return None,
            Choice::Ambiguous(positions) => {
                let mut diagnostic = Diagnostic::error(
                    Code::AmbiguousCall,
                    name.range.in_source(self.source),
                    format!(
                        "the call to `{alias}.{}` with ({}) is ambiguous",
                        name.value,
                        self.shown(&args)
                    ),
                );
                for position in positions {
                    diagnostic = diagnostic.with_note(format!(
                        "`{}({})` matches",
                        name.value,
                        self.shown(&overloads[position].params)
                    ));
                }
                self.diagnostics.push(diagnostic);
                return error;
            }
        };
        let overload = &overloads[chosen.index];
        if let Some(constant) = self.constant {
            self.diagnostics.push(Diagnostic::error(
                constant.code(),
                name.range.in_source(self.source),
                format!(
                    "{} cannot call the function `{}`",
                    constant.subject(),
                    name.value
                ),
            ));
            return error;
        }
        if overload.access == Access::Private {
            self.report_private(alias, name);
            return error;
        }
        if fluent && !overload.fluent && !allow_fluent {
            self.diagnostics.push(Diagnostic::error(
                Code::NotFluent,
                name.range.in_source(self.source),
                format!(
                    "`{alias}.{}` is not a fluent function, so it cannot be called with `.`",
                    name.value
                ),
            ));
            return error;
        }
        if overload.result == TypeId::ERROR {
            return error;
        }
        for ((operand, &conversion), &param) in operands
            .iter_mut()
            .zip(&chosen.conversions)
            .zip(&overload.params)
        {
            *operand = self.convert(*operand, conversion, param);
        }
        Some((
            NodeKind::FunctionRef {
                name: name.value.clone(),
                library: Some(alias.to_owned()),
                operands,
                signature: overload.params.clone(),
            },
            overload.result,
        ))
    }

    /// Resolves a call among the user-defined overloads at `candidates`, `fluent` when it uses
    /// dot syntax, in the given phase, or, without one, before [`Self::system_call`], which takes the
    /// call when it needs no declared conversion. `None` when none matches and nothing is reported;
    /// otherwise the call, or the error type once reported.
    ///
    /// This frame is on the on-demand recursion path, so choosing the overload, with all its
    /// Diagnostics, happens out of line.
    fn user_call(
        &mut self,
        candidates: &[usize],
        operands: Vec<NodeId>,
        name: &ast::Text,
        how: (bool, Option<Phase>),
    ) -> Option<(NodeKind, TypeId)> {
        let chosen = self.choose_overload(candidates, &operands, name, how)?;
        let ty = match &chosen {
            Ok((target, _, _)) => self.definition_type(*target, name.range),
            Err(()) => TypeId::ERROR,
        };
        Some(self.finish_call(chosen, operands, name, ty))
    }

    /// The `FunctionRef` for a call to the chosen overload, whose result type is `ty`.
    #[inline(never)]
    fn finish_call(
        &mut self,
        chosen: Result<Overload, ()>,
        mut operands: Vec<NodeId>,
        name: &ast::Text,
        ty: TypeId,
    ) -> (NodeKind, TypeId) {
        let Ok((_, conversions, params)) = chosen else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        if ty == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        for ((operand, &conversion), &param) in operands.iter_mut().zip(&conversions).zip(&params) {
            *operand = self.convert(*operand, conversion, param);
        }
        (
            NodeKind::FunctionRef {
                name: name.value.clone(),
                library: None,
                operands,
                signature: params,
            },
            ty,
        )
    }

    /// The overload a call chooses: its definition index, the conversion each argument needs,
    /// and its operand types. `None` when none matches and nothing is reported; `Err` once
    /// reported.
    #[inline(never)]
    fn choose_overload(
        &mut self,
        candidates: &[usize],
        operands: &[NodeId],
        name: &ast::Text,
        (fluent, phase): (bool, Option<Phase>),
    ) -> Option<Result<Overload, ()>> {
        let args: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        let phase = phase.unwrap_or_else(|| Phase::before(self.system_takes(name, operands)));
        let headers: Vec<(usize, Header)> = candidates
            .iter()
            .filter_map(|&index| Some((index, self.headers[index].clone()?)))
            .collect();
        let signatures: Vec<&[TypeId]> = headers.iter().map(|(_, h)| h.params.as_slice()).collect();
        let chosen = match resolve::resolve_signatures(self.env_in(phase), &signatures, &args) {
            Choice::Resolved(chosen) => chosen,
            // An overload whose signature failed might have matched.
            Choice::NoMatch if headers.len() < candidates.len() => return Some(Err(())),
            Choice::NoMatch => return None,
            Choice::Ambiguous(positions) => {
                let mut diagnostic = Diagnostic::error(
                    Code::AmbiguousCall,
                    name.range.in_source(self.source),
                    format!(
                        "the call to `{}` with ({}) is ambiguous",
                        name.value,
                        self.shown(&args)
                    ),
                );
                for position in positions {
                    let (index, header) = &headers[position];
                    diagnostic = diagnostic.with_label(
                        self.library.definitions[*index]
                            .name
                            .range
                            .in_source(self.source),
                        format!("`{}({})` matches", name.value, self.shown(&header.params)),
                    );
                }
                self.diagnostics.push(diagnostic);
                return Some(Err(()));
            }
        };
        let (target, header) = &headers[chosen.index];
        let target = *target;
        if let Some(constant) = self.constant {
            self.diagnostics.push(Diagnostic::error(
                constant.code(),
                name.range.in_source(self.source),
                format!(
                    "{} cannot call the function `{}`",
                    constant.subject(),
                    name.value
                ),
            ));
            return Some(Err(()));
        }
        if fluent && !header.fluent && !self.library.allows_fluent() {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::NotFluent,
                    name.range.in_source(self.source),
                    format!(
                        "`{}` is not a fluent function, so it cannot be called with `.`",
                        name.value
                    ),
                )
                .with_label(
                    self.library.definitions[target]
                        .name
                        .range
                        .in_source(self.source),
                    "declared without `fluent`",
                ),
            );
            return Some(Err(()));
        }
        if !fluent && let Some(operator) = SYSTEM.operator_named(&name.value) {
            self.warn_if_shadowing(operator, &args, chosen.score, name);
        }
        Some(Ok((target, chosen.conversions, header.params.clone())))
    }

    /// Warns when a local function wins a call that a System operator matches more cheaply.
    fn warn_if_shadowing(
        &mut self,
        operator: OperatorName,
        args: &[TypeId],
        score: u32,
        name: &ast::Text,
    ) {
        if let Outcome::Resolved(system) = resolve::resolve(self.env(), operator, args)
            && system.score < score
        {
            self.diagnostics.push(
                Diagnostic::warning(
                    Code::ShadowsSystem,
                    name.range.in_source(self.source),
                    format!(
                        "this calls the Library's `{}`, although the System `{}` matches these \
                         arguments with fewer conversions",
                        name.value,
                        operator.as_str()
                    ),
                )
                .with_note("an unqualified call tries the Library's own functions first"),
            );
        }
    }

    #[cold]
    #[inline(never)]
    fn report_no_overload(&mut self, candidates: &[usize], operands: &[NodeId], name: &ast::Text) {
        let args: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        let mut diagnostic = Diagnostic::error(
            Code::NoMatchingOverload,
            name.range.in_source(self.source),
            format!(
                "no overload of `{}` takes ({})",
                name.value,
                self.shown(&args)
            ),
        );
        for &index in candidates {
            if let Some(header) = &self.headers[index] {
                diagnostic = diagnostic.with_label(
                    self.library.definitions[index]
                        .name
                        .range
                        .in_source(self.source),
                    format!(
                        "`{}({})` is a candidate",
                        name.value,
                        self.shown(&header.params)
                    ),
                );
            }
        }
        let diagnostic = self.with_unused_conversions(diagnostic, &args, None, false);
        self.diagnostics.push(diagnostic);
    }

    fn shown(&self, types: &[TypeId]) -> String {
        types
            .iter()
            .map(|&ty| self.display(ty))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// A list selector: its elements, converted to the declared element type of `List<T> { … }`,
    /// else to their common type.
    #[inline(never)]
    fn list(&mut self, list: &ast::ListSelector) -> (NodeKind, TypeId) {
        let declared = list.element_type.as_ref().map(|spec| self.type_spec(spec));
        let elements: Vec<NodeId> = list.elements.iter().map(|e| self.expression(e)).collect();
        if let Some(declared) = declared {
            let Some(element_type) = declared.map(|spec| spec.ty) else {
                return (NodeKind::Error, TypeId::ERROR);
            };
            let elements: Vec<NodeId> = elements
                .into_iter()
                .map(|element| self.converted(element, element_type, "an element of the list"))
                .collect();
            if elements
                .iter()
                .any(|&element| self.ty(element) == TypeId::ERROR)
            {
                return (NodeKind::Error, TypeId::ERROR);
            }
            return (NodeKind::List(elements), self.types.list(element_type));
        }
        let (elements, element_type) = self.unify_or_choice(elements);
        if element_type == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        let ty = self.types.list(element_type);
        (NodeKind::List(elements), ty)
    }

    fn if_then_else(&mut self, node: &ast::If) -> (NodeKind, TypeId) {
        let condition = self.expression(&node.condition);
        let condition = self.condition(condition);
        let then = self.expression(&node.then);
        let otherwise = self.expression(&node.otherwise);
        let (branches, ty) = self.branches(vec![then, otherwise], node.range);
        match (condition, branches.as_slice()) {
            (Some(condition), &[then, otherwise]) if ty != TypeId::ERROR => (
                NodeKind::If {
                    condition,
                    then,
                    otherwise,
                },
                ty,
            ),
            _ => (NodeKind::Error, TypeId::ERROR),
        }
    }

    fn case(&mut self, node: &ast::Case) -> (NodeKind, TypeId) {
        let mut comparand = node.comparand.as_ref().map(|c| self.expression(c));
        let mut whens: Vec<NodeId> = node
            .items
            .iter()
            .map(|i| self.expression(&i.when))
            .collect();
        let mut failed = false;
        if let Some(selected) = comparand {
            // A selected case compares the comparand with each `when`: they share one type.
            let mut compared = vec![selected];
            compared.extend(&whens);
            let types: Vec<TypeId> = compared.iter().map(|&id| self.ty(id)).collect();
            let Some((compared, ty)) = self.unify(compared, true, Phase::Declared) else {
                return self.report_incomparable(&types, node.range);
            };
            failed |= ty == TypeId::ERROR;
            comparand = compared.first().copied();
            whens = compared[1..].to_vec();
        } else {
            for when in &mut whens {
                match self.condition(*when) {
                    Some(condition) => *when = condition,
                    None => failed = true,
                }
            }
        }
        let mut results: Vec<NodeId> = node
            .items
            .iter()
            .map(|i| self.expression(&i.then))
            .collect();
        results.push(self.expression(&node.otherwise));
        let (mut results, ty) = self.branches(results, node.range);
        let otherwise = results.pop();
        match otherwise {
            Some(otherwise) if !failed && ty != TypeId::ERROR => {
                let items = whens
                    .into_iter()
                    .zip(results)
                    .zip(&node.items)
                    .map(|((when, then), item)| CaseItem {
                        when,
                        then,
                        range: item.range,
                    })
                    .collect();
                (
                    NodeKind::Case {
                        comparand,
                        items,
                        otherwise,
                    },
                    ty,
                )
            }
            _ => (NodeKind::Error, TypeId::ERROR),
        }
    }

    /// `operand as <type>` or `cast operand as <type>`: the operand's type and the target must
    /// be related, one a subtype of the other, as the translator requires. A choice is cast as an
    /// alternative, or as a type related to one.
    fn cast(&mut self, node: &ast::AsType) -> (NodeKind, TypeId) {
        let operand = self.expression(&node.operand);
        let Some(type_spec) = self.type_spec(&node.type_spec) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        let target = type_spec.ty;
        let from = self.ty(operand);
        if from == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        if !self.castable(from, target) {
            self.report_uncastable(from, target, node.range);
            return (NodeKind::Error, TypeId::ERROR);
        }
        (
            NodeKind::Cast {
                operand,
                type_spec,
                strict: node.strict,
            },
            target,
        )
    }

    #[cold]
    #[inline(never)]
    fn report_uncastable(&mut self, from: TypeId, target: TypeId, range: TextRange) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::TypeMismatch,
                range.in_source(self.source),
                format!(
                    "{} cannot be cast as {}",
                    self.display(from),
                    self.display(target)
                ),
            )
            .with_note(
                "a cast needs one type to be a subtype of the other; use `convert` to change a \
                 value's type",
            ),
        );
    }

    /// Whether a value of type `from` may be cast as `target`: one is a subtype of the other, or
    /// that holds for an alternative of `from`, a choice, or `target` is a choice with a supertype
    /// of `from`.
    fn castable(&self, from: TypeId, target: TypeId) -> bool {
        let related = |from, target| {
            self.types.is_subtype(&SYSTEM, from, target)
                || self.types.is_subtype(&SYSTEM, target, from)
        };
        related(from, target)
            || self
                .types
                .alternatives(from)
                .is_some_and(|alternatives| alternatives.iter().any(|&ty| related(ty, target)))
            || resolve::cast(self.env(), from, target)
    }

    /// `operand is <type>`, which any operand may be tested against.
    fn is_type(&mut self, node: &ast::IsType) -> (NodeKind, TypeId) {
        let operand = self.expression(&node.operand);
        let Some(type_spec) = self.type_spec(&node.type_spec) else {
            return (NodeKind::Error, TypeId::ERROR);
        };
        if self.ty(operand) == TypeId::ERROR {
            return (NodeKind::Error, TypeId::ERROR);
        }
        (NodeKind::Is { operand, type_spec }, TypeId::BOOLEAN)
    }

    /// `convert operand to <type>`: the operand unchanged when it already has the type, an `As`
    /// for an untyped `null`, the System conversion, explicit or implicit, from its type to exactly
    /// the target, any other implicit conversion, or else a declared one (CQL 2.0), implicit or not
    /// (03-developersguide#explicit-conversion).
    fn convert_to(&mut self, node: &ast::Convert, range: TextRange) -> NodeId {
        let operand = self.expression(&node.operand);
        let error = |checker: &mut Self| checker.push(NodeKind::Error, TypeId::ERROR, range);
        let spec = match &node.target {
            ast::ConvertTarget::Type(spec) => spec,
            ast::ConvertTarget::Unit(unit) => return self.convert_to_unit(operand, unit, range),
        };
        let Some(target) = self.type_spec(spec).map(|spec| spec.ty) else {
            return error(self);
        };
        let from = self.ty(operand);
        if from == TypeId::ERROR {
            return error(self);
        }
        if from == target {
            return operand;
        }
        if from != TypeId::ANY
            && let Some(conversion) = SYSTEM.explicit_conversion(from, target)
        {
            let kind = NodeKind::Convert {
                conversion: ConvertKind::Operator(conversion.operator),
                operand,
                implicit: false,
            };
            return self.push(kind, target, range);
        }
        let undeclared = resolve::implicit(self.env().undeclared(), from, target);
        if undeclared.is_none()
            && let Some(conversion) = self.env().declared_conversion(from, target, false)
        {
            let conversion = conversion.clone();
            return match self.declared_conversion_call(operand, &conversion, range) {
                Some((kind, ty)) => self.push(kind, ty, range),
                None => error(self),
            };
        }
        match undeclared.or_else(|| resolve::implicit(self.env(), from, target)) {
            Some(conversion) if conversion != Conversion::None => {
                let converted = self.convert(operand, conversion, target);
                let node = &mut self.nodes[converted.index()];
                node.range = range;
                node.origin = Origin::Written;
                if let NodeKind::Convert { implicit, .. } = &mut node.kind {
                    *implicit = false;
                }
                converted
            }
            _ => {
                let diagnostic = Diagnostic::error(
                    Code::TypeMismatch,
                    range.in_source(self.source),
                    format!(
                        "there is no conversion from {} to {}",
                        self.display(from),
                        self.display(target)
                    ),
                );
                let diagnostic =
                    self.with_unused_conversions(diagnostic, &[from], Some(target), true);
                self.diagnostics.push(diagnostic);
                error(self)
            }
        }
    }

    /// `convert operand to <unit>`: `ConvertQuantity` to the unit, which must be valid UCUM or a
    /// calendar-duration keyword. A keyword, bare or quoted, is spelled as its UCUM unit, as the
    /// translator does (`days` is `'d'`).
    fn convert_to_unit(&mut self, operand: NodeId, unit: &ast::Unit, range: TextRange) -> NodeId {
        let text = &unit.text.value;
        let ucum = match calendar_ucum(text) {
            Some(ucum) => ucum.to_owned(),
            None if unit.keyword => text.clone(),
            None => {
                if let Err(error) = crate::unit::check(text) {
                    self.report_invalid_unit(unit, &error);
                    return self.push(NodeKind::Error, TypeId::ERROR, range);
                }
                text.clone()
            }
        };
        let target = self.push(NodeKind::Literal(ucum), TypeId::STRING, unit.text.range);
        let (kind, ty) = self.operator(OperatorName::ConvertQuantity, vec![operand, target], range);
        self.push(kind, ty, range)
    }

    /// `operand` as a Boolean condition, converted implicitly if it needs to be; `None` once
    /// reported, or when it already failed.
    fn condition(&mut self, operand: NodeId) -> Option<NodeId> {
        let ty = self.ty(operand);
        if ty == TypeId::ERROR {
            return None;
        }
        if let Some(conversion) = resolve::implicit(self.env(), ty, TypeId::BOOLEAN) {
            return Some(self.convert(operand, conversion, TypeId::BOOLEAN));
        }
        let range = self.nodes[operand.index()].range;
        let diagnostic = Diagnostic::error(
            Code::TypeMismatch,
            range.in_source(self.source),
            format!("expected a Boolean condition, found {}", self.display(ty)),
        );
        let to = Some(TypeId::BOOLEAN);
        let diagnostic = self.with_unused_conversions(diagnostic, &[ty], to, false);
        self.diagnostics.push(diagnostic);
        None
    }

    #[cold]
    #[inline(never)]
    fn report_incomparable(&mut self, types: &[TypeId], range: TextRange) -> (NodeKind, TypeId) {
        self.diagnostics.push(Diagnostic::error(
            Code::TypeMismatch,
            range.in_source(self.source),
            format!(
                "the `case` compares values with no common type: {}",
                self.shown(types)
            ),
        ));
        (NodeKind::Error, TypeId::ERROR)
    }

    /// The branches of a conditional at `range`, converted to their common type, or to a Choice of
    /// their types, with a warning when none of them is one already (the 2.0 publication's message
    /// 003-10000; ADR 0008).
    #[inline(never)]
    fn branches(&mut self, operands: Vec<NodeId>, range: TextRange) -> (Vec<NodeId>, TypeId) {
        let is_choice =
            |checker: &Self, &id: &NodeId| checker.types.alternatives(checker.ty(id)).is_some();
        let choices = operands.iter().any(|id| is_choice(self, id));
        let (operands, ty) = self.unify_or_choice(operands);
        if !choices && self.types.alternatives(ty).is_some() {
            self.diagnostics.push(
                Diagnostic::warning(
                    Code::ConditionalChoice,
                    range.in_source(self.source),
                    format!(
                        "the branches have no common type, so the result is {}",
                        self.display(ty)
                    ),
                )
                .with_note("cast the branches if this is not intended"),
            );
        }
        (operands, ty)
    }

    /// Converts `operands` to their common type, else casts them to a Choice of their types (ADR
    /// 0008). That always works, so it never takes a declared conversion. The type is the error type when an operand failed.
    fn unify_or_choice(&mut self, operands: Vec<NodeId>) -> (Vec<NodeId>, TypeId) {
        let types: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        if let Some(unified) = self.unify(operands.clone(), false, Phase::Undeclared) {
            return unified;
        }
        let Some(choice) = resolve::choice_of(self.env(), &types) else {
            return (operands, TypeId::ERROR);
        };
        let converted = operands
            .into_iter()
            .zip(types)
            .map(
                |(operand, ty)| match resolve::implicit(self.env(), ty, choice) {
                    Some(conversion) => self.convert(operand, conversion, choice),
                    None => operand,
                },
            )
            .collect();
        (converted, choice)
    }

    /// Converts `operands` to their common type (ADR 0008). The type is the error type when an
    /// operand failed; `None` when they have no common type. Only with `narrowing` may a choice
    /// lose alternatives.
    fn unify(
        &mut self,
        operands: Vec<NodeId>,
        narrowing: bool,
        phase: Phase,
    ) -> Option<(Vec<NodeId>, TypeId)> {
        let types: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        if types.contains(&TypeId::ERROR) {
            return Some((operands, TypeId::ERROR));
        }
        let common = resolve::common_type(self.env_in(phase), &types, narrowing)?;
        let mut converted = Vec::with_capacity(operands.len());
        for (operand, ty) in operands.into_iter().zip(types) {
            let conversion = resolve::implicit(self.env_in(phase), ty, common)?;
            converted.push(self.convert(operand, conversion, common));
        }
        Some((converted, common))
    }

    /// Wraps `operand` in an implicit conversion to `to`, unless it needs none.
    fn convert(&mut self, operand: NodeId, conversion: Conversion, to: TypeId) -> NodeId {
        let conversion = match conversion {
            Conversion::None => return operand,
            Conversion::As => ConvertKind::As,
            Conversion::Operator(operator) => ConvertKind::Operator(operator),
            Conversion::List => return self.convert_list(operand, to),
            Conversion::Interval => return self.convert_interval(operand, to),
            Conversion::Function => return self.convert_by_function(operand, to),
            Conversion::Narrow => return self.narrow(operand, to),
            Conversion::Widen(alternative) => return self.widen(operand, alternative),
            Conversion::Tied => return self.report_tied(operand, to),
        };
        let kind = NodeKind::Convert {
            conversion,
            operand,
            implicit: true,
        };
        self.push_conversion(kind, to, operand)
    }

    /// `operand` converted to `to` by the function that its Model Info or a declared conversion names.
    #[inline(never)]
    fn convert_by_function(&mut self, operand: NodeId, to: TypeId) -> NodeId {
        let range = self.nodes[operand.index()].range;
        match self.conversion_call(operand, to, range) {
            Some((kind, ty)) => self.push_conversion(kind, ty, operand),
            None => self.push(NodeKind::Error, TypeId::ERROR, range),
        }
    }

    /// The include of `library`, which a Model Info converts with. It is found by its local name, as
    /// the translator does, or else by its own (a Deviation).
    fn conversion_library(&self, library: &str) -> Option<usize> {
        match self.bound.lookup(library) {
            Some(Binding::Library(index)) => Some(index),
            _ => self
                .library
                .includes
                .iter()
                .position(|include| include.library.name.value == library),
        }
    }

    /// The call of the function that converts `operand` to `to`; `None` once reported, or when its
    /// Library failed.
    fn conversion_call(
        &mut self,
        operand: NodeId,
        to: TypeId,
        range: TextRange,
    ) -> Option<(NodeKind, TypeId)> {
        let from = self.ty(operand);
        let conversion = match self.env().function_conversion(from, to)? {
            FunctionConversion::Model(conversion) => conversion.clone(),
            FunctionConversion::Declared(conversion) => {
                let conversion = conversion.clone();
                return self.declared_conversion_call(operand, &conversion, range);
            }
        };
        let Some(include) = self.conversion_library(&conversion.library) else {
            self.report_missing_conversion_library(&conversion, range);
            return None;
        };
        let alias = self.library.includes[include].local_name().value.clone();
        let interface = self.includes.get(include)?.clone()?;
        if let Some(constant) = self.constant {
            self.diagnostics.push(Diagnostic::error(
                constant.code(),
                range.in_source(self.source),
                format!(
                    "{} cannot call the function `{}`",
                    constant.subject(),
                    conversion.function
                ),
            ));
            return None;
        }
        let functions = interface.functions(&conversion.function);
        // Every conversion function takes exactly its source type, so this is nearly always enough.
        let exact = functions.iter().find(|f| f.params == [from]);
        let chosen = exact.or_else(|| {
            let signatures: Vec<&[TypeId]> =
                functions.iter().map(|f| f.params.as_slice()).collect();
            match resolve::resolve_signatures(self.env().undeclared(), &signatures, &[from]) {
                Choice::Resolved(chosen) if chosen.conversions == [Conversion::None] => {
                    functions.get(chosen.index)
                }
                _ => None,
            }
        });
        let Some(function) = chosen
            .filter(|f| f.result == TypeId::ERROR || self.types.is_subtype(&SYSTEM, f.result, to))
        else {
            if !interface.has_failed_function(&conversion.function) {
                self.report_missing_conversion(&conversion, &alias, [from, to], range);
            }
            return None;
        };
        if function.result == TypeId::ERROR {
            return None;
        }
        if function.access == Access::Private {
            self.report_missing_conversion(&conversion, &alias, [from, to], range);
            return None;
        }
        let call = NodeKind::FunctionRef {
            name: conversion.function,
            library: Some(alias),
            operands: vec![operand],
            signature: function.params.clone(),
        };
        Some((call, function.result))
    }

    #[cold]
    #[inline(never)]
    fn report_missing_conversion_library(&mut self, missing: &ModelConversion, range: TextRange) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::ConversionUnavailable,
                range.in_source(self.source),
                format!(
                    "this needs an implicit conversion from {} to {}, by `{}.{}`",
                    self.display(missing.from),
                    self.display(missing.to),
                    missing.library,
                    missing.function
                ),
            )
            .with_note(format!("add `include {}`", missing.library)),
        );
    }

    #[cold]
    #[inline(never)]
    fn report_missing_conversion(
        &mut self,
        missing: &ModelConversion,
        alias: &str,
        [from, to]: [TypeId; 2],
        range: TextRange,
    ) {
        self.diagnostics.push(Diagnostic::error(
            Code::ConversionUnavailable,
            range.in_source(self.source),
            format!(
                "this needs an implicit conversion, but `{alias}` has no public function `{}` from \
                 {} to {}",
                missing.function,
                self.display(from),
                self.display(to)
            ),
        ));
    }

    /// `operand`, a choice, converted to `to`: each alternative that converts is cast and
    /// converted, in a `case` over them when there are several, as the translator spells it.
    #[inline(never)]
    fn narrow(&mut self, operand: NodeId, to: TypeId) -> NodeId {
        let range = self.nodes[operand.index()].range;
        let error = |checker: &mut Self| checker.push(NodeKind::Error, TypeId::ERROR, range);
        let Some(alternatives) = self.types.alternatives(self.ty(operand)) else {
            return operand;
        };
        // An alternative that only a declared conversion converts is left out, as it was before, when
        // another converts without one.
        let matches = self.env().prefer_undeclared(|env| {
            let matches: Vec<(TypeId, Conversion)> = alternatives
                .iter()
                .filter_map(|&ty| {
                    let conversion = resolve::implicit(env, ty, to)?;
                    Some((self.conversion_source(ty, to, conversion), conversion))
                })
                .collect();
            (!matches.is_empty()).then_some(matches)
        });
        let matches = matches.unwrap_or_default();
        if let &[(from, conversion)] = matches.as_slice() {
            let cast = self.cast_to(operand, from);
            return self.convert(cast, conversion, to);
        }
        let mut items = Vec::with_capacity(matches.len());
        let mut ty = to;
        for (position, (from, conversion)) in matches.into_iter().enumerate() {
            let tested = if position == 0 {
                Some(operand)
            } else {
                self.duplicate(operand)
            };
            let (Some(tested), Some(value)) = (tested, self.duplicate(operand)) else {
                return error(self);
            };
            let kind = NodeKind::IsType {
                operand: tested,
                ty: from,
            };
            let when = self.push_synthesized(kind, TypeId::BOOLEAN, range);
            let cast = self.cast_to(value, from);
            let then = self.convert(cast, conversion, to);
            if position == 0 {
                ty = self.ty(then);
            }
            items.push(CaseItem { when, then, range });
        }
        if ty == TypeId::ERROR {
            return error(self);
        }
        let otherwise = self.push_synthesized(NodeKind::Null, ty, range);
        let kind = NodeKind::Case {
            comparand: None,
            items,
            otherwise,
        };
        self.push_conversion(kind, to, operand)
    }

    /// `operand` converted to `alternative`, of a choice, after a cast to the type that the
    /// conversion is from, as the translator spells it.
    #[inline(never)]
    fn widen(&mut self, operand: NodeId, alternative: TypeId) -> NodeId {
        let from = self.ty(operand);
        let Some(conversion) = resolve::implicit(self.env(), from, alternative) else {
            return operand;
        };
        let source = self.conversion_source(from, alternative, conversion);
        let cast = self.cast_to(operand, source);
        self.convert(cast, conversion, alternative)
    }

    /// Reports that declared conversions convert `operand` to several alternatives of the choice `to`
    /// equally well.
    #[cold]
    #[inline(never)]
    fn report_tied(&mut self, operand: NodeId, to: TypeId) -> NodeId {
        let from = self.ty(operand);
        let range = self.nodes[operand.index()].range;
        let mut diagnostic = Diagnostic::error(
            Code::AmbiguousConversion,
            range.in_source(self.source),
            format!(
                "{} converts to more than one alternative of {} equally well",
                self.display(from),
                self.display(to)
            ),
        );
        for ty in resolve::tied_alternatives(self.env(), from, to) {
            diagnostic = diagnostic.with_note(format!("it converts to {}", self.display(ty)));
        }
        let diagnostic = diagnostic.with_note("use `convert` to choose one");
        // Both bounds of an interval have its place in the source.
        if self.diagnostics.last() != Some(&diagnostic) {
            self.diagnostics.push(diagnostic);
        }
        self.push(NodeKind::Error, TypeId::ERROR, range)
    }

    /// The type that `conversion`, of `from` to `to`, takes: one by a function may be for a base type.
    fn conversion_source(&self, from: TypeId, to: TypeId, conversion: Conversion) -> TypeId {
        if conversion != Conversion::Function {
            return from;
        }
        self.env()
            .function_conversion(from, to)
            .map_or(from, FunctionConversion::from)
    }

    /// `operand`, a list, converted element by element to the list type `to`: each element, as the
    /// alias `X`, takes the implicit conversion to `to`'s element type.
    fn convert_list(&mut self, operand: NodeId, to: TypeId) -> NodeId {
        let from = self.types.element(self.ty(operand));
        let (Some(from), Some(element_type)) = (from, self.types.element(to)) else {
            return operand;
        };
        let Some(conversion) = resolve::implicit(self.env(), from, element_type) else {
            return operand;
        };
        let range = self.nodes[operand.index()].range;
        let alias = self.push_synthesized(NodeKind::Alias, from, range);
        let element = self.convert(alias, conversion, element_type);
        let kind = NodeKind::ListConvert {
            source: operand,
            element,
        };
        self.push_conversion(kind, to, operand)
    }

    /// `<left> includes <right>` and the other phrases with a list form, `collection`, and a
    /// point form, `point`: whichever resolves with the lower score, then the lower type
    /// precedence (ADR 0008). A remaining tie, or either form being ambiguous, is an error; when
    /// neither resolves, the list form is reported, as the translator does.
    fn either(
        &mut self,
        collection: OperatorName,
        point: OperatorName,
        operands: Vec<NodeId>,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let args: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        if args.contains(&TypeId::ERROR) {
            return (NodeKind::Error, TypeId::ERROR);
        }
        let forms = [collection, point];
        // A form that resolves without a declared conversion is before one that needs any.
        let outcomes = self.env().prefer_undeclared(|env| {
            let outcomes = forms.map(|name| (name, resolve::resolve(env, name, &args)));
            let resolves = outcomes.iter().any(|(_, o)| *o != Outcome::NoMatch);
            resolves.then_some(outcomes)
        });
        let outcomes = outcomes.unwrap_or_else(|| forms.map(|name| (name, Outcome::NoMatch)));
        match outcomes {
            [
                (_, Outcome::Resolved(list_form)),
                (_, Outcome::Resolved(point_form)),
            ] if self.rank(&list_form) == self.rank(&point_form) => {
                let mut diagnostic = Diagnostic::error(
                    Code::AmbiguousCall,
                    range.in_source(self.source),
                    format!(
                        "the call to {} or {} with ({}) is ambiguous",
                        collection.as_str(),
                        point.as_str(),
                        self.shown(&args)
                    ),
                );
                for (name, params) in [(collection, list_form.params), (point, point_form.params)] {
                    diagnostic = diagnostic.with_note(format!(
                        "{}({}) matches",
                        name.as_str(),
                        self.shown(&params)
                    ));
                }
                self.diagnostics.push(diagnostic);
                (NodeKind::Error, TypeId::ERROR)
            }
            [
                (_, Outcome::Resolved(list_form)),
                (_, Outcome::Resolved(point_form)),
            ] => {
                if self.rank(&list_form) < self.rank(&point_form) {
                    self.apply(collection, operands, list_form, range)
                } else {
                    self.apply(point, operands, point_form, range)
                }
            }
            // An ambiguous form is reported, even when the other resolves.
            [(name, Outcome::Ambiguous(_)), _] | [_, (name, Outcome::Ambiguous(_))] => {
                self.operator(name, operands, range)
            }
            [(name, Outcome::Resolved(resolution)), _]
            | [_, (name, Outcome::Resolved(resolution))] => {
                self.apply(name, operands, resolution, range)
            }
            [(_, Outcome::NoMatch), (_, Outcome::NoMatch)] => {
                self.operator(collection, operands, range)
            }
        }
    }

    /// What a resolution ranks by: its score, then its type precedence, lower first (ADR 0008).
    fn rank(&self, resolution: &resolve::Resolution) -> (u32, u32) {
        let params = resolution.params.iter();
        let precedence = params.map(|&param| self.types.precedence(&SYSTEM, param));
        (resolution.score, precedence.sum())
    }

    /// Resolves a call to `name` and wraps each operand in the conversion it needs.
    fn operator(
        &mut self,
        name: OperatorName,
        operands: Vec<NodeId>,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let args: Vec<TypeId> = operands.iter().map(|&id| self.ty(id)).collect();
        if args.contains(&TypeId::ERROR) {
            return error;
        }
        let resolution = match resolve::resolve(self.env(), name, &args) {
            Outcome::Resolved(resolution) => resolution,
            Outcome::NoMatch => {
                if let Some(later) = resolve::resolves_in_later_version(self.env(), name, &args) {
                    self.report_language_version(name, &args, later, range);
                    return error;
                }
                let mut diagnostic = Diagnostic::error(
                    Code::NoMatchingOverload,
                    range.in_source(self.source),
                    format!(
                        "no overload of {} takes ({})",
                        name.as_str(),
                        self.shown(&args)
                    ),
                );
                for overload in SYSTEM.overloads(name) {
                    let params: Vec<String> = overload
                        .params
                        .iter()
                        .map(|&param| self.display_param(param))
                        .collect();
                    diagnostic = diagnostic.with_note(format!(
                        "{}{}({}) is a candidate{}",
                        name.as_str(),
                        if overload.params.iter().any(|p| p.mentions_t()) {
                            "<T>"
                        } else {
                            ""
                        },
                        params.join(", "),
                        if overload.since > self.version {
                            format!(" in CQL {}", overload.since)
                        } else {
                            String::new()
                        }
                    ));
                }
                let diagnostic = self.with_unused_conversions(diagnostic, &args, None, false);
                self.diagnostics.push(diagnostic);
                return error;
            }
            Outcome::Ambiguous(candidates) => {
                self.report_ambiguous_operator(name, &args, &candidates, range);
                return error;
            }
        };
        self.apply(name, operands, resolution, range)
    }

    /// Reports a call to `name` that `candidates` take equally well.
    #[cold]
    #[inline(never)]
    fn report_ambiguous_operator(
        &mut self,
        name: OperatorName,
        args: &[TypeId],
        candidates: &[Vec<TypeId>],
        range: TextRange,
    ) {
        let mut diagnostic = Diagnostic::error(
            Code::AmbiguousCall,
            range.in_source(self.source),
            format!(
                "the call to {} with ({}) is ambiguous",
                name.as_str(),
                self.shown(args)
            ),
        );
        let mut shown: Vec<String> = candidates.iter().map(|p| self.shown(p)).collect();
        // The bindings of one generic overload come in the order of type ids, which for the types
        // that a Library declares depends on what the cache has compiled before.
        if !self.conversions.is_empty() {
            shown.sort_unstable();
        }
        for params in shown {
            diagnostic = diagnostic.with_note(format!("{}({params}) matches", name.as_str()));
        }
        self.diagnostics.push(diagnostic);
    }

    /// Reports a call that only an overload from the `later` Language Version matches (ADR 0010).
    #[cold]
    #[inline(never)]
    fn report_language_version(
        &mut self,
        name: OperatorName,
        args: &[TypeId],
        later: LanguageVersion,
        range: TextRange,
    ) {
        self.diagnostics.push(Diagnostic::version_required(
            range.in_source(self.source),
            &format!("{}({})", name.as_str(), self.shown(args)),
            self.version,
            later,
        ));
    }

    /// The node for a call to `name` resolved as `resolution`, with each operand wrapped in the
    /// conversion it needs.
    fn apply(
        &mut self,
        name: OperatorName,
        mut operands: Vec<NodeId>,
        resolution: resolve::Resolution,
        range: TextRange,
    ) -> (NodeKind, TypeId) {
        if name == OperatorName::Width
            && [TypeId::DATE, TypeId::DATE_TIME, TypeId::TIME].contains(&resolution.result)
        {
            return self.width_of_temporal(resolution.result, range);
        }
        for ((operand, &conversion), &param) in operands
            .iter_mut()
            .zip(&resolution.conversions)
            .zip(&resolution.params)
        {
            *operand = self.convert(*operand, conversion, param);
        }
        if matches!(
            name,
            OperatorName::Skip | OperatorName::Take | OperatorName::Tail | OperatorName::Slice
        ) {
            operands = self.slice_bounds(name, operands, range);
        }
        let name = match (name, operands.as_mut_slice()) {
            (OperatorName::MatchesFull, [_, pattern]) => {
                *pattern = self.anchored_pattern(*pattern, range);
                OperatorName::Matches
            }
            _ => name,
        };
        (
            NodeKind::Operator {
                name,
                operands,
                signature: resolution.params,
                precision: None,
                modifier: None,
            },
            resolution.result,
        )
    }

    /// Translate `MatchesFull` to `Matches` with a pattern of `'^(?:' + pattern + ')$'`.
    /// Appendix I shows bare anchors, but `^a|b$` would accept a partial match on either
    /// alternative. A noncapturing group preserves capture numbers. String `+` propagates
    /// null and emits binary `Concatenate` nodes with empty signatures.
    /// Spec: 09-b-cqlreference#matchesfull, 16-i-fhirpathtranslation#matchesfull.
    fn anchored_pattern(&mut self, pattern: NodeId, range: TextRange) -> NodeId {
        let anchor = |checker: &mut Self, text: &str| {
            checker.push_synthesized(NodeKind::Literal(text.to_owned()), TypeId::STRING, range)
        };
        let open = anchor(self, "^(?:");
        let close = anchor(self, ")$");
        let concatenate = |checker: &mut Self, operands| {
            let kind = NodeKind::Operator {
                name: OperatorName::Concatenate,
                operands,
                signature: Vec::new(),
                precision: None,
                modifier: None,
            };
            checker.push_synthesized(kind, TypeId::STRING, range)
        };
        let opened = concatenate(self, vec![open, pattern]);
        concatenate(self, vec![opened, close])
    }

    /// `width of` an interval of `point`, a Date, `DateTime`, or Time, which the spec leaves
    /// undefined (09-b-cqlreference#width).
    #[cold]
    #[inline(never)]
    fn width_of_temporal(&mut self, point: TypeId, range: TextRange) -> (NodeKind, TypeId) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::TypeMismatch,
                range.in_source(self.source),
                format!(
                    "`width of` is not defined for intervals of {}",
                    self.display(point)
                ),
            )
            .with_note(
                "use `duration in <precisions> of` or `difference in <precisions> of` for date and \
                 time intervals",
            ),
        );
        (NodeKind::Error, TypeId::ERROR)
    }

    /// ELM `Slice` requires a source and both indexes. Keep each supplied index and fill in
    /// missing ones with Integer nulls (spec: 09-b-cqlreference#slice). `Skip` already gives
    /// the start, `Tail` starts at 1, and `Take` runs from 0 to `Coalesce(n, 0)` so a null
    /// count takes nothing, as in the 1.5 Oracles.
    fn slice_bounds(
        &mut self,
        name: OperatorName,
        mut operands: Vec<NodeId>,
        range: TextRange,
    ) -> Vec<NodeId> {
        let integer = |checker: &mut Self, value: &str| {
            checker.push_synthesized(NodeKind::Literal(value.to_owned()), TypeId::INTEGER, range)
        };
        match name {
            OperatorName::Take => {
                let Some(count) = operands.pop() else {
                    return operands;
                };
                let count_range = self.nodes[count.index()].range;
                let start = integer(self, "0");
                let zero = integer(self, "0");
                let (kind, ty) = self.operator(OperatorName::Coalesce, vec![count, zero], range);
                let end = self.push_synthesized(kind, ty, count_range);
                operands.extend([start, end]);
            }
            OperatorName::Tail => operands.push(integer(self, "1")),
            _ => {}
        }
        operands.resize_with(3, || {
            self.push_synthesized(NodeKind::Null, TypeId::INTEGER, range)
        });
        operands
    }

    fn display_param(&self, param: Param) -> String {
        match param {
            Param::Type(ty) => self.display(ty),
            Param::T => "T".to_owned(),
            Param::List(inner) => format!("List<{}>", self.display_param(*inner)),
            Param::Interval(inner) => format!("Interval<{}>", self.display_param(*inner)),
        }
    }

    fn reference(&mut self, name: &ast::Text) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        if let Some(local) = self.local(name) {
            return local;
        }
        // An operand hides any Library-level declaration of the same name.
        if let Some(&(_, ty)) = self.operands.iter().find(|(n, _)| *n == name.value) {
            return (NodeKind::OperandRef(name.value.clone()), ty);
        }
        let target = match self.bound.lookup(&name.value) {
            Some(Binding::Definition(target)) => target,
            Some(Binding::Failed) => return error,
            Some(Binding::Library(_)) => {
                self.report_library_as_value(name);
                return error;
            }
            Some(Binding::Model) | None => {
                self.report_unresolved(name);
                return error;
            }
        };
        let Some(kind) = self.ref_kind(target) else {
            return error;
        };
        // A bind expression or a parameter constraint may refer to this Library's parameters, and
        // to nothing else.
        if let Some(constant) = self.constant
            && !(constant.allows_parameters() && kind == RefKind::Parameter)
        {
            self.report_non_constant(constant, name, kind);
            return error;
        }
        let mut ty = self.definition_type(target, name.range);
        if !self.contexts.is_empty() {
            ty = self.local_in_context(target, ty, name.range);
        }
        if ty == TypeId::ERROR {
            return error;
        }
        (
            NodeKind::Ref {
                kind,
                name: name.value.clone(),
                library: None,
            },
            ty,
        )
    }

    #[cold]
    #[inline(never)]
    fn report_unresolved(&mut self, name: &ast::Text) {
        self.diagnostics.push(Diagnostic::error(
            Code::UnresolvedName,
            name.range.in_source(self.source),
            format!("nothing named `{}` is declared in this Library", name.value),
        ));
    }

    #[cold]
    #[inline(never)]
    fn report_library_as_value(&mut self, name: &ast::Text) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::LibraryAsValue,
                name.range.in_source(self.source),
                format!("`{}` is an included Library, not a value", name.value),
            )
            .with_note(format!(
                "refer to one of its declarations, such as `{}.Name`",
                name.value
            )),
        );
    }

    #[cold]
    #[inline(never)]
    fn report_non_constant(&mut self, constant: Constant, name: &ast::Text, kind: RefKind) {
        self.diagnostics.push(
            Diagnostic::error(
                constant.code(),
                name.range.in_source(self.source),
                format!("{} cannot refer to `{}`", constant.subject(), name.value),
            )
            .with_note(format!(
                "`{}` is {}, and {}",
                name.value,
                kind.describe(),
                constant.rule()
            )),
        );
    }

    #[cold]
    #[inline(never)]
    fn report_too_deep(&mut self, range: TextRange) {
        self.diagnostics.push(Diagnostic::error(
            Code::NestingTooDeep,
            range.in_source(self.source),
            format!("definitions may depend on each other at most {NESTING_LIMIT} levels deep"),
        ));
    }

    /// The type of the declaration at `target`, checking it on demand if it is not done yet. A
    /// reference back to one still in progress, at `range`, closes a cycle.
    fn definition_type(&mut self, target: usize, range: TextRange) -> TypeId {
        self.record_reference(target);
        match self.states[target] {
            State::Done(ty) => ty,
            State::InProgress => {
                self.report_cycle(target, range);
                TypeId::ERROR
            }
            State::NotStarted if self.on_demand_depth >= NESTING_LIMIT => {
                self.report_too_deep(range);
                TypeId::ERROR
            }
            State::NotStarted => {
                self.on_demand_depth += 1;
                // A definition checked on demand is never in a constant context of its own, and
                // sees none of the caller's operands.
                let constant = self.constant.take();
                let operands = std::mem::take(&mut self.operands);
                let ty = self.check_definition(target, Some(range));
                self.operands = operands;
                self.constant = constant;
                self.on_demand_depth -= 1;
                ty
            }
        }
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
