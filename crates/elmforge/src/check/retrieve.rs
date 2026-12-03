//! Retrieves (ADR 0012).
//!
//! A terminology filter compares the code at a path, the type's primary one unless it names
//! another, with a terminology. Without a comparator it is `in` a value set, a code system, or a
//! list, and `~` anything else. The comparison is resolved like the operator of that name, only to
//! find the conversion the terminology needs: the retrieve keeps the path and the codes. `codes` is
//! a `List<Code>` (04-logicalspecification#retrieve), so a single code becomes a list of one, and a
//! Concept becomes its codes.
//!
//! A path that does not exist is an error. One whose type has no comparison with the terminology is
//! an error when the Model Info asks for strict retrieve typing; else it gets a warning and the
//! terminology is kept as it is, as the translator does.

use super::{Checker, ElementOf, NodeId, NodeKind};
use crate::catalog::{Kind, OperatorName, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::resolve::{self, Conversion, Outcome, Resolution};
use crate::source::TextRange;
use crate::syntax::ast::{self, CodeComparator, PathStep};
use crate::types::TypeId;

/// A checked retrieve.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RetrieveNode {
    /// The identifier of the class, a profile's URL.
    pub(crate) template: Option<String>,
    /// The code path and how it is compared with `codes`.
    pub(crate) code: Option<(String, CodeComparator)>,
    pub(crate) codes: Option<NodeId>,
}

/// The code path of a retrieve.
struct Path {
    text: String,
    ty: TypeId,
    /// Where to report a comparison that does not resolve.
    range: TextRange,
}

