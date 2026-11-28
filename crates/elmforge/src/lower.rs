//! Lowering: the only code that builds ELM (ADR 0005). It emits every metadata field (result
//! types, locators, `localId`s, and `All` signatures on invocations); the strip pass drops the
//! ones the options turn off.
//!
//! An implicit conversion has no source of its own, so, as in the translator, it gets no
//! locator; it keeps its result type, which is part of Elmforge's metadata superset (ADR 0004).

use elmforge_elm::{
    AccessModifier, And, AnyExpressionDef, As, Expression, ExpressionDef, ExpressionRef, Implies,
    Library, LibraryStatements, LibraryUsings, Literal, NamedTypeSpecifier, Not, Null, Or, QName,
    TypeSpecifier, UsingDef, VersionedIdentifier, Xor,
};

use crate::catalog::OperatorName;
use crate::check::{CheckedDef, CheckedLibrary, ConvertKind, Node, NodeId, NodeKind, Tree};
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};
use crate::syntax::Locator;
use crate::syntax::ast::Access;
use crate::types::{SYSTEM_URI, TypeId};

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
        internal(self.source, range, what)
    }

    fn type_name(&self, ty: TypeId, range: TextRange) -> Result<QName, Box<Diagnostic>> {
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
            expression: Some(self.tree(&def.tree)?),
        })
    }

    /// Lowers a Checked Tree without recursion: its arena is in post-order, so every node's
    /// operands are lowered before it and wait in `lowered` until it takes them.
    fn tree(&mut self, tree: &Tree) -> Result<Expression, Box<Diagnostic>> {
        let mut lowered: Vec<Option<Expression>> = Vec::with_capacity(tree.len());
        for node in tree.nodes() {
            let expression = self.node(tree, node, &mut lowered)?;
            lowered.push(Some(expression));
        }
        lowered
            .get_mut(tree.root_id().index())
            .and_then(Option::take)
            .ok_or_else(|| {
                Box::new(self.internal(tree.root().range, "a Checked Tree out of post-order"))
            })
    }

    fn node(
        &mut self,
        tree: &Tree,
        node: &Node,
        lowered: &mut [Option<Expression>],
    ) -> Result<Expression, Box<Diagnostic>> {
        let range = node.range;
        let source = self.source;
        let mut operand = |id: NodeId| {
            lowered
                .get_mut(id.index())
                .and_then(Option::take)
                .ok_or_else(|| {
                    Box::new(internal(source, range, "a Checked Tree out of post-order"))
                })
        };
        let local_id = Some(self.ids.next());
        let implicit = matches!(node.kind, NodeKind::Convert { implicit: true, .. });
        let locator = (!implicit).then(|| self.locator.locate(node.range));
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
            NodeKind::Operator {
                name,
                operands,
                signature,
            } => {
                let operands = operands
                    .iter()
                    .map(|&id| operand(id))
                    .collect::<Result<Vec<_>, _>>()?;
                let signature = self.signature(signature, node.range)?;
                let call = Call {
                    local_id,
                    locator,
                    result_type_name,
                    signature,
                };
                self.call(*name, call, operands, node.range)?
            }
            NodeKind::Convert {
                conversion: ConvertKind::As,
                operand: inner,
                ..
            } => Expression::As(As {
                local_id,
                locator,
                result_type_name,
                as_type: Some(self.type_name(node.ty, node.range)?),
                strict: None,
                annotation: Vec::new(),
                result_type_specifier: None,
                signature: Vec::new(),
                operand: Box::new(operand(*inner)?),
                as_type_specifier: None,
            }),
            NodeKind::Convert {
                conversion: ConvertKind::Operator(name),
                operand: inner,
                ..
            } => {
                let from = tree.node(*inner).ty;
                let operand = operand(*inner)?;
                let signature = self.signature(&[from], node.range)?;
                let call = Call {
                    local_id,
                    locator,
                    result_type_name,
                    signature,
                };
                self.call(*name, call, vec![operand], node.range)?
            }
            NodeKind::Error => {
                return Err(Box::new(self.internal(node.range, "a failed expression")));
            }
        })
    }

    /// The `All`-level signature: one named type per parameter.
    fn signature(
        &mut self,
        params: &[TypeId],
        range: TextRange,
    ) -> Result<Vec<TypeSpecifier>, Box<Diagnostic>> {
        params
            .iter()
            .map(|&param| {
                Ok(TypeSpecifier::NamedTypeSpecifier(NamedTypeSpecifier {
                    local_id: Some(self.ids.next()),
                    locator: None,
                    result_type_name: None,
                    name: self.type_name(param, range)?,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                }))
            })
            .collect()
    }

    /// Builds the ELM node for System operator `name`.
    fn call(
        &self,
        name: OperatorName,
        call: Call,
        operands: Vec<Expression>,
        range: TextRange,
    ) -> Result<Expression, Box<Diagnostic>> {
        let arity = || {
            Box::new(self.internal(
                range,
                &format!("{} with the wrong operand count", name.as_str()),
            ))
        };
        let Call {
            local_id,
            locator,
            result_type_name,
            signature,
        } = call;
        macro_rules! binary {
            ($node:ident) => {
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    signature,
                    operand: Box::new(<[Expression; 2]>::try_from(operands).map_err(|_| arity())?),
                })
            };
        }
        macro_rules! unary {
            ($node:ident) => {{
                let [operand] = <[Expression; 1]>::try_from(operands).map_err(|_| arity())?;
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    signature,
                    operand: Box::new(operand),
                })
            }};
        }
        Ok(match name {
            OperatorName::And => binary!(And),
            OperatorName::Or => binary!(Or),
            OperatorName::Xor => binary!(Xor),
            OperatorName::Implies => binary!(Implies),
            OperatorName::Not => unary!(Not),
        })
    }
}

fn internal(source: &SourceId, range: TextRange, what: &str) -> Diagnostic {
    Diagnostic::error(
        Code::Internal,
        range.in_source(source),
        format!("{what} reached lowering; please report this"),
    )
}

/// The metadata every invocation node carries.
struct Call {
    local_id: Option<String>,
    locator: Option<String>,
    result_type_name: Option<QName>,
    signature: Vec<TypeSpecifier>,
}
