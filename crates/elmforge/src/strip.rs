//! The strip pass: drops the metadata that [`Options`] turns off (ADR 0004).
//!
//! It visits exactly the node kinds lowering builds. A node kind it does not know means lowering
//! grew without it, so it is reported as an `internal` error rather than left half-stripped.

use elmforge_elm::{
    AnyAliasedQuerySource, AnyExpressionDef, AnyInfoDef, Expression, Library, NamedTypeSpecifier,
    QName, RelationshipClause, SortByItem, TypeSpecifier,
};

use crate::options::Options;

/// The metadata fields every ELM element carries.
struct Metadata<'a> {
    local_id: &'a mut Option<String>,
    locator: &'a mut Option<String>,
    result_type_name: &'a mut Option<QName>,
    result_type_specifier: &'a mut Option<TypeSpecifier>,
}

impl Metadata<'_> {
    fn strip(self, options: &Options) {
        if !options.local_ids {
            *self.local_id = None;
        }
        if !options.locators {
            *self.locator = None;
        }
        if !options.result_types {
            *self.result_type_name = None;
            *self.result_type_specifier = None;
        }
    }
}

macro_rules! metadata {
    ($node:expr) => {
        Metadata {
            local_id: &mut $node.local_id,
            locator: &mut $node.locator,
            result_type_name: &mut $node.result_type_name,
            result_type_specifier: &mut $node.result_type_specifier,
        }
    };
}

/// Strips `library` in place. `Err` names an ELM node kind this pass does not know.
pub(crate) fn strip(library: &mut Library, options: &Options) -> Result<(), &'static str> {
    metadata!(library).strip(options);
    strip_headers(library, options)?;
    for parameter in library
        .parameters
        .iter_mut()
        .flat_map(|parameters| &mut parameters.def)
    {
        metadata!(parameter).strip(options);
        for specifier in parameter
            .result_type_specifier
            .iter_mut()
            .chain(&mut parameter.parameter_type_specifier)
        {
            strip_specifier(specifier, options);
        }
        if let Some(default) = &mut parameter.default {
            strip_expression(default, options)?;
        }
    }
    for code_system in library
        .code_systems
        .iter_mut()
        .flat_map(|code_systems| &mut code_systems.def)
    {
        metadata!(code_system).strip(options);
    }
    for value_set in library
        .value_sets
        .iter_mut()
        .flat_map(|value_sets| &mut value_sets.def)
    {
        metadata!(value_set).strip(options);
        for reference in &mut value_set.code_system {
            metadata!(reference).strip(options);
        }
    }
    for code in library.codes.iter_mut().flat_map(|codes| &mut codes.def) {
        metadata!(code).strip(options);
        if let Some(reference) = &mut code.code_system {
            metadata!(reference).strip(options);
        }
    }
    for concept in library
        .concepts
        .iter_mut()
        .flat_map(|concepts| &mut concepts.def)
    {
        metadata!(concept).strip(options);
        for reference in &mut concept.code {
            metadata!(reference).strip(options);
        }
    }
    for statement in library
        .statements
        .iter_mut()
        .flat_map(|statements| &mut statements.def)
    {
        match statement {
            AnyExpressionDef::ExpressionDef(def) => {
                metadata!(def).strip(options);
                if let Some(specifier) = &mut def.result_type_specifier {
                    strip_specifier(specifier, options);
                }
                if let Some(expression) = &mut def.expression {
                    strip_expression(expression, options)?;
                }
            }
            AnyExpressionDef::FunctionDef(def) => {
                metadata!(def).strip(options);
                if let Some(specifier) = &mut def.result_type_specifier {
                    strip_specifier(specifier, options);
                }
                for operand in &mut def.operand {
                    metadata!(operand).strip(options);
                    if let Some(specifier) = &mut operand.operand_type_specifier {
                        strip_specifier(specifier, options);
                    }
                }
                if let Some(expression) = &mut def.expression {
                    strip_expression(expression, options)?;
                }
            }
        }
    }
    Ok(())
}

