//! Lowering: the only code that builds ELM (ADR 0005). It emits every metadata field (result
//! types, locators, `localId`s, and `All` signatures on invocations); the strip pass drops the
//! ones the options turn off.
//!
//! A node gets a locator, and a narrative span (ADR 0004), when it is written in the source (its
//! [`Origin`]). An implicit conversion has no source of its own, so, as in the translator, it gets
//! no locator, but its narrative span is that of the node it converts, which it nests outside. The
//! nodes a phrase or a conversion builds, and operands copied into several places, get neither: the
//! comparisons of `between`, the interval of a timing phrase, the alias of a list conversion, the
//! properties an interval conversion reads, and the clauses of a query a method builds. Each keeps
//! its result type, which is part of Elmforge's metadata superset (ADR 0004). A named type is
//! written as `resultTypeName` and a list or interval type as `resultTypeSpecifier`, as the
//! translator writes them. Neither do the components of a Date, `DateTime`, or Time literal get
//! locators.

use std::collections::HashMap;

use elmforge_elm::{
    Abs, AccessModifier, Add, After, Aggregate, AggregateClause, AliasRef, AliasedQuerySource,
    AllTrue, And, Annotation, AnyAliasedQuerySource, AnyExpressionDef, AnyInCodeSystem,
    AnyInValueSet, AnyInfoDef, AnyTrue, As, Avg, Before, ByColumn, ByDirection, ByExpression,
    CalculateAge, CalculateAgeAt, CanConvertQuantity, Case, CaseItem, Ceiling, Children,
    ChoiceTypeSpecifier, ClassInfoDef, ClassInfoDefElement, Coalesce, CodeDef, CodeRef,
    CodeSystemContains, CodeSystemContainsAny, CodeSystemDef, CodeSystemRef, Collapse, Combine,
    Comparable, Concatenate, Concept, ConceptDef, ConceptRef, Contains, ContextDef, ContextInfoDef,
    ConversionInfoDef, ConvertQuantity, ConvertsToBoolean, ConvertsToDate, ConvertsToDateTime,
    ConvertsToDecimal, ConvertsToInteger, ConvertsToLong, ConvertsToQuantity, ConvertsToRatio,
    ConvertsToString, ConvertsToTime, Count, CqlToElmBase, Date, DateFrom, DateTime,
    DateTimeComponentFrom, DateTimePrecision, Decimal, Descendants, Descendents, DifferenceBetween,
    DirectiveDef, Distinct, Divide, DurationBetween, End, Ends, EndsWith, Equal, Equivalent,
    EquivalentContains, EquivalentIn, Except, Exists, Exp, Expand, Expression, ExpressionDef,
    ExpressionRef, First, Flatten, Floor, FunctionDef, FunctionRef, GeometricMean, Greater,
    GreaterOrEqual, HighBoundary, IdentifierRef, If, Implies, In, InCodeSystem, InValueSet,
    IncludeDef, IncludedIn, Includes, IndexOf, Indexer, Instance, InstanceElement, Intersect,
    Interval, IntervalTypeSpecifier, Is, IsFalse, IsNull, IsTrue, Iteration, Last, LastPositionOf,
    Length, Less, LessOrEqual, LetClause, Library, LibraryCodeSystems, LibraryCodes,
    LibraryConcepts, LibraryContexts, LibraryDirectives, LibraryIncludes, LibraryInfoDefs,
    LibraryParameters, LibraryStatements, LibraryUsings, LibraryValueSets, List, ListTypeSpecifier,
    Literal, Ln, Log, LowBoundary, Lower, Matches, Max, MaxValue, Median, Meets, MeetsAfter,
    MeetsBefore, Message, Min, MinValue, Mode, Modulo, Multiply, NamedTypeSpecifier, Negate, Not,
    Now, Null, OperandDef, OperandRef, Or, Overlaps, OverlapsAfter, OverlapsBefore, ParameterDef,
    ParameterRef, PointFrom, PopulationStdDev, PopulationVariance, PositionOf, Power, Precision,
    Predecessor, Product, ProperContains, ProperIn, ProperIncludedIn, ProperIncludes, Property,
    QName, Quantity, Query, QueryLetRef, Ratio, RelationshipClause, RelationshipInfoDef, Repeat,
    ReplaceMatches, Retrieve, ReturnClause, Round, SameAs, SameOrAfter, SameOrBefore,
    SingletonFrom, Size, Slice, SortByItem, SortClause, SortDirection, Split, SplitOnMatches,
    Start, Starts, StartsWith, StdDev, Substring, SubsumedBy, Subsumes, Subtract, Successor, Sum,
    Time, TimeFrom, TimeOfDay, TimezoneOffsetFrom, ToBoolean, ToChars, ToConcept, ToDate,
    ToDateTime, ToDecimal, ToInteger, ToList, ToLong, ToQuantity, ToRatio, ToString, ToTime, Today,
    Total, Truncate, TruncatedDivide, Tuple, TupleElement, TupleElementDefinition,
    TupleTypeSpecifier, TypeSpecifier, Union, Upper, UsingDef, ValueSetContains,
    ValueSetContainsAny, ValueSetDef, ValueSetRef, Variance, VersionedIdentifier, Width, With,
    Without, Xor,
};

use crate::catalog::{OperatorName, SYSTEM};
use crate::check::{
    CheckedContext, CheckedConversion, CheckedDef, CheckedInclude, CheckedKind, CheckedLibrary,
    CheckedOperand, CheckedRelationship, CheckedType, CheckedTypeSpec, CheckedUsing, Closed,
    ConvertKind, ElementOf, Node, NodeId, NodeKind, Origin, QueryNode, RatioTerm, RefKind, SortKey,
    StructureOperator, TermRef, Tree,
};
use crate::diagnostic::{Code, Diagnostic};
use crate::narrative::{Declaration, SpanRecord};
use crate::options::Options;
use crate::source::{SourceId, TextRange};
use crate::syntax::ast::{self, Access, CodeComparator, TemporalKind};
use crate::syntax::{Locator, Tag};
use crate::types::{SYSTEM_URI, Shape, TypeId, Types};

/// The alias of the Query that converts a list element by element, as the translator names it.
const LIST_ALIAS: &str = "X";

/// The scope of a `Repeat`, as the translator names it.
const THIS: &str = "$this";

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

/// A Library's declarations, grouped by the ELM section each goes in, in source order.
#[derive(Default)]
struct Sections {
    parameters: Vec<ParameterDef>,
    code_systems: Vec<CodeSystemDef>,
    value_sets: Vec<ValueSetDef>,
    codes: Vec<CodeDef>,
    concepts: Vec<ConceptDef>,
    statements: Vec<AnyExpressionDef>,
}

