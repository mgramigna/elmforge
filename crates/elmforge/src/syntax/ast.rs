//! The spanned syntax tree (ADR 0002). It covers the Library header, `using` and `include`
//! declarations, parameter and terminology declarations, and expression definitions over literals
//! (Date, `DateTime`, and Time literals included), references, parentheses, function
//! calls, member and indexer suffixes, list and interval selectors, `if` and `case`, the logical, nullological,
//! comparison, arithmetic, and concatenation operators, `between`, `predecessor of` and `successor of`, `start of`,
//! `end of`, `width of`, `point from`, `expand` and `collapse`, timing phrases, `minimum` and `maximum`, `is`, `as`,
//! `cast`, and `convert`, tuple and instance selectors, the empty Concept selector, queries, and `$this`, `$index`, and
//! `$total`.

use std::collections::HashMap;

use super::Tag;
use crate::LanguageVersion;
use crate::source::TextRange;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Library {
    /// The directives before the `library` declaration (CQL 2.0).
    pub(crate) directives: Vec<Directive>,
    pub(crate) header: Option<LibraryHeader>,
    pub(crate) usings: Vec<Using>,
    pub(crate) includes: Vec<Include>,
    pub(crate) contexts: Vec<Context>,
    pub(crate) definitions: Vec<Definition>,
    /// The class types it declares (CQL 2.0), in source order. Type names have a namespace of
    /// their own.
    pub(crate) types: Vec<TypeDef>,
    /// The names of the type declarations that failed, already reported. References to them fail
    /// silently.
    pub(crate) failed_types: Vec<QualifiedName>,
    /// The contexts it declares (CQL 2.0), in source order. Context names have a namespace of their
    /// own too.
    pub(crate) context_defs: Vec<ContextTypeDef>,
    /// The names of the context declarations that failed, already reported. References to them fail
    /// silently.
    pub(crate) failed_contexts: Vec<Text>,
    /// The conversions it declares (CQL 2.0), in source order. A conversion has no name.
    pub(crate) conversions: Vec<ConversionDef>,
    /// Each declaration's comment tags, by where it starts.
    pub(crate) tags: HashMap<u32, Vec<Tag>>,
}

/// `context [<model>.]<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Context {
    pub(crate) model: Option<Text>,
    pub(crate) name: Text,
    pub(crate) range: TextRange,
    /// How many definitions come before it.
    pub(crate) before: usize,
}

impl Context {
    /// The name of the context in which expressions are not restricted to one subject.
    pub(crate) const UNFILTERED: &str = "Unfiltered";

    pub(crate) fn is_unfiltered(&self) -> bool {
        self.name.value == Self::UNFILTERED
    }

    /// The context as the source names it.
    pub(crate) fn text(&self) -> String {
        match &self.model {
            Some(model) => format!("{}.{}", model.value, self.name.value),
            None => self.name.value.clone(),
        }
    }
}

impl Library {
    /// Whether its functions may all be called with fluent syntax, by the tag that the translator
    /// takes for that.
    pub(crate) fn allows_fluent(&self) -> bool {
        self.header
            .as_ref()
            .and_then(|header| self.tags.get(&header.range.start))
            .and_then(|tags| tags.iter().find(|tag| tag.name == "allowFluent"))
            .and_then(|tag| tag.value.as_ref())
            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
    }

    /// The `context` declaration that the definition at `index` is in; `None` before the first.
    pub(crate) fn context_of(&self, index: usize) -> Option<&Context> {
        self.contexts.get(self.context_index_of(index)?)
    }

    /// The index of [`Self::context_of`].
    pub(crate) fn context_index_of(&self, index: usize) -> Option<usize> {
        let after = self.contexts.partition_point(|c| c.before <= index);
        after.checked_sub(1)
    }
}

/// `#<name> [: '<value>']`, or `#DefaultComparisonPrecision: <precision> [<inclusion>]` (CQL 2.0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Directive {
    pub(crate) name: Text,
    /// The string's value, or the bare word of a `DefaultComparisonPrecision`.
    pub(crate) value: Option<Text>,
    /// The `default`, `override`, or `check included libraries` after the value, and where it is.
    pub(crate) inclusion: Option<(Inclusion, TextRange)>,
    pub(crate) range: TextRange,
}

/// How a `DefaultComparisonPrecision` applies to included Libraries: the first word of its
/// `<inclusion behavior>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Inclusion {
    Default,
    Override,
    Check,
}

impl Inclusion {
    /// The behavior that `word` starts, before `included libraries`.
    pub(crate) fn named(word: &str) -> Option<Self> {
        Some(match word {
            "default" => Self::Default,
            "override" => Self::Override,
            "check" => Self::Check,
            _ => return None,
        })
    }
}

impl Directive {
    /// The name of the directive that gives a Library's default comparison precision.
    pub(crate) const DEFAULT_PRECISION: &str = "DefaultComparisonPrecision";

    pub(crate) fn is_default_precision(&self) -> bool {
        self.name.value == Self::DEFAULT_PRECISION
    }
}

/// `library <name> [version '<version>']`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryHeader {
    pub(crate) name: QualifiedName,
    pub(crate) version: Option<Text>,
    pub(crate) range: TextRange,
}