/// Strips one expression and everything under it, without recursion: each node strips its own
/// metadata and leaves its operands on a worklist.
fn strip_expression(expression: &mut Expression, options: &Options) -> Result<(), &'static str> {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        strip_node(expression, options, &mut pending)?;
    }
    Ok(())
}

/// Strips one node's own metadata and pushes the expressions directly under it onto `pending`.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per ELM node kind lowering builds, each naming its operands"
)]
fn strip_node<'a>(
    expression: &'a mut Expression,
    options: &Options,
    pending: &mut Vec<&'a mut Expression>,
) -> Result<(), &'static str> {
    macro_rules! node {
        ($node:expr) => {{
            let node = $node;
            metadata!(node).strip(options);
            if let Some(specifier) = &mut node.result_type_specifier {
                strip_specifier(specifier, options);
            }
            node
        }};
    }
    // A query clause: its own metadata and result type, but no operands of its own.
    macro_rules! clause {
        ($clause:expr) => {{
            let clause = $clause;
            metadata!(clause).strip(options);
            if let Some(specifier) = &mut clause.result_type_specifier {
                strip_specifier(specifier, options);
            }
        }};
    }
    macro_rules! invocation {
        ($node:expr, unary) => {{
            let node = node!($node);
            strip_signature(&mut node.signature, options);
            pending.push(&mut node.operand);
        }};
        ($node:expr, many) => {{
            let node = node!($node);
            strip_signature(&mut node.signature, options);
            pending.extend(node.operand.iter_mut());
        }};
    }
    // An invocation whose operands are named fields: the required ones, then, after `;`, the
    // optional ones.
    macro_rules! named {
        ($node:expr, $($required:ident),+ $(; $($optional:ident),+)?) => {{
            let node = node!($node);
            strip_signature(&mut node.signature, options);
            $(pending.push(&mut node.$required);)+
            $($(if let Some(component) = &mut node.$optional {
                pending.push(component);
            })+)?
        }};
    }
    match expression {
        Expression::Literal(node) => {
            node!(node);
        }
        Expression::Null(node) => {
            node!(node);
        }
        Expression::Quantity(node) => {
            node!(node);
        }
        Expression::Ratio(node) => {
            let node = node!(node);
            for term in [&mut node.numerator, &mut node.denominator] {
                metadata!(term).strip(options);
            }
        }
        Expression::ExpressionRef(node) => {
            node!(node);
        }
        Expression::ParameterRef(node) => {
            node!(node);
        }
        Expression::OperandRef(node) => {
            node!(node);
        }
        Expression::FunctionRef(node) => invocation!(node, many),
        Expression::CodeSystemRef(node) => {
            node!(node);
        }
        Expression::ValueSetRef(node) => {
            node!(node);
        }
        Expression::CodeRef(node) => {
            node!(node);
        }
        Expression::ConceptRef(node) => {
            node!(node);
        }
        Expression::MinValue(node) => {
            node!(node);
        }
        Expression::MaxValue(node) => {
            node!(node);
        }
        Expression::Not(node) => invocation!(node, unary),
        Expression::IsNull(node) => invocation!(node, unary),
        Expression::IsTrue(node) => invocation!(node, unary),
        Expression::IsFalse(node) => invocation!(node, unary),
        Expression::Negate(node) => invocation!(node, unary),
        Expression::Abs(node) => invocation!(node, unary),
        Expression::Ceiling(node) => invocation!(node, unary),
        Expression::Floor(node) => invocation!(node, unary),
        Expression::Truncate(node) => invocation!(node, unary),
        Expression::Exp(node) => invocation!(node, unary),
        Expression::Ln(node) => invocation!(node, unary),
        Expression::Precision(node) => invocation!(node, unary),
        Expression::Predecessor(node) => invocation!(node, unary),
        Expression::Successor(node) => invocation!(node, unary),
        Expression::ToDecimal(node) => invocation!(node, unary),
        Expression::ToLong(node) => invocation!(node, unary),
        Expression::ConvertsToBoolean(node) => invocation!(node, unary),
        Expression::ConvertsToDate(node) => invocation!(node, unary),
        Expression::ConvertsToDateTime(node) => invocation!(node, unary),
        Expression::ConvertsToDecimal(node) => invocation!(node, unary),
        Expression::ConvertsToInteger(node) => invocation!(node, unary),
        Expression::ConvertsToLong(node) => invocation!(node, unary),
        Expression::ConvertsToQuantity(node) => invocation!(node, unary),
        Expression::ConvertsToRatio(node) => invocation!(node, unary),
        Expression::ConvertsToString(node) => invocation!(node, unary),
        Expression::ConvertsToTime(node) => invocation!(node, unary),
        Expression::ToBoolean(node) => invocation!(node, unary),
        Expression::ToChars(node) => invocation!(node, unary),
        Expression::ToConcept(node) => invocation!(node, unary),
        Expression::ToDate(node) => invocation!(node, unary),
        Expression::ToDateTime(node) => invocation!(node, unary),
        Expression::ToInteger(node) => invocation!(node, unary),
        Expression::ToQuantity(node) => invocation!(node, unary),
        Expression::ToRatio(node) => invocation!(node, unary),
        Expression::ToString(node) => invocation!(node, unary),
        Expression::ToTime(node) => invocation!(node, unary),
        Expression::CanConvertQuantity(node) => invocation!(node, many),
        Expression::Comparable(node) => invocation!(node, many),
        Expression::ConvertQuantity(node) => invocation!(node, many),
        Expression::Is(node) => {
            if let Some(specifier) = &mut node.is_type_specifier {
                strip_specifier(specifier, options);
            }
            invocation!(node, unary);
        }
        Expression::As(node) => {
            if let Some(specifier) = &mut node.as_type_specifier {
                strip_specifier(specifier, options);
            }
            invocation!(node, unary);
        }
        Expression::Round(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            pending.push(&mut node.operand);
            if let Some(precision) = &mut node.precision {
                pending.push(precision);
            }
        }
        Expression::And(node) => invocation!(node, many),
        Expression::Or(node) => invocation!(node, many),
        Expression::Xor(node) => invocation!(node, many),
        Expression::Implies(node) => invocation!(node, many),
        Expression::Equal(node) => invocation!(node, many),
        Expression::Equivalent(node) => invocation!(node, many),
        Expression::Less(node) => invocation!(node, many),
        Expression::LessOrEqual(node) => invocation!(node, many),
        Expression::Greater(node) => invocation!(node, many),
        Expression::GreaterOrEqual(node) => invocation!(node, many),
        Expression::Add(node) => invocation!(node, many),
        Expression::Subtract(node) => invocation!(node, many),
        Expression::Multiply(node) => invocation!(node, many),
        Expression::Divide(node) => invocation!(node, many),
        Expression::TruncatedDivide(node) => invocation!(node, many),
        Expression::Modulo(node) => invocation!(node, many),
        Expression::Power(node) => invocation!(node, many),
        Expression::Log(node) => invocation!(node, many),
        Expression::LowBoundary(node) => invocation!(node, many),
        Expression::HighBoundary(node) => invocation!(node, many),
        Expression::Coalesce(node) => invocation!(node, many),
        Expression::Date(node) => named!(node, year; month, day),
        Expression::DateTime(node) => named!(
            node,
            year;
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
            timezone_offset
        ),
        Expression::Time(node) => named!(node, hour; minute, second, millisecond),
        Expression::Message(node) => named!(node, source; condition, code, severity, message),
        Expression::Now(node) => strip_signature(&mut node!(node).signature, options),
        Expression::Today(node) => strip_signature(&mut node!(node).signature, options),
        Expression::TimeOfDay(node) => strip_signature(&mut node!(node).signature, options),
        Expression::DateFrom(node) => invocation!(node, unary),
        Expression::DurationBetween(node) => invocation!(node, many),
        Expression::SameAs(node) => invocation!(node, many),
        Expression::SameOrBefore(node) => invocation!(node, many),
        Expression::SameOrAfter(node) => invocation!(node, many),
        Expression::Before(node) => invocation!(node, many),
        Expression::After(node) => invocation!(node, many),
        Expression::DifferenceBetween(node) => invocation!(node, many),
        Expression::TimeFrom(node) => invocation!(node, unary),
        Expression::TimezoneOffsetFrom(node) => invocation!(node, unary),
        Expression::DateTimeComponentFrom(node) => invocation!(node, unary),
        Expression::Length(node) => invocation!(node, unary),
        Expression::Upper(node) => invocation!(node, unary),
        Expression::Lower(node) => invocation!(node, unary),
        Expression::Concatenate(node) => invocation!(node, many),
        Expression::Indexer(node) => invocation!(node, many),
        Expression::StartsWith(node) => invocation!(node, many),
        Expression::EndsWith(node) => invocation!(node, many),
        Expression::Matches(node) => invocation!(node, many),
        Expression::ReplaceMatches(node) => invocation!(node, many),
        Expression::Subsumes(node) => invocation!(node, many),
        Expression::SubsumedBy(node) => invocation!(node, many),
        Expression::InValueSet(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            pending.push(&mut node.code);
            if let Some(value_set) = &mut node.valueset {
                clause!(value_set);
            }
            if let Some(value_set) = &mut node.valueset_expression {
                pending.push(value_set);
            }
        }
        Expression::AnyInValueSet(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            pending.push(&mut node.codes);
            if let Some(set) = &mut node.valueset {
                clause!(set);
            }
            if let Some(set) = &mut node.valueset_expression {
                pending.push(set);
            }
        }
        Expression::InCodeSystem(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            pending.push(&mut node.code);
            if let Some(set) = &mut node.codesystem {
                clause!(set);
            }
            if let Some(set) = &mut node.codesystem_expression {
                pending.push(set);
            }
        }
        Expression::AnyInCodeSystem(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            pending.push(&mut node.codes);
            if let Some(set) = &mut node.codesystem {
                clause!(set);
            }
            if let Some(set) = &mut node.codesystem_expression {
                pending.push(set);
            }
        }
        Expression::ValueSetContains(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            if let Some(value_set) = &mut node.valueset {
                clause!(value_set);
            }
            if let Some(value_set) = &mut node.valueset_expression {
                pending.push(value_set);
            }
            pending.push(&mut node.code);
        }
        Expression::ValueSetContainsAny(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            if let Some(set) = &mut node.valueset {
                clause!(set);
            }
            if let Some(set) = &mut node.valueset_expression {
                pending.push(set);
            }
            pending.push(&mut node.codes);
        }
        Expression::CodeSystemContains(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            if let Some(set) = &mut node.codesystem {
                clause!(set);
            }
            if let Some(set) = &mut node.codesystem_expression {
                pending.push(set);
            }
            pending.push(&mut node.code);
        }
        Expression::CodeSystemContainsAny(node) => {
            let node = node!(node);
            strip_signature(&mut node.signature, options);
            if let Some(set) = &mut node.codesystem {
                clause!(set);
            }
            if let Some(set) = &mut node.codesystem_expression {
                pending.push(set);
            }
            pending.push(&mut node.codes);
        }
        Expression::Retrieve(node) => {
            let node = node!(node);
            for operand in [&mut node.codes, &mut node.context].into_iter().flatten() {
                pending.push(operand);
            }
        }
        Expression::ToList(node) => invocation!(node, unary),
        Expression::CalculateAge(node) => invocation!(node, unary),
        Expression::CalculateAgeAt(node) => invocation!(node, many),
        Expression::Combine(node) => named!(node, source; separator),
        Expression::Split(node) => named!(node, string_to_split; separator),
        Expression::SplitOnMatches(node) => named!(node, string_to_split, separator_pattern),
        Expression::PositionOf(node) => named!(node, pattern, string),
        Expression::LastPositionOf(node) => named!(node, pattern, string),
        Expression::Substring(node) => named!(node, string_to_sub, start_index; length),
        Expression::List(node) => {
            let node = node!(node);
            pending.extend(node.element.iter_mut());
        }
        Expression::If(node) => {
            let node = node!(node);
            pending.push(&mut node.condition);
            pending.push(&mut node.then);
            pending.push(&mut node.r#else);
        }
        Expression::Case(node) => {
            let node = node!(node);
            if let Some(comparand) = &mut node.comparand {
                pending.push(comparand);
            }
            for item in &mut node.case_item {
                metadata!(item).strip(options);
                pending.push(&mut item.when);
                pending.push(&mut item.then);
            }
            pending.push(&mut node.r#else);
        }
        Expression::Contains(node) => invocation!(node, many),
        Expression::In(node) => invocation!(node, many),
        Expression::EquivalentContains(node) => invocation!(node, many),
        Expression::EquivalentIn(node) => invocation!(node, many),
        Expression::Includes(node) => invocation!(node, many),
        Expression::IncludedIn(node) => invocation!(node, many),
        Expression::ProperContains(node) => invocation!(node, many),
        Expression::ProperIn(node) => invocation!(node, many),
        Expression::ProperIncludes(node) => invocation!(node, many),
        Expression::ProperIncludedIn(node) => invocation!(node, many),
        Expression::Union(node) => invocation!(node, many),
        Expression::Intersect(node) => invocation!(node, many),
        Expression::Except(node) => invocation!(node, many),
        Expression::Distinct(node) => invocation!(node, unary),
        Expression::Exists(node) => invocation!(node, unary),
        Expression::Flatten(node) => invocation!(node, unary),
        Expression::SingletonFrom(node) => invocation!(node, unary),
        Expression::First(node) => named!(node, source),
        Expression::Last(node) => named!(node, source),
        Expression::Children(node) => named!(node, source),
        Expression::Descendents(node) => named!(node, source),
        Expression::Descendants(node) => named!(node, source),
        Expression::IndexOf(node) => named!(node, source, element),
        Expression::Slice(node) => named!(node, source, start_index, end_index),
        Expression::Repeat(node) => {
            let node = node!(node);
            pending.push(&mut node.source);
            pending.push(&mut node.element);
        }
        Expression::Total(node) => {
            node!(node);
        }
        Expression::Aggregate(node) => named!(node, source, iteration; initial_value),
        Expression::AllTrue(node) => named!(node, source),
        Expression::AnyTrue(node) => named!(node, source),
        Expression::Avg(node) => named!(node, source),
        Expression::Count(node) => named!(node, source),
        Expression::GeometricMean(node) => named!(node, source),
        Expression::Max(node) => named!(node, source),
        Expression::Min(node) => named!(node, source),
        Expression::Median(node) => named!(node, source),
        Expression::Mode(node) => named!(node, source),
        Expression::PopulationStdDev(node) => named!(node, source),
        Expression::PopulationVariance(node) => named!(node, source),
        Expression::Product(node) => named!(node, source),
        Expression::StdDev(node) => named!(node, source),
        Expression::Sum(node) => named!(node, source),
        Expression::Variance(node) => named!(node, source),
        Expression::AliasRef(node) => {
            node!(node);
        }
        Expression::Interval(node) => {
            let node = node!(node);
            for bound in [
                &mut node.low,
                &mut node.low_closed_expression,
                &mut node.high,
                &mut node.high_closed_expression,
            ]
            .into_iter()
            .flatten()
            {
                pending.push(bound);
            }
        }
        Expression::Property(node) => {
            let node = node!(node);
            if let Some(source) = &mut node.source {
                pending.push(source);
            }
        }
        Expression::Start(node) => invocation!(node, unary),
        Expression::End(node) => invocation!(node, unary),
        Expression::Width(node) => invocation!(node, unary),
        Expression::Size(node) => invocation!(node, unary),
        Expression::PointFrom(node) => invocation!(node, unary),
        Expression::Collapse(node) => invocation!(node, many),
        Expression::Expand(node) => invocation!(node, many),
        Expression::Starts(node) => invocation!(node, many),
        Expression::Ends(node) => invocation!(node, many),
        Expression::Meets(node) => invocation!(node, many),
        Expression::MeetsBefore(node) => invocation!(node, many),
        Expression::MeetsAfter(node) => invocation!(node, many),
        Expression::Overlaps(node) => invocation!(node, many),
        Expression::OverlapsBefore(node) => invocation!(node, many),
        Expression::OverlapsAfter(node) => invocation!(node, many),
        Expression::QueryLetRef(node) => {
            node!(node);
        }
        Expression::IdentifierRef(node) => {
            node!(node);
        }
        Expression::Iteration(node) => {
            node!(node);
        }
        Expression::Tuple(node) => {
            let node = node!(node);
            pending.extend(node.element.iter_mut().map(|element| &mut *element.value));
        }
        Expression::Instance(node) => {
            let node = node!(node);
            pending.extend(node.element.iter_mut().map(|element| &mut *element.value));
        }
        Expression::Concept(node) => {
            let node = node!(node);
            for code in &mut node.code {
                metadata!(code).strip(options);
                metadata!(code.system).strip(options);
            }
        }
        Expression::Query(node) => {
            let node = node!(node);
            for source in &mut node.source {
                let AnyAliasedQuerySource::AliasedQuerySource(source) = source else {
                    return Err("this query source");
                };
                clause!(&mut *source);
                pending.push(&mut source.expression);
            }
            for item in &mut node.r#let {
                clause!(&mut *item);
                pending.push(&mut item.expression);
            }
            for relationship in &mut node.relationship {
                let (expression, such_that) = match relationship {
                    RelationshipClause::With(with) => {
                        clause!(&mut *with);
                        (&mut with.expression, &mut with.such_that)
                    }
                    RelationshipClause::Without(without) => {
                        clause!(&mut *without);
                        (&mut without.expression, &mut without.such_that)
                    }
                };
                pending.push(expression);
                pending.push(such_that);
            }
            if let Some(condition) = &mut node.r#where {
                pending.push(condition);
            }
            if let Some(clause) = &mut node.r#return {
                clause!(&mut *clause);
                pending.push(&mut clause.expression);
            }
            if let Some(clause) = &mut node.aggregate {
                clause!(&mut *clause);
                if let Some(starting) = &mut clause.starting {
                    pending.push(starting);
                }
                pending.push(&mut clause.expression);
            }
            if let Some(clause) = &mut node.sort {
                clause!(&mut *clause);
                for item in &mut clause.by {
                    match item {
                        SortByItem::ByDirection(item) => {
                            clause!(&mut *item);
                        }
                        SortByItem::ByColumn(item) => {
                            clause!(&mut *item);
                        }
                        SortByItem::ByExpression(item) => {
                            clause!(&mut *item);
                            pending.push(&mut item.expression);
                        }
                    }
                }
            }
        }
        _ => return Err("this expression"),
    }
    Ok(())
}

