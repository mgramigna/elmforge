//! Parsing Model Info XML into one normalized, owned form (#15, decision 11): one field spelling,
//! `List<X>` and `Interval<X>` strings read as specifiers, and namespace prefixes resolved.
//!
//! The document comes from the host, so nothing here may panic on it, and every recursion is
//! bounded.

use roxmltree::{Document, Node};

use crate::catalog::Kind;
use crate::diagnostic::Code;
use crate::source::TextRange;

/// The XML namespace of every Model Info element.
const MODEL_INFO_NS: &str = "urn:hl7-org:elm-modelinfo:r1";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";

/// The deepest type specifier nesting accepted. Real Model Infos nest two or three deep.
const SPECIFIER_LIMIT: u32 = 64;

/// Every concrete type the Model Info schema declares for `xsi:type`.
const XSI_TYPES: &[&str] = &[
    "BoundParameterTypeSpecifier",
    "ChoiceTypeInfo",
    "ChoiceTypeSpecifier",
    "ClassInfo",
    "IntervalTypeInfo",
    "IntervalTypeSpecifier",
    "ListTypeInfo",
    "ListTypeSpecifier",
    "NamedTypeSpecifier",
    "ParameterTypeSpecifier",
    "ProfileInfo",
    "SimpleTypeInfo",
    "TupleTypeInfo",
    "TupleTypeSpecifier",
];

/// A parsed Model Info.
#[derive(Debug)]
pub(super) struct ModelInfo {
    pub(super) name: String,
    pub(super) version: Option<String>,
    pub(super) url: String,
    /// Whether a retrieve's terminology must be comparable with its code path.
    pub(super) strict_retrieves: bool,
    /// The `modelInfo` start tag, for Diagnostics.
    pub(super) range: TextRange,
    pub(super) required: Vec<Required>,
    /// The named types, in document order.
    pub(super) types: Vec<TypeInfo>,
    pub(super) conversions: Vec<ConversionInfo>,
    pub(super) contexts: Vec<ContextInfo>,
}

/// One `conversionInfo`: an implicit conversion by a function of a Library.
#[derive(Debug)]
pub(super) struct ConversionInfo {
    pub(super) library: String,
    pub(super) function: String,
    pub(super) from: Specifier,
    pub(super) to: Specifier,
    pub(super) range: TextRange,
}

/// One `contextInfo`: the name of a context, and the type of its subject.
#[derive(Debug)]
pub(super) struct ContextInfo {
    pub(super) name: String,
    pub(super) ty: Specifier,
    /// The path of each key element, if the context declares any.
    pub(super) keys: Vec<String>,
    /// The path of the subject's birth date, if the context declares one.
    pub(super) birth_date: Option<String>,
    pub(super) range: TextRange,
}

/// One `requiredModelInfo`.
#[derive(Debug)]
pub(super) struct Required {
    pub(super) name: String,
    pub(super) url: Option<String>,
    pub(super) version: Option<String>,
    pub(super) range: TextRange,
}

/// One named type.
#[derive(Debug)]
pub(super) struct TypeInfo {
    /// The name without the model's own qualifier.
    pub(super) name: String,
    pub(super) kind: Kind,
    /// `None` when the type names no base, so its base is `System.Any`.
    pub(super) base: Option<Specifier>,
    pub(super) label: Option<String>,
    /// The identifier of the class, a profile's URL.
    pub(super) identifier: Option<String>,
    /// Whether a retrieve may name it.
    pub(super) retrievable: bool,
    /// The path that a retrieve's terminology filters by when it names none.
    pub(super) code_path: Option<String>,
    pub(super) elements: Vec<ElementInfo>,
    /// The `typeInfo` start tag.
    pub(super) range: TextRange,
}

/// One element of a class, with its type not yet resolved.
#[derive(Debug)]
pub(super) struct ElementInfo {
    pub(super) name: String,
    /// `None` when the element names no type.
    pub(super) specifier: Option<Specifier>,
    /// Whether the Model Info forbids referring to the element.
    pub(super) prohibited: bool,
    /// The `element` start tag.
    pub(super) range: TextRange,
}