/// `using [<namespace>.]<model> [version '<version>'] [called <alias>]`. CQL 2.0 added the
/// namespace and the alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Using {
    /// The model's own name: the last part of a qualified name.
    pub(crate) model: Text,
    /// The namespace name, the qualifiers before the model name joined by `.`, such as
    /// `hl7.fhir.us.core`.
    pub(crate) namespace: Option<String>,
    pub(crate) version: Option<Text>,
    /// The `called` local name.
    pub(crate) alias: Option<Text>,
    pub(crate) range: TextRange,
}

impl Using {
    /// The name the Library uses for the model: the `called` alias, else the model's own name.
    pub(crate) fn local_name(&self) -> &Text {
        self.alias.as_ref().unwrap_or(&self.model)
    }
}

/// `include <library> [version '<version>'] [called <alias>] [bind <tuple>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Include {
    pub(crate) library: QualifiedName,
    pub(crate) version: Option<Text>,
    pub(crate) alias: Option<Text>,
    /// The `bind` clause's tuple selector: a value for each named parameter of the included
    /// Library (CQL 2.0).
    pub(crate) bind: Option<TupleSelector>,
    /// The whole declaration, the `bind` clause included.
    pub(crate) range: TextRange,
}

impl Include {
    /// The name the including Library uses: the `called` alias, else the Library's own name.
    pub(crate) fn local_name(&self) -> &Text {
        self.alias.as_ref().unwrap_or(&self.library.name)
    }
}

/// A Library-level declaration whose name parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definition {
    pub(crate) name: Text,
    pub(crate) kind: DefinitionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DefinitionKind {
    /// `define [access] <name>: <expression>`.
    Expression(ExpressionDef),
    /// `[access] parameter <name> [<type>] [default <expression>]`.
    Parameter(ParameterDef),
    /// `[access] codesystem <name>: '<id>' [version '<version>']`.
    CodeSystem(CodeSystemDef),
    /// `[access] valueset <name>: '<id>' [version '<version>'] [codesystems { … }]`.
    ValueSet(ValueSetDef),
    /// `[access] code <name>: '<id>' from <codesystem> [display '<display>']`.
    Code(CodeDef),
    /// `[access] concept <name>: { <code>, … } [display '<display>']`; CQL 2.0 also allows
    /// `{ }`, with no codes.
    Concept(ConceptDef),
    /// `define [access] [fluent] function <name>(<operands>) [returns <type>]: <body>`. Its
    /// name joins its overload set, not the Library's namespace.
    Function(FunctionDef),
    /// The definition a `context` declaration, at this index of [`Library::contexts`], generates:
    /// the context's subject, by the context's name.
    Context(usize, TextRange),
    /// A function definition whose header or body failed, already reported. Calls to its name
    /// fail silently.
    FailedFunction,
    /// A declaration Elmforge registers by name but cannot compile yet, or one whose body
    /// failed. Either way it has already been reported, and references to it fail silently.
    Failed,
}

impl DefinitionKind {
    /// The declared access level; public for a failed declaration.
    pub(crate) fn access(&self) -> Access {
        match self {
            Self::Expression(def) => def.access,
            Self::Parameter(def) => def.access,
            Self::CodeSystem(def) => def.access,
            Self::ValueSet(def) => def.access,
            Self::Code(def) => def.access,
            Self::Concept(def) => def.access,
            Self::Function(def) => def.access,
            Self::Context(..) | Self::Failed | Self::FailedFunction => Access::Public,
        }
    }