/// One part of the model that a Library declares.
enum Info<'a> {
    Type(&'a CheckedType),
    Context(&'a CheckedContext),
    Conversion(&'a CheckedConversion),
}

/// The ELM depth of the root of a Checked Tree, and of the nodes numbered outside one, inside
/// the declaration at depth 0.
const TREE_DEPTH: u32 = 1;

/// The ELM depth of one level of a Checked Tree: the node, its clauses, and their items.
const LEVEL: u32 = 3;

/// Where each node of a Checked Tree sits, for narrative (ADR 0004).
struct Layout {
    /// Whether each node has a source span: it was written, or it converts a node that has one.
    spanned: Vec<bool>,
    /// Each node's ELM depth below the root, [`LEVEL`] per level of the tree.
    depth: Vec<u32>,
}

impl Layout {
    fn of(tree: &Tree) -> Self {
        let nodes = tree.nodes();
        let mut spanned = Vec::with_capacity(nodes.len());
        // Post-order: a converted node comes before its conversion.
        for node in nodes {
            let has_span = match node.origin {
                Origin::Written => true,
                Origin::Conversion(of) => spanned.get(of.index()).copied().unwrap_or(false),
                Origin::Synthesized => false,
            };
            spanned.push(has_span);
        }
        // And a node's operands come before it, so a reverse walk meets each node's user first.
        let mut depth = vec![0; nodes.len()];
        for (index, node) in nodes.iter().enumerate().rev() {
            let below = depth[index] + LEVEL;
            for child in node.kind.children() {
                if let Some(slot) = depth.get_mut(child.index()) {
                    *slot = below;
                }
            }
        }
        Self { spanned, depth }
    }
}

/// Whether one node of a Checked Tree has a source span, and its ELM depth.
#[derive(Clone, Copy)]
struct Placement {
    spanned: bool,
    depth: u32,
}

struct Lowerer<'a> {
    tags: &'a HashMap<u32, Vec<Tag>>,
    ids: LocalIds,
    /// The span of every node numbered from source, by declaration, when narrative is on
    /// (ADR 0004).
    spans: Option<Vec<Declaration>>,
    /// The ELM depth of the nodes [`Self::number_at`] numbers, which orders spans that share a
    /// range: the declaration is at 0, and each Checked Tree node at [`LEVEL`] times its depth
    /// in the tree past [`TREE_DEPTH`], so that a query's clauses, and the items of its sort
    /// clause, fit between it and its operands.
    depth: u32,
    /// Whether the nodes [`Self::number_at`] numbers are written in the source. Those of a node
    /// with no source of its own, such as the type of a copied `as`, or the clauses of a query a
    /// method builds, are not.
    written: bool,
    locator: &'a Locator<'a>,
    source: &'a SourceId,
    types: &'a Types,
    /// The compilation's Language Version, for the values a 1.5 field cannot take (ADR 0010).
    version: crate::LanguageVersion,
}

/// A lowered Library, with the span of every node lowering numbered from source when narrative
/// is on.
pub(crate) struct Lowered {
    pub(crate) library: Library,
    /// Each declaration numbered from source, in numbering order. Empty when narrative is off.
    pub(crate) declarations: Vec<Declaration>,
}

/// Lowers a checked Library, recording spans when narrative is enabled. An error type or an
/// unavailable ELM construct reaching here is a broken invariant (ADR 0010).
pub(crate) fn lower(
    library: &CheckedLibrary,
    types: &Types,
    locator: &Locator<'_>,
    source: &SourceId,
    options: &Options,
) -> Result<Lowered, Box<Diagnostic>> {
    let mut lowerer = Lowerer {
        tags: &library.tags,
        ids: LocalIds::default(),
        spans: options.narrative.then(Vec::new),
        depth: TREE_DEPTH,
        written: true,
        locator,
        source,
        types,
        version: options.language_version,
    };
    let local_id = Some(lowerer.ids.next());
    let directives: Vec<DirectiveDef> = library
        .directives
        .iter()
        .map(|directive| lowerer.directive(directive))
        .collect();
    let (system_id, system_locator) = match library.system {
        Some(range) => lowerer.number_declaration(range),
        None => (Some(lowerer.ids.next()), None),
    };
    let system = UsingDef {
        local_id: system_id,
        locator: system_locator,
        result_type_name: None,
        local_identifier: "System".to_owned(),
        uri: SYSTEM_URI.to_owned(),
        name: None,
        version: None,
        annotation: library
            .system
            .map_or_else(Vec::new, |range| lowerer.annotation(range)),
        result_type_specifier: None,
    };
    let mut usings = vec![system];
    usings.extend(library.usings.iter().map(|using| lowerer.using(using)));
    let includes: Vec<IncludeDef> = library
        .includes
        .iter()
        .map(|include| lowerer.include(include))
        .collect::<Result<_, _>>()?;
    let contexts = lowerer.contexts(&library.contexts);
    let mut sections = Sections::default();
    for def in &library.definitions {
        lowerer.declaration(def, &mut sections)?;
    }
    let Sections {
        parameters,
        code_systems,
        value_sets,
        codes,
        concepts,
        statements,
    } = sections;
    let info_defs = lowerer.info_defs(library)?;
    let header = library.range;
    let library = Library {
        local_id,
        locator: None,
        result_type_name: None,
        annotation: lowerer.annotation(library.range),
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
        directives: (!directives.is_empty()).then_some(LibraryDirectives { def: directives }),
        usings: Some(LibraryUsings { def: usings }),
        includes: (!includes.is_empty()).then_some(LibraryIncludes { def: includes }),
        parameters: (!parameters.is_empty()).then_some(LibraryParameters { def: parameters }),
        code_systems: (!code_systems.is_empty())
            .then_some(LibraryCodeSystems { def: code_systems }),
        value_sets: (!value_sets.is_empty()).then_some(LibraryValueSets { def: value_sets }),
        codes: (!codes.is_empty()).then_some(LibraryCodes { def: codes }),
        concepts: (!concepts.is_empty()).then_some(LibraryConcepts { def: concepts }),
        contexts,
        statements: (!statements.is_empty()).then_some(LibraryStatements { def: statements }),
        info_defs: (!info_defs.is_empty()).then_some(LibraryInfoDefs { def: info_defs }),
    };
    check_version(&library, options.language_version, source, header)?;
    Ok(Lowered {
        library,
        declarations: lowerer.spans.unwrap_or_default(),
    })
}

/// Check the completed tree before any metadata is stripped. A System function can be
/// newer than its ELM representation, as with `Slice`, so only wire markers apply here.
fn check_version(
    library: &Library,
    version: crate::LanguageVersion,
    source: &SourceId,
    header: TextRange,
) -> Result<(), Box<Diagnostic>> {
    library.check_version(version).map_err(|kind| {
        Box::new(internal(
            source,
            header,
            &format!("an ELM {kind} node or field unavailable in CQL {version}"),
        ))
    })
}

impl Lowerer<'_> {
    fn internal(&self, range: TextRange, what: &str) -> Diagnostic {
        internal(self.source, range, what)
    }

    /// Numbers a node built from the source at `range`: its `localId` and its locator. When
    /// narrative is on, it also records the span. Inside a node with no source of its own, it
    /// gives only a `localId`.
    fn number_at(&mut self, range: TextRange) -> (Option<String>, Option<String>) {
        let local_id = self.ids.next();
        if !self.written {
            return (Some(local_id), None);
        }
        self.record(&local_id, range, self.depth);
        (Some(local_id), Some(self.locator.locate(range)))
    }

    /// Numbers a declaration that carries narrative, built from the source at `range`. The
    /// spans recorded until the next one are its own.
    fn number_declaration(&mut self, range: TextRange) -> (Option<String>, Option<String>) {
        let local_id = self.ids.next();
        if let Some(declarations) = &mut self.spans {
            declarations.push(Declaration {
                local_id: local_id.clone(),
                range,
                spans: Vec::new(),
            });
        }
        self.record(&local_id, range, 0);
        (Some(local_id), Some(self.locator.locate(range)))
    }

    /// Records the span of a node numbered `local_id`, at ELM depth `depth`, in the declaration
    /// being lowered, when narrative is on.
    fn record(&mut self, local_id: &str, range: TextRange, depth: u32) {
        if let Some(declaration) = self.spans.as_mut().and_then(|spans| spans.last_mut()) {
            declaration.spans.push(SpanRecord {
                range,
                local_id: local_id.to_owned(),
                depth,
            });
        }
    }

    /// A directive, with its value as written: a consumer sees `minutes`, not `minute`.
    // spec: 04-logicalspecification#directivedef
    fn directive(&mut self, directive: &ast::Directive) -> DirectiveDef {
        let (local_id, locator) = self.number_declaration(directive.range);
        DirectiveDef {
            local_id,
            locator,
            result_type_name: None,
            identifier: directive.name.value.clone(),
            value: directive.value.as_ref().map(|value| value.value.clone()),
            annotation: self.annotation(directive.range),
            result_type_specifier: None,
        }
    }

    fn using(&mut self, using: &CheckedUsing) -> UsingDef {
        let (local_id, locator) = self.number_declaration(using.range);
        UsingDef {
            local_id,
            locator,
            result_type_name: None,
            local_identifier: using.local_name.clone(),
            uri: using.url.clone(),
            name: using.name.clone(),
            version: using.version.clone(),
            annotation: self.annotation(using.range),
            result_type_specifier: None,
        }
    }

    fn include(&mut self, include: &CheckedInclude) -> Result<IncludeDef, Box<Diagnostic>> {
        let (local_id, locator) = self.number_declaration(include.range);
        let bind = match &include.bind {
            Some(tree) => {
                if let Expression::Tuple(tuple) = self.tree(tree)? {
                    Some(tuple)
                } else {
                    let range = tree.root().range;
                    return Err(Box::new(
                        self.internal(range, "a `bind` clause not a tuple"),
                    ));
                }
            }
            None => None,
        };
        Ok(IncludeDef {
            local_id,
            locator,
            result_type_name: None,
            local_identifier: include.local_name.clone(),
            media_type: None,
            path: include.path.clone(),
            version: include.version.clone(),
            annotation: self.annotation(include.range),
            result_type_specifier: None,
            bind,
        })
    }

    /// The `context` declarations, each as it is named.
    fn contexts(&mut self, contexts: &[(String, TextRange)]) -> Option<LibraryContexts> {
        let def: Vec<ContextDef> = contexts
            .iter()
            .map(|(name, range)| {
                let (local_id, locator) = self.number_declaration(*range);
                ContextDef {
                    local_id,
                    locator,
                    result_type_name: None,
                    name: Some(name.clone()),
                    annotation: Vec::new(),
                    result_type_specifier: None,
                }
            })
            .collect();
        (!def.is_empty()).then_some(LibraryContexts { def })
    }

    /// The class types, contexts and conversions the Library declares, in source order. The
    /// namespace of each type is the name of its model, which is the Library's
    /// (03-developersguide#model-metadata). `InfoDef` has no access level.
    fn info_defs(&mut self, library: &CheckedLibrary) -> Result<Vec<AnyInfoDef>, Box<Diagnostic>> {
        let model = &library.model;
        let types = model.types.iter();
        let contexts = model.contexts.iter();
        let conversions = model.conversions.iter();
        let mut declared: Vec<(u32, Info)> = types
            .map(|ty| (ty.range.start, Info::Type(ty)))
            .chain(contexts.map(|context| (context.range.start, Info::Context(context))))
            .chain(conversions.map(|c| (c.range.start, Info::Conversion(c))))
            .collect();
        declared.sort_by_key(|&(start, _)| start);
        let mut defs = Vec::with_capacity(declared.len());
        for (_, info) in declared {
            defs.push(match info {
                Info::Type(ty) => self.class_info(ty, &library.name)?,
                Info::Context(context) => self.context_info(context)?,
                Info::Conversion(conversion) => self.conversion_info(conversion)?,
            });
        }
        Ok(defs)
    }

    /// The schema has no field for whether the conversion is implicit, nor for its access level.
    // spec: 04-logicalspecification#conversioninfodef
    fn conversion_info(
        &mut self,
        conversion: &CheckedConversion,
    ) -> Result<AnyInfoDef, Box<Diagnostic>> {
        let (local_id, locator) = self.number_declaration(conversion.range);
        Ok(AnyInfoDef::ConversionInfoDef(ConversionInfoDef {
            local_id,
            locator,
            result_type_name: None,
            function_name: Some(conversion.function.clone()),
            annotation: self.annotation(conversion.range),
            result_type_specifier: None,
            from_type_specifier: self.declared_type(&conversion.from)?,
            to_type_specifier: self.declared_type(&conversion.to)?,
        }))
    }

    // spec: 04-logicalspecification#contextinfodef
    fn context_info(&mut self, context: &CheckedContext) -> Result<AnyInfoDef, Box<Diagnostic>> {
        let (local_id, locator) = self.number_declaration(context.range);
        let TypeSpecifier::NamedTypeSpecifier(context_type) =
            self.declared_type(&context.type_spec)?
        else {
            let what = "a context of a type that has no name";
            return Err(Box::new(self.internal(context.type_spec.range, what)));
        };
        Ok(AnyInfoDef::ContextInfoDef(ContextInfoDef {
            local_id,
            locator,
            result_type_name: None,
            name: Some(context.name.clone()),
            annotation: self.annotation(context.range),
            result_type_specifier: None,
            context_type,
            key_element: context.keys.clone(),
        }))
    }

    // spec: 04-logicalspecification#classinfodef
    fn class_info(&mut self, ty: &CheckedType, model: &str) -> Result<AnyInfoDef, Box<Diagnostic>> {
        let (local_id, locator) = self.number_declaration(ty.range);
        let base_type_specifier = match &ty.base {
            Some(base) => self.declared_type(base)?,
            None => self.type_specifier(TypeId::ANY, ty.range)?,
        };
        let mut element = Vec::with_capacity(ty.elements.len());
        for declared in &ty.elements {
            let (local_id, locator) = self.number_at(declared.range);
            element.push(ClassInfoDefElement {
                local_id,
                locator,
                result_type_name: None,
                name: declared.name.clone(),
                prohibited: declared.prohibited.then_some(true),
                one_based: None,
                annotation: self.annotation(declared.range),
                result_type_specifier: None,
                element_type_specifier: self.declared_type(&declared.type_spec)?,
            });
        }
        let relationships = ty.relationships.iter();
        let context_relationship = relationships
            .map(|relationship| self.context_relationship(relationship))
            .collect();
        Ok(AnyInfoDef::ClassInfoDef(ClassInfoDef {
            local_id,
            locator,
            result_type_name: None,
            namespace: Some(model.to_owned()),
            name: ty.name.clone(),
            identifier: ty.identifier.clone(),
            label: ty.label.clone(),
            retrievable: ty.retrievable.then_some(true),
            primary_code_path: ty.code_path.clone(),
            primary_value_set_path: None,
            annotation: self.annotation(ty.range),
            result_type_specifier: None,
            base_type_specifier,
            element,
            context_relationship,
            target_context_relationship: Vec::new(),
        }))
    }

    // spec: 04-logicalspecification#relationshipinfodef
    fn context_relationship(&mut self, relationship: &CheckedRelationship) -> RelationshipInfoDef {
        let (local_id, locator) = self.number_at(relationship.range);
        RelationshipInfoDef {
            local_id,
            locator,
            result_type_name: None,
            context: relationship.context.clone(),
            annotation: Vec::new(),
            result_type_specifier: None,
            related_key_element: relationship.elements.clone(),
        }
    }

    /// The annotation of the declaration at `range`: its comment tags, if it has any.
    fn annotation(&self, range: TextRange) -> Vec<CqlToElmBase> {
        let Some(tags) = self.tags.get(&range.start) else {
            return Vec::new();
        };
        let t = tags
            .iter()
            .map(|tag| elmforge_elm::Tag {
                name: Some(tag.name.clone()),
                value: tag.value.clone(),
            })
            .collect();
        vec![CqlToElmBase::Annotation(Annotation {
            t,
            s: None,
            locator: None,
        })]
    }

    fn type_name(&self, ty: TypeId, range: TextRange) -> Result<QName, Box<Diagnostic>> {
        if let Some(model) = self.types.model(ty)
            && let Some(ty) = model.type_at(ty)
        {
            return Ok(QName::new(model.url.clone(), ty.name.clone()));
        }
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
            Some(Shape::Interval(point)) => {
                let local_id = Some(self.ids.next());
                let point_type = Box::new(self.type_specifier(point, range)?);
                Ok(TypeSpecifier::IntervalTypeSpecifier(
                    IntervalTypeSpecifier {
                        local_id,
                        locator: None,
                        result_type_name: None,
                        annotation: Vec::new(),
                        result_type_specifier: None,
                        point_type,
                    },
                ))
            }
            Some(Shape::Tuple(elements)) => {
                let local_id = Some(self.ids.next());
                let element = elements
                    .iter()
                    .map(|(name, ty)| {
                        Ok(TupleElementDefinition {
                            local_id: Some(self.ids.next()),
                            locator: None,
                            result_type_name: None,
                            name: name.clone(),
                            annotation: Vec::new(),
                            result_type_specifier: None,
                            element_type: Some(Box::new(self.type_specifier(*ty, range)?)),
                        })
                    })
                    .collect::<Result<_, Box<Diagnostic>>>()?;
                Ok(TypeSpecifier::TupleTypeSpecifier(TupleTypeSpecifier {
                    local_id,
                    locator: None,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    element,
                }))
            }
            Some(Shape::Choice(alternatives)) => {
                let local_id = Some(self.ids.next());
                let choice = alternatives
                    .iter()
                    .map(|&ty| self.type_specifier(ty, range))
                    .collect::<Result<_, _>>()?;
                Ok(TypeSpecifier::ChoiceTypeSpecifier(ChoiceTypeSpecifier {
                    local_id,
                    locator: None,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    choice,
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
            Some(Shape::List(_) | Shape::Interval(_) | Shape::Tuple(_) | Shape::Choice(_)) => {
                Ok((None, Some(self.type_specifier(ty, range)?)))
            }
            None => Err(Box::new(
                self.internal(range, "an expression with the error type"),
            )),
        }
    }

    /// Lowers one declaration into its section.
    fn declaration(
        &mut self,
        def: &CheckedDef,
        sections: &mut Sections,
    ) -> Result<(), Box<Diagnostic>> {
        let (local_id, locator) = self.number_declaration(def.range);
        let access_level = Some(access(def.access));
        match &def.kind {
            CheckedKind::Expression(tree) => sections.statements.push(
                AnyExpressionDef::ExpressionDef(self.expression_def(local_id, def, tree)?),
            ),
            CheckedKind::Context { template } => {
                let subject = self.context_def(local_id, def, template.clone())?;
                sections
                    .statements
                    .push(AnyExpressionDef::ExpressionDef(subject));
            }
            CheckedKind::Parameter { type_spec, default } => {
                let parameter = self.parameter(local_id, def, type_spec.as_ref(), default.as_ref());
                sections.parameters.push(parameter?);
            }
            CheckedKind::CodeSystem { id, version } => sections.code_systems.push(CodeSystemDef {
                local_id,
                locator,
                result_type_name: Some(self.type_name(def.ty, def.range)?),
                name: def.name.clone(),
                id: id.clone(),
                version: version.clone(),
                access_level,
                annotation: self.annotation(def.range),
                result_type_specifier: None,
            }),
            CheckedKind::ValueSet {
                id,
                version,
                code_systems,
            } => sections.value_sets.push(ValueSetDef {
                local_id,
                locator,
                result_type_name: Some(self.type_name(def.ty, def.range)?),
                name: Some(def.name.clone()),
                id: id.clone(),
                version: version.clone(),
                access_level,
                annotation: self.annotation(def.range),
                result_type_specifier: None,
                code_system: code_systems
                    .iter()
                    .map(|reference| self.code_system_ref(reference))
                    .collect(),
            }),
            CheckedKind::Code {
                id,
                display,
                code_system,
            } => sections.codes.push(CodeDef {
                local_id,
                locator,
                result_type_name: Some(self.type_name(def.ty, def.range)?),
                name: def.name.clone(),
                id: id.clone(),
                display: display.clone(),
                access_level,
                annotation: self.annotation(def.range),
                result_type_specifier: None,
                code_system: Some(self.code_system_ref(code_system)),
            }),
            CheckedKind::Function {
                operands,
                fluent,
                body,
            } => {
                let function =
                    self.function_def(local_id, locator, def, operands, *fluent, body.as_ref());
                sections
                    .statements
                    .push(AnyExpressionDef::FunctionDef(function?));
            }
            CheckedKind::Concept { display, codes } => sections.concepts.push(ConceptDef {
                local_id,
                locator,
                result_type_name: Some(self.type_name(def.ty, def.range)?),
                name: def.name.clone(),
                display: display.clone(),
                access_level,
                annotation: self.annotation(def.range),
                result_type_specifier: None,
                code: codes
                    .iter()
                    .map(|reference| {
                        let (local_id, locator) = self.number_at(reference.range);
                        CodeRef {
                            local_id,
                            locator,
                            result_type_name: Some(QName::new(SYSTEM_URI, "Code")),
                            name: Some(reference.name.clone()),
                            library_name: reference.library.clone(),
                            annotation: Vec::new(),
                            result_type_specifier: None,
                        }
                    })
                    .collect(),
            }),
        }
        Ok(())
    }

    fn function_def(
        &mut self,
        local_id: Option<String>,
        locator: Option<String>,
        def: &CheckedDef,
        operands: &[CheckedOperand],
        fluent: bool,
        body: Option<&Tree>,
    ) -> Result<FunctionDef, Box<Diagnostic>> {
        let (result_type_name, result_type_specifier) = self.result_type(def.ty, def.range)?;
        let operand = operands
            .iter()
            .map(|operand| {
                let (local_id, locator) = self.number_at(operand.range);
                Ok(OperandDef {
                    local_id,
                    locator,
                    result_type_name: None,
                    name: Some(operand.name.clone()),
                    operand_type: None,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    operand_type_specifier: Some(self.declared_type(&operand.type_spec)?),
                })
            })
            .collect::<Result<Vec<_>, Box<Diagnostic>>>()?;
        Ok(FunctionDef {
            local_id,
            locator,
            result_type_name,
            name: Some(def.name.clone()),
            context: Some(def.context.clone()),
            access_level: Some(access(def.access)),
            external: body.is_none().then_some(true),
            fluent: fluent.then_some(true),
            annotation: self.annotation(def.range),
            result_type_specifier,
            expression: body.map(|tree| self.tree(tree)).transpose()?,
            operand,
        })
    }

    fn expression_def(
        &mut self,
        local_id: Option<String>,
        def: &CheckedDef,
        tree: &Tree,
    ) -> Result<ExpressionDef, Box<Diagnostic>> {
        let (result_type_name, result_type_specifier) =
            self.result_type(def.result_type(), def.range)?;
        Ok(ExpressionDef {
            local_id,
            locator: Some(self.locator.locate(def.range)),
            result_type_name,
            name: Some(def.name.clone()),
            context: Some(def.context.clone()),
            access_level: Some(access(def.access)),
            annotation: self.annotation(def.range),
            result_type_specifier,
            expression: Some(self.tree(tree)?),
        })
    }

    /// The definition of a context's subject: the one instance of its class, without an access
    /// level, as the translator writes it.
    fn context_def(
        &mut self,
        local_id: Option<String>,
        def: &CheckedDef,
        template_id: Option<String>,
    ) -> Result<ExpressionDef, Box<Diagnostic>> {
        let locator = Some(self.locator.locate(def.range));
        let name = self.type_name(def.ty, def.range)?;
        let list = self.types.list(def.ty);
        // The Retrieve is written by the `context` itself, so it shares its span.
        let retrieve_id = self.ids.next();
        self.record(&retrieve_id, def.range, TREE_DEPTH);
        let retrieve = bare_retrieve(
            name.clone(),
            template_id,
            Meta {
                local_id: Some(retrieve_id),
                locator: locator.clone(),
                result_type_name: None,
                result_type_specifier: Some(self.type_specifier(list, def.range)?),
            },
        );
        let singleton = SingletonFrom {
            local_id: Some(self.ids.next()),
            locator: None,
            result_type_name: Some(name.clone()),
            annotation: Vec::new(),
            result_type_specifier: None,
            signature: Vec::new(),
            operand: Box::new(Expression::Retrieve(retrieve)),
        };
        Ok(ExpressionDef {
            local_id,
            locator,
            result_type_name: Some(name),
            name: Some(def.name.clone()),
            context: Some(def.context.clone()),
            access_level: None,
            annotation: Vec::new(),
            result_type_specifier: None,
            expression: Some(Expression::SingletonFrom(singleton)),
        })
    }

    fn parameter(
        &mut self,
        local_id: Option<String>,
        def: &CheckedDef,
        type_spec: Option<&CheckedTypeSpec>,
        default: Option<&Tree>,
    ) -> Result<ParameterDef, Box<Diagnostic>> {
        let (result_type_name, result_type_specifier) = self.result_type(def.ty, def.range)?;
        Ok(ParameterDef {
            local_id,
            locator: Some(self.locator.locate(def.range)),
            result_type_name,
            name: Some(def.name.clone()),
            parameter_type: None,
            access_level: Some(access(def.access)),
            annotation: self.annotation(def.range),
            result_type_specifier,
            default: default.map(|tree| self.tree(tree)).transpose()?,
            parameter_type_specifier: type_spec.map(|spec| self.declared_type(spec)).transpose()?,
        })
    }

    /// A type specifier written in the source, such as a parameter's type: it has a locator,
    /// and its result type, as the translator writes it.
    fn declared_type(&mut self, spec: &CheckedTypeSpec) -> Result<TypeSpecifier, Box<Diagnostic>> {
        let (local_id, locator) = self.number_at(spec.range);
        let shape = self.types.shape(spec.ty);
        if let Some(Shape::Named(_)) | None = shape {
            let name = self.type_name(spec.ty, spec.range)?;
            return Ok(TypeSpecifier::NamedTypeSpecifier(NamedTypeSpecifier {
                local_id,
                locator,
                result_type_name: Some(name.clone()),
                name,
                annotation: Vec::new(),
                result_type_specifier: None,
            }));
        }
        let result_type_specifier = Some(Box::new(self.type_specifier(spec.ty, spec.range)?));
        let inner = match (&shape, spec.parts.first()) {
            (Some(Shape::Interval(_) | Shape::List(_)), Some(part)) => {
                Some(self.declared_type(part)?)
            }
            _ => None,
        };
        Ok(match (shape, inner) {
            (Some(Shape::Interval(_)), Some(point)) => {
                TypeSpecifier::IntervalTypeSpecifier(IntervalTypeSpecifier {
                    local_id,
                    locator,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier,
                    point_type: Box::new(point),
                })
            }
            (Some(Shape::List(_)), Some(element)) => {
                TypeSpecifier::ListTypeSpecifier(ListTypeSpecifier {
                    local_id,
                    locator,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier,
                    element_type: Box::new(element),
                })
            }
            (Some(Shape::Tuple(elements)), _) => {
                let element = elements
                    .iter()
                    .zip(&spec.parts)
                    .zip(&spec.elements)
                    .map(|(((name, _), part), range)| {
                        let (local_id, locator) = self.number_at(*range);
                        Ok(TupleElementDefinition {
                            local_id,
                            locator,
                            result_type_name: None,
                            name: name.clone(),
                            annotation: Vec::new(),
                            result_type_specifier: None,
                            element_type: Some(Box::new(self.declared_type(part)?)),
                        })
                    })
                    .collect::<Result<_, Box<Diagnostic>>>()?;
                TypeSpecifier::TupleTypeSpecifier(TupleTypeSpecifier {
                    local_id,
                    locator,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier,
                    element,
                })
            }
            _ => {
                let choice = spec
                    .parts
                    .iter()
                    .map(|part| self.declared_type(part))
                    .collect::<Result<_, _>>()?;
                TypeSpecifier::ChoiceTypeSpecifier(ChoiceTypeSpecifier {
                    local_id,
                    locator,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier,
                    choice,
                })
            }
        })
    }

    fn code_system_ref(&mut self, reference: &TermRef) -> CodeSystemRef {
        let (local_id, locator) = self.number_at(reference.range);
        CodeSystemRef {
            local_id,
            locator,
            result_type_name: Some(QName::new(SYSTEM_URI, "CodeSystem")),
            name: Some(reference.name.clone()),
            library_name: reference.library.clone(),
            annotation: Vec::new(),
            result_type_specifier: None,
        }
    }

    /// Lowers a Checked Tree without recursion: its arena is in post-order, so every node's
    /// operands are lowered before it and wait in `lowered` until it takes them.
    fn tree(&mut self, tree: &Tree) -> Result<Expression, Box<Diagnostic>> {
        let base = self.depth;
        let layout = Layout::of(tree);
        let mut lowered: Vec<Option<Expression>> = Vec::with_capacity(tree.len());
        for (index, node) in tree.nodes().iter().enumerate() {
            if node.kind == NodeKind::Moved {
                lowered.push(None);
                continue;
            }
            let at = Placement {
                spanned: layout.spanned.get(index).copied().unwrap_or(false),
                depth: base.saturating_add(layout.depth.get(index).copied().unwrap_or(0)),
            };
            let expression = self.node(tree, node, at, &mut lowered);
            self.depth = base;
            self.written = true;
            lowered.push(Some(expression?));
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
        at: Placement,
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
        let local_id = self.ids.next();
        // A conversion shares the span of the node it converts, but has no locator, as in the
        // translator.
        let written = at.spanned && node.origin == Origin::Written;
        if at.spanned {
            self.record(&local_id, node.range, at.depth);
        }
        // What this node numbers itself, such as its clauses or a written type, nests inside it.
        self.depth = at.depth + 1;
        self.written = written;
        let local_id = Some(local_id);
        let locator = written.then(|| self.locator.locate(node.range));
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
            NodeKind::Temporal {
                kind,
                components,
                offset,
            } => self.temporal_literal(meta, *kind, components, offset.as_deref(), node.range)?,
            NodeKind::Quantity { value, unit } => Expression::Quantity(Quantity {
                value: Some(self.decimal(value, node.range)?),
                unit: Some(unit.clone()),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Ratio(terms) => Expression::Ratio(Ratio {
                numerator: self.ratio_term(&terms[0])?,
                denominator: self.ratio_term(&terms[1])?,
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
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
            NodeKind::Ref {
                kind,
                name,
                library,
            } => reference(*kind, name.clone(), library.clone(), meta),
            NodeKind::OperandRef(name) => Expression::OperandRef(OperandRef {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                name: Some(name.clone()),
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::FunctionRef {
                name,
                library,
                operands,
                signature,
            } => {
                let operand = operands
                    .iter()
                    .map(|&id| operand(id))
                    .collect::<Result<Vec<_>, _>>()?;
                Expression::FunctionRef(FunctionRef {
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    name: Some(name.clone()),
                    library_name: library.clone(),
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                    signature: self.signature(signature, node.range)?,
                    operand,
                })
            }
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
                    let when = Box::new(operand(item.when)?);
                    let then = Box::new(operand(item.then)?);
                    let local_id = self.ids.next();
                    if written {
                        self.record(&local_id, item.range, at.depth + 1);
                    }
                    case_item.push(CaseItem {
                        when,
                        then,
                        local_id: Some(local_id),
                        locator: written.then(|| self.locator.locate(item.range)),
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
                type_spec,
                strict,
            } => Expression::As(As {
                operand: Box::new(operand(*inner)?),
                as_type: None,
                as_type_specifier: Some(self.declared_type(type_spec)?),
                strict: Some(*strict),
                signature: Vec::new(),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Is {
                operand: inner,
                type_spec,
            } => Expression::Is(Is {
                operand: Box::new(operand(*inner)?),
                is_type: None,
                is_type_specifier: Some(self.declared_type(type_spec)?),
                signature: Vec::new(),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Operator {
                name,
                operands,
                signature,
                precision,
                modifier,
            } => {
                let operands = operands
                    .iter()
                    .map(|&id| operand(id))
                    .collect::<Result<Vec<_>, _>>()?;
                let signature = self.signature(signature, node.range)?;
                let call = Call {
                    meta,
                    signature,
                    operands,
                    precision: precision.map(elm_precision),
                };
                let mut expression = match self.list_call(*name, call, node.range)? {
                    Ok(expression) => expression,
                    Err(call) => match self.interval_call(*name, call, node.range)? {
                        Ok(expression) => expression,
                        Err(call) => match self.clinical_call(*name, call, node.range)? {
                            Ok(expression) => expression,
                            Err(call) => self.call(*name, call, node.range)?,
                        },
                    },
                };
                if let Some(modifier) = modifier {
                    self.set_modifier(&mut expression, *modifier, node.range)?;
                }
                expression
            }
            NodeKind::Convert {
                conversion: ConvertKind::As,
                operand: inner,
                ..
            } => {
                // Like a result type, a named target is an attribute and any other a specifier.
                let (as_type, as_type_specifier) = self.result_type(node.ty, node.range)?;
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
                let call = Call {
                    meta,
                    signature,
                    operands: vec![operand],
                    precision: None,
                };
                self.call(*name, call, node.range)?
            }
            NodeKind::Alias => Expression::AliasRef(AliasRef {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                name: Some(LIST_ALIAS.to_owned()),
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::ListConvert { source, element } => {
                // The translator's list conversion: `X` from the source, returning each `X`
                // converted.
                let source = AnyAliasedQuerySource::AliasedQuerySource(AliasedQuerySource {
                    local_id: Some(self.ids.next()),
                    locator: None,
                    result_type_name: None,
                    alias: LIST_ALIAS.to_owned(),
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    expression: Box::new(operand(*source)?),
                });
                let r#return = ReturnClause {
                    local_id: Some(self.ids.next()),
                    locator: None,
                    result_type_name: None,
                    distinct: Some(false),
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    expression: Box::new(operand(*element)?),
                };
                Expression::Query(Query {
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                    source: vec![source],
                    r#let: Vec::new(),
                    relationship: Vec::new(),
                    r#where: None,
                    r#return: Some(Box::new(r#return)),
                    aggregate: None,
                    sort: None,
                })
            }
            NodeKind::Interval {
                low,
                low_closed,
                high,
                high_closed,
                ..
            } => {
                let low = Box::new(operand(*low)?);
                let high = Box::new(operand(*high)?);
                let mut closed = |closed: Closed| match closed {
                    Closed::Fixed(fixed) => Ok((Some(fixed), None)),
                    Closed::Expr(id) => operand(id).map(|expr| (None, Some(Box::new(expr)))),
                };
                let (low_closed, low_closed_expression) = closed(*low_closed)?;
                let (high_closed, high_closed_expression) = closed(*high_closed)?;
                Expression::Interval(Interval {
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    low_closed,
                    high_closed,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                    low: Some(low),
                    low_closed_expression,
                    high: Some(high),
                    high_closed_expression,
                })
            }
            NodeKind::Property { source, path } => Expression::Property(Property {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                path: (*path).to_owned(),
                scope: None,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
                source: Some(Box::new(operand(*source)?)),
            }),
            NodeKind::AliasRef(name) => Expression::AliasRef(AliasRef {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                name: Some(name.clone()),
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::QueryLetRef(name) => Expression::QueryLetRef(QueryLetRef {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                name: Some(name.clone()),
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::IdentifierRef(name) => Expression::IdentifierRef(IdentifierRef {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                name: Some(name.clone()),
                library_name: None,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Iteration => Expression::Iteration(Iteration {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                scope: None,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Tuple(elements) => Expression::Tuple(Tuple {
                element: elements
                    .iter()
                    .map(|(name, id)| {
                        Ok(TupleElement {
                            name: name.clone(),
                            value: Box::new(operand(*id)?),
                        })
                    })
                    .collect::<Result<_, Box<Diagnostic>>>()?,
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Concept { display } => Expression::Concept(Concept {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                display: display.clone(),
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
                code: Vec::new(),
            }),
            NodeKind::Instance(elements) => Expression::Instance(Instance {
                element: elements
                    .iter()
                    .map(|(name, id)| {
                        Ok(InstanceElement {
                            name: name.clone(),
                            value: Box::new(operand(*id)?),
                        })
                    })
                    .collect::<Result<_, Box<Diagnostic>>>()?,
                class_type: self.type_name(node.ty, node.range)?,
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Element { source, path } => {
                let (scope, source) = match source {
                    ElementOf::Alias(alias) => (Some(alias.clone()), None),
                    ElementOf::Node(id) => (None, Some(Box::new(operand(*id)?))),
                };
                Expression::Property(Property {
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    path: path.clone(),
                    scope,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                    source,
                })
            }
            NodeKind::Total => Expression::Total(Total {
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                scope: None,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::IsType { operand: inner, ty } => {
                let (is_type, is_type_specifier) = self.result_type(*ty, node.range)?;
                Expression::Is(Is {
                    operand: Box::new(operand(*inner)?),
                    is_type,
                    is_type_specifier,
                    signature: Vec::new(),
                    local_id: meta.local_id,
                    locator: meta.locator,
                    result_type_name: meta.result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier: meta.result_type_specifier,
                })
            }
            // spec: 16-i-fhirpathtranslation#repeatall
            NodeKind::Repeat {
                source,
                element,
                all,
            } => Expression::Repeat(Repeat {
                source: Box::new(operand(*source)?),
                element: Box::new(operand(*element)?),
                scope: Some(THIS.to_owned()),
                all: all.then_some(true),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Aggregate {
                source,
                iteration,
                initial,
            } => Expression::Aggregate(Aggregate {
                source: Box::new(operand(*source)?),
                iteration: Box::new(operand(*iteration)?),
                initial_value: initial.map(&mut operand).transpose()?.map(Box::new),
                path: None,
                signature: Vec::new(),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
            }),
            NodeKind::Retrieve(retrieve) => {
                let class = self.types.element(node.ty).unwrap_or(TypeId::ERROR);
                let data_type = self.type_name(class, range)?;
                let (code_property, code_comparator) = match &retrieve.code {
                    Some((path, comparator)) => {
                        let comparator = code_comparator(*comparator, self.version)
                            .map_err(|what| Box::new(self.internal(range, &what)))?;
                        (Some(path.clone()), Some(comparator))
                    }
                    None => (None, None),
                };
                Expression::Retrieve(Retrieve {
                    code_property,
                    code_comparator,
                    context: retrieve
                        .context
                        .map(&mut operand)
                        .transpose()?
                        .map(Box::new),
                    codes: retrieve.codes.map(&mut operand).transpose()?.map(Box::new),
                    ..bare_retrieve(data_type, retrieve.template.clone(), meta)
                })
            }
            NodeKind::ToList(item) => Expression::ToList(ToList {
                operand: Box::new(operand(*item)?),
                local_id: meta.local_id,
                locator: meta.locator,
                result_type_name: meta.result_type_name,
                annotation: Vec::new(),
                result_type_specifier: meta.result_type_specifier,
                signature: Vec::new(),
            }),
            NodeKind::Structure { operator, source } => {
                let source = Box::new(operand(*source)?);
                // Each node has the same fields; the translator emits an empty signature.
                macro_rules! structure {
                    ($node:ident) => {
                        Expression::$node($node {
                            local_id: meta.local_id,
                            locator: meta.locator,
                            result_type_name: meta.result_type_name,
                            annotation: Vec::new(),
                            result_type_specifier: meta.result_type_specifier,
                            signature: Vec::new(),
                            source,
                        })
                    };
                }
                match operator {
                    StructureOperator::Children => structure!(Children),
                    StructureOperator::Descendents => structure!(Descendents),
                    StructureOperator::Descendants => structure!(Descendants),
                }
            }
            NodeKind::Query(query) => {
                let mut take = |id: NodeId| operand(id);
                self.written &= query.written;
                self.query(tree, query, meta, &mut take)?
            }
            NodeKind::Error | NodeKind::Moved => {
                return Err(Box::new(self.internal(node.range, "a failed expression")));
            }
        })
    }

    /// The ELM of a query, whose clauses' nodes `take` hands over.
    #[expect(
        clippy::too_many_lines,
        reason = "one block per query clause, each building its ELM element"
    )]
    fn query(
        &mut self,
        tree: &Tree,
        query: &QueryNode,
        meta: Meta,
        take: &mut dyn FnMut(NodeId) -> Result<Expression, Box<Diagnostic>>,
    ) -> Result<Expression, Box<Diagnostic>> {
        let mut source = Vec::with_capacity(query.sources.len());
        for (alias, id, range) in &query.sources {
            let (result_type_name, result_type_specifier) =
                self.result_type(tree.node(*id).ty, *range)?;
            let (local_id, locator) = self.number_at(*range);
            source.push(AnyAliasedQuerySource::AliasedQuerySource(
                AliasedQuerySource {
                    local_id,
                    locator,
                    result_type_name,
                    alias: alias.clone(),
                    annotation: Vec::new(),
                    result_type_specifier,
                    expression: Box::new(take(*id)?),
                },
            ));
        }
        let mut r#let = Vec::with_capacity(query.lets.len());
        for (identifier, id, range) in &query.lets {
            let (result_type_name, result_type_specifier) =
                self.result_type(tree.node(*id).ty, *range)?;
            let (local_id, locator) = self.number_at(*range);
            r#let.push(LetClause {
                local_id,
                locator,
                result_type_name,
                identifier: identifier.clone(),
                annotation: Vec::new(),
                result_type_specifier,
                expression: Box::new(take(*id)?),
            });
        }
        let mut relationship = Vec::with_capacity(query.relationships.len());
        for clause in &query.relationships {
            let (result_type_name, result_type_specifier) =
                self.result_type(tree.node(clause.source).ty, clause.range)?;
            let (local_id, locator) = self.number_at(clause.range);
            let alias = clause.alias.clone();
            let expression = Box::new(take(clause.source)?);
            let such_that = Box::new(take(clause.such_that)?);
            relationship.push(if clause.without {
                RelationshipClause::Without(Without {
                    local_id,
                    locator,
                    result_type_name,
                    alias,
                    annotation: Vec::new(),
                    result_type_specifier,
                    expression,
                    such_that,
                })
            } else {
                RelationshipClause::With(With {
                    local_id,
                    locator,
                    result_type_name,
                    alias,
                    annotation: Vec::new(),
                    result_type_specifier,
                    expression,
                    such_that,
                })
            });
        }
        let r#where = query.r#where.map(&mut *take).transpose()?.map(Box::new);
        let r#return = match &query.r#return {
            Some(clause) => {
                let value = tree.node(clause.value);
                let ty = if query.singular {
                    value.ty
                } else {
                    self.types.list(value.ty)
                };
                let (result_type_name, result_type_specifier) =
                    self.result_type(ty, value.range)?;
                let (local_id, locator) = match clause.range {
                    Some(range) => self.number_at(range),
                    None => (Some(self.ids.next()), None),
                };
                Some(Box::new(ReturnClause {
                    local_id,
                    locator,
                    result_type_name,
                    distinct: clause.distinct,
                    annotation: Vec::new(),
                    result_type_specifier,
                    expression: Box::new(take(clause.value)?),
                }))
            }
            None => None,
        };
        let aggregate = match &query.aggregate {
            Some(clause) => {
                let (result_type_name, result_type_specifier) =
                    self.result_type(tree.node(clause.value).ty, clause.range)?;
                let (local_id, locator) = self.number_at(clause.range);
                Some(Box::new(AggregateClause {
                    local_id,
                    locator,
                    result_type_name,
                    identifier: clause.name.clone(),
                    distinct: clause.distinct,
                    annotation: Vec::new(),
                    result_type_specifier,
                    starting: Some(Box::new(take(clause.starting)?)),
                    expression: Box::new(take(clause.value)?),
                }))
            }
            None => None,
        };
        let sort = match &query.sort {
            Some(clause) => {
                let mut by = Vec::with_capacity(clause.items.len());
                // An item nests inside its clause, which it may share a span with.
                self.depth += 1;
                for item in &clause.items {
                    let (local_id, locator) = self.number_at(item.range);
                    let direction = Some(sort_direction(item.direction));
                    by.push(match &item.key {
                        SortKey::Direction => SortByItem::ByDirection(ByDirection {
                            local_id,
                            locator,
                            result_type_name: None,
                            direction,
                            annotation: Vec::new(),
                            result_type_specifier: None,
                        }),
                        SortKey::Column(path, ty) => {
                            let (result_type_name, result_type_specifier) =
                                self.result_type(*ty, item.range)?;
                            SortByItem::ByColumn(ByColumn {
                                local_id,
                                locator,
                                result_type_name,
                                direction,
                                path: Some(path.clone()),
                                annotation: Vec::new(),
                                result_type_specifier,
                            })
                        }
                        SortKey::Expression(id) => {
                            let (result_type_name, result_type_specifier) =
                                self.result_type(tree.node(*id).ty, item.range)?;
                            SortByItem::ByExpression(ByExpression {
                                local_id,
                                locator,
                                result_type_name,
                                direction,
                                annotation: Vec::new(),
                                result_type_specifier,
                                expression: Box::new(take(*id)?),
                            })
                        }
                    });
                }
                self.depth -= 1;
                let (local_id, locator) = self.number_at(clause.range);
                Some(Box::new(SortClause {
                    local_id,
                    locator,
                    result_type_name: None,
                    annotation: Vec::new(),
                    result_type_specifier: None,
                    by,
                }))
            }
            None => None,
        };
        Ok(Expression::Query(Query {
            local_id: meta.local_id,
            locator: meta.locator,
            result_type_name: meta.result_type_name,
            annotation: Vec::new(),
            result_type_specifier: meta.result_type_specifier,
            source,
            r#let,
            relationship,
            r#where,
            r#return,
            aggregate,
            sort,
        }))
    }

    /// The canonical Decimal of a literal's digits (ADR 0005).
    fn decimal(&self, digits: &str, range: TextRange) -> Result<Decimal, Box<Diagnostic>> {
        digits
            .parse()
            .map_err(|_| Box::new(self.internal(range, "a Quantity value that is not a number")))
    }

    /// A term of a Ratio literal: a Quantity.
    fn ratio_term(&mut self, term: &RatioTerm) -> Result<Quantity, Box<Diagnostic>> {
        let (local_id, locator) = self.number_at(term.range);
        Ok(Quantity {
            local_id,
            locator,
            result_type_name: Some(QName::new(SYSTEM_URI, "Quantity")),
            value: Some(self.decimal(&term.value, term.range)?),
            unit: Some(term.unit.clone()),
            annotation: Vec::new(),
            result_type_specifier: None,
        })
    }

    /// A Date, `DateTime`, or Time literal: a selector node whose components are Integer
    /// literals, and whose offset is a Decimal literal, with no locators, and no signature.
    fn temporal_literal(
        &mut self,
        meta: Meta,
        kind: TemporalKind,
        components: &[String],
        offset: Option<&str>,
        range: TextRange,
    ) -> Result<Expression, Box<Diagnostic>> {
        let mut literal = |value: &str, ty: &str| {
            Box::new(Expression::Literal(Literal {
                local_id: Some(self.ids.next()),
                locator: None,
                result_type_name: Some(QName::new(SYSTEM_URI, ty)),
                value_type: QName::new(SYSTEM_URI, ty),
                value: Some(value.to_owned()),
                annotation: Vec::new(),
                result_type_specifier: None,
            }))
        };
        let parts: Vec<_> = components
            .iter()
            .map(|value| literal(value, "Integer"))
            .collect();
        let timezone_offset = offset.map(|value| literal(value, "Decimal"));
        let mut parts = parts.into_iter();
        let first = parts.next().ok_or_else(|| {
            Box::new(internal(
                self.source,
                range,
                "a temporal literal with no components",
            ))
        })?;
        let mut next = || parts.next();
        let Meta {
            local_id,
            locator,
            result_type_name,
            result_type_specifier,
        } = meta;
        Ok(match kind {
            TemporalKind::Date => Expression::Date(Date {
                year: first,
                month: next(),
                day: next(),
                signature: Vec::new(),
                local_id,
                locator,
                result_type_name,
                annotation: Vec::new(),
                result_type_specifier,
            }),
            TemporalKind::DateTime => {
                let (month, day, hour, minute, second, millisecond) =
                    (next(), next(), next(), next(), next(), next());
                Expression::DateTime(DateTime {
                    year: first,
                    month,
                    day,
                    hour,
                    minute,
                    second,
                    millisecond,
                    timezone_offset,
                    signature: Vec::new(),
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                })
            }
            TemporalKind::Time => Expression::Time(Time {
                hour: first,
                minute: next(),
                second: next(),
                millisecond: next(),
                signature: Vec::new(),
                local_id,
                locator,
                result_type_name,
                annotation: Vec::new(),
                result_type_specifier,
            }),
        })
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
        call: Call,
        range: TextRange,
    ) -> Result<Expression, Box<Diagnostic>> {
        let Call {
            meta,
            signature,
            operands,
            precision,
        } = call;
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
        // A unary node with a date and time precision.
        macro_rules! precise_unary {
            ($node:ident) => {{
                let [operand] = <[Expression; 1]>::try_from(operands).map_err(|_| arity())?;
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    precision,
                    operand: Box::new(operand),
                })
            }};
        }
        // A binary node with a date and time precision.
        macro_rules! precise_binary {
            ($node:ident) => {
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    precision,
                    operand: Box::new(<[Expression; 2]>::try_from(operands).map_err(|_| arity())?),
                })
            };
        }
        // A node with no operands.
        macro_rules! nullary {
            ($node:ident) => {{
                if !operands.is_empty() {
                    return Err(arity());
                }
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                })
            }};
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
        // A node whose operands fill named fields in order: the required ones, then, after `;`,
        // the optional ones.
        macro_rules! named {
            ($node:ident { $($required:ident),+ $(; $($optional:ident),+)? }) => {{
                let mut operands = operands.into_iter().map(Box::new);
                $(let $required = operands.next().ok_or_else(arity)?;)+
                $($(let $optional = operands.next();)+)?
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
                    $($required,)+
                    $($($optional,)+)?
                })
            }};
        }
        Ok(match name {
            OperatorName::Combine => named!(Combine { source; separator }),
            OperatorName::Concatenate => Expression::Concatenate(Concatenate {
                local_id,
                locator,
                result_type_name,
                annotation: Vec::new(),
                result_type_specifier,
                signature,
                operand: operands,
            }),
            OperatorName::EndsWith => binary!(EndsWith),
            OperatorName::Indexer => binary!(Indexer),
            OperatorName::LastPositionOf => named!(LastPositionOf { pattern, string }),
            OperatorName::Length => unary!(Length),
            OperatorName::Lower => unary!(Lower),
            OperatorName::Matches => binary!(Matches),
            OperatorName::PositionOf => named!(PositionOf { pattern, string }),
            OperatorName::ReplaceMatches => Expression::ReplaceMatches(ReplaceMatches {
                local_id,
                locator,
                result_type_name,
                annotation: Vec::new(),
                result_type_specifier,
                signature,
                operand: Box::new(<[Expression; 3]>::try_from(operands).map_err(|_| arity())?),
            }),
            OperatorName::Split => named!(Split { string_to_split; separator }),
            OperatorName::SplitOnMatches => {
                named!(SplitOnMatches {
                    string_to_split,
                    separator_pattern
                })
            }
            OperatorName::StartsWith => binary!(StartsWith),
            OperatorName::Substring => named!(Substring { string_to_sub, start_index; length }),
            OperatorName::Upper => unary!(Upper),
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
            // Built by `clinical_call`.
            OperatorName::Subsumes
            | OperatorName::SubsumedBy
            | OperatorName::InValueSet
            | OperatorName::AnyInValueSet
            | OperatorName::InCodeSystem
            | OperatorName::AnyInCodeSystem
            | OperatorName::ValueSetContains
            | OperatorName::ValueSetContainsAny
            | OperatorName::CodeSystemContains
            | OperatorName::CodeSystemContainsAny => {
                return Err(Box::new(
                    self.internal(range, "a clinical operator outside `clinical_call`"),
                ));
            }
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
            OperatorName::ConvertsToBoolean => unary!(ConvertsToBoolean),
            OperatorName::ConvertsToDate => unary!(ConvertsToDate),
            OperatorName::ConvertsToDateTime => unary!(ConvertsToDateTime),
            OperatorName::ConvertsToDecimal => unary!(ConvertsToDecimal),
            OperatorName::ConvertsToInteger => unary!(ConvertsToInteger),
            OperatorName::ConvertsToLong => unary!(ConvertsToLong),
            OperatorName::ConvertsToQuantity => unary!(ConvertsToQuantity),
            OperatorName::ConvertsToRatio => unary!(ConvertsToRatio),
            OperatorName::ConvertsToString => unary!(ConvertsToString),
            OperatorName::ConvertsToTime => unary!(ConvertsToTime),
            OperatorName::ToBoolean => unary!(ToBoolean),
            OperatorName::ToChars => unary!(ToChars),
            OperatorName::ToConcept => unary!(ToConcept),
            OperatorName::ToDate => unary!(ToDate),
            OperatorName::ToDateTime => unary!(ToDateTime),
            OperatorName::ToInteger => unary!(ToInteger),
            OperatorName::ToQuantity => unary!(ToQuantity),
            OperatorName::ToRatio => unary!(ToRatio),
            OperatorName::ToString => unary!(ToString),
            OperatorName::ToTime => unary!(ToTime),
            OperatorName::CanConvertQuantity => binary!(CanConvertQuantity),
            OperatorName::Comparable => binary!(Comparable),
            OperatorName::ConvertQuantity => binary!(ConvertQuantity),
            OperatorName::ToLong => unary!(ToLong),
            OperatorName::Date => named!(Date { year; month, day }),
            OperatorName::DateTime => named!(DateTime {
                year;
                month,
                day,
                hour,
                minute,
                second,
                millisecond,
                timezone_offset
            }),
            OperatorName::Time => named!(Time {
                hour;
                minute,
                second,
                millisecond
            }),
            OperatorName::DurationBetween => precise_binary!(DurationBetween),
            OperatorName::CalculateAgeAt => precise_binary!(CalculateAgeAt),
            OperatorName::SameAs => precise_binary!(SameAs),
            OperatorName::SameOrBefore => precise_binary!(SameOrBefore),
            OperatorName::SameOrAfter => precise_binary!(SameOrAfter),
            OperatorName::Before => precise_binary!(Before),
            OperatorName::After => precise_binary!(After),
            OperatorName::DifferenceBetween => precise_binary!(DifferenceBetween),
            OperatorName::Now => nullary!(Now),
            OperatorName::Today => nullary!(Today),
            OperatorName::TimeOfDay => nullary!(TimeOfDay),
            OperatorName::DateFrom => unary!(DateFrom),
            OperatorName::TimeFrom => unary!(TimeFrom),
            OperatorName::TimezoneOffsetFrom => unary!(TimezoneOffsetFrom),
            OperatorName::CalculateAge => precise_unary!(CalculateAge),
            OperatorName::DateTimeComponentFrom => precise_unary!(DateTimeComponentFrom),
            OperatorName::Message => named!(Message {
                source;
                condition,
                code,
                severity,
                message
            }),
            // The checker spells it as `Matches`.
            OperatorName::MatchesFull => {
                return Err(Box::new(self.internal(
                    range,
                    "untranslated `MatchesFull` reached ELM lowering",
                )));
            }
            // Built by `list_call`.
            OperatorName::Contains
            | OperatorName::In
            | OperatorName::EquivalentContains
            | OperatorName::EquivalentIn
            | OperatorName::Includes
            | OperatorName::IncludedIn
            | OperatorName::ProperContains
            | OperatorName::ProperIn
            | OperatorName::ProperIncludes
            | OperatorName::ProperIncludedIn
            | OperatorName::Distinct
            | OperatorName::Exists
            | OperatorName::Flatten
            | OperatorName::SingletonFrom
            | OperatorName::Union
            | OperatorName::Intersect
            | OperatorName::Except
            | OperatorName::First
            | OperatorName::Last
            | OperatorName::IndexOf
            | OperatorName::Skip
            | OperatorName::Take
            | OperatorName::Tail
            | OperatorName::Slice
            | OperatorName::AllTrue
            | OperatorName::AnyTrue
            | OperatorName::Avg
            | OperatorName::Count
            | OperatorName::GeometricMean
            | OperatorName::Max
            | OperatorName::Min
            | OperatorName::Median
            | OperatorName::Mode
            | OperatorName::PopulationStdDev
            | OperatorName::PopulationVariance
            | OperatorName::Product
            | OperatorName::StdDev
            | OperatorName::Sum
            | OperatorName::Variance => {
                return Err(Box::new(
                    self.internal(range, "a list operator outside `list_call`"),
                ));
            }
            // Built by `interval_call`.
            OperatorName::Collapse
            | OperatorName::End
            | OperatorName::Ends
            | OperatorName::Expand
            | OperatorName::Meets
            | OperatorName::MeetsBefore
            | OperatorName::MeetsAfter
            | OperatorName::Overlaps
            | OperatorName::OverlapsBefore
            | OperatorName::OverlapsAfter
            | OperatorName::PointFrom
            | OperatorName::Size
            | OperatorName::Start
            | OperatorName::Starts
            | OperatorName::Width => {
                return Err(Box::new(
                    self.internal(range, "an interval operator outside `interval_call`"),
                ));
            }
        })
    }

    /// Sets `all`, and `ordered` for `all ordered`, on a list `Union`, `Intersect`, or `Except`.
    /// Without a modifier both stay absent, as in 1.5.
    // spec: 04-logicalspecification#union, #intersect, #except
    fn set_modifier(
        &self,
        expression: &mut Expression,
        modifier: ast::SetModifier,
        range: TextRange,
    ) -> Result<(), Box<Diagnostic>> {
        let (all, ordered) = match expression {
            Expression::Union(node) => (&mut node.all, &mut node.ordered),
            Expression::Intersect(node) => (&mut node.all, &mut node.ordered),
            Expression::Except(node) => (&mut node.all, &mut node.ordered),
            _ => {
                return Err(Box::new(self.internal(
                    range,
                    "a set operator modifier on an operator that takes none",
                )));
            }
        };
        *all = Some(true);
        *ordered = (modifier == ast::SetModifier::AllOrdered).then_some(true);
        Ok(())
    }

    /// Builds the ELM node for a list or aggregate operator, or gives `call` back for any other.
    /// It is apart from [`Self::call`] to keep that frame small: an unoptimized build gives every
    /// arm of a `match` its own stack slots, so one function for every operator needs most of a
    /// megabyte, and the nesting tests run on small stacks.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per list or aggregate operator, each naming its ELM node"
    )]
    fn list_call(
        &self,
        name: OperatorName,
        call: Call,
        range: TextRange,
    ) -> Result<Result<Expression, Call>, Box<Diagnostic>> {
        let Call {
            meta,
            signature,
            operands,
            precision,
        } = call;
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
        // Only operators that also accept intervals carry a precision.
        macro_rules! binary {
            ($node:ident $(, $precision:ident)?) => {
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    $($precision,)?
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
        // A node whose operands fill named fields in order.
        macro_rules! named {
            ($node:ident { $($field:ident),+ }) => {{
                let mut operands = operands.into_iter().map(Box::new);
                $(let $field = operands.next().ok_or_else(arity)?;)+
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
                    $($field,)+
                })
            }};
        }
        // A node with any number of operands, such as `Union`.
        macro_rules! many {
            ($node:ident) => {
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    operand: operands,
                    all: None,
                    ordered: None,
                })
            };
        }
        // An aggregate function: its list is `source`, and it has no `path`.
        macro_rules! aggregate {
            ($node:ident) => {{
                let [source] = <[Expression; 1]>::try_from(operands).map_err(|_| arity())?;
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    source: Box::new(source),
                    path: None,
                })
            }};
        }
        // `First` or `Last`, of a list in its own order.
        macro_rules! end_of_list {
            ($node:ident) => {{
                let [source] = <[Expression; 1]>::try_from(operands).map_err(|_| arity())?;
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    source: Box::new(source),
                    order_by: None,
                })
            }};
        }
        Ok(Ok(match name {
            OperatorName::Contains => binary!(Contains, precision),
            OperatorName::In => binary!(In, precision),
            OperatorName::EquivalentContains => binary!(EquivalentContains),
            OperatorName::EquivalentIn => binary!(EquivalentIn),
            OperatorName::Includes => binary!(Includes, precision),
            OperatorName::IncludedIn => binary!(IncludedIn, precision),
            OperatorName::ProperContains => binary!(ProperContains, precision),
            OperatorName::ProperIn => binary!(ProperIn, precision),
            OperatorName::ProperIncludes => binary!(ProperIncludes, precision),
            OperatorName::ProperIncludedIn => binary!(ProperIncludedIn, precision),
            OperatorName::Distinct => unary!(Distinct),
            OperatorName::Exists => unary!(Exists),
            OperatorName::Flatten => unary!(Flatten),
            OperatorName::SingletonFrom => unary!(SingletonFrom),
            OperatorName::Union => many!(Union),
            OperatorName::Intersect => many!(Intersect),
            OperatorName::Except => many!(Except),
            OperatorName::First => end_of_list!(First),
            OperatorName::Last => end_of_list!(Last),
            OperatorName::IndexOf => named!(IndexOf { source, element }),
            // The checker gives each the start and end indexes.
            OperatorName::Skip | OperatorName::Take | OperatorName::Tail | OperatorName::Slice => {
                named!(Slice {
                    source,
                    start_index,
                    end_index
                })
            }
            OperatorName::AllTrue => aggregate!(AllTrue),
            OperatorName::AnyTrue => aggregate!(AnyTrue),
            OperatorName::Avg => aggregate!(Avg),
            OperatorName::Count => aggregate!(Count),
            OperatorName::GeometricMean => aggregate!(GeometricMean),
            OperatorName::Max => aggregate!(Max),
            OperatorName::Min => aggregate!(Min),
            OperatorName::Median => aggregate!(Median),
            OperatorName::Mode => aggregate!(Mode),
            OperatorName::PopulationStdDev => aggregate!(PopulationStdDev),
            OperatorName::PopulationVariance => aggregate!(PopulationVariance),
            OperatorName::Product => aggregate!(Product),
            OperatorName::StdDev => aggregate!(StdDev),
            OperatorName::Sum => aggregate!(Sum),
            OperatorName::Variance => aggregate!(Variance),
            _ => {
                return Ok(Err(Call {
                    meta: Meta {
                        local_id,
                        locator,
                        result_type_name,
                        result_type_specifier,
                    },
                    signature,
                    operands,
                    precision,
                }));
            }
        }))
    }
}

impl Lowerer<'_> {
    /// Builds the ELM node for an interval operator that only intervals have, or gives `call`
    /// back for any other. Like [`Self::list_call`], it is apart to keep each frame small.
    fn interval_call(
        &self,
        name: OperatorName,
        call: Call,
        range: TextRange,
    ) -> Result<Result<Expression, Call>, Box<Diagnostic>> {
        let Call {
            meta,
            signature,
            operands,
            precision,
        } = call;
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
        macro_rules! precise_binary {
            ($node:ident) => {
                Expression::$node($node {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    precision,
                    operand: Box::new(<[Expression; 2]>::try_from(operands).map_err(|_| arity())?),
                })
            };
        }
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
        Ok(Ok(match name {
            OperatorName::Collapse => binary!(Collapse),
            OperatorName::Expand => binary!(Expand),
            OperatorName::End => unary!(End),
            OperatorName::Start => unary!(Start),
            OperatorName::PointFrom => unary!(PointFrom),
            OperatorName::Size => unary!(Size),
            OperatorName::Width => unary!(Width),
            OperatorName::Ends => precise_binary!(Ends),
            OperatorName::Starts => precise_binary!(Starts),
            OperatorName::Meets => precise_binary!(Meets),
            OperatorName::MeetsBefore => precise_binary!(MeetsBefore),
            OperatorName::MeetsAfter => precise_binary!(MeetsAfter),
            OperatorName::Overlaps => precise_binary!(Overlaps),
            OperatorName::OverlapsBefore => precise_binary!(OverlapsBefore),
            OperatorName::OverlapsAfter => precise_binary!(OverlapsAfter),
            _ => {
                return Ok(Err(Call {
                    meta: Meta {
                        local_id,
                        locator,
                        result_type_name,
                        result_type_specifier,
                    },
                    signature,
                    operands,
                    precision,
                }));
            }
        }))
    }

    /// Builds the ELM node for a clinical terminology operator, or gives `call` back for any
    /// other. Like [`Self::list_call`], it is apart to keep each frame small.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per clinical operator, each naming its ELM node"
    )]
    fn clinical_call(
        &self,
        name: OperatorName,
        call: Call,
        range: TextRange,
    ) -> Result<Result<Expression, Call>, Box<Diagnostic>> {
        let Call {
            meta,
            signature,
            operands,
            precision,
        } = call;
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
        Ok(Ok(match name {
            OperatorName::Subsumes => binary!(Subsumes),
            OperatorName::SubsumedBy => binary!(SubsumedBy),
            OperatorName::InValueSet => {
                let [code, value_set] =
                    <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (valueset, valueset_expression) = match value_set {
                    Expression::ValueSetRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::InValueSet(InValueSet {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    code: Box::new(code),
                    valueset,
                    valueset_expression,
                })
            }
            OperatorName::AnyInValueSet => {
                let [codes, value_set] =
                    <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (valueset, valueset_expression) = match value_set {
                    Expression::ValueSetRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::AnyInValueSet(AnyInValueSet {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    codes: Box::new(codes),
                    valueset,
                    valueset_expression,
                })
            }
            OperatorName::InCodeSystem => {
                let [code, system] = <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (codesystem, codesystem_expression) = match system {
                    Expression::CodeSystemRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::InCodeSystem(InCodeSystem {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    code: Box::new(code),
                    codesystem,
                    codesystem_expression,
                })
            }
            OperatorName::AnyInCodeSystem => {
                let [codes, system] = <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (codesystem, codesystem_expression) = match system {
                    Expression::CodeSystemRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::AnyInCodeSystem(AnyInCodeSystem {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    codes: Box::new(codes),
                    codesystem,
                    codesystem_expression,
                })
            }
            OperatorName::ValueSetContains => {
                let [value_set, code] =
                    <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (valueset, valueset_expression) = match value_set {
                    Expression::ValueSetRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::ValueSetContains(ValueSetContains {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    valueset,
                    valueset_expression,
                    code: Box::new(code),
                })
            }
            OperatorName::ValueSetContainsAny => {
                let [value_set, codes] =
                    <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (valueset, valueset_expression) = match value_set {
                    Expression::ValueSetRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::ValueSetContainsAny(ValueSetContainsAny {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    valueset,
                    valueset_expression,
                    codes: Box::new(codes),
                })
            }
            OperatorName::CodeSystemContains => {
                let [system, code] = <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (codesystem, codesystem_expression) = match system {
                    Expression::CodeSystemRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::CodeSystemContains(CodeSystemContains {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    codesystem,
                    codesystem_expression,
                    code: Box::new(code),
                })
            }
            OperatorName::CodeSystemContainsAny => {
                let [system, codes] = <[Expression; 2]>::try_from(operands).map_err(|_| arity())?;
                let (codesystem, codesystem_expression) = match system {
                    Expression::CodeSystemRef(reference) => (Some(reference), None),
                    other => (None, Some(Box::new(other))),
                };
                Expression::CodeSystemContainsAny(CodeSystemContainsAny {
                    local_id,
                    locator,
                    result_type_name,
                    annotation: Vec::new(),
                    result_type_specifier,
                    signature,
                    codesystem,
                    codesystem_expression,
                    codes: Box::new(codes),
                })
            }
            _ => {
                return Ok(Err(Call {
                    meta: Meta {
                        local_id,
                        locator,
                        result_type_name,
                        result_type_specifier,
                    },
                    signature,
                    operands,
                    precision,
                }));
            }
        }))
    }
}

fn sort_direction(direction: ast::SortDirection) -> SortDirection {
    match direction {
        ast::SortDirection::Asc => SortDirection::Asc,
        ast::SortDirection::Ascending => SortDirection::Ascending,
        ast::SortDirection::Desc => SortDirection::Desc,
        ast::SortDirection::Descending => SortDirection::Descending,
    }
}

fn access(access: Access) -> AccessModifier {
    match access {
        Access::Public => AccessModifier::Public,
        Access::Private => AccessModifier::Private,
    }
}

/// The ELM reference node for a declaration of `kind`.
fn reference(kind: RefKind, name: String, library_name: Option<String>, meta: Meta) -> Expression {
    let Meta {
        local_id,
        locator,
        result_type_name,
        result_type_specifier,
    } = meta;
    let name = Some(name);
    let annotation = Vec::new();
    macro_rules! reference {
        ($node:ident $(, $extra:ident: $value:expr)*) => {
            Expression::$node($node {
                local_id,
                locator,
                result_type_name,
                name,
                library_name,
                annotation,
                result_type_specifier,
                $($extra: $value,)*
            })
        };
    }
    match kind {
        RefKind::Expression => reference!(ExpressionRef),
        RefKind::Parameter => reference!(ParameterRef),
        RefKind::CodeSystem => reference!(CodeSystemRef),
        // The translator preserves value set references since CQL 1.5.
        RefKind::ValueSet => reference!(ValueSetRef, preserve: Some(true)),
        RefKind::Code => reference!(CodeRef),
        RefKind::Concept => reference!(ConceptRef),
    }
}

fn internal(source: &SourceId, range: TextRange, what: &str) -> Diagnostic {
    Diagnostic::error(
        Code::Internal,
        range.in_source(source),
        format!("{what} reached lowering; please report this"),
    )
}

/// A System operator's lowered parts, before its ELM node is built.
struct Call {
    meta: Meta,
    signature: Vec<TypeSpecifier>,
    operands: Vec<Expression>,
    precision: Option<DateTimePrecision>,
}

fn elm_precision(precision: ast::Precision) -> DateTimePrecision {
    match precision {
        ast::Precision::Year => DateTimePrecision::Year,
        ast::Precision::Month => DateTimePrecision::Month,
        ast::Precision::Week => DateTimePrecision::Week,
        ast::Precision::Day => DateTimePrecision::Day,
        ast::Precision::Hour => DateTimePrecision::Hour,
        ast::Precision::Minute => DateTimePrecision::Minute,
        ast::Precision::Second => DateTimePrecision::Second,
        ast::Precision::Millisecond => DateTimePrecision::Millisecond,
    }
}

/// A retrieve's `codeComparator`. It is a string in both schemas, so no version marker guards it:
/// a 2.0 comparator in a 1.5 compile means a gate leaked (ADR 0010).
fn code_comparator(
    comparator: CodeComparator,
    version: crate::LanguageVersion,
) -> Result<String, String> {
    if comparator.since() > version {
        return Err(format!(
            "a retrieve code comparator `{}` unavailable in CQL {version}",
            comparator.text()
        ));
    }
    Ok(comparator.text().to_owned())
}

/// A retrieve of `data_type`, with no filters.
fn bare_retrieve(data_type: QName, template_id: Option<String>, meta: Meta) -> Retrieve {
    Retrieve {
        local_id: meta.local_id,
        locator: meta.locator,
        result_type_name: meta.result_type_name,
        data_type,
        template_id,
        id_property: None,
        id_search: None,
        context_property: None,
        context_search: None,
        code_property: None,
        code_search: None,
        code_comparator: None,
        value_set_property: None,
        date_property: None,
        date_low_property: None,
        date_high_property: None,
        date_search: None,
        included_in: None,
        annotation: Vec::new(),
        result_type_specifier: meta.result_type_specifier,
        id: None,
        codes: None,
        date_range: None,
        context: None,
        include: Vec::new(),
        code_filter: Vec::new(),
        date_filter: Vec::new(),
        other_filter: Vec::new(),
    }
}

/// The metadata every expression node carries.
struct Meta {
    local_id: Option<String>,
    locator: Option<String>,
    result_type_name: Option<QName>,
    result_type_specifier: Option<TypeSpecifier>,
}

#[cfg(test)]
mod tests {
    use crate::source::TextRange;
    use crate::{Cache, Code, EmptyResolver, LanguageVersion, Source, compile};

    #[test]
    fn a_two_point_zero_code_comparator_is_refused_under_one_point_five() {
        use crate::syntax::ast::CodeComparator::{
            Contains, Equal, Equivalent, EquivalentContains, EquivalentIn, In,
        };
        for comparator in [In, Equal, Equivalent] {
            for version in [LanguageVersion::V1_5, LanguageVersion::V2_0] {
                let text = super::code_comparator(comparator, version);
                assert_eq!(text.as_deref(), Ok(comparator.text()));
            }
        }
        for comparator in [Contains, EquivalentIn, EquivalentContains] {
            let refused = super::code_comparator(comparator, LanguageVersion::V1_5).unwrap_err();
            assert!(refused.contains(comparator.text()), "{refused}");
            let text = super::code_comparator(comparator, LanguageVersion::V2_0);
            assert_eq!(text.as_deref(), Ok(comparator.text()));
        }
    }

    #[test]
    fn a_version_gate_leak_is_an_internal_error() {
        let source = Source::new("Test.cql", "library Test");
        let mut library = compile(&source, &EmptyResolver, &Cache::default())
            .elm
            .unwrap();
        // A 2.0-only field cannot normally reach lowering on a 1.5 compile.
        library.usings.as_mut().unwrap().def[0].name = Some("System".into());
        let header = TextRange::new(0, 12);
        let validate = |version| super::check_version(&library, version, &source.id, header);
        let error = validate(LanguageVersion::V1_5).unwrap_err();
        assert_eq!(error.code, Code::Internal);
        assert_eq!(error.span, header.in_source(&source.id));
        assert!(error.message.contains("UsingDef"));
        assert!(validate(LanguageVersion::V2_0).is_ok());
    }
}