/// Strips the `using`, `include`, and `context` declarations, and each include's bound values.
fn strip_headers(library: &mut Library, options: &Options) -> Result<(), &'static str> {
    for directive in library
        .directives
        .iter_mut()
        .flat_map(|directives| &mut directives.def)
    {
        metadata!(directive).strip(options);
    }
    for using in library.usings.iter_mut().flat_map(|usings| &mut usings.def) {
        metadata!(using).strip(options);
    }
    for include in library
        .includes
        .iter_mut()
        .flat_map(|includes| &mut includes.def)
    {
        metadata!(include).strip(options);
        if let Some(bind) = &mut include.bind {
            metadata!(bind).strip(options);
            if let Some(specifier) = &mut bind.result_type_specifier {
                strip_specifier(specifier, options);
            }
            for element in &mut bind.element {
                strip_expression(&mut element.value, options)?;
            }
        }
    }
    for context in library
        .contexts
        .iter_mut()
        .flat_map(|contexts| &mut contexts.def)
    {
        metadata!(context).strip(options);
    }
    for def in library.info_defs.iter_mut().flat_map(|defs| &mut defs.def) {
        let def = match def {
            AnyInfoDef::ClassInfoDef(def) => def,
            AnyInfoDef::ContextInfoDef(def) => {
                metadata!(def).strip(options);
                strip_named(&mut def.context_type, options);
                continue;
            }
            AnyInfoDef::ConversionInfoDef(def) => {
                metadata!(def).strip(options);
                strip_specifier(&mut def.from_type_specifier, options);
                strip_specifier(&mut def.to_type_specifier, options);
                continue;
            }
            _ => return Err("a definition of another kind of type"),
        };
        metadata!(def).strip(options);
        strip_specifier(&mut def.base_type_specifier, options);
        for element in &mut def.element {
            metadata!(element).strip(options);
            strip_specifier(&mut element.element_type_specifier, options);
        }
        for relationship in &mut def.context_relationship {
            metadata!(relationship).strip(options);
        }
    }
    Ok(())
}

