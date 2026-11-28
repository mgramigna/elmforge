//! The strip pass: drops the metadata that [`Options`] turns off (ADR 0004).
//!
//! It visits exactly the node kinds lowering builds. A node kind it does not know means lowering
//! grew without it, so it is reported as an `internal` error rather than left half-stripped.
//! Signatures appear only on invocations, which lowering does not build yet.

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
        if let Some(expression) = &mut def.expression {
            strip_expression(expression, options)?;
        }
    }
    Ok(())
}

fn strip_expression(expression: &mut Expression, options: &Options) -> Result<(), &'static str> {
    match expression {
        Expression::Literal(node) => metadata!(node).strip(options),
        Expression::Null(node) => metadata!(node).strip(options),
        Expression::ExpressionRef(node) => metadata!(node).strip(options),
        _ => return Err("this expression"),
    }
    Ok(())
}