impl Checker<'_> {
    /// This frame is on the path of every nested retrieve, so all but the recursion is out of line
    /// (ADR 0009).
    #[inline(never)]
    pub(super) fn retrieve(&mut self, node: &ast::Retrieve) -> (NodeKind, TypeId) {
        let terminology = match &node.filter {
            Some(filter) if !self.constant => Some(self.expression(&filter.terminology)),
            _ => None,
        };
        self.finish_retrieve(node, terminology)
    }

    /// The retrieve, with its terminology checked.
    #[inline(never)]
    fn finish_retrieve(
        &mut self,
        node: &ast::Retrieve,
        terminology: Option<NodeId>,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        if self.constant {
            self.diagnostics.push(Diagnostic::error(
                Code::NonConstantDefault,
                node.range.in_source(self.source),
                "a parameter default cannot retrieve data",
            ));
            return error;
        }
        let filter = node.filter.as_ref();
        let Some(ty) = self.named_type(&node.type_name) else {
            return error;
        };
        let model = self.types.model(ty);
        let class = model.as_ref().and_then(|model| model.type_at(ty));
        let class = class.filter(|class| class.kind == Kind::Class && class.retrievable);
        let (Some(model), Some(class)) = (&model, class) else {
            self.diagnostics.push(Diagnostic::error(
                Code::NotRetrievable,
                node.type_name.range.in_source(self.source),
                format!("{} cannot be retrieved", self.display(ty)),
            ));
            return error;
        };
        let mut retrieve = RetrieveNode {
            template: class.identifier.clone(),
            ..RetrieveNode::default()
        };
        if let (Some(filter), Some(terminology)) = (filter, terminology) {
            let comparator = filter.path.as_ref().map(|&(_, comparator)| comparator);
            let Some(path) = self.code_path(node, filter, ty, class.code_path.as_deref()) else {
                return error;
            };
            if self.ty(terminology) == TypeId::ERROR {
                return error;
            }
            let strict = model.strict_retrieves;
            let Some((comparator, codes)) = self.codes(&path, comparator, terminology, strict)
            else {
                return error;
            };
            retrieve.code = Some((path.text, comparator));
            retrieve.codes = Some(codes);
        }
        (NodeKind::Retrieve(Box::new(retrieve)), self.types.list(ty))
    }

    /// The path of the code to compare on `ty`: the one `filter` names, else `primary`. `None` once
    /// reported.
    fn code_path(
        &mut self,
        node: &ast::Retrieve,
        filter: &ast::TerminologyFilter,
        ty: TypeId,
        primary: Option<&str>,
    ) -> Option<Path> {
        if let Some((path, _)) = &filter.path {
            return Some(Path {
                text: path.text(),
                ty: self.path_type(ty, &path.steps)?,
                range: path.range,
            });
        }
        let range = node.type_name.range;
        let Some(primary) = primary else {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::CodePathMissing,
                    range.in_source(self.source),
                    format!("{} has no primary code path to filter by", self.display(ty)),
                )
                .with_note("name the path, as in `[<type>: <path> in <terminology>]`"),
            );
            return None;
        };
        let path = Path {
            text: primary.to_owned(),
            ty: self.path_type(ty, &super::context::path_steps(primary, range))?,
            range,
        };
        if self.types.alternatives(path.ty).is_some() {
            self.unsupported(range, "retrieves by a code path with a choice type");
            return None;
        }
        Some(path)
    }

    /// The type of the path `steps` from `ty`, through lists, whose items' elements it lists; `None`
    /// once reported.
    pub(super) fn path_type(&mut self, mut ty: TypeId, steps: &[PathStep]) -> Option<TypeId> {
        for step in steps {
            let item = self.types.element(ty);
            ty = match step {
                PathStep::Element(name) => {
                    let found = self
                        .element(item.unwrap_or(ty), name, true)
                        .filter(|&found| found != TypeId::ERROR)?;
                    if item.is_some() && self.types.element(found).is_none() {
                        self.types.list(found)
                    } else {
                        found
                    }
                }
                PathStep::Index(index) => {
                    let Some(item) = item else {
                        self.diagnostics.push(Diagnostic::error(
                            Code::TypeMismatch,
                            index.range.in_source(self.source),
                            format!("{} has no items to index", self.display(ty)),
                        ));
                        return None;
                    };
                    item
                }
            };
        }
        Some(ty)
    }

    /// The comparator of a retrieve by `path`, and the codes to compare with; `None` once reported.
    fn codes(
        &mut self,
        path: &Path,
        comparator: Option<CodeComparator>,
        terminology: NodeId,
        strict: bool,
    ) -> Option<(CodeComparator, NodeId)> {
        let is_vocabulary =
            |checker: &Self, ty| checker.types.is_subtype(&SYSTEM, ty, TypeId::VOCABULARY);
        if comparator.is_none() && is_vocabulary(self, path.ty) {
            self.unsupported(
                path.range,
                "retrieves by a code path with a vocabulary type",
            );
            return None;
        }
        let ty = self.ty(terminology);
        let list = self.types.element(ty);
        let whole = list.is_some() || is_vocabulary(self, ty);
        let comparator = comparator.unwrap_or(if whole {
            CodeComparator::In
        } else {
            CodeComparator::Equivalent
        });
        let resolution = self.comparison(path.ty, comparator, ty);
        let resolved = match (list, &resolution) {
            // Codes need no conversion, whatever the comparison converts them to.
            (Some(TypeId::CODE), _) => resolution.as_ref().map(|_| terminology),
            (Some(TypeId::CONCEPT), _) => {
                let codes = self.codes_of_concepts(terminology);
                if resolution.is_none() {
                    self.report_mismatch(path, comparator, ty, strict)?;
                }
                return Some((comparator, codes));
            }
            (_, Some(resolution)) => self.converted_codes(terminology, comparator, resolution),
            (_, None) => None,
        };
        if resolved.is_none() {
            self.report_mismatch(path, comparator, ty, strict)?;
        }
        let codes = match resolved {
            Some(codes) => codes,
            None if whole => terminology,
            None => self.list_of_one(terminology),
        };
        Some((comparator, codes))
    }

    /// The operator that `comparator` is for a code path of type `path` and a terminology of type
    /// `terminology`, when it resolves and the path converts to what it takes. The codes of a list
    /// compare one by one.
    fn comparison(
        &mut self,
        path: TypeId,
        comparator: CodeComparator,
        terminology: TypeId,
    ) -> Option<Resolution> {
        let paths = self.types.element(path).is_some();
        let mut right = terminology;
        let operator = match (comparator, terminology, paths) {
            (CodeComparator::Equal, ..) => OperatorName::Equal,
            (CodeComparator::Equivalent, ..) => OperatorName::Equivalent,
            (CodeComparator::In, TypeId::VALUE_SET, false) => OperatorName::InValueSet,
            (CodeComparator::In, TypeId::VALUE_SET, true) => OperatorName::AnyInValueSet,
            (CodeComparator::In, TypeId::CODE_SYSTEM, false) => OperatorName::InCodeSystem,
            (CodeComparator::In, TypeId::CODE_SYSTEM, true) => OperatorName::AnyInCodeSystem,
            (CodeComparator::In, ..) => match self.types.element(terminology) {
                Some(element @ (TypeId::CODE | TypeId::CONCEPT)) => {
                    right = element;
                    OperatorName::Equivalent
                }
                _ => OperatorName::In,
            },
        };
        let Outcome::Resolved(resolution) = resolve::resolve(self.env(), operator, &[path, right])
        else {
            return None;
        };
        let (&conversion, &param) = resolution
            .conversions
            .first()
            .zip(resolution.params.first())?;
        let before = (self.nodes.len(), self.diagnostics.len());
        let value = self.push(NodeKind::Null, path, TextRange::default());
        let converted = self.convert(value, conversion, param);
        let converts = self.ty(converted) != TypeId::ERROR;
        self.undo(before);
        converts.then_some(resolution)
    }

    /// `terminology` as the codes of a comparison resolved as `resolution`; `None` when a conversion
    /// it needs is not available.
    fn converted_codes(
        &mut self,
        terminology: NodeId,
        comparator: CodeComparator,
        resolution: &Resolution,
    ) -> Option<NodeId> {
        let (&conversion, &param) = resolution
            .conversions
            .get(1)
            .zip(resolution.params.get(1))?;
        // A code that is compared as a Concept is still a code.
        if conversion == Conversion::Operator(OperatorName::ToConcept) {
            return Some(self.list_of_one(terminology));
        }
        let before = (self.nodes.len(), self.diagnostics.len());
        let codes = self.convert(terminology, conversion, param);
        let ty = self.ty(codes);
        if ty == TypeId::ERROR {
            self.undo(before);
            return None;
        }
        Some(match self.types.element(ty) {
            Some(TypeId::CONCEPT) => self.codes_of_concepts(codes),
            Some(_) => codes,
            None if comparator == CodeComparator::In => codes,
            None if self.types.is_subtype(&SYSTEM, ty, TypeId::VOCABULARY) => codes,
            None if ty == TypeId::CONCEPT => {
                let range = self.nodes[codes.index()].range;
                let kind = NodeKind::Element {
                    source: ElementOf::Node(codes),
                    path: "codes".to_owned(),
                };
                let list = self.types.list(TypeId::CODE);
                self.push_implicit(kind, list, range)
            }
            None => self.list_of_one(codes),
        })
    }

    /// Drops the nodes and Diagnostics since `before`, the numbers of each there were.
    fn undo(&mut self, before: (usize, usize)) {
        self.nodes.truncate(before.0);
        self.diagnostics.truncate(before.1);
    }

    fn list_of_one(&mut self, operand: NodeId) -> NodeId {
        let range = self.nodes[operand.index()].range;
        let list = self.types.list(self.ty(operand));
        self.push_implicit(NodeKind::ToList(operand), list, range)
    }

    /// The codes of a list of Concepts, as `<concepts>.codes` is spelled.
    fn codes_of_concepts(&mut self, concepts: NodeId) -> NodeId {
        let range = self.nodes[concepts.index()].range;
        let name = ast::Text {
            value: "codes".to_owned(),
            range,
        };
        let (kind, ty) = self.list_traversal(concepts, &name, range);
        self.push_implicit(kind, ty, range)
    }

    /// Reports a terminology of type `ty` that has no comparison with `path`; `None` when that is an
    /// error.
    #[cold]
    #[inline(never)]
    fn report_mismatch(
        &mut self,
        path: &Path,
        comparator: CodeComparator,
        ty: TypeId,
        strict: bool,
    ) -> Option<()> {
        let span = path.range.in_source(self.source);
        let message = format!(
            "the code path `{}` is {}, which has no comparison by `{}` with {}",
            path.text,
            self.display(path.ty),
            comparator.text(),
            self.display(ty)
        );
        let code = Code::TerminologyMismatch;
        self.diagnostics.push(if strict {
            Diagnostic::error(code, span, message)
        } else {
            Diagnostic::warning(code, span, message)
                .with_note("the model leaves this comparison to the execution engine")
        });
        (!strict).then_some(())
    }
}
