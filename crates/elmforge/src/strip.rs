//! The strip pass: drops the metadata that [`Options`] turns off (ADR 0004).
//!
//! It visits exactly the node kinds lowering builds. A node kind it does not know means lowering
//! grew without it, so it is reported as an `internal` error rather than left half-stripped.

use elmforge_elm::{AnyExpressionDef, Expression, Library, QName, TypeSpecifier};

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
    for using in library.usings.iter_mut().flat_map(|usings| &mut usings.def) {
        metadata!(using).strip(options);
    }
    for statement in library
        .statements
        .iter_mut()
        .flat_map(|statements| &mut statements.def)
    {
        let AnyExpressionDef::ExpressionDef(def) = statement else {
            return Err("FunctionDef");
        };
        metadata!(def).strip(options);
        if let Some(specifier) = &mut def.result_type_specifier {
            strip_specifier(specifier, options);
        }
        if let Some(expression) = &mut def.expression {
            strip_expression(expression, options)?;
        }
    }
    Ok(())
}

/// Strips one expression and everything under it. Lowered ELM is at most about twice the AST
/// nesting limit deep (ADR 0009), so recursion is bounded.
fn strip_expression(expression: &mut Expression, options: &Options) -> Result<(), &'static str> {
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
    macro_rules! invocation {
        ($node:expr, unary) => {{
            let node = node!($node);
            strip_signature(&mut node.signature, options);
            strip_expression(&mut node.operand, options)?;
        }};
        ($node:expr, many) => {{
            let node = node!($node);
            strip_signature(&mut node.signature, options);
            for operand in node.operand.iter_mut() {
                strip_expression(operand, options)?;
            }
        }};
    }
    macro_rules! selector {
        ($node:expr, $first:ident $(, $rest:ident)*) => {{
            let node = node!($node);
            strip_signature(&mut node.signature, options);
            strip_expression(&mut node.$first, options)?;
            $(if let Some(component) = &mut node.$rest {
                strip_expression(component, options)?;
            })*
        }};
    }
    match expression {
        Expression::Literal(node) => {
            node!(node);
        }
        Expression::Null(node) => {
            node!(node);
        }
        Expression::ExpressionRef(node) => {
            node!(node);
        }
        Expression::Not(node) => invocation!(node, unary),
        Expression::IsNull(node) => invocation!(node, unary),
        Expression::IsTrue(node) => invocation!(node, unary),
        Expression::IsFalse(node) => invocation!(node, unary),
        Expression::As(node) => {
            if let Some(specifier) = &mut node.as_type_specifier {
                strip_specifier(specifier, options);
            }
            invocation!(node, unary);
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
        Expression::Coalesce(node) => invocation!(node, many),
        Expression::Date(node) => selector!(node, year, month, day),
        Expression::DateTime(node) => selector!(
            node,
            year,
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
            timezone_offset
        ),
        Expression::Time(node) => selector!(node, hour, minute, second, millisecond),
        other => strip_structured(other, options)?,
    }
    Ok(())
}

/// Strips a list selector, `if`, or `case`; `Err` for any other node kind.
fn strip_structured(expression: &mut Expression, options: &Options) -> Result<(), &'static str> {
    macro_rules! structured {
        ($node:expr) => {{
            let node = $node;
            metadata!(node).strip(options);
            if let Some(specifier) = &mut node.result_type_specifier {
                strip_specifier(specifier, options);
            }
            node
        }};
    }
    match expression {
        Expression::List(node) => {
            let node = structured!(node);
            for element in &mut node.element {
                strip_expression(element, options)?;
            }
        }
        Expression::If(node) => {
            let node = structured!(node);
            strip_expression(&mut node.condition, options)?;
            strip_expression(&mut node.then, options)?;
            strip_expression(&mut node.r#else, options)?;
        }
        Expression::Case(node) => {
            let node = structured!(node);
            if let Some(comparand) = &mut node.comparand {
                strip_expression(comparand, options)?;
            }
            for item in &mut node.case_item {
                metadata!(item).strip(options);
                strip_expression(&mut item.when, options)?;
                strip_expression(&mut item.then, options)?;
            }
            strip_expression(&mut node.r#else, options)?;
        }
        _ => return Err("this expression"),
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

/// Strips a type specifier and the specifiers inside it.
fn strip_specifier(specifier: &mut TypeSpecifier, options: &Options) {
    match specifier {
        TypeSpecifier::NamedTypeSpecifier(named) => {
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
            strip_specifier(&mut list.element_type, options);
        }
        _ => {}
    }
}
