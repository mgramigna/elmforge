//! Retrieves (ADR 0012).
//!
//! A terminology filter compares the code at a path, the type's primary one unless it names
//! another, with a terminology. Without a comparator it is `in` a value set, a code system, or a
//! list, and `~` anything else. The comparison is resolved like the operator of that name, only to
//! find the conversion the terminology needs: the retrieve keeps the path and the codes. `codes` is
//! a `List<Code>` (04-logicalspecification#retrieve), so a single code becomes a list of one, and a
//! Concept becomes its codes.
//!
//! A code path with a choice type, when no comparator chooses a representation, makes the `Union` of a
//! retrieve per alternative. With `FHIRHelpers`, a `Reference` alternative to a Medication becomes a
//! query for the Medications with such a code.
//!
//! A related context (03-developersguide#related-context-retrieves) is kept as the name it is.
//!
//! A path that does not exist is an error. One whose type has no comparison with the terminology is
//! an error when the Model Info asks for strict retrieve typing; else it gets a warning and the
//! terminology is kept as it is, as the translator does.
//!
//! CQL 2.0 adds the `contains`, `~in`, and `~contains` comparators
//! (04-logicalspecification#codecomparator). `~in` resolves like `in`, and `~contains` against a
//! value set or code system path like the terminology operator of that name
//! (09-b-cqlreference#equivalentcontains-valueset). Without a comparator, a code path that is a
//! value set or code system, such as the extent of an activity not done, compares a terminology
//! that is not one by `~contains`, so a direct-reference code can select it
//! (v2.0-changelog#contains-in-a-retrieve). Under 1.5 each of these is a version Diagnostic where
//! the 1.5 reading fails (ADR 0010).

use super::{Checker, ElementOf, NodeId, NodeKind, QueryNode, RelationshipNode};
use crate::LanguageVersion;
use crate::catalog::{Kind, OperatorName, SYSTEM};
use crate::diagnostic::{Code, Diagnostic};
use crate::resolve::{self, Conversion, Outcome, Resolution};
use crate::source::TextRange;
use crate::syntax::ast::{self, CodeComparator, CodePath, PathStep};
use crate::types::TypeId;

/// A checked retrieve.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RetrieveNode {
    /// The identifier of the class, a profile's URL.
    pub(crate) template: Option<String>,
    /// The code path and how it is compared with `codes`.
    pub(crate) code: Option<(String, CodeComparator)>,
    pub(crate) codes: Option<NodeId>,
    /// The related context.
    pub(crate) context: Option<NodeId>,
}

/// What a [`MEDICATION_REFERENCES`] retrieve refers to.
const MEDICATION: &str = "Medication";

/// The types whose code path may be a `Reference` to a [`MEDICATION`], by name, each with that path.
/// The translator expands exactly these, when `FHIRHelpers` is included (ADR 0012).
const MEDICATION_REFERENCES: [(&str, &str); 4] = [
    ("MedicationAdministration", "medication"),
    ("MedicationDispense", "medication"),
    ("MedicationRequest", "medication"),
    ("MedicationStatement", "medication"),
];

/// The expansion of a `Reference` alternative: the `Medication` it refers to, by its type and
/// template, and the types of the elements compared.
struct MedicationReference {
    path: String,
    reference: TypeId,
    medication: TypeId,
    template: Option<String>,
    id: TypeId,
    code: TypeId,
}

