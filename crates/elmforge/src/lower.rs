//! Lowering: the only code that builds ELM (ADR 0005). It emits every metadata field (result
//! types, locators, `localId`s, and `All` signatures on invocations); the strip pass drops the
//! ones the options turn off.
//!
//! An implicit conversion has no source of its own, so, as in the translator, it gets no
//! locator; it keeps its result type, which is part of Elmforge's metadata superset (ADR 0004).
//! A named type is written as `resultTypeName` and a list type as `resultTypeSpecifier`, as the
//! translator writes them. Neither do the components of a Time literal get locators.

use elmforge_elm::{
    Abs, AccessModifier, Add, And, AnyExpressionDef, As, Case, CaseItem, Ceiling, Coalesce, Date,
    DateTime, Divide, Equal, Equivalent, Exp, Expression, ExpressionDef, ExpressionRef, Floor,
    Greater, GreaterOrEqual, HighBoundary, If, Implies, IsFalse, IsNull, IsTrue, Less, LessOrEqual,
    Library, LibraryStatements, LibraryUsings, List, ListTypeSpecifier, Literal, Ln, Log,
    LowBoundary, MaxValue, MinValue, Modulo, Multiply, NamedTypeSpecifier, Negate, Not, Null, Or,
    Power, Precision, Predecessor, QName, Round, Subtract, Successor, Time, ToDecimal, Truncate,
    TruncatedDivide, TypeSpecifier, UsingDef, VersionedIdentifier, Xor,
};