/// A type specifier, whichever way it was spelled.
#[derive(Debug)]
pub(super) enum Specifier {
    /// A name, usually qualified by a model name.
    Named(String),
    List(Box<Specifier>),
    Interval(Box<Specifier>),
    Tuple(Vec<(String, Specifier)>),
    Choice(Vec<Specifier>),
    /// A list whose element type is missing, which leaves the whole specifier without a type.
    Missing,
    /// A type parameter of a generic class, or a reference to a generic class.
    Generic,
}

impl Specifier {
    /// Whether it is, or is built from, a choice.
    pub(super) fn has_choice(&self) -> bool {
        match self {
            Self::Choice(_) => true,
            Self::List(inner) | Self::Interval(inner) => inner.has_choice(),
            Self::Tuple(elements) => elements.iter().any(|(_, ty)| ty.has_choice()),
            Self::Named(_) | Self::Missing | Self::Generic => false,
        }
    }
}

/// Why a Model Info cannot be loaded, and where in its source.
#[derive(Debug)]
pub(super) struct Problem {
    pub(super) code: Code,
    pub(super) message: String,
    pub(super) range: TextRange,
}

impl Problem {
    pub(super) fn malformed(message: impl Into<String>, range: TextRange) -> Self {
        Self {
            code: Code::ModelInfoMalformed,
            message: message.into(),
            range,
        }
    }

    pub(super) fn unsupported(what: &str, range: TextRange) -> Self {
        Self {
            code: Code::Unsupported,
            message: format!("Elmforge cannot compile {what} yet"),
            range,
        }
    }
}

/// Parses `text`.
pub(super) fn parse(text: &str) -> Result<ModelInfo, Problem> {
    if u32::try_from(text.len()).is_err() {
        return Err(Problem {
            code: Code::SourceTooLarge,
            message: "a Model Info source must be smaller than 4 GiB".to_owned(),
            range: TextRange::default(),
        });
    }
    let document = Document::parse(text)
        .map_err(|error| Problem::malformed(error.to_string(), position(text, error.pos())))?;
    let root = document.root_element();
    if !root.has_tag_name((MODEL_INFO_NS, "modelInfo")) {
        return Err(Problem::malformed(
            "the root element is not `modelInfo` in the Model Info namespace",
            start_tag(root),
        ));
    }
    for node in root.descendants() {
        check_xsi_type(node)?;
    }
    let range = start_tag(root);
    if root.attribute("targetUrl").is_some() {
        return Err(Problem::unsupported(
            "a Model Info with a `targetUrl`",
            range,
        ));
    }
    let name = required(root, "name").map_err(|problem| {
        // A Model Info that declares no name is not the model that was asked for.
        Problem {
            code: Code::ModelNameMismatch,
            ..problem
        }
    })?;
    let name = name.to_owned();
    let mut info = ModelInfo {
        version: attribute(root, "version").map(str::to_owned),
        url: required(root, "url")?.to_owned(),
        strict_retrieves: boolean(root, "strictRetrieveTyping"),
        range,
        required: Vec::new(),
        types: Vec::new(),
        conversions: Vec::new(),
        contexts: Vec::new(),
        name,
    };
    for child in elements(root) {
        match child.tag_name().name() {
            "requiredModelInfo" => info.required.push(Required {
                name: required(child, "name")?.to_owned(),
                url: attribute(child, "url").map(str::to_owned),
                version: attribute(child, "version").map(str::to_owned),
                range: start_tag(child),
            }),
            "typeInfo" => {
                if let Some(ty) = type_info(child, &info.name)? {
                    info.types.push(ty);
                }
            }
            "conversionInfo" => {
                let conversion = conversion_info(child, &info.name)?;
                info.conversions.push(conversion);
            }
            "contextInfo" => {
                let context = context_info(child, &info.name)?;
                info.contexts.push(context);
            }
            _ => {}
        }
    }
    Ok(info)
}