    /// The whole declaration; empty for a failed one.
    pub(crate) fn range(&self) -> TextRange {
        match self {
            Self::Expression(def) => def.range,
            Self::Parameter(def) => def.range,
            Self::CodeSystem(def) => def.range,
            Self::ValueSet(def) => def.range,
            Self::Code(def) => def.range,
            Self::Concept(def) => def.range,
            Self::Function(def) => def.range,
            Self::Context(_, range) => *range,
            Self::Failed | Self::FailedFunction => TextRange::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpressionDef {
    pub(crate) access: Access,
    pub(crate) body: Expr,
    /// From `define` to the end of the body.
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParameterDef {
    pub(crate) access: Access,
    pub(crate) type_spec: Option<TypeSpec>,
    pub(crate) default: Option<Expr>,
    /// The whole declaration, access modifier included.
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeSystemDef {
    pub(crate) access: Access,
    pub(crate) id: Text,
    pub(crate) version: Option<Text>,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ValueSetDef {
    pub(crate) access: Access,
    pub(crate) id: Text,
    pub(crate) version: Option<Text>,
    /// The `codesystems` names, each optionally qualified by a Library alias.
    pub(crate) code_systems: Vec<QualifiedName>,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeDef {
    pub(crate) access: Access,
    pub(crate) id: Text,
    /// The `from` code system, optionally qualified by a Library alias.
    pub(crate) code_system: QualifiedName,
    pub(crate) display: Option<Text>,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConceptDef {
    pub(crate) access: Access,
    /// The codes, each optionally qualified by a Library alias; none for CQL 2.0's `{ }`.
    pub(crate) codes: Vec<QualifiedName>,
    pub(crate) display: Option<Text>,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FunctionDef {
    pub(crate) access: Access,
    pub(crate) fluent: bool,
    pub(crate) operands: Vec<OperandDef>,
    pub(crate) returns: Option<TypeSpec>,
    /// The body, or `None` for `external`.
    pub(crate) body: Option<Expr>,
    /// From `define` to the end of the body.
    pub(crate) range: TextRange,
}

/// `<name> <type>`, one function operand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OperandDef {
    pub(crate) name: Text,
    pub(crate) type_spec: TypeSpec,
}

/// `define context <name> of type <type> with key { <element>, … }` (CQL 2.0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextTypeDef {
    pub(crate) name: Text,
    /// The type of its subject.
    pub(crate) ty: QualifiedName,
    /// The path of each key element from the subject.
    pub(crate) keys: Vec<CodePath>,
    /// From `define` to the `}`.
    pub(crate) range: TextRange,
}

/// `define [access] (implicit | explicit) conversion from <type> to <type> using <function>`
/// (CQL 2.0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConversionDef {
    pub(crate) access: Access,
    /// Whether it applies without a `convert`.
    pub(crate) implicit: bool,
    pub(crate) from: TypeSpec,
    pub(crate) to: TypeSpec,
    /// The function that converts, which an include's local name may qualify.
    pub(crate) function: QualifiedName,
    /// From `define` to the function's name.
    pub(crate) range: TextRange,
}

/// `related to <context> by { <element>, … }`, a clause of a class type (CQL 2.0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextRelationship {
    pub(crate) context: QualifiedName,
    /// The path of each element from the type, in the order of the context's keys.
    pub(crate) elements: Vec<CodePath>,
    pub(crate) range: TextRange,
}

/// `define [access] type <name> [extends <type>] [{ <name> <type>, … }] [label <label>]
/// [identifier '<identifier>'] [retrievable] [primary code path <path>] <relationship>*`, a class
/// type (CQL 2.0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeDef {
    pub(crate) access: Access,
    pub(crate) name: QualifiedName,
    /// The `extends` type.
    pub(crate) base: Option<QualifiedName>,
    /// The `{` and the `}` around its elements.
    pub(crate) braces: Option<(TextRange, TextRange)>,
    /// Each element's name and type; none without braces.
    pub(crate) elements: Vec<(Text, TypeSpec)>,
    pub(crate) label: Option<Text>,
    pub(crate) identifier: Option<Text>,
    /// The `retrievable` keyword.
    pub(crate) retrievable: Option<TextRange>,
    /// The `primary code path`.
    pub(crate) code_path: Option<CodePath>,
    pub(crate) relationships: Vec<ContextRelationship>,
    /// From `define` to the last clause.
    pub(crate) range: TextRange,
}

/// A type specifier: a named type, `List<…>`, `Interval<…>`, `Tuple { … }`, or `Choice<…>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TypeSpec {
    Named(QualifiedName),
    List(Box<TypeSpec>, TextRange),
    Interval(Box<TypeSpec>, TextRange),
    /// Each element's name and type; none for CQL 2.0's `Tuple { }`.
    Tuple(Vec<(Text, TypeSpec)>, TextRange),
    Choice(Vec<TypeSpec>, TextRange),
}

impl TypeSpec {
    pub(crate) fn range(&self) -> TextRange {
        match self {
            Self::Named(name) => name.range,
            Self::List(_, range)
            | Self::Interval(_, range)
            | Self::Tuple(_, range)
            | Self::Choice(_, range) => *range,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Public,
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    Literal(Literal),
    /// An unqualified name: an identifier in any spelling, or a keyword identifier.
    Name(Text),
    Paren(Box<Paren>),
    Unary(Box<Unary>),
    Binary(Box<Binary>),
    Call(Box<Call>),
    List(Box<ListSelector>),
    /// `Interval[<low>, <high>]`, with `(` or `)` for an open bound.
    Interval(Box<IntervalSelector>),
    /// `expand <source> [per …]` or `collapse <source> [per …]`.
    SetAggregate(Box<SetAggregate>),
    If(Box<If>),
    Case(Box<Case>),
    Test(Box<Test>),
    /// `<operand> is <type>`.
    Is(Box<IsType>),
    As(Box<AsType>),
    /// `convert <operand> to <type or unit>`.
    Convert(Box<Convert>),
    Extent(Box<TypeExtent>),
    Between(Box<Between>),
    /// `<receiver>.<name>` or `<receiver>.<name>(<args>)`.
    Member(Box<Member>),
    /// `<operand>[<index>]`.
    Indexed(Box<Indexed>),
    /// `<component> from <operand>`.
    Component(Box<ComponentFrom>),
    /// `[duration in] <precisions> between <low> and <high>`, or with `difference in`.
    DurationBetween(Box<DurationBetween>),
    /// `duration in <precisions> of <interval>`, or with `difference in`.
    DurationOf(Box<DurationOf>),
    /// `<left> <timing phrase> <right>`.
    Timing(Box<Timing>),
    /// `Tuple { <name>: <value>, … }`, `{ <name>: <value>, … }`, or `{ : }`.
    Tuple(Box<TupleSelector>),
    /// `<type> { <name>: <value>, … }`.
    Instance(Box<InstanceSelector>),
    /// `Concept { } [display '<display>']`, with no codes (CQL 2.0).
    Concept(Box<ConceptSelector>),
    /// A query over one or more aliased sources.
    Query(Box<Query>),
    /// `[<type>]` or `[<type>: <terminology>]`.
    Retrieve(Box<Retrieve>),
    /// `$this`, `$index`, or `$total`.
    Special(Special, TextRange),
}

impl Expr {
    pub(crate) fn range(&self) -> TextRange {
        match self {
            Self::Literal(literal) => literal.range,
            Self::Name(name) => name.range,
            Self::Paren(paren) => paren.range,
            Self::Unary(unary) => unary.range,
            Self::Binary(binary) => binary.range,
            Self::Call(call) => call.range,
            Self::List(list) => list.range,
            Self::Interval(node) => node.range,
            Self::SetAggregate(node) => node.range,
            Self::If(node) => node.range,
            Self::Case(node) => node.range,
            Self::Test(test) => test.range,
            Self::Is(node) => node.range,
            Self::As(node) => node.range,
            Self::Convert(node) => node.range,
            Self::Extent(node) => node.range,
            Self::Between(node) => node.range,
            Self::Member(node) => node.range,
            Self::Indexed(node) => node.range,
            Self::Component(node) => node.range,
            Self::DurationBetween(node) => node.range,
            Self::DurationOf(node) => node.range,
            Self::Timing(node) => node.range,
            Self::Tuple(node) => node.range,
            Self::Instance(node) => node.range,
            Self::Concept(node) => node.range,
            Self::Query(node) => node.range,
            Self::Retrieve(node) => node.range,
            Self::Special(_, range) => *range,
        }
    }

    /// The expressions directly inside this one, in source order.
    pub(crate) fn children(&self) -> Vec<&Expr> {
        match self {
            Self::Literal(_)
            | Self::Name(_)
            | Self::Extent(_)
            | Self::Concept(_)
            | Self::Special(..) => Vec::new(),
            Self::Tuple(node) => node.elements.iter().map(|e| &e.value).collect(),
            Self::Instance(node) => node.elements.iter().map(|e| &e.value).collect(),
            Self::Query(node) => node.children(),
            Self::Retrieve(node) => {
                let terminology = node.filter.iter().map(|filter| &filter.terminology);
                node.context.iter().chain(terminology).collect()
            }
            Self::Paren(paren) => vec![&paren.inner],
            Self::Unary(unary) => vec![&unary.operand],
            Self::Binary(binary) => vec![&binary.left, &binary.right],
            Self::Call(call) => call.args.iter().collect(),
            Self::List(list) => list.elements.iter().collect(),
            Self::Interval(node) => vec![&node.low, &node.high],
            Self::SetAggregate(node) => match &node.per {
                Some(Per::Expr(per)) => vec![&node.source, per],
                _ => vec![&node.source],
            },
            Self::If(node) => vec![&node.condition, &node.then, &node.otherwise],
            Self::Case(node) => node
                .comparand
                .iter()
                .chain(node.items.iter().flat_map(|item| [&item.when, &item.then]))
                .chain([&node.otherwise])
                .collect(),
            Self::Test(test) => vec![&test.operand],
            Self::Is(node) => vec![&node.operand],
            Self::As(node) => vec![&node.operand],
            Self::Convert(node) => vec![&node.operand],
            Self::Between(node) => vec![&node.operand, &node.low, &node.high],
            Self::Member(node) => std::iter::once(&node.receiver)
                .chain(node.args.iter().flatten())
                .collect(),
            Self::Indexed(node) => vec![&node.operand, &node.index],
            Self::Component(node) => vec![&node.operand],
            Self::DurationBetween(node) => vec![&node.low, &node.high],
            Self::DurationOf(node) => vec![&node.operand],
            Self::Timing(node) => vec![&node.left, &node.right],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Literal {
    pub(crate) kind: LiteralKind,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LiteralKind {
    Boolean(bool),
    Null,
    /// The digits as written, leading zeros included.
    Integer(String),
    /// The digits as written, without the `L`.
    Long(String),
    /// The digits as written.
    Decimal(String),
    /// The value, with escapes applied.
    String(String),
    /// `@…`: a Date, `DateTime`, or Time literal, as written.
    Temporal(Box<TemporalLiteral>),
    /// `<number> <unit>`.
    Quantity(Box<QuantityLiteral>),
    /// `<quantity> : <quantity>`, whose terms may have no unit.
    Ratio(Box<[QuantityLiteral; 2]>),
}

/// Which System type a temporal literal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemporalKind {
    /// `@2014-01-25`: a year, then optionally a month and a day.
    Date,
    /// `@2014-01-25T14:30`: a date, `T`, then optionally a time and an offset.
    DateTime,
    /// `@T14:30`: an hour, then optionally a minute, a second, and a fraction.
    Time,
}

/// A digit group of a temporal literal, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Digits {
    pub(crate) text: String,
    pub(crate) range: TextRange,
}

/// A Date, `DateTime`, or Time literal, split into its parts as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TemporalLiteral {
    pub(crate) kind: TemporalKind,
    /// The year, month, day, hour, minute, and second present, in that order; a Time starts at
    /// the hour.
    pub(crate) components: Vec<Digits>,
    /// The digits after the seconds' `.`.
    pub(crate) fraction: Option<Digits>,
    pub(crate) offset: Option<Offset>,
}

/// A `DateTime` literal's timezone offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Offset {
    /// `Z`.
    Utc,
    /// `+hh:mm` or `-hh:mm`, over its whole range.
    Hours {
        negative: bool,
        hours: Digits,
        minutes: Digits,
        range: TextRange,
    },
}

/// A Quantity, or a term of a Ratio, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuantityLiteral {
    /// The digits as written.
    pub(crate) value: String,
    pub(crate) value_range: TextRange,
    pub(crate) unit: Option<Unit>,
    /// The number and its unit.
    pub(crate) range: TextRange,
}

/// The unit of a Quantity literal or of `convert … to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unit {
    /// The unit as written, quotes removed and escapes applied.
    pub(crate) text: Text,
    /// Whether it is a bare calendar-duration keyword, such as `days`, rather than a string.
    pub(crate) keyword: bool,
}

/// `( <expression> )`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Paren {
    pub(crate) inner: Expr,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Not,
    /// Prefix `+`, which leaves its operand as it is.
    Plus,
    /// Prefix `-`.
    Negate,
    /// `predecessor of`.
    Predecessor,
    /// `successor of`.
    Successor,
    /// `exists`, an `expression`-tier prefix like `not`.
    Exists,
    /// `distinct`, whose operand is a whole expression.
    Distinct,
    /// `flatten`, whose operand is a whole expression.
    Flatten,
    /// `singleton from`.
    SingletonFrom,
    /// `start of`.
    Start,
    /// `end of`.
    End,
    /// `width of`.
    Width,
    /// `point from`.
    PointFrom,
}

/// `<op> <operand>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unary {
    pub(crate) op: UnaryOp,
    pub(crate) operand: Expr,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinaryOp {
    And,
    Or,
    Xor,
    Implies,
    Equal,
    /// `!=`.
    NotEqual,
    Equivalent,
    /// `!~`.
    NotEquivalent,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    /// `div`.
    TruncatedDivide,
    /// `mod`.
    Modulo,
    /// `^`.
    Power,
    /// `&`, which treats a null operand as the empty string.
    Concatenate,
    /// `in`, membership.
    In,
    /// `contains`, membership.
    Contains,
    /// `~in`, membership by equivalence (CQL 2.0).
    EquivalentIn,
    /// `~contains`, membership by equivalence (CQL 2.0).
    EquivalentContains,
    /// `union` or `|`.
    Union,
    Intersect,
    Except,
}

/// `<left> <op> <right>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Binary {
    pub(crate) op: BinaryOp,
    /// Under 1.5, a contiguous `~contains` that could also start a 2.0 membership test.
    /// The 1.5 meaning wins when the name resolves (ADR 0010).
    pub(crate) tilde_contains: Option<TextRange>,
    pub(crate) left: Expr,
    pub(crate) right: Expr,
    /// The `<precision> of` after `in`, `contains`, `~in`, or `~contains`.
    pub(crate) precision: Option<(Precision, TextRange)>,
    /// The `all` or `all ordered` after `union`, `|`, `intersect`, or `except` (CQL 2.0).
    pub(crate) modifier: Option<(SetModifier, TextRange)>,
    pub(crate) range: TextRange,
}

/// How a set operator treats duplicates and order (the 2.0 grammar's `('all' 'ordered'?)?`).
/// Without one, the operator eliminates duplicates and need not keep order.
// spec: 04-logicalspecification#union, 09-b-cqlreference#union-1
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetModifier {
    /// `all`: keeps duplicates, in no particular order.
    All,
    /// `all ordered`: keeps duplicates, the left operand's elements in order first.
    AllOrdered,
}

/// `<name>(<args>)`, an unqualified function call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Call {
    pub(crate) name: Text,
    pub(crate) args: Vec<Expr>,
    pub(crate) range: TextRange,
}