use crate::catalog::{OperatorName, SYSTEM};
use crate::check::{CheckedDef, CheckedLibrary, ConvertKind, Node, NodeId, NodeKind, Tree};
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, TextRange};
use crate::syntax::Locator;
use crate::syntax::ast::Access;
use crate::types::{SYSTEM_URI, Shape, TypeId, Types};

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
    types: &'a Types,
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
        types: &library.types,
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
        SYSTEM
            .type_name(ty)
            .map(|name| QName::new(SYSTEM_URI, name))
            .ok_or_else(|| Box::new(self.internal(range, "an expression with the error type")))
    }

    /// The type specifier for `ty`.
    fn type_specifier(
        &mut self,
        ty: TypeId,
        range: TextRange,
    ) -> Result<TypeSpecifier, Box<Diagnostic>> {
        match self.types.shape(ty) {
            Some(Shape::List(element)) => {
                let local_id = Some(self.ids.next());
                let element_type = Box::new(self.type_specifier(element, range)?);
                Ok(TypeSpecifier::ListTypeSpecifier(ListTypeSpecifier {
                    local_id,
                    locator: None,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    element_type,
                }))
            }
            _ => Ok(TypeSpecifier::NamedTypeSpecifier(NamedTypeSpecifier {
                local_id: Some(self.ids.next()),
                locator: None,
                result_type_name: None,
                name: self.type_name(ty, range)?,
                annotation: Vec::new(),
                result_type_specifier: None,
            })),
        }
    }

    /// `ty` as result-type metadata: a `resultTypeName` for a named type, a
    /// `resultTypeSpecifier` otherwise.
    fn result_type(
        &mut self,
        ty: TypeId,
        range: TextRange,
    ) -> Result<(Option<QName>, Option<TypeSpecifier>), Box<Diagnostic>> {
        match self.types.shape(ty) {
            Some(Shape::Named(_)) => Ok((Some(self.type_name(ty, range)?), None)),
            Some(Shape::List(_)) => Ok((None, Some(self.type_specifier(ty, range)?))),
            None => Err(Box::new(
                self.internal(range, "an expression with the error type"),
            )),
        }
    }

    fn definition(&mut self, def: &CheckedDef) -> Result<ExpressionDef, Box<Diagnostic>> {
        let local_id = Some(self.ids.next());
        let (result_type_name, result_type_specifier) =
            self.result_type(def.result_type(), def.range)?;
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
            result_type_specifier,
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

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per Checked Tree node kind, each building its ELM node"
    )]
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
        let (result_type_name, result_type_specifier) = self.result_type(node.ty, node.range)?;
        let meta = Meta {
            local_id,
            locator,
            result_type_name,
            result_type_specifier,
        };
        Ok(match &node.kind {
            NodeKind::Literal(value) => Expression::Literal(Literal {
                value_type: self.type_name(node.ty, node.range)?,
                value: Some(value.clone()),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Null => Expression::Null(Null {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                value_type: None,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Time(components) => self.time_literal(meta, components, node.range)?,
            NodeKind::Extent { maximum } => {
                let value_type = self.type_name(node.ty, node.range)?;
                if *maximum {
                    Expression::MaxValue(MaxValue {
                        local_id: meta.local_id,
                        locator: meta.locator,
                        result_type_name: meta.result_type_name,
                        value_type,
                        annotation: Vec::new(),
                        result_type_specifier: meta.result_type_specifier,
                    })
                } else {
                    Expression::MinValue(MinValue {
                        local_id: meta.local_id,
                        locator: meta.locator,
                        result_type_name: meta.result_type_name,
                        value_type,
                        annotation: Vec::new(),
                        result_type_specifier: meta.result_type_specifier,
                    })
                }
            }
            NodeKind::ExpressionRef(name) => Expression::ExpressionRef(ExpressionRef {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                name: Some(name.clone()),
                library_name: None,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::List(elements) => Expression::List(List {
                element: elements
                    .iter()
                    .map(|&id| operand(id))
                    .collect::<Result<_, _>>()?,
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
                type_specifier: None,
            }),
            NodeKind::If {
                condition,
                then,
                otherwise,
            } => Expression::If(If {
                condition: Box::new(operand(*condition)?),
                then: Box::new(operand(*then)?),
                r#else: Box::new(operand(*otherwise)?),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Case {
                comparand,
                items,
                otherwise,
            } => {
                let comparand = comparand.map(&mut operand).transpose()?.map(Box::new);
                let mut case_item = Vec::with_capacity(items.len());
                for item in items {
                    case_item.push(CaseItem {
                        when: Box::new(operand(item.when)?),
                        then: Box::new(operand(item.then)?),
                        local_id: Some(self.ids.next()),
                        locator: Some(self.locator.locate(item.range)),
                        result_type_name: None,
                        annotation: Vec::new(),
                        result_type_specifier: None,
                    });
                }
                Expression::Case(Case {
                    comparand,
                    case_item,
                    r#else: Box::new(operand(*otherwise)?),
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                })
            }
            NodeKind::Cast {
                operand: inner,
                type_range,
            } => {
                let name = self.type_name(node.ty, *type_range)?;
                let specifier = TypeSpecifier::NamedTypeSpecifier(NamedTypeSpecifier {
                    local_id: Some(self.ids.next()),
                    locator: Some(self.locator.locate(*type_range)),
                    result_type_name: Some(name.clone()),
                    name,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                });
                Expression::As(As {
                    operand: Box::new(operand(*inner)?),
                    as_type: None,
                    as_type_specifier: Some(specifier),
                    strict: Some(false),
                    signature: Vec::new(),
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                })
            }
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
                self.call(*name, meta, signature, operands, node.range)?
            }
            NodeKind::Convert {
                conversion: ConvertKind::As,
                operand: inner,
                ..
            } => {
                // The translator names a named target type with `asType`, any other with a
                // specifier.
                let (as_type, as_type_specifier) = match self.types.shape(node.ty) {
                    Some(Shape::Named(_)) => (Some(self.type_name(node.ty, node.range)?), None),
                    _ => (None, Some(self.type_specifier(node.ty, node.range)?)),
                };
                Expression::As(As {
                    operand: Box::new(operand(*inner)?),
                    as_type,
                    as_type_specifier,
                    strict: None,
                    signature: Vec::new(),
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                })
            }
            NodeKind::Convert {
                conversion: ConvertKind::Operator(name),
                operand: inner,
                ..
            } => {
                let from = tree.node(*inner).ty;
                let operand = operand(*inner)?;
                let signature = self.signature(&[from], node.range)?;
                self.call(*name, meta, signature, vec![operand], node.range)?
            }
            NodeKind::Error => {
                return Err(Box::new(self.internal(node.range, "a failed expression")));
            }
        })
    }

    /// A Time literal: a `Time` node whose components are Integer literals with no locators,
    /// and no signature.
    fn time_literal(
        &mut self,
        meta: Meta,
        components: &[String],
        range: TextRange,
    ) -> Result<Expression, Box<Diagnostic>> {
        let literals: Vec<Expression> = components
            .iter()
            .map(|value| {
                Expression::Literal(Literal {
                    local_id: Some(self.ids.next()),
                    locator: None,
                    result_type_name: Some(QName::new(SYSTEM_URI, "Integer")),
                    value_type: QName::new(SYSTEM_URI, "Integer"),
                    value: Some(value.clone()),
                    annotation: Vec::new(),
                    result_type_specifier: None,
                })
            })
            .collect();
        let mut literals = literals.into_iter();
        let hour = literals
            .next()
            .ok_or_else(|| Box::new(self.internal(range, "a Time literal without an hour")))?;
        let (minute, second, millisecond) = (literals.next(), literals.next(), literals.next());
        Ok(Expression::Time(Time {
            hour: Box::new(hour),
            minute: minute.map(Box::new),
            second: second.map(Box::new),
            millisecond: millisecond.map(Box::new),
            signature: Vec::new(),
            local_id: meta.local_id,
            locator: meta.locator,
            result_type_name: meta.result_type_name,
            annotation: Vec::new(),
            result_type_specifier: meta.result_type_specifier,
        }))
    }

    /// The `All`-level signature: one type specifier per parameter.
    fn signature(
        &mut self,
        params: &[TypeId],
        range: TextRange,
    ) -> Result<Vec<TypeSpecifier>, Box<Diagnostic>> {
        params
            .iter()
            .map(|&param| self.type_specifier(param, range))
            .collect()
    }

    /// Builds the ELM node for System operator `name`.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per System operator, each naming its ELM node"
    )]
    fn call(
        &self,
        name: OperatorName,
        meta: Meta,
        signature: Vec<TypeSpecifier>,
        operands: Vec<Expression>,
        range: TextRange,
    ) -> Result<Expression, Box<Diagnostic>> {
        let arity = || {
            Box::new(self.internal(
                range,
                &format!("{} with the wrong operand count", name.as_str()),
            ))
        };
        let Meta {
            local_id,
            locator,
            result_type_name,
            result_type_specifier,
        } = meta;
        macro_rules! binary {
            ($node:ident) => {
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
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
                    result_type_specifier,
                    signature,
                    operand: Box::new(operand),
                })
            }};
        }
        // A selector's operands fill its component fields in order; the first is required.
        macro_rules! selector {
            ($node:ident { $first:ident $(, $rest:ident)* }) => {{
                let mut operands = operands.into_iter().map(Box::new);
                let $first = operands.next().ok_or_else(arity)?;
                $(let $rest = operands.next();)*
                if operands.next().is_some() {
                    return Err(arity());
                }
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    $first,
                    $($rest,)*
                })
            }};
        }
        Ok(match name {
            OperatorName::And => binary!(And),
            OperatorName::Or => binary!(Or),
            OperatorName::Xor => binary!(Xor),
            OperatorName::Implies => binary!(Implies),
            OperatorName::Not => unary!(Not),
            OperatorName::IsNull => unary!(IsNull),
            OperatorName::IsTrue => unary!(IsTrue),
            OperatorName::IsFalse => unary!(IsFalse),
            OperatorName::Coalesce => Expression::Coalesce(Coalesce {
                local_id,
                locator,
                result_type_name,
                annotation: Vec::new(),
                result_type_specifier,
                signature,
                operand: operands,
            }),
            OperatorName::Equal => binary!(Equal),
            OperatorName::Equivalent => binary!(Equivalent),
            OperatorName::Less => binary!(Less),
            OperatorName::LessOrEqual => binary!(LessOrEqual),
            OperatorName::Greater => binary!(Greater),
            OperatorName::GreaterOrEqual => binary!(GreaterOrEqual),
            OperatorName::Abs => unary!(Abs),
            OperatorName::Add => binary!(Add),
            OperatorName::Ceiling => unary!(Ceiling),
            OperatorName::Divide => binary!(Divide),
            OperatorName::Exp => unary!(Exp),
            OperatorName::Floor => unary!(Floor),
            OperatorName::HighBoundary => binary!(HighBoundary),
            OperatorName::Log => binary!(Log),
            OperatorName::LowBoundary => binary!(LowBoundary),
            OperatorName::Ln => unary!(Ln),
            OperatorName::Modulo => binary!(Modulo),
            OperatorName::Multiply => binary!(Multiply),
            OperatorName::Negate => unary!(Negate),
            OperatorName::Precision => unary!(Precision),
            OperatorName::Predecessor => unary!(Predecessor),
            OperatorName::Power => binary!(Power),
            // `Round` names its optional second operand `precision`.
            OperatorName::Round => {
                let mut operands = operands.into_iter().map(Box::new);
                let operand = operands.next().ok_or_else(arity)?;
                let precision = operands.next();
                if operands.next().is_some() {
                    return Err(arity());
                }
                Expression::Round(Round {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    operand,
                    precision,
                })
            }
            OperatorName::Subtract => binary!(Subtract),
            OperatorName::Successor => unary!(Successor),
            OperatorName::Truncate => unary!(Truncate),
            OperatorName::TruncatedDivide => binary!(TruncatedDivide),
            OperatorName::ToDecimal => unary!(ToDecimal),
            OperatorName::Date => selector!(Date { year, month, day }),
            OperatorName::DateTime => selector!(DateTime {
                year,
                month,
                day,
                hour,
                minute,
                second,
                millisecond,
                timezone_offset
            }),
            OperatorName::Time => selector!(Time {
                hour,
                minute,
                second,
                millisecond
            }),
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

/// The metadata every expression node carries.
struct Meta {
    local_id: Option<String>,
    locator: Option<String>,
    result_type_name: Option<QName>,
    result_type_specifier: Option<TypeSpecifier>,
}