/// A `conversionInfo`, whose function must be qualified by its Library's name.
fn conversion_info(node: Node<'_, '_>, model: &str) -> Result<ConversionInfo, Problem> {
    let range = start_tag(node);
    let name = required(node, "functionName")?;
    let (library, function) = name.split_once('.').ok_or_else(|| {
        Problem::malformed(
            format!("the conversion function `{name}` names no Library"),
            range,
        )
    })?;
    let side = |attribute: &str, child: &str| {
        specified(node, attribute, child, model, 0)?.ok_or_else(|| {
            Problem::malformed(
                format!("a `conversionInfo` must have a `{attribute}`"),
                range,
            )
        })
    };
    Ok(ConversionInfo {
        library: library.to_owned(),
        function: function.to_owned(),
        from: side("fromType", "fromTypeSpecifier")?,
        to: side("toType", "toTypeSpecifier")?,
        range,
    })
}

fn context_info(node: Node<'_, '_>, model: &str) -> Result<ContextInfo, Problem> {
    let range = start_tag(node);
    let child = elements(node)
        .find(|child| child.tag_name().name() == "contextType")
        .ok_or_else(|| Problem::malformed("a `contextInfo` must have a `contextType`", range))?;
    let name = required(child, "name")?;
    let qualifier = attribute(child, "namespace").or_else(|| attribute(child, "modelName"));
    Ok(ContextInfo {
        name: required(node, "name")?.to_owned(),
        ty: Specifier::Named(format!("{}.{name}", qualifier.unwrap_or(model))),
        keys: attribute(node, "keyElement")
            .into_iter()
            .flat_map(|keys| keys.split(';'))
            .map(|key| key.trim().to_owned())
            .collect(),
        birth_date: attribute(node, "birthDateElement").map(str::to_owned),
        range,
    })
}

/// A `typeInfo`; `None` for an anonymous list, interval, tuple, or choice type, which nothing
/// can refer to.
fn type_info(node: Node<'_, '_>, model: &str) -> Result<Option<TypeInfo>, Problem> {
    let range = start_tag(node);
    let kind = match xsi_type(node) {
        Some("SimpleTypeInfo") => Kind::Simple,
        Some("ClassInfo" | "ProfileInfo") => Kind::Class,
        Some("IntervalTypeInfo" | "ListTypeInfo" | "TupleTypeInfo" | "ChoiceTypeInfo") => {
            return Ok(None);
        }
        Some(other) => {
            return Err(Problem::malformed(
                format!("`{other}` is not a kind of type"),
                range,
            ));
        }
        None => {
            return Err(Problem::malformed(
                "a `typeInfo` must have an `xsi:type`",
                range,
            ));
        }
    };
    let name = required(node, "name")?;
    let qualifier = format!("{model}.");
    let name = name.strip_prefix(&qualifier).unwrap_or(name);
    let base = specified(node, "baseType", "baseTypeSpecifier", model, 0)?;
    if name.contains('<') || matches!(base, Some(Specifier::Generic)) {
        return Err(Problem::unsupported("a generic Model Info type", range));
    }
    if node.attribute("target").is_some() {
        return Err(Problem::unsupported(
            "a Model Info type with a `target`",
            range,
        ));
    }
    let mut class_elements = Vec::new();
    if kind == Kind::Class {
        for element in elements(node).filter(|node| node.tag_name().name() == "element") {
            class_elements.push(ElementInfo {
                name: required(element, "name")?.to_owned(),
                specifier: element_type(element, model, 0)?,
                prohibited: boolean(element, "prohibited"),
                range: start_tag(element),
            });
        }
    }
    Ok(Some(TypeInfo {
        name: name.to_owned(),
        kind,
        base,
        label: attribute(node, "label").map(str::to_owned),
        identifier: attribute(node, "identifier").map(str::to_owned),
        retrievable: boolean(node, "retrievable"),
        code_path: attribute(node, "primaryCodePath").map(str::to_owned),
        elements: class_elements,
        range,
    }))
}