/// The code path of a retrieve.
#[derive(Clone)]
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
        let context = match &node.context {
            Some(context) if self.constant.is_none() => Some(self.expression(context)),
            _ => None,
        };
        let before = self.diagnostics.len();
        let terminology = match &node.filter {
            Some(filter) if self.constant.is_none() => Some(self.expression(&filter.terminology)),
            _ => None,
        };
        self.finish_retrieve(node, context, terminology, before)
    }

    /// The retrieve, with its related context and its terminology checked. The Diagnostics from
    /// `before` on are the terminology's.
    #[inline(never)]
    fn finish_retrieve(
        &mut self,
        node: &ast::Retrieve,
        context: Option<NodeId>,
        terminology: Option<NodeId>,
        before: usize,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        if let Some(constant) = self.constant {
            self.diagnostics.push(Diagnostic::error(
                constant.code(),
                node.range.in_source(self.source),
                format!("{} cannot retrieve data", constant.subject()),
            ));
            return error;
        }
        let filter = node.filter.as_ref();
        if let Some(filter) = filter {
            self.rewrite_tilde_contains_comparator(filter, before);
        }
        if context.is_some_and(|context| !self.related_context(context)) {
            return error;
        }
        let Some(ty) = self.named_type(&node.type_name) else {
            return error;
        };
        if let Some(filter) = filter
            && self.rewrite_contains_comparator(filter, ty, before)
        {
            return error;
        }
        let model = self.types.model(ty);
        let class = model.as_ref().and_then(|model| model.type_at(ty));
        let class = class.filter(|class| class.kind == Kind::Class && class.retrievable);
        let (Some(model), Some(class)) = (&model, class) else {
            let mut diagnostic = Diagnostic::error(
                Code::NotRetrievable,
                node.type_name.range.in_source(self.source),
                format!("{} cannot be retrieved", self.display(ty)),
            );
            if model.is_some_and(|model| model.source.is_none()) {
                diagnostic = diagnostic.with_note("its declaration does not say `retrievable`");
            }
            self.diagnostics.push(diagnostic);
            return error;
        };
        let mut retrieve = RetrieveNode {
            template: class.identifier.clone(),
            context,
            ..RetrieveNode::default()
        };
        if let (Some(filter), Some(terminology)) = (filter, terminology) {
            let comparator = filter.path.as_ref().map(|&(_, comparator)| comparator);
            // The Library that declares a type has reported what is wrong with its primary path.
            let declared = model.source.is_none() && filter.path.is_none();
            let before = self.diagnostics.len();
            let Some(path) = self.code_path(node, filter, ty, class.code_path.as_ref()) else {
                if declared && class.code_path.is_some() {
                    self.diagnostics.truncate(before);
                }
                return error;
            };
            if declared && !self.may_have_codes(path.ty) {
                return error;
            }
            if self.ty(terminology) == TypeId::ERROR {
                return error;
            }
            let strict = model.strict_retrieves;
            let expanded = comparator
                .is_none()
                .then(|| self.types.alternatives(path.ty));
            if let Some(alternatives) = expanded.flatten() {
                return self
                    .choice_retrieve(node.range, ty, &path, &alternatives, &retrieve, terminology)
                    .unwrap_or(error);
            }
            let Some((comparator, codes)) = self.codes(&path, comparator, terminology, strict)
            else {
                return error;
            };
            retrieve.code = Some((path.text, comparator));
            retrieve.codes = Some(codes);
        }
        (NodeKind::Retrieve(Box::new(retrieve)), self.types.list(ty))
    }

    /// Under 1.5, rewrites the one unresolved name `contains` that the 1.5 reading of `<path>
    /// ~contains <terminology>` leaves, as `~` and a terminology that starts with that name, to a
    /// 2.0 version Diagnostic at `~contains` (ADR 0010).
    fn rewrite_tilde_contains_comparator(
        &mut self,
        filter: &ast::TerminologyFilter,
        before: usize,
    ) {
        if let Some(operator) = filter.tilde_contains
            && let [error] = &mut self.diagnostics[before..]
            && error.code == Code::UnresolvedName
            && error.span.start == filter.terminology.range().start
            && error.span.end == operator.end
        {
            *error = Diagnostic::version_required(
                operator.in_source(self.source),
                "the `~contains` code comparator",
                self.version,
                LanguageVersion::V2_0,
            );
        }
    }

    /// Under 1.5, prefer a valid `path contains x` expression. If its first name is
    /// unresolved, check whether the whole path would be a valid 2.0 code path.
    fn rewrite_contains_comparator(
        &mut self,
        filter: &ast::TerminologyFilter,
        ty: TypeId,
        before: usize,
    ) -> bool {
        if self.version >= LanguageVersion::V2_0 || filter.path.is_some() {
            return false;
        }
        let ast::Expr::Binary(binary) = &filter.terminology else {
            return false;
        };
        if binary.op != ast::BinaryOp::Contains || binary.precision.is_some() {
            return false;
        }
        let [error] = &self.diagnostics[before..] else {
            return false;
        };
        let Some(names) = ast::dotted_names(&binary.left) else {
            return false;
        };
        if error.code != Code::UnresolvedName
            || names
                .first()
                .is_none_or(|name| error.span != name.range.in_source(self.source))
        {
            return false;
        }
        let steps: Vec<_> = names.into_iter().map(PathStep::Element).collect();
        let valid = self.path_type(ty, &steps).is_some();
        self.diagnostics.truncate(before + 1);
        if valid {
            self.diagnostics[before] = Diagnostic::version_required(
                binary.range.in_source(self.source),
                "the `contains` code comparator",
                self.version,
                LanguageVersion::V2_0,
            );
        }
        valid
    }

    /// The comparator for a code path whose type is a value set or code system, with no comparator
    /// written: `~contains` under 2.0 (v2.0-changelog#contains-in-a-retrieve). `None` once
    /// reported, as a version Diagnostic at the terminology under 1.5, or, when the terminology is
    /// a value set or code system itself, as unsupported.
    fn implicit_contains(&mut self, path: &Path, terminology: NodeId) -> Option<CodeComparator> {
        if self.is_vocabulary(self.ty(terminology)) {
            self.unsupported(
                path.range,
                "retrieves by a code path with a vocabulary type",
            );
            return None;
        }
        if self.version < LanguageVersion::V2_0 {
            let range = self.nodes[terminology.index()].range;
            self.diagnostics.push(Diagnostic::version_required(
                range.in_source(self.source),
                "a retrieve by a value set or code system code path (an implicit `~contains`)",
                self.version,
                LanguageVersion::V2_0,
            ));
            return None;
        }
        Some(CodeComparator::EquivalentContains)
    }

    fn is_vocabulary(&self, ty: TypeId) -> bool {
        self.types.is_subtype(&SYSTEM, ty, TypeId::VOCABULARY)
    }

    /// The path of the code to compare on `ty`: the one `filter` names, else `primary`. `None` once
    /// reported.
    fn code_path(
        &mut self,
        node: &ast::Retrieve,
        filter: &ast::TerminologyFilter,
        ty: TypeId,
        primary: Option<&CodePath>,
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
        Some(Path {
            text: primary.text(),
            ty: self.path_type(ty, &primary.clone().at(range).steps)?,
            range,
        })
    }

    /// Whether `context`, a related context, is one value, of a primitive type or of a class that a
    /// model in use declares a context for (03-developersguide#related-context-retrieves). Reported
    /// when it is not.
    fn related_context(&mut self, context: NodeId) -> bool {
        let ty = self.ty(context);
        if ty == TypeId::ERROR {
            return false;
        }
        let alternatives = self.types.alternatives(ty);
        let alternatives = alternatives.as_deref().unwrap_or(std::slice::from_ref(&ty));
        let valid = alternatives.iter().any(|&ty| self.has_context_id(ty));
        if !valid {
            let message = if self.types.element(ty).is_some() {
                format!("a related context is one value, not {}", self.display(ty))
            } else if self.has_failed_context() {
                return false;
            } else {
                format!("no model used declares a context for {}", self.display(ty))
            };
            let range = self.nodes[context.index()].range;
            let at = range.in_source(self.source);
            let mut diagnostic = Diagnostic::error(Code::InvalidRelatedContext, at, message);
            if let Some(library) = alternatives.iter().find_map(|&ty| self.missing_include(ty)) {
                diagnostic = diagnostic.with_note(format!(
                    "the Library `{library}` declares one, and must be included directly to use it"
                ));
            }
            self.diagnostics.push(diagnostic);
        }
        valid
    }

    /// Whether a value of `ty`, which is not a choice, is a context's id or has one.
    fn has_context_id(&self, ty: TypeId) -> bool {
        if ty == TypeId::ANY {
            return true;
        }
        match self.types.kind(&SYSTEM, ty) {
            Some(Kind::Simple) => true,
            Some(Kind::Class) => self.is_subject(ty),
            None => false,
        }
    }

    /// A retrieve by a code path of a choice type, whose terminology may be any of `alternatives`: the
    /// `Union` of a retrieve for each. `retrieve` has no terminology yet. `None` once reported.
    ///
    /// The path's type is the choice in each, so they differ only where a reference is expanded,
    /// or, under 2.0, where an alternative is a value set or code system, which compares by an
    /// implicit `~contains`.
    #[inline(never)]
    fn choice_retrieve(
        &mut self,
        range: TextRange,
        class: TypeId,
        path: &Path,
        alternatives: &[TypeId],
        retrieve: &RetrieveNode,
        terminology: NodeId,
    ) -> Option<(NodeKind, TypeId)> {
        let (vocabularies, others): (Vec<TypeId>, Vec<TypeId>) = alternatives
            .iter()
            .partition(|&&alternative| self.is_vocabulary(alternative));
        if !vocabularies.is_empty() {
            self.implicit_contains(path, terminology)?;
        }
        let reference = self.medication_reference(class, path, alternatives);
        let mut queries = Vec::new();
        for &alternative in alternatives {
            queries.push(match &reference {
                Some((at, reference)) if *at == alternative => {
                    let terminology = self.duplicate(terminology)?;
                    Some(self.medication_query(range, class, retrieve, reference, terminology)?)
                }
                _ => None,
            });
        }
        let strict = self.types.model(class)?.strict_retrieves;
        // The terminology itself goes to the first comparison; each other one gets a copy.
        let mut unused = Some(terminology);
        let mut shared = None;
        if !others.is_empty() {
            let others = Path {
                ty: if vocabularies.is_empty() {
                    path.ty
                } else {
                    self.types.choice(&SYSTEM, others.iter().copied())?
                },
                ..path.clone()
            };
            let terminology = self.take_or_copy(&mut unused, terminology)?;
            shared = Some(self.codes(&others, None, terminology, strict)?);
        }
        let mut contained = Vec::new();
        for &vocabulary in &vocabularies {
            let terminology = self.take_or_copy(&mut unused, terminology)?;
            let alternative = Path {
                ty: vocabulary,
                ..path.clone()
            };
            let comparator = Some(CodeComparator::EquivalentContains);
            let codes = self.codes(&alternative, comparator, terminology, strict)?;
            contained.push((vocabulary, codes));
        }
        let list = self.types.list(class);
        let mut shared_codes = shared.map(|(_, codes)| codes);
        let mut context = retrieve.context;
        let mut union = None;
        for (&alternative, query) in alternatives.iter().zip(queries) {
            let next = if let Some(query) = query {
                query
            } else {
                let found = contained.iter().find(|&&(ty, _)| ty == alternative);
                let (comparator, codes) = match (found, shared) {
                    (Some(&(_, codes)), _) => codes,
                    (None, Some((comparator, codes))) => {
                        let codes = self.take_or_copy(&mut shared_codes, codes)?;
                        (comparator, codes)
                    }
                    (None, None) => return None,
                };
                let context = match retrieve.context {
                    Some(original) => Some(self.take_or_copy(&mut context, original)?),
                    None => None,
                };
                let retrieve = RetrieveNode {
                    code: Some((path.text.clone(), comparator)),
                    codes: Some(codes),
                    context,
                    ..retrieve.clone()
                };
                let kind = NodeKind::Retrieve(Box::new(retrieve));
                self.push_synthesized(kind, list, range)
            };
            union = Some(match union {
                None => next,
                Some(union) => {
                    let (kind, ty) =
                        self.set_operator(OperatorName::Union, [union, next], None, range);
                    self.push_synthesized(kind, ty, range)
                }
            });
        }
        // The caller pushes the last one.
        let root = self.nodes.pop().filter(|_| union.is_some())?;
        Some((root.kind, root.ty))
    }

    /// `original` the first time, which `unused` holds until then, and a copy of it after.
    fn take_or_copy(&mut self, unused: &mut Option<NodeId>, original: NodeId) -> Option<NodeId> {
        match unused.take() {
            Some(node) => Some(node),
            None => self.duplicate(original),
        }
    }

    /// `retrieve`, with copies of the nodes it uses.
    fn copy_of(&mut self, retrieve: &RetrieveNode) -> Option<RetrieveNode> {
        let mut copy = retrieve.clone();
        for operand in [&mut copy.context, &mut copy.codes].into_iter().flatten() {
            *operand = self.duplicate(*operand)?;
        }
        Some(copy)
    }

    /// The alternative of `path` that is a reference to expand, for a retrieve of `class`.
    fn medication_reference(
        &mut self,
        class: TypeId,
        path: &Path,
        alternatives: &[TypeId],
    ) -> Option<(TypeId, MedicationReference)> {
        self.conversion_library("FHIRHelpers")?;
        let model = self.types.model(class)?;
        let name = model.type_at(class)?.name.as_str();
        if !MEDICATION_REFERENCES.contains(&(name, path.text.as_str())) {
            return None;
        }
        let alternative = alternatives.iter().copied().find(|&ty| {
            let model = self.types.model(ty);
            let alternative = model.as_ref().and_then(|model| model.type_at(ty));
            alternative.is_some_and(|alternative| alternative.name == "Reference")
        })?;
        let &[medication] = model.lookup(MEDICATION).as_slice() else {
            return None;
        };
        let template = model.type_at(medication)?.identifier.clone();
        // A model without one of these elements has nothing to expand to.
        let before = (self.nodes.len(), self.diagnostics.len());
        let text = format!("{}.reference", path.text);
        let mut element = |ty, path: &str| {
            let path = CodePath::dotted(path, TextRange::default());
            self.path_type(ty, &path.steps)
        };
        let found = (
            element(class, &text),
            element(medication, "id"),
            element(medication, "code"),
        );
        let (Some(reference), Some(id), Some(code)) = found else {
            self.undo(before);
            return None;
        };
        let expansion = MedicationReference {
            path: text,
            reference,
            medication,
            template,
            id,
            code,
        };
        Some((alternative, expansion))
    }

    /// A retrieve of `class` by the code of the [`MEDICATION`] each item refers to; `None` once
    /// reported:
    ///
    /// ```cql
    /// [<class>] MR
    ///   with [Medication] M
    ///     such that M.id = Last(Split(MR.medication.reference, '/'))
    ///       and M.code in <terminology>
    /// ```
    fn medication_query(
        &mut self,
        range: TextRange,
        class: TypeId,
        retrieve: &RetrieveNode,
        reference: &MedicationReference,
        terminology: NodeId,
    ) -> Option<NodeId> {
        let request_alias = self.alias_not_in("MR", terminology);
        let medication_alias = self.alias_not_in("M", terminology);
        let mut bare = |ty, template| {
            let retrieve = RetrieveNode {
                template,
                ..self.copy_of(&RetrieveNode {
                    code: None,
                    codes: None,
                    ..retrieve.clone()
                })?
            };
            let list = self.types.list(ty);
            Some(self.push_synthesized(NodeKind::Retrieve(Box::new(retrieve)), list, range))
        };
        let requests = bare(class, retrieve.template.clone())?;
        let medications = bare(reference.medication, reference.template.clone())?;

        let id = self.alias_element(&medication_alias, "id", reference.id, range);
        let text = self.alias_element(&request_alias, &reference.path, reference.reference, range);
        let separator = NodeKind::Literal("/".to_owned());
        let separator = self.push_synthesized(separator, TypeId::STRING, range);
        let parts = self.implicit_operator(OperatorName::Split, vec![text, separator], range);
        let id_text = self.implicit_operator(OperatorName::Last, vec![parts], range);
        let same = self.implicit_operator(OperatorName::Equal, vec![id, id_text], range);

        let code = self.alias_element(&medication_alias, "code", reference.code, range);
        let terms = self.ty(terminology);
        let compared = if self.types.element(terms).is_some() {
            self.implicit_operator(OperatorName::In, vec![code, terminology], range)
        } else if let Some((kind, ty)) = self.in_terminology(code, terminology, range) {
            self.push_synthesized(kind, ty, range)
        } else {
            let name = if self.types.is_subtype(&SYSTEM, terms, TypeId::VOCABULARY) {
                OperatorName::In
            } else {
                OperatorName::Equivalent
            };
            self.implicit_operator(name, vec![code, terminology], range)
        };
        let such_that = self.implicit_operator(OperatorName::And, vec![same, compared], range);
        if self.ty(such_that) == TypeId::ERROR {
            return None;
        }
        let query = QueryNode {
            sources: vec![(request_alias, requests, range)],
            relationships: vec![RelationshipNode {
                without: false,
                alias: medication_alias,
                source: medications,
                such_that,
                range,
            }],
            ..QueryNode::default()
        };
        let list = self.types.list(class);
        Some(self.push_synthesized(NodeKind::Query(Box::new(query)), list, range))
    }

    fn alias_element(&mut self, alias: &str, path: &str, ty: TypeId, range: TextRange) -> NodeId {
        let kind = NodeKind::Element {
            source: ElementOf::Alias(alias.to_owned()),
            path: path.to_owned(),
        };
        self.push_synthesized(kind, ty, range)
    }

    fn implicit_operator(
        &mut self,
        name: OperatorName,
        operands: Vec<NodeId>,
        range: TextRange,
    ) -> NodeId {
        let (kind, ty) = self.operator(name, operands, range);
        self.push_synthesized(kind, ty, range)
    }

    /// `name`, or a name like it when `expr` refers to an enclosing query's alias of that name, which
    /// this one would hide (a Deviation).
    fn alias_not_in(&self, name: &str, expr: NodeId) -> String {
        let visible = |name: &str| {
            let mut aliases = self.visible().iter().flat_map(|scope| &scope.aliases);
            aliases.any(|(alias, _)| alias == name)
        };
        let mut pending = if visible(name) {
            vec![expr]
        } else {
            Vec::new()
        };
        while let Some(id) = pending.pop() {
            let kind = &self.nodes[id.index()].kind;
            match kind {
                NodeKind::AliasRef(alias)
                | NodeKind::Element {
                    source: ElementOf::Alias(alias),
                    ..
                } if alias == name => {
                    let mut names = (1_u32..).map(|number| format!("{name}{number}"));
                    return names
                        .find(|name| !visible(name))
                        .unwrap_or_else(|| name.to_owned());
                }
                _ => pending.extend(kind.children()),
            }
        }
        name.to_owned()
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
        let comparator = match comparator {
            None if self.is_vocabulary(path.ty) => Some(self.implicit_contains(path, terminology)?),
            comparator => comparator,
        };
        let ty = self.ty(terminology);
        let list = self.types.element(ty);
        let whole = list.is_some() || self.is_vocabulary(ty);
        let comparator = comparator.unwrap_or(if whole {
            CodeComparator::In
        } else {
            CodeComparator::Equivalent
        });
        let resolution = self.comparison(path.ty, comparator, ty, strict);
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
    ///
    /// `~in` is `in` by equivalence; against a value set or a code system both are the terminology
    /// operator. `~contains` on a value set or code system path is the terminology operator of
    /// that name, and on a list `EquivalentContains`. `contains` is list `Contains`, which has no
    /// terminology form (04-logicalspecification#codecomparator).
    ///
    /// Without a comparison the retrieve still compiles, with a warning, unless the model is
    /// `strict`, so only then may a declared conversion give it one.
    fn comparison(
        &mut self,
        path: TypeId,
        comparator: CodeComparator,
        terminology: TypeId,
        strict: bool,
    ) -> Option<Resolution> {
        use CodeComparator::{Contains, Equal, Equivalent, EquivalentContains, EquivalentIn, In};
        let paths = self.types.element(path).is_some();
        let terminologies = self.types.element(terminology).is_some();
        let mut right = terminology;
        let operator = match (comparator, terminology, paths) {
            (Equal, ..) => OperatorName::Equal,
            (Equivalent, ..) => OperatorName::Equivalent,
            (Contains, ..) => OperatorName::Contains,
            (In | EquivalentIn, TypeId::VALUE_SET, false) => OperatorName::InValueSet,
            (In | EquivalentIn, TypeId::VALUE_SET, true) => OperatorName::AnyInValueSet,
            (In | EquivalentIn, TypeId::CODE_SYSTEM, false) => OperatorName::InCodeSystem,
            (In | EquivalentIn, TypeId::CODE_SYSTEM, true) => OperatorName::AnyInCodeSystem,
            (In | EquivalentIn, ..) => match self.types.element(terminology) {
                Some(element @ (TypeId::CODE | TypeId::CONCEPT)) => {
                    right = element;
                    OperatorName::Equivalent
                }
                _ if comparator == In => OperatorName::In,
                _ => OperatorName::EquivalentIn,
            },
            (EquivalentContains, ..) => match (path, terminologies) {
                (TypeId::VALUE_SET, false) => OperatorName::ValueSetContains,
                (TypeId::VALUE_SET, true) => OperatorName::ValueSetContainsAny,
                (TypeId::CODE_SYSTEM, false) => OperatorName::CodeSystemContains,
                (TypeId::CODE_SYSTEM, true) => OperatorName::CodeSystemContainsAny,
                _ => OperatorName::EquivalentContains,
            },
        };
        let env = self.env_in(if strict {
            super::Phase::Declared
        } else {
            super::Phase::Undeclared
        });
        let Outcome::Resolved(resolution) = resolve::resolve(env, operator, &[path, right]) else {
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
            None if matches!(
                comparator,
                CodeComparator::In | CodeComparator::EquivalentIn
            ) =>
            {
                codes
            }
            None if self.types.is_subtype(&SYSTEM, ty, TypeId::VOCABULARY) => codes,
            None if ty == TypeId::CONCEPT => {
                let kind = NodeKind::Element {
                    source: ElementOf::Node(codes),
                    path: "codes".to_owned(),
                };
                let list = self.types.list(TypeId::CODE);
                self.push_conversion(kind, list, codes)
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
        let list = self.types.list(self.ty(operand));
        self.push_conversion(NodeKind::ToList(operand), list, operand)
    }

    /// The codes of a list of Concepts, as `<concepts>.codes` is spelled.
    fn codes_of_concepts(&mut self, concepts: NodeId) -> NodeId {
        let range = self.nodes[concepts.index()].range;
        let name = ast::Text {
            value: "codes".to_owned(),
            range,
        };
        let (kind, ty) = self.list_traversal(concepts, &name, range);
        self.push_synthesized(kind, ty, range)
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