/// `<receiver>.<name>`, with `( <args> )` for an invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Member {
    pub(crate) receiver: Expr,
    pub(crate) name: Text,
    pub(crate) args: Option<Vec<Expr>>,
    pub(crate) range: TextRange,
}

/// A date and time precision (the grammar's `dateTimePrecision`), singular or plural.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Precision {
    Year,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
}

impl Precision {
    /// The singular keyword.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Month => "month",
            Self::Week => "week",
            Self::Day => "day",
            Self::Hour => "hour",
            Self::Minute => "minute",
            Self::Second => "second",
            Self::Millisecond => "millisecond",
        }
    }
}

/// What `<component> from` extracts (the grammar's `dateTimeComponent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Component {
    Precision(Precision),
    Date,
    Time,
    TimezoneOffset,
}

/// `<component> from <operand>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ComponentFrom {
    pub(crate) component: Component,
    pub(crate) component_range: TextRange,
    pub(crate) operand: Expr,
    pub(crate) range: TextRange,
}

/// `[duration in] <precisions> between <low> and <high>`, or `difference in <precisions>
/// between <low> and <high>` when `difference`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DurationBetween {
    pub(crate) precision: Precision,
    pub(crate) difference: bool,
    pub(crate) low: Expr,
    pub(crate) high: Expr,
    pub(crate) range: TextRange,
}