/// The type of an `element`, in the current spelling (`elementType`, `elementTypeSpecifier`) or
/// the deprecated one (`type`, `typeSpecifier`).
fn element_type(node: Node<'_, '_>, model: &str, depth: u32) -> Result<Option<Specifier>, Problem> {
    Ok(
        match specified(node, "elementType", "elementTypeSpecifier", model, depth)? {
            Some(specifier) => Some(specifier),
            None => specified(node, "type", "typeSpecifier", model, depth)?,
        },
    )
}

/// The type `node` gives in a child element or an attribute; the child wins, as in the
/// translator.
fn specified(
    node: Node<'_, '_>,
    attribute_name: &str,
    child_name: &str,
    model: &str,
    depth: u32,
) -> Result<Option<Specifier>, Problem> {
    if let Some(child) = elements(node).find(|child| child.tag_name().name() == child_name) {
        return specifier(child, model, depth).map(Some);
    }
    attribute(node, attribute_name)
        .map(|name| named(name, depth, start_tag(node)))
        .transpose()
}

/// A type specifier element.
fn specifier(node: Node<'_, '_>, model: &str, depth: u32) -> Result<Specifier, Problem> {
    let range = start_tag(node);
    if depth >= SPECIFIER_LIMIT {
        return Err(too_deep(range));
    }
    let depth = depth + 1;
    match xsi_type(node) {
        Some("NamedTypeSpecifier") => {
            let name = required(node, "name")?;
            let qualifier = attribute(node, "namespace").or_else(|| attribute(node, "modelName"));
            Ok(Specifier::Named(format!(
                "{}.{name}",
                qualifier.unwrap_or(model)
            )))
        }
        Some("ListTypeSpecifier") => {
            let element = element_type(node, model, depth)?;
            Ok(element.map_or(Specifier::Missing, |element| {
                Specifier::List(Box::new(element))
            }))
        }
        Some("IntervalTypeSpecifier") => {
            let point = specified(node, "pointType", "pointTypeSpecifier", model, depth)?;
            let point = point.ok_or_else(|| {
                Problem::malformed("an `IntervalTypeSpecifier` must have a point type", range)
            })?;
            Ok(Specifier::Interval(Box::new(point)))
        }
        Some("TupleTypeSpecifier") => elements(node)
            .filter(|child| child.tag_name().name() == "element")
            .map(|element| {
                let name = required(element, "name")?.to_owned();
                let ty = match elements(element)
                    .find(|child| child.tag_name().name() == "elementType")
                {
                    Some(child) => Some(specifier(child, model, depth)?),
                    None => element_type(element, model, depth)?,
                };
                let ty = ty.ok_or_else(|| {
                    Problem::malformed("a tuple element must have a type", start_tag(element))
                })?;
                Ok((name, ty))
            })
            .collect::<Result<_, _>>()
            .map(Specifier::Tuple),
        Some("ChoiceTypeSpecifier") => elements(node)
            .filter(|child| matches!(child.tag_name().name(), "choice" | "type"))
            .map(|choice| specifier(choice, model, depth))
            .collect::<Result<_, _>>()
            .map(Specifier::Choice),
        Some("ParameterTypeSpecifier" | "BoundParameterTypeSpecifier") => Ok(Specifier::Generic),
        Some(other) => Err(Problem::malformed(
            format!("`{other}` is not a kind of type specifier"),
            range,
        )),
        // The schema fixes the type of these two, so they need no `xsi:type`.
        None if matches!(node.tag_name().name(), "choice" | "type")
            && attribute(node, "name").is_some() =>
        {
            let name = required(node, "name")?;
            let qualifier = attribute(node, "namespace").or_else(|| attribute(node, "modelName"));
            Ok(Specifier::Named(format!(
                "{}.{name}",
                qualifier.unwrap_or(model)
            )))
        }
        None => Err(Problem::malformed(
            "a type specifier must have an `xsi:type`",
            range,
        )),
    }
}

