//! Lowering: the only code that builds ELM (ADR 0005). It emits every metadata field (result
//! types, locators, `localId`s); the strip pass drops the ones the options turn off.

use elmforge_elm::{
    AccessModifier, AnyExpressionDef, Expression, ExpressionDef, ExpressionRef, Library,
    LibraryStatements, LibraryUsings, Literal, Null, QName, UsingDef, VersionedIdentifier,
};

use crate::check::{CheckedDef, CheckedLibrary, Node, NodeKind};
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};
use crate::syntax::Locator;
use crate::syntax::ast::Access;
use crate::types::{SYSTEM_URI, Type};

/// The context every definition is in while Libraries cannot declare one.
const UNFILTERED: &str = "Unfiltered";

/// Numbers ELM nodes in the order lowering creates them.
#[derive(Debug, Default)]
struct LocalIds(u32);

impl LocalIds {
    fn next(&mut self) -> String {
        let id = self.0;
        self.0 += 1;
        id.to_string()
    }
}

struct Lowerer<'a> {
    ids: LocalIds,
    locator: &'a Locator<'a>,
    source: &'a SourceId,
}

/// Lowers a checked Library. An error type reaching here is a broken invariant, reported as an
/// `internal` Diagnostic.
pub(crate) fn lower(
    library: &CheckedLibrary,
    locator: &Locator<'_>,
    source: &SourceId,
) -> Result<Library, Box<Diagnostic>> {
    let mut lowerer = Lowerer {
        ids: LocalIds::default(),
        locator,
        source,
    };
    let local_id = Some(lowerer.ids.next());
    let system = UsingDef {
        local_id: Some(lowerer.ids.next()),
        locator: None,
        result_type_name: None,
        local_identifier: "System".to_owned(),
        uri: SYSTEM_URI.to_owned(),
        name: None,
        version: None,
        annotation: Vec::new(),
        result_type_specifier: None,
    };
    let statements = library
        .definitions
        .iter()
        .map(|def| lowerer.definition(def).map(AnyExpressionDef::ExpressionDef))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Library {
        local_id,
        locator: None,
        result_type_name: None,
        annotation: Vec::new(),
        result_type_specifier: None,
        identifier: VersionedIdentifier {
            id: Some(library.name.clone()),
            system: None,
            version: library.version.clone(),
        },
        schema_identifier: VersionedIdentifier {
            id: Some("urn:hl7-org:elm".to_owned()),
            system: None,
            version: Some("r1".to_owned()),
        },
        directives: None,
        usings: Some(LibraryUsings { def: vec![system] }),
        includes: None,
        parameters: None,
        code_systems: None,
        value_sets: None,
        codes: None,
        concepts: None,
        contexts: None,
        statements: (!statements.is_empty()).then_some(LibraryStatements { def: statements }),
        info_defs: None,
    })
}

impl Lowerer<'_> {
    fn internal(&self, range: TextRange, what: &str) -> Diagnostic {
        Diagnostic::error(
            Code::Internal,
            range.in_source(self.source),
            format!("{what} reached lowering; please report this"),
        )
    }

    fn type_name(&self, ty: Type, range: TextRange) -> Result<QName, Box<Diagnostic>> {
        ty.system_name()
            .map(|name| QName::new(SYSTEM_URI, name))
            .ok_or_else(|| Box::new(self.internal(range, "an expression with the error type")))
    }

    fn definition(&mut self, def: &CheckedDef) -> Result<ExpressionDef, Box<Diagnostic>> {
        let local_id = Some(self.ids.next());
        let result_type_name = Some(self.type_name(def.result_type(), def.range)?);
        Ok(ExpressionDef {
            local_id,
            locator: Some(self.locator.locate(def.range)),
            result_type_name,
            name: Some(def.name.clone()),
            context: Some(UNFILTERED.to_owned()),
            access_level: Some(match def.access {
                Access::Public => AccessModifier::Public,
                Access::Private => AccessModifier::Private,
            }),
            annotation: Vec::new(),
            result_type_specifier: None,
            expression: Some(self.expression(def.tree.root())?),
        })
    }

    fn expression(&mut self, node: &Node) -> Result<Expression, Box<Diagnostic>> {
        let local_id = Some(self.ids.next());
        let locator = Some(self.locator.locate(node.range));
        let result_type_name = Some(self.type_name(node.ty, node.range)?);
        Ok(match &node.kind {
            NodeKind::Literal(value) => Expression::Literal(Literal {
                local_id,
                locator,
                value_type: self.type_name(node.ty, node.range)?,
                result_type_name,
                value: Some(value.clone()),
                annotation: Vec::new(),
                result_type_specifier: None,
            }),
            NodeKind::Null => Expression::Null(Null {
                local_id,
                locator,
                result_type_name,
                value_type: None,
                annotation: Vec::new(),
                result_type_specifier: None,
            }),
            NodeKind::ExpressionRef(name) => Expression::ExpressionRef(ExpressionRef {
                local_id,
                locator,
                result_type_name,
                name: Some(name.clone()),
                library_name: None,
                annotation: Vec::new(),
                result_type_specifier: None,
            }),
            NodeKind::Error => {
                return Err(Box::new(self.internal(node.range, "a failed expression")));
            }
        })
    }
}