/// `duration in <precisions> of <operand>`, or `difference in <precisions> of <operand>` when
/// `difference`: the periods between the interval's start and end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DurationOf {
    pub(crate) precision: Precision,
    pub(crate) difference: bool,
    pub(crate) operand: Expr,
    pub(crate) range: TextRange,
}

/// `<left> <phrase> <right>`, a timing expression. It is generic over points and intervals; the
/// checker decides what each phrase means for its operands (ADR 0002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Timing {
    pub(crate) left: Expr,
    pub(crate) phrase: TimingPhrase,
    pub(crate) right: Expr,
    pub(crate) range: TextRange,
}

/// The grammar's `concurrentWithIntervalOperatorPhrase`, `includesIntervalOperatorPhrase`,
/// `includedInIntervalOperatorPhrase`, and `beforeOrAfterIntervalOperatorPhrase`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimingPhrase {
    /// `starts`, `ends`, or `occurs` before the phrase.
    pub(crate) left_bound: Option<(PhraseBound, TextRange)>,
    pub(crate) relation: Relation,
    /// `same <precision>`, or `<precision> of` after `before`, `after`, `includes`, `included
    /// in`, or `during`.
    pub(crate) precision: Option<(Precision, TextRange)>,
    /// `start` or `end` after the phrase.
    pub(crate) right_bound: Option<(PhraseBound, TextRange)>,
    pub(crate) range: TextRange,
}