/// A type name written as a string, where `list<X>` and `interval<X>` in any case are specifiers.
fn named(name: &str, depth: u32, range: TextRange) -> Result<Specifier, Problem> {
    if depth >= SPECIFIER_LIMIT {
        return Err(too_deep(range));
    }
    let name = name.trim();
    let Some((outer, rest)) = name.split_once('<') else {
        return Ok(Specifier::Named(name.to_owned()));
    };
    let wrap: fn(Box<Specifier>) -> Specifier = match outer.trim().to_ascii_lowercase().as_str() {
        "list" => Specifier::List,
        "interval" => Specifier::Interval,
        _ => return Ok(Specifier::Generic),
    };
    let inner = rest.strip_suffix('>').ok_or_else(|| {
        Problem::malformed(format!("the type name `{name}` has no closing `>`"), range)
    })?;
    Ok(wrap(Box::new(named(inner, depth + 1, range)?)))
}

fn too_deep(range: TextRange) -> Problem {
    Problem::malformed(
        format!("a type specifier nests deeper than {SPECIFIER_LIMIT} levels"),
        range,
    )
}

/// The child elements in the Model Info namespace.
fn elements<'a, 'input>(node: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children()
        .filter(|child| child.is_element() && child.tag_name().namespace() == Some(MODEL_INFO_NS))
}

/// A non-empty attribute.
fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute(name).filter(|value| !value.is_empty())
}

/// An `xs:boolean` attribute, false without one.
fn boolean(node: Node<'_, '_>, name: &str) -> bool {
    matches!(attribute(node, name).map(str::trim), Some("true" | "1"))
}

fn required<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str, Problem> {
    attribute(node, name).ok_or_else(|| {
        Problem::malformed(
            format!("`{}` must have a `{name}`", node.tag_name().name()),
            start_tag(node),
        )
    })
}

/// The local name of an `xsi:type`, already checked by [`check_xsi_type`].
fn xsi_type<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    let value = node.attribute((XSI_NS, "type"))?.trim();
    Some(value.split_once(':').map_or(value, |(_, local)| local))
}

/// Checks that an `xsi:type`, prefixed or not, names a type of the Model Info schema.
fn check_xsi_type(node: Node<'_, '_>) -> Result<(), Problem> {
    let Some(value) = node.attribute((XSI_NS, "type")) else {
        return Ok(());
    };
    let value = value.trim();
    let (prefix, local) = match value.split_once(':') {
        Some((prefix, local)) => (Some(prefix), local),
        None => (None, value),
    };
    if node.lookup_namespace_uri(prefix) == Some(MODEL_INFO_NS) && XSI_TYPES.contains(&local) {
        return Ok(());
    }
    Err(Problem::malformed(
        format!("`{value}` is not a type of the Model Info schema"),
        start_tag(node),
    ))
}

/// The range of a node's start tag, so that a label never covers a whole document.
fn start_tag(node: Node<'_, '_>) -> TextRange {
    let range = node.range();
    let text = node
        .document()
        .input_text()
        .get(range.clone())
        .unwrap_or_default();
    // `>` may appear in an attribute value, so skip quoted text.
    let mut quote = None;
    let length = text
        .bytes()
        .position(|byte| match (quote, byte) {
            (None, b'>') => true,
            (None, b'"' | b'\'') => {
                quote = Some(byte);
                false
            }
            (Some(open), _) if byte == open => {
                quote = None;
                false
            }
            _ => false,
        })
        .map_or(text.len(), |end| end + 1);
    text_range(range.start, range.start + length)
}

/// The zero-width range at a row and column, which count characters from 1.
fn position(text: &str, at: roxmltree::TextPos) -> TextRange {
    let row = usize::try_from(at.row).unwrap_or(usize::MAX);
    let column = usize::try_from(at.col).unwrap_or(usize::MAX);
    let mut line_start = 0;
    for line in text.split_inclusive('\n').take(row.saturating_sub(1)) {
        line_start += line.len();
    }
    let rest = text.get(line_start..).unwrap_or_default();
    let offset = rest
        .char_indices()
        .nth(column.saturating_sub(1))
        .map_or(rest.len(), |(offset, _)| offset);
    let at = line_start + offset;
    text_range(at, at)
}

fn text_range(start: usize, end: usize) -> TextRange {
    let offset = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
    TextRange::new(offset(start), offset(end))
}