/// Drops an invocation's signature, or strips the metadata of its type specifiers.
fn strip_signature(signature: &mut Vec<TypeSpecifier>, options: &Options) {
    if !options.signatures {
        signature.clear();
    }
    for specifier in signature {
        strip_specifier(specifier, options);
    }
}

fn strip_named(named: &mut NamedTypeSpecifier, options: &Options) {
    if !options.local_ids {
        named.local_id = None;
    }
    if !options.locators {
        named.locator = None;
    }
    if !options.result_types {
        named.result_type_name = None;
        named.result_type_specifier = None;
    }
}

/// Strips a type specifier and the specifiers inside it.
fn strip_specifier(specifier: &mut TypeSpecifier, options: &Options) {
    match specifier {
        TypeSpecifier::NamedTypeSpecifier(named) => strip_named(named, options),
        TypeSpecifier::ListTypeSpecifier(list) => {
            if !options.local_ids {
                list.local_id = None;
            }
            if !options.locators {
                list.locator = None;
            }
            if !options.result_types {
                list.result_type_name = None;
                list.result_type_specifier = None;
            }
            if let Some(result_type) = &mut list.result_type_specifier {
                strip_specifier(result_type, options);
            }
            strip_specifier(&mut list.element_type, options);
        }
        TypeSpecifier::IntervalTypeSpecifier(interval) => {
            if !options.local_ids {
                interval.local_id = None;
            }
            if !options.locators {
                interval.locator = None;
            }
            if !options.result_types {
                interval.result_type_name = None;
                interval.result_type_specifier = None;
            }
            if let Some(result_type) = &mut interval.result_type_specifier {
                strip_specifier(result_type, options);
            }
            strip_specifier(&mut interval.point_type, options);
        }
        TypeSpecifier::TupleTypeSpecifier(tuple) => {
            if !options.local_ids {
                tuple.local_id = None;
            }
            if !options.locators {
                tuple.locator = None;
            }
            if !options.result_types {
                tuple.result_type_name = None;
                tuple.result_type_specifier = None;
            }
            if let Some(result_type) = &mut tuple.result_type_specifier {
                strip_specifier(result_type, options);
            }
            for element in &mut tuple.element {
                if !options.local_ids {
                    element.local_id = None;
                }
                if !options.locators {
                    element.locator = None;
                }
                if !options.result_types {
                    element.result_type_name = None;
                    element.result_type_specifier = None;
                }
                if let Some(element_type) = &mut element.element_type {
                    strip_specifier(element_type, options);
                }
            }
        }
        TypeSpecifier::ChoiceTypeSpecifier(choice) => {
            if !options.local_ids {
                choice.local_id = None;
            }
            if !options.locators {
                choice.locator = None;
            }
            if !options.result_types {
                choice.result_type_name = None;
                choice.result_type_specifier = None;
            }
            if let Some(result_type) = &mut choice.result_type_specifier {
                strip_specifier(result_type, options);
            }
            for alternative in &mut choice.choice {
                strip_specifier(alternative, options);
            }
        }
        // Lowering never builds one.
        TypeSpecifier::ParameterTypeSpecifier(_) => {}
    }
}