/// Which part of an operand a timing phrase compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhraseBound {
    /// `starts` or `start`.
    Start,
    /// `ends` or `end`.
    End,
    /// `occurs`, which changes nothing.
    Occurs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Relation {
    /// `same as`, `same or before`, or `same or after`.
    Same(SameRelation),
    /// `[on or] before`, `before [or on]`, and the `after` forms, optionally after an offset.
    BeforeOrAfter {
        before: bool,
        /// `on or` or `or on`.
        inclusive: bool,
        offset: Option<QuantityOffset>,
    },
    /// `[properly] includes`.
    Includes { proper: bool },
    /// `[properly] included in` or `[properly] during`.
    IncludedIn { proper: bool },
    /// `[properly] within <quantity> of`.
    Within {
        proper: bool,
        quantity: QuantityLiteral,
    },
    /// `meets`, `meets before`, or `meets after`.
    Meets(Option<Side>),
    /// `overlaps`, `overlaps before`, or `overlaps after`.
    Overlaps(Option<Side>),
    /// `starts` as the whole phrase: the operands start together.
    Starts,
    /// `ends` as the whole phrase: the operands end together.
    Ends,
}

/// `before` or `after` after `meets` or `overlaps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Before,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SameRelation {
    As,
    OrBefore,
    OrAfter,
}

/// `<quantity> [or more | or less]` or `(more than | less than) <quantity>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuantityOffset {
    pub(crate) quantity: QuantityLiteral,
    pub(crate) qualifier: Option<(OffsetQualifier, TextRange)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OffsetQualifier {
    OrMore,
    OrLess,
    MoreThan,
    LessThan,
}

/// `<operand>[<index>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Indexed {
    pub(crate) operand: Expr,
    pub(crate) index: Expr,
    pub(crate) range: TextRange,
}

/// `{ <element>, ... }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListSelector {
    /// The `T` of `List<T> { … }`.
    pub(crate) element_type: Option<TypeSpec>,
    pub(crate) elements: Vec<Expr>,
    pub(crate) range: TextRange,
}

/// `Interval[<low>, <high>]`, with `(` or `)` for an open bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IntervalSelector {
    pub(crate) low: Expr,
    pub(crate) low_closed: bool,
    pub(crate) high: Expr,
    pub(crate) high_closed: bool,
    pub(crate) range: TextRange,
}

/// `expand <source> [per …]`, or `collapse <source> [per …]` when `collapse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SetAggregate {
    pub(crate) collapse: bool,
    pub(crate) source: Expr,
    pub(crate) per: Option<Per>,
    pub(crate) range: TextRange,
}

/// What follows `per`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Per {
    /// A precision keyword, such as `day`.
    Precision(Precision, TextRange),
    Expr(Expr),
}

/// `if <condition> then <then> else <otherwise>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct If {
    pub(crate) condition: Expr,
    pub(crate) then: Expr,
    pub(crate) otherwise: Expr,
    pub(crate) range: TextRange,
}

/// `case [<comparand>] (when <when> then <then>)+ else <otherwise> end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Case {
    pub(crate) comparand: Option<Expr>,
    pub(crate) items: Vec<CaseItem>,
    pub(crate) otherwise: Expr,
    pub(crate) range: TextRange,
}

/// `when <when> then <then>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CaseItem {
    pub(crate) when: Expr,
    pub(crate) then: Expr,
    pub(crate) range: TextRange,
}

/// What `is [not]` tests for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TestKind {
    Null,
    True,
    False,
}

/// `<operand> is [not] (null | true | false)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Test {
    pub(crate) operand: Expr,
    pub(crate) kind: TestKind,
    pub(crate) negated: bool,
    pub(crate) range: TextRange,
}

/// `<operand> is <type>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IsType {
    pub(crate) operand: Expr,
    pub(crate) type_spec: TypeSpec,
    pub(crate) range: TextRange,
}

/// `<operand> as <type>`, or `cast <operand> as <type>` when `strict`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AsType {
    pub(crate) operand: Expr,
    pub(crate) type_spec: TypeSpec,
    pub(crate) strict: bool,
    pub(crate) range: TextRange,
}

/// `convert <operand> to <target>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Convert {
    pub(crate) operand: Expr,
    pub(crate) target: ConvertTarget,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConvertTarget {
    Type(TypeSpec),
    Unit(Unit),
}

/// `<operand> [properly] between <low> and <high>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Between {
    pub(crate) operand: Expr,
    pub(crate) low: Expr,
    pub(crate) high: Expr,
    /// `properly between`, which excludes both bounds.
    pub(crate) proper: bool,
    pub(crate) range: TextRange,
}

/// `minimum <type>` or `maximum <type>`, with a named type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeExtent {
    pub(crate) maximum: bool,
    pub(crate) type_name: QualifiedName,
    pub(crate) range: TextRange,
}

/// `Tuple { … }` or `{ … }`; no elements for `{ : }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TupleSelector {
    pub(crate) elements: Vec<ElementSelector>,
    pub(crate) range: TextRange,
}

/// `<type> { … }`, a selector of a class type's instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstanceSelector {
    pub(crate) type_name: QualifiedName,
    pub(crate) elements: Vec<ElementSelector>,
    pub(crate) range: TextRange,
}

/// `Concept { } [display '<display>']`: a Concept selector with no codes (CQL 2.0). A Concept
/// selector with codes is not parsed yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConceptSelector {
    pub(crate) display: Option<Text>,
    pub(crate) range: TextRange,
}

/// `<name>: <value>`, one element of a tuple or instance selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ElementSelector {
    pub(crate) name: Text,
    pub(crate) value: Expr,
}

/// An iteration accessor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Special {
    /// `$this`, the current element.
    This,
    /// `$index`, the 0-based index of the current iteration.
    Index,
    /// `$total`, the accumulator of an aggregation.
    Total,
}

/// `[from] <source> <alias>, … [let …] [with|without …]* [where …] [return …|aggregate …]
/// [sort …]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query {
    /// The primary sources, in order; only a query starting with `from` has more than one.
    pub(crate) sources: Vec<AliasedSource>,
    pub(crate) lets: Vec<LetItem>,
    pub(crate) relationships: Vec<Relationship>,
    pub(crate) r#where: Option<Expr>,
    pub(crate) result: Option<QueryResult>,
    pub(crate) sort: Option<Sort>,
    pub(crate) range: TextRange,
}

impl Query {
    /// The expressions directly inside the query, in source order.
    fn children(&self) -> Vec<&Expr> {
        let mut children: Vec<&Expr> = self.sources.iter().map(|s| &s.source).collect();
        children.extend(self.lets.iter().map(|item| &item.value));
        for relationship in &self.relationships {
            children.extend([&relationship.source.source, &relationship.such_that]);
        }
        children.extend(&self.r#where);
        match &self.result {
            Some(QueryResult::Return(clause)) => children.push(&clause.value),
            Some(QueryResult::Aggregate(clause)) => {
                children.extend(&clause.starting);
                children.push(&clause.value);
            }
            None => {}
        }
        if let Some(Sort {
            by: SortBy::Items(items),
            ..
        }) = &self.sort
        {
            children.extend(items.iter().map(|item| &item.key));
        }
        children
    }
}

/// `[<type>]` or `[<type>: <terminology>]`, either with `<context> ->` before the type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Retrieve {
    /// The related context, a name, qualified or not.
    pub(crate) context: Option<Expr>,
    pub(crate) type_name: QualifiedName,
    pub(crate) filter: Option<TerminologyFilter>,
    pub(crate) range: TextRange,
}

/// `<path> <comparator> <terminology>`, or the terminology alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TerminologyFilter {
    pub(crate) path: Option<(CodePath, CodeComparator)>,
    pub(crate) terminology: Expr,
    /// Under 1.5, a contiguous `~contains` after the path that the 1.5 grammar reads as `~` and a
    /// terminology that starts with the name `contains`. That reading wins when the name resolves
    /// (ADR 0010).
    pub(crate) tilde_contains: Option<TextRange>,
}

/// The path of a code, such as `code.coding[0]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodePath {
    pub(crate) steps: Vec<PathStep>,
    pub(crate) range: TextRange,
}

impl CodePath {
    /// The path that a Model Info writes as element names joined by `.`, at `range`.
    pub(crate) fn dotted(path: &str, range: TextRange) -> Self {
        let step = |name: &str| {
            PathStep::Element(Text {
                value: name.to_owned(),
                range,
            })
        };
        Self {
            steps: path.split('.').map(step).collect(),
            range,
        }
    }

    /// The same path with every part at `range`.
    pub(crate) fn at(mut self, range: TextRange) -> Self {
        self.range = range;
        for step in &mut self.steps {
            let (PathStep::Element(name) | PathStep::Index(name)) = step;
            name.range = range;
        }
        self
    }

    /// The names of its elements; `None` when it has an index.
    pub(crate) fn names(&self) -> Option<Vec<&Text>> {
        let names = self.steps.iter().map(|step| match step {
            PathStep::Element(name) => Some(name),
            PathStep::Index(_) => None,
        });
        names.collect()
    }

    /// The path as ELM writes it.
    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        for step in &self.steps {
            match step {
                PathStep::Element(name) => {
                    if !text.is_empty() {
                        text.push('.');
                    }
                    text.push_str(&name.value);
                }
                PathStep::Index(index) => {
                    text.push('[');
                    text.push_str(&index.value);
                    text.push(']');
                }
            }
        }
        text
    }
}

/// One step of a [`CodePath`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PathStep {
    Element(Text),
    /// `[<index>]`, with the index, a number or a string literal, as written.
    Index(Text),
}

/// How a retrieve compares codes (04-logicalspecification#codecomparator).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeComparator {
    In,
    Equal,
    Equivalent,
    /// `contains`, list membership by equality (CQL 2.0).
    Contains,
    /// `~in`, membership by equivalence (CQL 2.0).
    EquivalentIn,
    /// `~contains`, membership by equivalence, the converse of `~in` (CQL 2.0).
    EquivalentContains,
}

impl CodeComparator {
    /// The comparator as ELM names it.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::In => "in",
            Self::Equal => "=",
            Self::Equivalent => "~",
            Self::Contains => "contains",
            Self::EquivalentIn => "~in",
            Self::EquivalentContains => "~contains",
        }
    }

    /// The first Language Version whose grammar has the comparator. The 1.5.3 `codeComparator`
    /// rule has only `in`, `=`, and `~`.
    pub(crate) fn since(self) -> LanguageVersion {
        match self {
            Self::In | Self::Equal | Self::Equivalent => LanguageVersion::V1_5,
            Self::Contains | Self::EquivalentIn | Self::EquivalentContains => LanguageVersion::V2_0,
        }
    }
}

/// `<source> <alias>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AliasedSource {
    pub(crate) source: Expr,
    pub(crate) alias: Text,
}

impl AliasedSource {
    pub(crate) fn range(&self) -> TextRange {
        self.source.range().cover(self.alias.range)
    }
}

/// `<name>: <value>`, one item of a `let` clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LetItem {
    pub(crate) name: Text,
    pub(crate) value: Expr,
}

/// `with <source> <alias> such that <condition>`, or `without` when `without`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Relationship {
    pub(crate) without: bool,
    pub(crate) source: AliasedSource,
    pub(crate) such_that: Expr,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QueryResult {
    Return(ReturnClause),
    Aggregate(AggregateClause),
}

/// `return [all|distinct] <value>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReturnClause {
    /// `Some(false)` for `all`, `Some(true)` for `distinct`, `None` when neither is written.
    pub(crate) distinct: Option<bool>,
    pub(crate) value: Expr,
    pub(crate) range: TextRange,
}

/// `aggregate [all|distinct] <name> [starting <starting>]: <value>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AggregateClause {
    pub(crate) distinct: Option<bool>,
    pub(crate) name: Text,
    pub(crate) starting: Option<Expr>,
    pub(crate) value: Expr,
    pub(crate) range: TextRange,
}

/// `sort <direction>` or `sort by <item>, …`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sort {
    pub(crate) by: SortBy,
    pub(crate) range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SortBy {
    /// `sort asc`: the elements themselves.
    Direction(SortDirection, TextRange),
    Items(Vec<SortItem>),
}

/// `<key> [<direction>]`, whose key is an `expressionTerm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SortItem {
    pub(crate) key: Expr,
    pub(crate) direction: Option<SortDirection>,
    pub(crate) range: TextRange,
}

/// A sort direction as spelled, which ELM keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortDirection {
    Asc,
    Ascending,
    Desc,
    Descending,
}

/// `(<qualifier> '.')* <name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QualifiedName {
    pub(crate) qualifiers: Vec<Text>,
    pub(crate) name: Text,
    pub(crate) range: TextRange,
}

impl QualifiedName {
    /// The namespace name a host sees for a qualified model or Library.
    pub(crate) fn namespace(&self) -> Option<String> {
        (!self.qualifiers.is_empty()).then(|| {
            self.qualifiers
                .iter()
                .map(|part| part.value.as_str())
                .collect::<Vec<_>>()
                .join(".")
        })
    }

    /// The whole name, its parts joined by `.`.
    pub(crate) fn dotted(&self) -> String {
        self.dotted_after(0)
    }

    /// The name without its first `skipped` qualifiers, its parts joined by `.`.
    pub(crate) fn dotted_after(&self, skipped: usize) -> String {
        self.qualifiers
            .iter()
            .skip(skipped)
            .chain([&self.name])
            .map(|part| part.value.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }
}

/// An identifier or string, with quotes removed and escapes applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) value: String,
    pub(crate) range: TextRange,
}

/// The names of a dotted chain of bare names, `A` or `A.B.C`, such as the qualifiers of a type
/// name that an instance selector's `{` follows. `None` for anything else.
pub(crate) fn dotted_names(expr: &Expr) -> Option<Vec<Text>> {
    match expr {
        Expr::Name(name) => Some(vec![name.clone()]),
        Expr::Member(member) if member.args.is_none() => {
            let mut names = dotted_names(&member.receiver)?;
            names.push(member.name.clone());
            Some(names)
        }
        _ => None,
    }
}
